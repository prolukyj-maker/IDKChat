package main

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"go.mau.fi/whatsmeow/appstate"
	"go.mau.fi/whatsmeow/proto/waCommon"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/proto/waSyncAction"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"google.golang.org/protobuf/proto"
	"google.golang.org/protobuf/reflect/protoreflect"
	"net/http"
	"net/url"
	"regexp"
	"strings"
	"time"
)

const prioritySchema = `CREATE TABLE IF NOT EXISTS reading_positions(chat TEXT PRIMARY KEY,body TEXT NOT NULL); CREATE TABLE IF NOT EXISTS removed_messages(chat TEXT,id TEXT,PRIMARY KEY(chat,id)); CREATE TABLE IF NOT EXISTS cleared_chats(chat TEXT PRIMARY KEY,cutoff INTEGER NOT NULL,removed INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS drafts(chat TEXT PRIMARY KEY,body TEXT NOT NULL); CREATE TABLE IF NOT EXISTS chat_timers(chat TEXT PRIMARY KEY,seconds INTEGER NOT NULL,ts INTEGER NOT NULL);`

func (a *App) suppressedLocked(m Msg) bool {
	if a.history == nil {
		return false
	}
	var n int
	err := a.history.QueryRow(`SELECT EXISTS(SELECT 1 FROM removed_messages WHERE chat=? AND id=?) OR EXISTS(SELECT 1 FROM cleared_chats WHERE chat=? AND cutoff>=?)`, m.Chat, m.ID, m.Chat, m.Time).Scan(&n)
	return err == nil && n != 0
}
func (a *App) removeLocal(chat, id string, cutoff int64, remove bool) error {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.history == nil {
		return errors.New("Historial no disponible")
	}
	tx, e := a.history.Begin()
	if e != nil {
		return e
	}
	defer tx.Rollback()
	clause := "chat=? AND id=?"
	args := []any{chat, id}
	if id != "" {
		_, e = tx.Exec(`INSERT OR IGNORE INTO removed_messages VALUES(?,?)`, chat, id)
	} else {
		if cutoff <= 0 {
			return errors.New("Falta el límite del historial")
		}
		_, e = tx.Exec(`INSERT INTO cleared_chats VALUES(?,?,?) ON CONFLICT(chat) DO UPDATE SET cutoff=max(cutoff,excluded.cutoff),removed=CASE WHEN excluded.cutoff>=cutoff THEN excluded.removed ELSE removed END`, chat, cutoff, boolNum(remove))
		clause = "chat=? AND id IN (SELECT id FROM messages WHERE chat=? AND ts<=?)"
		args = []any{chat, chat, cutoff}
	}
	if e != nil {
		return e
	}
	for _, t := range []string{"unread_messages", "delivery", "message_marks", "poll_votes", "messages"} {
		if _, e = tx.Exec(`DELETE FROM `+t+` WHERE `+clause, args...); e != nil {
			return e
		}
	}
	if id == "" && remove {
		for _, q := range []string{`DELETE FROM chat_activity WHERE chat=?`, `DELETE FROM drafts WHERE chat=?`, `DELETE FROM reading_positions WHERE chat=?`, `DELETE FROM chat_options WHERE chat=?`, `DELETE FROM archived WHERE jid=?`} {
			if _, e = tx.Exec(q, chat); e != nil {
				return e
			}
		}
	}
	if e = tx.Commit(); e != nil {
		return e
	}
	kept := a.msgs[:0]
	for _, m := range a.msgs {
		if m.Chat == chat && ((id != "" && m.ID == id) || (id == "" && m.Time <= cutoff)) {
			delete(a.reactionActors, m.Chat+"|"+m.ID)
			continue
		}
		kept = append(kept, m)
	}
	clear(a.msgs[len(kept):])
	a.msgs = kept
	if id == "" && remove {
		delete(a.archived, chat)
	}
	return nil
}
func lastKey(m Msg) *waCommon.MessageKey {
	k := &waCommon.MessageKey{RemoteJID: proto.String(m.Chat), ID: proto.String(m.ID), FromMe: proto.Bool(m.Mine)}
	if strings.HasSuffix(m.Chat, "@g.us") && !m.Mine {
		k.Participant = proto.String(m.Sender)
	}
	return k
}
func deletionPatch(j types.JID, m Msg, action string) appstate.PatchInfo {
	if action == "delete_chat" {
		return appstate.BuildDeleteChat(j, time.Unix(m.Time, 0), lastKey(m), false)
	}
	if action == "delete_me" {
		return appstate.PatchInfo{Type: appstate.WAPatchRegularHigh, Mutations: []appstate.MutationInfo{{Index: []string{appstate.IndexDeleteMessageForMe, j.String(), m.ID, map[bool]string{true: "1", false: "0"}[m.Mine], "0"}, Version: 3, Value: &waSyncAction.SyncActionValue{DeleteMessageForMeAction: &waSyncAction.DeleteMessageForMeAction{DeleteMedia: proto.Bool(false), MessageTimestamp: proto.Int64(m.Time)}}}}}
	}
	return appstate.PatchInfo{Type: appstate.WAPatchRegularHigh, Mutations: []appstate.MutationInfo{{Index: []string{appstate.IndexClearChat, j.String(), "1", "0"}, Version: 6, Value: &waSyncAction.SyncActionValue{ClearChatAction: &waSyncAction.ClearChatAction{MessageRange: &waSyncAction.SyncActionMessageRange{LastMessageTimestamp: proto.Int64(m.Time), Messages: []*waSyncAction.SyncActionMessage{{Key: lastKey(m), Timestamp: proto.Int64(m.Time)}}}}}}}}
}
func timerValid(n int64) bool { return n == 0 || n == 86400 || n == 604800 || n == 7776000 }
func (a *App) saveTimer(chat string, n, ts int64) {
	if !timerValid(n) {
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.history != nil {
		_, _ = a.history.Exec(`INSERT INTO chat_timers VALUES(?,?,?) ON CONFLICT(chat) DO UPDATE SET seconds=excluded.seconds,ts=excluded.ts WHERE excluded.ts>=chat_timers.ts`, chat, n, ts)
	}
}
func (a *App) timer(chat string) (int64, bool) {
	a.mu.RLock()
	defer a.mu.RUnlock()
	if a.history == nil {
		return 0, false
	}
	var n int64
	e := a.history.QueryRow(`SELECT seconds FROM chat_timers WHERE chat=?`, chat).Scan(&n)
	return n, e == nil
}
func addExpiration(m *waE2E.Message, n int64) {
	if n <= 0 || !timerValid(n) || m == nil {
		return
	}
	if m.Conversation != nil {
		m.ExtendedTextMessage = &waE2E.ExtendedTextMessage{Text: m.Conversation}
		m.Conversation = nil
	}
	pm := m.ProtoReflect()
	for i := 0; i < pm.Descriptor().Fields().Len(); i++ {
		f := pm.Descriptor().Fields().Get(i)
		if f.Kind() != protoreflect.MessageKind || f.IsList() || f.IsMap() || !pm.Has(f) {
			continue
		}
		p := pm.Mutable(f).Message()
		cf := p.Descriptor().Fields().ByJSONName("contextInfo")
		if cf == nil || cf.Kind() != protoreflect.MessageKind {
			continue
		}
		c := p.Mutable(cf).Message()
		ef := c.Descriptor().Fields().ByJSONName("expiration")
		if ef != nil && ef.Kind() == protoreflect.Uint32Kind {
			c.Set(ef, protoreflect.ValueOfUint32(uint32(n)))
			return
		}
	}
}
func (a *App) prepareTimed(ctx context.Context, j types.JID, m *waE2E.Message) {
	if !chatAllowed(j) {
		return
	}
	n, known := a.timer(j.String())
	if j.Server == types.GroupServer && !known {
		if g, e := a.cli.GetGroupInfo(ctx, j); e == nil && g != nil {
			n = int64(g.DisappearingTimer)
			a.saveTimer(j.String(), n, time.Now().Unix())
		}
	}
	addExpiration(m, n)
}
func (a *App) timerProtocol(j types.JID, m *waE2E.Message, ts int64) {
	p := m.GetProtocolMessage()
	if p != nil && p.GetType().String() == "EPHEMERAL_SETTING" {
		a.saveTimer(j.String(), int64(p.GetEphemeralExpiration()), ts)
	}
}
func rangeCutoff(p protoreflect.Message) int64 {
	if p == nil {
		return 0
	}
	r := nested(p, "messageRange")
	if r == nil {
		return 0
	}
	return firstInt(r, "lastMessageTimestamp")
}
func (a *App) priorityEvent(ev any) {
	switch v := ev.(type) {
	case *events.DeleteForMe:
		if chatAllowed(v.ChatJID) && v.MessageID != "" {
			_ = a.removeLocal(v.ChatJID.String(), v.MessageID, 0, false)
		}
	case *events.DeleteChat:
		if v.Action != nil && chatAllowed(v.JID) {
			if n := rangeCutoff(v.Action.ProtoReflect()); n > 0 {
				_ = a.removeLocal(v.JID.String(), "", n, true)
			}
		}
	case *events.ClearChat:
		if v.Action != nil && chatAllowed(v.JID) {
			if n := rangeCutoff(v.Action.ProtoReflect()); n > 0 {
				_ = a.removeLocal(v.JID.String(), "", n, false)
			}
		}
	case *events.GroupInfo:
		if v.Ephemeral != nil {
			a.saveTimer(v.JID.String(), int64(v.Ephemeral.DisappearingTimer), v.Timestamp.Unix())
		}
	case *events.Contact:
		if v.Action != nil {
			go a.resolveName(v.JID.String())
		}
	}
}

type LinkCard struct {
	URL         string `json:"url"`
	Title       string `json:"title,omitempty"`
	Description string `json:"description,omitempty"`
}

var linkRE = regexp.MustCompile(`https?://[^\s<>"']+`)

func linkURL(s string) string {
	u, e := url.Parse(strings.TrimRight(s, ".,;!?)]}"))
	if e != nil || u.Hostname() == "" || u.User != nil || (u.Scheme != "http" && u.Scheme != "https") {
		return ""
	}
	return u.String()
}
func messageLink(m *waE2E.Message, text string) *LinkCard {
	u := linkURL(linkRE.FindString(text))
	if u == "" {
		return nil
	}
	r := &LinkCard{URL: u}
	if x := m.GetExtendedTextMessage(); x != nil {
		if linkURL(x.GetMatchedText()) == u {
			r.Title = shorten(x.GetTitle(), 200)
			r.Description = shorten(x.GetDescription(), 500)
		}
	}
	return r
}
func addLink(m *waE2E.Message, text string) {
	l := messageLink(m, text)
	if l == nil {
		return
	}
	if m.Conversation != nil {
		m.ExtendedTextMessage = &waE2E.ExtendedTextMessage{Text: m.Conversation}
		m.Conversation = nil
	}
	if x := m.GetExtendedTextMessage(); x != nil {
		x.MatchedText = proto.String(l.URL)
	}
}
func (a *App) registerPriority(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/priority", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		var p struct{ Action, Chat, ID, Text string }
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 65536)).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		j, e := types.ParseJID(p.Chat)
		if e != nil || !chatAllowed(j) {
			http.Error(w, "Chat inválido", 400)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 30*time.Second)
		defer cancel()
		switch p.Action {
		case "reading_get", "reading_set":
			a.mu.Lock()
			defer a.mu.Unlock()
			if a.history == nil {
				http.Error(w, "Historial no disponible", 409)
				return
			}
			if p.Action == "reading_get" {
				var t string
				e = a.history.QueryRow(`SELECT body FROM reading_positions WHERE chat=?`, p.Chat).Scan(&t)
				if e != nil && !errors.Is(e, sql.ErrNoRows) {
					http.Error(w, "Posición no disponible", 500)
					return
				}
				respond(w, map[string]string{"text": t})
				return
			}
			if len(p.Text) > 2048 || !json.Valid([]byte(p.Text)) {
				http.Error(w, "Posición inválida", 400)
				return
			}
			_, e = a.history.Exec(`INSERT INTO reading_positions VALUES(?,?) ON CONFLICT(chat) DO UPDATE SET body=excluded.body`, p.Chat, p.Text)
		case "draft_get", "draft_set":
			a.mu.Lock()
			defer a.mu.Unlock()
			if a.history == nil {
				http.Error(w, "Historial no disponible", 409)
				return
			}
			if p.Action == "draft_get" {
				var t string
				e = a.history.QueryRow(`SELECT body FROM drafts WHERE chat=?`, p.Chat).Scan(&t)
				if e != nil && !errors.Is(e, sql.ErrNoRows) {
					http.Error(w, "Borrador no disponible", 500)
					return
				}
				respond(w, map[string]string{"text": t})
				return
			}
			if len(p.Text) > 32768 {
				http.Error(w, "Borrador demasiado largo", 400)
				return
			}
			if p.Text == "" {
				_, e = a.history.Exec(`DELETE FROM drafts WHERE chat=?`, `DELETE FROM reading_positions WHERE chat=?`, p.Chat)
			} else {
				_, e = a.history.Exec(`INSERT INTO drafts VALUES(?,?) ON CONFLICT(chat) DO UPDATE SET body=excluded.body`, p.Chat, p.Text)
			}
		case "delete_me", "clear_chat", "delete_chat":
			if !a.canSend() {
				http.Error(w, "WhatsApp desconectado", 409)
				return
			}
			var m Msg
			if p.Action == "delete_me" {
				var ok bool
				m, ok = a.lookup(p.Chat, p.ID)
				if !ok {
					http.Error(w, "Mensaje no disponible", 404)
					return
				}
			} else {
				a.mu.RLock()
				items, err := a.historyViewLocked(p.Chat, 1)
				a.mu.RUnlock()
				if err != nil || len(items) == 0 {
					http.Error(w, "No hay historial para sincronizar el borrado", 409)
					return
				}
				m = items[len(items)-1]
			}
			if e = a.cli.SendAppState(ctx, deletionPatch(j, m, p.Action)); e == nil {
				if p.Action == "delete_me" {
					e = a.removeLocal(p.Chat, p.ID, 0, false)
				} else {
					e = a.removeLocal(p.Chat, "", m.Time, p.Action == "delete_chat")
				}
			}
		case "photo":
			if !a.canSend() {
				http.Error(w, "WhatsApp desconectado", 409)
				return
			}
			photo, err := a.cli.GetProfilePictureInfo(ctx, j, nil)
			if err != nil || photo == nil || photo.URL == "" {
				respond(w, map[string]string{})
				return
			}
			u, err := url.Parse(photo.URL)
			if err != nil || u.Scheme != "https" || u.User != nil || !(strings.HasSuffix(u.Hostname(), ".whatsapp.net") || strings.HasSuffix(u.Hostname(), ".fbcdn.net")) {
				http.Error(w, "Foto no disponible", 404)
				return
			}
			respond(w, map[string]string{"url": u.String()})
			return
		case "contacts":
			if !a.canSend() {
				http.Error(w, "WhatsApp desconectado", 409)
				return
			}
			a.refreshDirectory()
			a.mu.RLock()
			defer a.mu.RUnlock()
			respond(w, a.names)
			return
		default:
			http.Error(w, "Acción inválida", 400)
			return
		}
		if e != nil {
			http.Error(w, e.Error(), 502)
			return
		}
		respond(w, map[string]bool{"ok": true})
	})
}
