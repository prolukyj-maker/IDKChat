package main

import (
	"context"
	"encoding/json"
	"errors"
	"go.mau.fi/whatsmeow"
	"go.mau.fi/whatsmeow/appstate"
	"go.mau.fi/whatsmeow/proto/waCommon"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"google.golang.org/protobuf/proto"
	"net/http"
	"strings"
	"time"
)

const clientSchema = `CREATE TABLE IF NOT EXISTS chat_options(chat TEXT PRIMARY KEY,pinned INTEGER NOT NULL DEFAULT 0,muted INTEGER NOT NULL DEFAULT 0,manual INTEGER NOT NULL DEFAULT 0); CREATE TABLE IF NOT EXISTS unread_messages(chat TEXT NOT NULL,id TEXT NOT NULL,PRIMARY KEY(chat,id)); CREATE TABLE IF NOT EXISTS delivery(chat TEXT NOT NULL,id TEXT NOT NULL,actor TEXT NOT NULL,rank INTEGER NOT NULL,ts INTEGER NOT NULL,PRIMARY KEY(chat,id,actor));`

type chatOption struct {
	Pinned bool  `json:"pinned"`
	Muted  int64 `json:"muted"`
	Unread int   `json:"unread"`
}
type typingState struct {
	Actor string `json:"actor"`
	Media string `json:"media"`
	Until int64  `json:"until"`
}

func (a *App) newUnreadLocked(m Msg) {
	if a.history != nil && !m.Mine && !m.historical && !m.localEcho && !unavailableMessage(m) {
		_, _ = a.history.Exec(`INSERT OR IGNORE INTO unread_messages(chat,id) VALUES(?,?)`, m.Chat, m.ID)
	}
}
func (a *App) chatOptionLocked(chat, field string, value int64) {
	if a.history == nil {
		return
	}
	switch field {
	case "pinned", "muted", "manual":
	default:
		return
	}
	_, _ = a.history.Exec(`INSERT INTO chat_options(chat,`+field+`) VALUES(?,?) ON CONFLICT(chat) DO UPDATE SET `+field+`=excluded.`+field, chat, value)
}
func (a *App) markChatLocal(j types.JID, read bool) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.history == nil {
		return
	}
	if read {
		_, _ = a.history.Exec(`DELETE FROM unread_messages WHERE chat=?`, j.String())
		a.chatOptionLocked(j.String(), "manual", 0)
	} else {
		a.chatOptionLocked(j.String(), "manual", 1)
	}
}
func receiptRank(t types.ReceiptType) int {
	switch string(t) {
	case "":
		return 1
	case "read":
		return 2
	case "played":
		return 3
	}
	return 0
}
func (a *App) clientReceipt(v *events.Receipt) {
	if !chatAllowed(v.Chat) {
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.history == nil {
		return
	}
	if v.IsFromMe && (string(v.Type) == "read-self" || string(v.Type) == "read") {
		for _, id := range v.MessageIDs {
			_, _ = a.history.Exec(`DELETE FROM unread_messages WHERE chat=? AND id=?`, v.Chat.String(), string(id))
		}
		return
	}
	rank := receiptRank(v.Type)
	if rank == 0 || v.IsFromMe || v.Sender.IsEmpty() {
		return
	}
	for _, id := range v.MessageIDs {
		_, _ = a.history.Exec(`INSERT INTO delivery(chat,id,actor,rank,ts) VALUES(?,?,?,?,?) ON CONFLICT(chat,id,actor) DO UPDATE SET rank=excluded.rank,ts=excluded.ts WHERE excluded.rank>delivery.rank`, v.Chat.String(), string(id), v.Sender.ToNonAD().String(), rank, v.Timestamp.Unix())
	}
}
func (a *App) clientEvent(ev any) {
	switch v := ev.(type) {
	case *events.Pin:
		if v.Action != nil {
			a.mu.Lock()
			a.chatOptionLocked(v.JID.String(), "pinned", boolNum(v.Action.GetPinned()))
			a.mu.Unlock()
		}
	case *events.Mute:
		if v.Action != nil {
			a.mu.Lock()
			end := int64(0)
			if v.Action.GetMuted() {
				end = v.Action.GetMuteEndTimestamp()
				if end > 100000000000 {
					end /= 1000
				}
				if end == 0 {
					end = -1
				}
			}
			a.chatOptionLocked(v.JID.String(), "muted", end)
			a.mu.Unlock()
		}
	case *events.MarkChatAsRead:
		if v.Action != nil {
			a.markChatLocal(v.JID, v.Action.GetRead())
		}
	case *events.ChatPresence:
		if !chatAllowed(v.Chat) || v.IsFromMe {
			return
		}
		a.mu.Lock()
		defer a.mu.Unlock()
		if a.typing == nil {
			a.typing = map[string]typingState{}
		}
		if string(v.State) == "composing" {
			a.typing[v.Chat.String()] = typingState{v.Sender.ToNonAD().String(), string(v.Media), time.Now().Add(8 * time.Second).Unix()}
		} else if old := a.typing[v.Chat.String()]; old.Actor == v.Sender.ToNonAD().String() {
			delete(a.typing, v.Chat.String())
		}
	}
}
func boolNum(b bool) int64 {
	if b {
		return 1
	}
	return 0
}
func (a *App) clientState(chat string) map[string]any {
	a.mu.Lock()
	defer a.mu.Unlock()
	opts := map[string]chatOption{}
	receipts := map[string]map[string]int{}
	cleared := map[string]bool{}
	if a.history != nil {
		rows, e := a.history.Query(`SELECT c.chat,c.removed FROM cleared_chats c WHERE NOT EXISTS(SELECT 1 FROM messages m WHERE m.chat=c.chat AND m.ts>c.cutoff)`)
		if e == nil {
			for rows.Next() {
				var j string
				var r bool
				if rows.Scan(&j, &r) == nil {
					cleared[j] = r
				}
			}
			rows.Close()
		}
	}
	now := time.Now().Unix()
	for k, v := range a.typing {
		if v.Until <= now {
			delete(a.typing, k)
		}
	}
	typing := map[string]typingState{}
	if v, ok := a.typing[chat]; ok {
		typing[chat] = v
	}
	if a.history != nil {
		rows, e := a.history.Query(`SELECT chat,pinned,muted,manual FROM chat_options`)
		if e == nil {
			for rows.Next() {
				var j string
				var p, m, n int64
				if rows.Scan(&j, &p, &m, &n) == nil {
					if m > 0 && m <= now {
						m = 0
					}
					opts[j] = chatOption{p != 0, m, int(n)}
				}
			}
			rows.Close()
		}
		rows, e = a.history.Query(`SELECT chat,count(*) FROM unread_messages GROUP BY chat`)
		if e == nil {
			for rows.Next() {
				var j string
				var n int
				if rows.Scan(&j, &n) == nil {
					o := opts[j]
					if n > o.Unread {
						o.Unread = n
					}
					opts[j] = o
				}
			}
			rows.Close()
		}
		if chat != "" {
			rows, e = a.history.Query(`SELECT id,actor,rank FROM delivery WHERE chat=?`, chat)
			if e == nil {
				for rows.Next() {
					var id, actor string
					var rank int
					if rows.Scan(&id, &actor, &rank) == nil {
						if receipts[id] == nil {
							receipts[id] = map[string]int{}
						}
						receipts[id][actor] = rank
					}
				}
				rows.Close()
			}
		}
	}
	return map[string]any{"chats": opts, "receipts": receipts, "typing": typing, "cleared": cleared}
}
func (a *App) readChat(ctx context.Context, j types.JID, read bool) error {
	a.mu.RLock()
	msgs, e := a.historyViewLocked(j.String(), 300)
	a.mu.RUnlock()
	if e != nil {
		return e
	}
	var key *waCommon.MessageKey
	var ts time.Time
	if len(msgs) > 0 {
		m := msgs[len(msgs)-1]
		ts = time.Unix(m.Time, 0)
		key = &waCommon.MessageKey{RemoteJID: proto.String(j.String()), ID: proto.String(m.ID), FromMe: proto.Bool(m.Mine)}
		if j.Server == types.GroupServer && !m.Mine {
			key.Participant = proto.String(m.Sender)
		}
	}
	if e = a.cli.SendAppState(ctx, appstate.BuildMarkChatAsRead(j, read, ts, key)); e != nil {
		return e
	}
	if read {
		bySender := map[types.JID][]types.MessageID{}
		for _, m := range msgs {
			if m.Mine || m.Kind == "deleted" || unavailableMessage(m) {
				continue
			}
			s, e := types.ParseJID(m.Sender)
			if e == nil && !s.IsEmpty() {
				bySender[s] = append(bySender[s], types.MessageID(m.ID))
			}
		}
		for s, ids := range bySender {
			if e = a.cli.MarkRead(ctx, ids, time.Now(), j, s); e != nil {
				return e
			}
		}
	}
	a.markChatLocal(j, read)
	return nil
}
func (a *App) registerClientFeatures(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/client/state", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		var p struct{ Chat string }
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		respond(w, a.clientState(p.Chat))
	})
	mux.HandleFunc("/client/action", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		var p struct {
			Chat, Action, Text, Target string
			Value                      bool
			Seconds                    int64
		}
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 65536)).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		a.mu.RLock()
		ready := a.connected && a.linked
		a.mu.RUnlock()
		if !ready {
			http.Error(w, "WhatsApp desconectado", 409)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 30*time.Second)
		defer cancel()
		if p.Action == "group_create" {
			name := strings.TrimSpace(p.Text)
			if len([]rune(name)) < 1 || len([]rune(name)) > 25 {
				http.Error(w, "Nombre de 1 a 25 caracteres", 400)
				return
			}
			var participants []types.JID
			seen := map[string]bool{}
			for _, n := range strings.FieldsFunc(p.Target, func(r rune) bool { return r == ',' || r == ' ' || r == '\n' }) {
				n = strings.TrimPrefix(n, "+")
				if len(n) < 7 || len(n) > 15 || strings.Trim(n, "0123456789") != "" {
					http.Error(w, "Número inválido", 400)
					return
				}
				if !seen[n] {
					participants = append(participants, types.NewJID(n, types.DefaultUserServer))
					seen[n] = true
				}
			}
			if len(participants) < 1 || len(participants) > 30 {
				http.Error(w, "Selecciona entre 1 y 30 participantes", 400)
				return
			}
			g, err := a.cli.CreateGroup(ctx, whatsmeow.ReqCreateGroup{Name: name, Participants: participants})
			if err != nil {
				http.Error(w, err.Error(), 400)
				return
			}
			a.setName(g.JID.String(), g.Name)
			go a.refreshDirectory()
			respond(w, map[string]any{"chat": g.JID.String(), "name": g.Name})
			return
		}
		if p.Action == "profile_name" {
			name := strings.TrimSpace(p.Text)
			if len([]rune(name)) < 1 || len([]rune(name)) > 25 {
				http.Error(w, "Nombre de 1 a 25 caracteres", 400)
				return
			}
			if err := a.cli.SendAppState(ctx, appstate.BuildSettingPushName(name)); err != nil {
				http.Error(w, err.Error(), 400)
				return
			}
			respond(w, map[string]bool{"ok": true})
			return
		}
		j, e := types.ParseJID(p.Chat)
		if e != nil || !chatAllowed(j) {
			http.Error(w, "Chat inválido", 400)
			return
		}
		out := map[string]any{"ok": true}
		switch p.Action {
		case "pin":
			e = a.cli.SendAppState(ctx, appstate.BuildPin(j, p.Value))
			if e == nil {
				a.mu.Lock()
				a.chatOptionLocked(j.String(), "pinned", boolNum(p.Value))
				a.mu.Unlock()
			}
		case "mute":
			if p.Seconds != 0 && p.Seconds != 28800 && p.Seconds != 604800 {
				e = errors.New("Duración inválida")
				break
			}
			e = a.cli.SendAppState(ctx, appstate.BuildMute(j, p.Value, time.Duration(p.Seconds)*time.Second))
			if e == nil {
				end := int64(0)
				if p.Value {
					end = -1
					if p.Seconds > 0 {
						end = time.Now().Unix() + p.Seconds
					}
				}
				a.mu.Lock()
				a.chatOptionLocked(j.String(), "muted", end)
				a.mu.Unlock()
			}
		case "read":
			e = a.readChat(ctx, j, p.Value)
		case "typing":
			state := types.ChatPresence("paused")
			if p.Value {
				state = types.ChatPresence("composing")
			}
			media := types.ChatPresenceMediaText
			if p.Text == "audio" {
				media = types.ChatPresenceMedia("audio")
			}
			e = a.cli.SendChatPresence(ctx, j, state, media)
		case "temporary":
			if p.Seconds != 0 && p.Seconds != 86400 && p.Seconds != 604800 && p.Seconds != 7776000 {
				e = errors.New("Duración inválida")
				break
			}
			e = a.cli.SetDisappearingTimer(ctx, j, time.Duration(p.Seconds)*time.Second, time.Now())
			if e == nil {
				a.saveTimer(j.String(), p.Seconds, time.Now().Unix())
			}
		default:
			if j.Server != types.GroupServer {
				e = errors.New("Acción exclusiva de grupos")
				break
			}
			switch p.Action {
			case "group_info":
				var g *types.GroupInfo
				g, e = a.cli.GetGroupInfo(ctx, j)
				if e == nil {
					out["group"] = g
				}
			case "group_name":
				if strings.TrimSpace(p.Text) == "" || len(p.Text) > 400 {
					e = errors.New("Nombre inválido")
					break
				}
				e = a.cli.SetGroupName(ctx, j, p.Text)
				if e == nil {
					a.setName(j.String(), p.Text)
				}
			case "group_description":
				if len(p.Text) > 2048 {
					e = errors.New("Descripción demasiado larga")
					break
				}
				e = a.cli.SetGroupDescription(ctx, j, p.Text)
			case "group_announce":
				e = a.cli.SetGroupAnnounce(ctx, j, p.Value)
			case "group_locked":
				e = a.cli.SetGroupLocked(ctx, j, p.Value)
			case "group_approval":
				e = a.cli.SetGroupJoinApprovalMode(ctx, j, p.Value)
			case "group_invite":
				out["link"], e = a.cli.GetGroupInviteLink(ctx, j, p.Value)
			case "group_leave":
				e = a.cli.LeaveGroup(ctx, j)
			case "group_add", "group_remove", "group_promote", "group_demote":
				t, err := types.ParseJID(p.Target)
				if err != nil || !chatAllowed(t) || t.Server == types.GroupServer {
					e = errors.New("Participante inválido")
					break
				}
				var result []types.GroupParticipant
				result, e = a.cli.UpdateGroupParticipants(ctx, j, []types.JID{t}, whatsmeow.ParticipantChange(strings.TrimPrefix(p.Action, "group_")))
				if e == nil {
					out["participants"] = result
				}
			default:
				e = errors.New("Acción desconocida")
			}
		}
		if e != nil {
			http.Error(w, e.Error(), 400)
			return
		}
		respond(w, out)
	})
}
