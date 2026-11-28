package main

import (
	"crypto/sha256"
	"database/sql"
	"encoding/json"
	"fmt"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"log"
	"os"
	"path/filepath"
	"sort"
	"time"
)

const historyLimit = 3000
const historySchema = `CREATE TABLE IF NOT EXISTS chat_activity(chat TEXT PRIMARY KEY, ts INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS messages(chat TEXT NOT NULL,id TEXT NOT NULL, ts INTEGER NOT NULL, body BLOB NOT NULL, raw BLOB, actors BLOB, expires INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(chat,id)); CREATE INDEX IF NOT EXISTS messages_ts ON messages(ts); CREATE INDEX IF NOT EXISTS messages_chat_ts ON messages(chat,ts DESC,id DESC); CREATE TABLE IF NOT EXISTS names(jid TEXT PRIMARY KEY,name TEXT NOT NULL); CREATE TABLE IF NOT EXISTS archived(jid TEXT PRIMARY KEY,value INTEGER NOT NULL)`

func chatAllowed(j types.JID) bool {
	return j.User != "" && (j.Server == types.DefaultUserServer || j.Server == types.HiddenUserServer || j.Server == types.GroupServer)
}
func temporary(m Msg) bool {
	return m.ExpiresAt > 0 || (m.Advanced != nil && (m.Advanced.ViewOnce || m.Advanced.Ephemeral))
}

// All database access is serialized by a.mu. The filename is account scoped.
func (a *App) openHistory() error {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.history != nil || a.cli.Store.ID == nil {
		return nil
	}
	sum := sha256.Sum256([]byte(a.cli.Store.ID.ToNonAD().String()))
	path := filepath.Join(a.dataDir, fmt.Sprintf("history-%x.db", sum[:16]))
	f, err := os.OpenFile(path, os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		return err
	}
	f.Close()
	if err = os.Chmod(path, 0600); err != nil {
		return err
	}
	db, err := sql.Open("sqlite", "file:"+path+"?_pragma=busy_timeout(5000)&_pragma=secure_delete(1)")
	if err != nil {
		return err
	}
	db.SetMaxOpenConns(1)
	if _, err = db.Exec(historySchema + ";" + stickerSchema + ";" + statusSchema + ";" + toolsSchema + ";" + clientSchema + ";" + prioritySchema); err != nil {
		db.Close()
		return err
	}
	if err = migrateExpiry(db); err != nil {
		db.Close()
		return err
	}
	if err = purgeExpiredRows(db, time.Now().Unix()); err != nil {
		db.Close()
		return err
	}
	rows, err := db.Query(`SELECT body,raw,actors FROM (SELECT * FROM messages ORDER BY ts DESC LIMIT ?) ORDER BY ts ASC`, historyLimit)
	if err != nil {
		db.Close()
		return err
	}
	for rows.Next() {
		var body, raw, actors []byte
		var m Msg
		if rows.Scan(&body, &raw, &actors) != nil || json.Unmarshal(body, &m) != nil || unavailableMessage(m) {
			continue
		}
		m.raw = raw
		a.msgs = append(a.msgs, m)
		if len(actors) > 0 {
			var byActor map[string]string
			if json.Unmarshal(actors, &byActor) == nil {
				if a.reactionActors == nil {
					a.reactionActors = map[string]map[string]string{}
				}
				a.reactionActors[m.Chat+"|"+m.ID] = byActor
			}
		}
	}
	rows.Close()
	rows, err = db.Query(`SELECT jid,name FROM names`)
	if err == nil {
		if a.names == nil {
			a.names = map[string]string{}
		}
		for rows.Next() {
			var j, n string
			if rows.Scan(&j, &n) == nil {
				a.names[j] = n
			}
		}
		rows.Close()
	}
	rows, err = db.Query(`SELECT jid,value FROM archived`)
	if err == nil {
		if a.archived == nil {
			a.archived = map[string]bool{}
		}
		for rows.Next() {
			var j string
			var v bool
			if rows.Scan(&j, &v) == nil {
				a.archived[j] = v
			}
		}
		rows.Close()
	}
	a.history = db
	a.restoreStatusesLocked()
	return nil
}
func (a *App) saveNameLocked(jid, name string) {
	if a.history != nil {
		if _, e := a.history.Exec(`INSERT INTO names(jid,name) VALUES(?,?) ON CONFLICT(jid) DO UPDATE SET name=excluded.name`, jid, name); e != nil {
			log.Print("historial: no se pudo guardar nombre")
		}
	}
}
func (a *App) saveMsgLocked(m Msg) bool {
	if a.history != nil && unavailableMessage(m) {
		_, _ = a.history.Exec(`DELETE FROM messages WHERE chat=? AND id=?`, m.Chat, m.ID)
		return false
	}
	if a.history == nil || m.ID == "" || m.Kind == "protocol" || m.Kind == "reaction" || m.Kind == "poll_update" {
		return false
	}
	body, e := json.Marshal(m)
	if e != nil {
		return false
	}
	actors, _ := json.Marshal(a.reactionActors[m.Chat+"|"+m.ID])
	if _, e = a.history.Exec(`INSERT INTO messages(chat,id,ts,body,raw,actors,expires) VALUES(?,?,?,?,?,?,?) ON CONFLICT(chat,id) DO UPDATE SET ts=excluded.ts,body=excluded.body,raw=excluded.raw,actors=excluded.actors,expires=excluded.expires`, m.Chat, m.ID, m.Time, body, m.raw, actors, m.ExpiresAt); e != nil {
		log.Printf("historial: no se pudo guardar mensaje: %v", e)
		return false
	}
	return true
}
func (a *App) importHistory(v *events.HistorySync) {
	if v.Data == nil {
		return
	}
	// Prevent a history batch being staged for a different linked account.
	epoch := uint64(0)
	if a.syncQueue != nil {
		a.syncSessionMu.Lock()
		defer a.syncSessionMu.Unlock()
		epoch = a.syncQueue.generation()
		a.mu.RLock()
		linked := a.linked
		a.mu.RUnlock()
		if !linked {
			return
		}
	}
	log.Printf("sincronización: lote %s, fragmento %d, progreso %d, %d estados directos", v.Data.GetSyncType().String(), v.Data.GetChunkOrder(), v.Data.GetProgress(), len(v.Data.GetStatusV3Messages()))
	statusParsed, statusFailed := 0, 0
	indexOnly := !a.fullHistory && v.Data.GetSyncType().String() != "ON_DEMAND"
	statusHistory := v.Data.GetStatusV3Messages()
	if indexOnly {
		statusHistory = nil
	}
	for _, h := range statusHistory {
		if h == nil {
			continue
		}
		chat, ok := historyStatusChat(h.GetKey().GetRemoteJID())
		if !ok {
			statusFailed++
			continue
		}
		ev, e := a.cli.ParseWebMessage(chat, h)
		if e == nil && ev != nil {
			statusParsed++
			if !a.ingestGroupStatus(ev) && chat == types.StatusBroadcastJID {
				a.ingestStatus(ev)
			}
		} else {
			statusFailed++
		}
	}
	var pending []*events.Message
	unread := map[string]bool{}

	activity := make(map[string]int64)
	for _, c := range v.Data.GetConversations() {
		j, e := types.ParseJID(c.GetID())
		if e != nil {
			continue
		}
		if j == types.StatusBroadcastJID {
			if indexOnly {
				continue
			}
			for _, h := range c.GetMessages() {
				if h.GetMessage() == nil {
					continue
				}
				ev, err := a.cli.ParseWebMessage(j, h.GetMessage())
				if err == nil && ev != nil {
					statusParsed++
					if !a.ingestGroupStatus(ev) {
						a.ingestStatus(ev)
					}
				} else {
					statusFailed++
				}
			}
			continue
		}
		if !chatAllowed(j) {
			continue
		}
		if firstInt(c.ProtoReflect(), "unreadCount") > 0 {
			unread[j.String()] = true
		}
		a.setName(j.String(), c.GetName())
		if v.Data.GetSyncType().String() != "ON_DEMAND" {
			cp := c.ProtoReflect()
			if f := cp.Descriptor().Fields().ByJSONName("ephemeralExpiration"); f != nil && cp.Has(f) {
				a.saveTimer(j.String(), firstInt(cp, "ephemeralExpiration"), firstInt(cp, "ephemeralSettingTimestamp"))
			}
		}
		if c.Archived != nil && v.Data.GetSyncType().String() != "ON_DEMAND" {
			a.setArchived(j, c.GetArchived())
		}
		if indexOnly {
			ts := max(c.GetConversationTimestamp(), c.GetLastMsgTimestamp())
			if ts == 0 {
				for _, h := range c.GetMessages() {
					ts = max(ts, h.GetMessage().GetMessageTimestamp())
				}
			}
			activity[j.String()] = max(activity[j.String()], int64(ts))
			continue
		}
		for _, h := range c.GetMessages() {
			if h.GetMessage() == nil {
				continue
			}
			ev, e := a.cli.ParseWebMessage(j, h.GetMessage())
			if e == nil && ev != nil {
				pending = append(pending, ev)
				if h.GetMessage().GetStarred() && !ev.IsViewOnce && !ev.IsEphemeral && messageExpiry(ev.Message, ev.Info.Timestamp.Unix()) == 0 {
					a.markMessage(j.String(), string(ev.Info.ID), "star", 1, 0)
				}
			}
		}
	}
	if len(activity) > 0 {
		a.mu.Lock()
		if a.history != nil {
			if err := saveChatActivity(a.history, activity); err != nil {
				log.Printf("historial: no se pudo guardar el orden de chats: %v", err)
			}
		}
		a.mu.Unlock()
	}
	sort.SliceStable(pending, func(i, j int) bool { return pending[i].Info.Timestamp.Before(pending[j].Info.Timestamp) })
	log.Printf("historial: lote %s, %d conversaciones, %d mensajes recibidos", v.Data.GetSyncType().String(), len(v.Data.GetConversations()), len(pending))
	if a.syncQueue == nil {
		for _, ev := range pending {
			a.ingestMessage(ev, true)
		}
	} else {
		byChat := map[string][]syncEntry{}
		for _, ev := range pending {
			chat := ev.Info.Chat.String()
			byChat[chat] = append(byChat[chat], syncEntry{event: ev, historical: true})
		}
		// Also account for unread messages previously delivered to this client.
		a.mu.RLock()
		if a.history != nil {
			if rows, e := a.history.Query(`SELECT DISTINCT chat FROM unread_messages`); e == nil {
				for rows.Next() {
					var chat string
					if rows.Scan(&chat) == nil {
						unread[chat] = true
					}
				}
				rows.Close()
			}
		}
		a.mu.RUnlock()
		for chat, entries := range byChat {
			a.syncQueue.submit(epoch, chat, entries, unread[chat])
		}
	}
	a.mu.Lock()
	if a.linked {
		a.historyBatches++
		if a.syncQueue == nil {
			a.historyReceived += len(pending)
		}
		a.historyLast = time.Now().Unix()
		log.Printf("estados: lote procesado: %d interpretados, %d fallidos, %d vigentes en caché", statusParsed, statusFailed, len(a.statuses))
	}
	a.mu.Unlock()
}

// Preserve the actual group for group status entries in a status history batch.
// Do not turn an unrelated private message into a status.
func historyStatusChat(remote string) (types.JID, bool) {
	if remote == "" || remote == types.StatusBroadcastJID.String() {
		return types.StatusBroadcastJID, true
	}
	j, err := types.ParseJID(remote)
	return j, err == nil && j.Server == types.GroupServer && j.User != ""
}

func saveChatActivity(db *sql.DB, activity map[string]int64) error {
	tx, err := db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	for chat, ts := range activity {
		if _, err := tx.Exec(`INSERT INTO chat_activity VALUES(?,?) ON CONFLICT(chat) DO UPDATE SET ts=max(ts,excluded.ts)`, chat, ts); err != nil {
			return err
		}
	}
	return tx.Commit()
}
