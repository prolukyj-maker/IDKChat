package main

import (
	"context"
	"encoding/json"
	"net/http"
	"sort"
	"time"

	"go.mau.fi/whatsmeow/types"
)

// Only the window displayed in the client is bounded. SQLite retains the
// ordinary messages delivered by WhatsApp independently of the memory cache.
const historyViewLimit = 9999

func (a *App) readStoredLocked(chat, id string) (Msg, map[string]string, bool) {
	if a.history == nil {
		return Msg{}, nil, false
	}
	var body, raw, actors []byte
	var m Msg
	if a.history.QueryRow(`SELECT body,raw,actors FROM messages WHERE chat=? AND id=?`, chat, id).Scan(&body, &raw, &actors) != nil || json.Unmarshal(body, &m) != nil || unavailableMessage(m) || expiredMessage(m, time.Now()) {
		return Msg{}, nil, false
	}
	m.raw = raw
	var byActor map[string]string
	_ = json.Unmarshal(actors, &byActor)
	return m, byActor, true
}

func (a *App) applyStoredMutationLocked(m Msg) bool {
	if m.Advanced == nil {
		return false
	}
	adv := m.Advanced
	id := ""
	switch {
	case adv.Reaction != nil:
		id = adv.Reaction.TargetID
	case adv.Deleted:
		id = adv.DeleteTarget
	case adv.Edited:
		id = adv.EditTarget
	}
	if id == "" {
		return false
	}
	for _, v := range a.msgs {
		if v.Chat == m.Chat && v.ID == id {
			return false
		}
	}
	target, actors, ok := a.readStoredLocked(m.Chat, id)
	if !ok {
		return false
	}
	if target.Kind == "deleted" || unavailableMessage(target) {
		return true
	}
	key := m.Chat + "|" + id
	isolated := &App{msgs: []Msg{target}, reactionActors: map[string]map[string]string{key: actors}}
	if !isolated.applyAdvanced(m) {
		return false
	}
	if a.reactionActors == nil {
		a.reactionActors = map[string]map[string]string{}
	}
	if isolated.msgs[0].Kind != "deleted" {
		a.reactionActors[key] = isolated.reactionActors[key]
	}
	a.saveMsgLocked(isolated.msgs[0])
	delete(a.reactionActors, key)
	return true
}

func messageLess(a, b Msg) bool {
	if a.Time != b.Time {
		return a.Time < b.Time
	}
	return a.ID < b.ID
}
func (a *App) historyViewLocked(chat string, limit int) ([]Msg, error) {
	entries := map[string]Msg{}
	add := func(m Msg) {
		if expiredMessage(m, time.Now()) || (chat != "" && m.Chat != chat) {
			return
		}
		key := m.Chat + "|" + m.ID
		if chat == "" {
			key = m.Chat
			if old, ok := entries[key]; ok && messageLess(m, old) {
				return
			}
		}
		m.HasRich = m.Rich != ""
		// Rich content is fetched on demand through /rich/get to keep history
		// responses bounded while retaining its availability in SQLite.
		m.raw = nil
		entries[key] = m
	}
	if a.history != nil {
		if chat == "" {
			rows, err := a.history.Query("SELECT chat,ts FROM chat_activity")
			if err != nil {
				return nil, err
			}
			defer rows.Close()
			for rows.Next() {
				m := Msg{Kind: "chat_index", Text: "Actividad anterior"}
				if err := rows.Scan(&m.Chat, &m.Time); err != nil {
					return nil, err
				}
				add(m)
			}
			if err := rows.Err(); err != nil {
				return nil, err
			}
			rows.Close()
		}
		q := `SELECT body FROM messages WHERE chat=? AND (expires=0 OR expires>?) ORDER BY ts DESC,id DESC LIMIT ?`
		var args []any = []any{chat, time.Now().Unix(), limit}
		if chat == "" {
			q = `SELECT m.body FROM (SELECT DISTINCT chat FROM messages) c JOIN messages m ON m.chat=c.chat AND m.id=(SELECT x.id FROM messages x WHERE x.chat=c.chat AND (x.expires=0 OR x.expires>?) ORDER BY x.ts DESC,x.id DESC LIMIT 1)`
			args = []any{time.Now().Unix()}
		}
		rows, err := a.history.Query(q, args...)
		if err != nil {
			return nil, err
		}
		defer rows.Close()
		for rows.Next() {
			var b []byte
			var m Msg
			if err = rows.Scan(&b); err != nil {
				return nil, err
			}
			if json.Unmarshal(b, &m) == nil && !unavailableMessage(m) {
				add(m)
			}
		}
		if err = rows.Err(); err != nil {
			return nil, err
		}
	}
	for _, m := range a.msgs {
		add(m)
	}
	out := make([]Msg, 0, len(entries))
	for _, m := range entries {
		out = append(out, m)
	}
	sort.Slice(out, func(i, j int) bool { return messageLess(out[i], out[j]) })
	if chat != "" && len(out) > limit {
		out = out[len(out)-limit:]
	}
	return out, nil
}

func (a *App) oldestHistoryLocked(chat string) (Msg, bool) {
	var oldest Msg
	found := false
	add := func(m Msg) {
		if m.Chat != chat || m.ID == "" || m.Time <= 0 || unavailableMessage(m) || m.Kind == "deleted" || m.Kind == "protocol" || m.Kind == "reaction" || m.Kind == "poll_update" {
			return
		}
		if !found || messageLess(m, oldest) {
			oldest = m
			found = true
		}
	}
	if a.history != nil {
		rows, e := a.history.Query(`SELECT body FROM messages WHERE chat=? ORDER BY ts ASC,id ASC`, chat)
		if e == nil {
			for rows.Next() {
				var b []byte
				var m Msg
				if rows.Scan(&b) == nil && json.Unmarshal(b, &m) == nil {
					add(m)
					if found {
						break
					}
				}
			}
			rows.Close()
		}
	}
	for _, m := range a.msgs {
		add(m)
	}
	return oldest, found
}

func (a *App) registerHistory(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/history/request", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		var p struct{ Chat string }
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		j, e := types.ParseJID(p.Chat)
		if e != nil || !chatAllowed(j) {
			http.Error(w, "Chat inválido", 400)
			return
		}
		if !a.canSend() {
			http.Error(w, "Conecta WhatsApp primero", 409)
			return
		}
		a.mu.Lock()
		old, ok := a.oldestHistoryLocked(j.String())
		if !ok {
			a.mu.Unlock()
			http.Error(w, "Necesitas al menos un mensaje de este chat para solicitar anteriores", 409)
			return
		}
		now := time.Now()
		if a.historyRequests == nil {
			a.historyRequests = map[string]time.Time{}
		}
		if now.Sub(a.historyRequests[j.String()]) < time.Minute {
			a.mu.Unlock()
			http.Error(w, "Ya solicitaste historial. Espera un minuto antes de volver a pedirlo", 429)
			return
		}
		a.historyRequests[j.String()] = now
		a.mu.Unlock()
		info := &types.MessageInfo{MessageSource: types.MessageSource{Chat: j, IsFromMe: old.Mine, IsGroup: j.Server == types.GroupServer}, ID: types.MessageID(old.ID), Timestamp: time.Unix(old.Time, 0)}
		ctx, cancel := context.WithTimeout(r.Context(), 30*time.Second)
		defer cancel()
		_, err := a.cli.SendPeerMessage(ctx, a.cli.BuildHistorySyncRequest(info, 50))
		if err != nil {
			a.mu.Lock()
			delete(a.historyRequests, j.String())
			a.mu.Unlock()
			http.Error(w, "No se pudo solicitar historial al teléfono", 502)
			return
		}
		respond(w, map[string]any{"requested": true, "count": 50})
	})
}
