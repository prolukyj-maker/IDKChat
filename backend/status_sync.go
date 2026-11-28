package main

import (
	"context"
	"encoding/json"
	"log"
	"net/http"
	"time"

	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
)

// Separate, account-scoped cache, never part of chat history. The expiry is
// derived from the original publication, not the time it was synchronized.
const statusSchema = `CREATE TABLE IF NOT EXISTS status_cache(key TEXT PRIMARY KEY, expires INTEGER NOT NULL, body BLOB, raw BLOB, revoked INTEGER NOT NULL DEFAULT 0); CREATE INDEX IF NOT EXISTS status_cache_expiry ON status_cache(expires); CREATE TABLE IF NOT EXISTS status_mutes(sender TEXT PRIMARY KEY)`

func (a *App) saveStatusLocked(key string, m Msg) {
	if a.history == nil || !statusAlive(m, time.Now()) || temporary(m) {
		return
	}
	body, err := json.Marshal(m)
	if err != nil {
		return
	}
	_, err = a.history.Exec(`INSERT INTO status_cache(key,expires,body,raw,revoked) VALUES(?,?,?,?,0) ON CONFLICT(key) DO UPDATE SET expires=excluded.expires,body=excluded.body,raw=excluded.raw WHERE status_cache.revoked=0`, key, m.Time+86400, body, m.raw)
	if err != nil {
		log.Print("estados: no se pudo guardar caché")
	}
}
func (a *App) deleteStatusLocked(key string) {
	delete(a.statuses, key)
	if a.history != nil {
		_, _ = a.history.Exec(`DELETE FROM status_cache WHERE key=?`, key)
	}
}
func (a *App) revokeStatusLocked(key string) {
	delete(a.statuses, key)
	delete(a.statusMissing, key)
	if a.statusRevoked == nil {
		a.statusRevoked = map[string]int64{}
	}
	expires := time.Now().Add(24 * time.Hour).Unix()
	a.statusRevoked[key] = expires
	if a.history != nil {
		_, _ = a.history.Exec(`INSERT INTO status_cache(key,expires,revoked) VALUES(?,?,1) ON CONFLICT(key) DO UPDATE SET expires=excluded.expires,body=NULL,raw=NULL,revoked=1`, key, expires)
	}
}
func (a *App) restoreStatusesLocked() {
	if a.history == nil {
		return
	}
	now := time.Now()
	_, _ = a.history.Exec(`DELETE FROM status_cache WHERE expires<=?`, now.Unix())
	rows, err := a.history.Query(`SELECT key,expires,body,raw,revoked FROM status_cache ORDER BY expires DESC`)
	if err != nil {
		log.Print("estados: no se pudo leer caché")
		return
	}
	defer rows.Close()
	if a.statuses == nil {
		a.statuses = map[string]Msg{}
	}
	if a.statusRevoked == nil {
		a.statusRevoked = map[string]int64{}
	}
	for rows.Next() {
		var key string
		var expires int64
		var body, raw []byte
		var revoked bool
		if rows.Scan(&key, &expires, &body, &raw, &revoked) != nil {
			continue
		}
		if revoked {
			a.statusRevoked[key] = expires
			delete(a.statuses, key)
			continue
		}
		var m Msg
		if json.Unmarshal(body, &m) != nil || !statusAlive(m, now) || temporary(m) {
			continue
		}
		if _, ok := a.statuses[key]; !ok && len(a.statuses) < 500 {
			m.raw = raw
			a.statuses[key] = m
		}
	}
}

// Apply only read events from our own linked devices. Never infer a view from
// another contact's receipt or from merely downloading a status.
func (a *App) syncStatusReceipt(v *events.Receipt) {
	if v == nil || (v.Type != types.ReceiptTypeReadSelf && !(v.Type == types.ReceiptTypeRead && v.IsFromMe)) {
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if !a.linked {
		return
	}
	a.pruneStatusesLocked(time.Now())
	for key, m := range a.statuses {
		if m.Mine || m.StatusSeen || m.Chat != v.Chat.String() {
			continue
		}
		if !v.MessageSender.IsEmpty() && m.Sender != v.MessageSender.ToNonAD().String() {
			continue
		}
		for _, id := range v.MessageIDs {
			if m.ID == string(id) {
				m.StatusSeen = true
				a.statuses[key] = m
				a.saveStatusLocked(key, m)
				break
			}
		}
	}
}

// No documented fetch-all API: request the missing references we actually received
// and a normal history batch from a real, active personal status anchor.
func (a *App) registerStatusSync(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/statuses/sync", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		if !a.canSend() {
			http.Error(w, "Conecta WhatsApp primero", 409)
			return
		}
		a.mu.Lock()
		now := time.Now()
		a.pruneStatusesLocked(now)
		personal, groups := 0, 0
		for _, m := range a.statuses {
			if m.GroupStatus {
				groups++
			} else {
				personal++
			}
		}
		pending := len(a.statusMissing)
		anchor, hasAnchor := a.statusHistoryAnchorLocked(now)
		if !hasAnchor {
			a.mu.Unlock()
			respond(w, map[string]any{"requested": false, "reason": "no_anchor", "personal": personal, "groups": groups, "pending": pending})
			return
		}
		if now.Sub(a.statusRequest) < time.Minute {
			a.mu.Unlock()
			http.Error(w, "Espera un minuto antes de volver a solicitar estados", 429)
			return
		}
		a.statusRequest = now
		refs := a.takeMissingStatusesLocked(now, 5)
		a.mu.Unlock()
		ctx, cancel := context.WithTimeout(r.Context(), 45*time.Second)
		defer cancel()
		retried, failed := 0, 0
		for _, ref := range refs {
			// Recheck to avoid requesting a status already received/revoked meanwhile.
			a.mu.RLock()
			key, valid := statusRecoveryKey(ref.Info, time.Now())
			_, stillPending := a.statusMissing[key]
			allowed := a.linked && valid && stillPending && a.statusRevoked[key] <= time.Now().Unix()
			a.mu.RUnlock()
			if !allowed {
				continue
			}
			if _, err := a.cli.SendPeerMessage(ctx, a.cli.BuildUnavailableMessageRequest(ref.Info.Chat, ref.Info.Sender, string(ref.Info.ID))); err != nil {
				failed++
				log.Print("estados: no se pudo solicitar una actualización pendiente")
			} else {
				retried++
			}
		}
		historyRequested := false
		if a.canSend() {
			a.mu.RLock()
			anchorKey, valid := statusRecoveryKey(anchor, time.Now())
			valid = valid && a.statusRevoked[anchorKey] <= time.Now().Unix()
			a.mu.RUnlock()
			if valid {
				if _, err := a.cli.SendPeerMessage(ctx, a.cli.BuildHistorySyncRequest(&anchor, 50)); err != nil {
					failed++
					log.Print("estados: el teléfono no aceptó la solicitud de historial")
				} else {
					historyRequested = true
				}
			}
		}
		log.Printf("estados: recuperación solicitada: %d referencias, historial=%t, errores=%d", retried, historyRequested, failed)
		respond(w, map[string]any{"requested": retried > 0 || historyRequested, "experimental": true, "historyRequested": historyRequested, "retried": retried, "failed": failed, "personal": personal, "groups": groups, "pending": pending})
	})
}
