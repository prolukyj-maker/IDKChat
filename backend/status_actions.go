package main

import (
	"context"
	"encoding/json"
	"errors"
	"log"
	"net/http"
	"strings"
	"time"

	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"google.golang.org/protobuf/proto"
)

var statusEmojis = map[string]bool{"❤️": true, "👍": true, "😂": true, "😮": true, "😢": true, "🙏": true, "🔥": true, "👏": true}

func statusTarget(m Msg) (types.JID, types.JID, error) {
	chat, err := types.ParseJID(m.Chat)
	sender, se := types.ParseJID(m.Sender)
	if err != nil || se != nil || sender.User == "" || (sender.Server != types.DefaultUserServer && sender.Server != types.HiddenUserServer) || m.ID == "" || m.Mine || temporary(m) || !statusAlive(m, time.Now()) || (m.GroupStatus && (chat.Server != types.GroupServer || chat.User == "")) || (!m.GroupStatus && chat != types.StatusBroadcastJID) {
		return types.EmptyJID, types.EmptyJID, errors.New("Estado no disponible")
	}
	return chat, sender.ToNonAD(), nil
}

func statusReply(m Msg, text string) (types.JID, *waE2E.Message, error) {
	chat, sender, err := statusTarget(m)
	if err != nil {
		return types.EmptyJID, nil, err
	}
	text = strings.TrimSpace(text)
	if text == "" || len(text) > 8000 {
		return types.EmptyJID, nil, errors.New("Respuesta inválida")
	}
	// Quote a minimal preview, not the original media keys or attachment.
	preview := "Estado de WhatsApp"
	if m.Kind == "text" {
		preview = shorten(m.Text, 1000)
	}
	if preview == "" {
		preview = "Estado de WhatsApp"
	}
	dest := sender
	quote := &waE2E.Message{Conversation: proto.String(preview)}
	ci := &waE2E.ContextInfo{StanzaID: proto.String(m.ID), Participant: proto.String(sender.String()), RemoteJID: proto.String(chat.String())}
	if m.GroupStatus {
		dest = chat
		quote = &waE2E.Message{GroupStatusMessageV2: &waE2E.FutureProofMessage{Message: quote}}
		ci.IsGroupStatus = proto.Bool(true)
	}
	ci.QuotedMessage = quote
	return dest, &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{Text: proto.String(text), ContextInfo: ci}}, nil
}

func (a *App) registerStatusActions(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/statuses/action", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		r.Body = http.MaxBytesReader(w, r.Body, 16384)
		var p struct{ Chat, Sender, ID, Action, Text, Emoji string }
		if json.NewDecoder(r.Body).Decode(&p) != nil || p.ID == "" || p.Sender == "" {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		if !a.canSend() {
			http.Error(w, "WhatsApp no conectado", 409)
			return
		}
		if p.Chat == "" {
			p.Chat = types.StatusBroadcastJID.String()
		}
		m, ok := a.sectionLookup(p.Chat, p.ID, p.Sender)
		if !ok || m.Mine || temporary(m) {
			http.Error(w, "Estado no disponible", 404)
			return
		}
		chat, sender, err := statusTarget(m)
		if err != nil {
			http.Error(w, err.Error(), 400)
			return
		}
		key := m.Sender + "|" + m.ID
		if m.GroupStatus {
			key = groupStatusKey(m.Chat, m.Sender, m.ID)
		}
		ctx, cancel := context.WithTimeout(r.Context(), 30*time.Second)
		defer cancel()
		switch p.Action {
		case "view":
			if m.StatusSeen {
				respond(w, map[string]bool{"ok": true, "seen": true})
				return
			}
			// Group receipts use the actual group and author; support is experimental.
			if e := a.cli.MarkRead(ctx, []types.MessageID{types.MessageID(m.ID)}, time.Now(), chat, sender); e != nil {
				log.Printf("estados: confirmación fallida: %v", e)
				http.Error(w, "No se pudo marcar el estado como visto", 502)
				return
			}
			a.mu.Lock()
			if stored, ok := a.statuses[key]; ok && statusAlive(stored, time.Now()) {
				stored.StatusSeen = true
				a.statuses[key] = stored
				a.saveStatusLocked(key, stored)
			}
			a.mu.Unlock()
			respond(w, map[string]bool{"ok": true, "seen": true})
		case "reply", "react":
			text := p.Text
			if p.Action == "react" {
				if !statusEmojis[p.Emoji] {
					http.Error(w, "Emoji inválido", 400)
					return
				}
				text = p.Emoji
			}
			dest, out, e := statusReply(m, text)
			if m.GroupStatus && p.Action == "react" && e == nil {
				dest = chat
				out = a.cli.BuildReaction(chat, sender, types.MessageID(m.ID), p.Emoji)
			}
			if e != nil {
				http.Error(w, e.Error(), 400)
				return
			}
			a.prepareTimed(ctx, dest, out)
			res, e := a.cli.SendMessage(ctx, dest, out)
			if e != nil {
				log.Printf("estados: respuesta fallida: %v", e)
				http.Error(w, "No se pudo enviar la respuesta", 502)
				return
			}
			a.recordSent(dest, string(res.ID), out)
			if p.Action == "react" {
				a.mu.Lock()
				if stored, ok := a.statuses[key]; ok && statusAlive(stored, time.Now()) {
					stored.StatusReaction = p.Emoji
					a.statuses[key] = stored
					a.saveStatusLocked(key, stored)
				}
				a.mu.Unlock()
			}
			respond(w, map[string]bool{"ok": true})
		default:
			http.Error(w, "Acción desconocida", 400)
		}
	})
}
