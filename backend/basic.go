package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"go.mau.fi/whatsmeow"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"google.golang.org/protobuf/proto"
	"log"
	"net/http"
	"path/filepath"
	"strings"
	"time"
)

const mediaLimit = 25 * 1024 * 1024

func mediaNode(m *waE2E.Message, depth int) *waE2E.Message {
	if m == nil || depth > 8 {
		return nil
	}
	if m.GetImageMessage() != nil || m.GetVideoMessage() != nil || m.GetAudioMessage() != nil || m.GetStickerMessage() != nil || m.GetDocumentMessage() != nil {
		return m
	}
	for _, ch := range wrapped(m) {
		if n := mediaNode(ch, depth+1); n != nil {
			return n
		}
	}
	return nil
}
func mediaRaw(m *waE2E.Message, decoded Msg) []byte {
	if unavailableMessage(decoded) {
		return nil
	}
	n := mediaNode(m, 0)
	if n == nil {
		return nil
	}
	clean := &waE2E.Message{}
	switch {
	case n.GetImageMessage() != nil:
		clean.ImageMessage = proto.Clone(n.GetImageMessage()).(*waE2E.ImageMessage)
		clean.ImageMessage.ContextInfo = nil
	case n.GetVideoMessage() != nil:
		clean.VideoMessage = proto.Clone(n.GetVideoMessage()).(*waE2E.VideoMessage)
		clean.VideoMessage.ContextInfo = nil
	case n.GetAudioMessage() != nil:
		clean.AudioMessage = proto.Clone(n.GetAudioMessage()).(*waE2E.AudioMessage)
		clean.AudioMessage.ContextInfo = nil
	case n.GetStickerMessage() != nil:
		clean.StickerMessage = proto.Clone(n.GetStickerMessage()).(*waE2E.StickerMessage)
		clean.StickerMessage.ContextInfo = nil
	case n.GetDocumentMessage() != nil:
		clean.DocumentMessage = proto.Clone(n.GetDocumentMessage()).(*waE2E.DocumentMessage)
		clean.DocumentMessage.ContextInfo = nil
	}
	b, e := proto.Marshal(clean)
	if e != nil || len(b) > 2*1024*1024 {
		return nil
	}
	return b
}
func (a *App) lookup(chat, id string) (Msg, bool) {
	a.mu.RLock()
	defer a.mu.RUnlock()
	for i := len(a.msgs) - 1; i >= 0; i-- {
		if a.msgs[i].Chat == chat && a.msgs[i].ID == id {
			if expiredMessage(a.msgs[i], time.Now()) {
				return Msg{}, false
			}
			return a.msgs[i], true
		}
	}
	m, _, ok := a.readStoredLocked(chat, id)
	return m, ok
}
func (a *App) ownSender(j types.JID) string {
	if j.Server == types.HiddenUserServer && !a.cli.Store.LID.IsEmpty() {
		return a.cli.Store.LID.ToNonAD().String()
	}
	if a.cli.Store.ID != nil {
		return a.cli.Store.ID.ToNonAD().String()
	}
	return ""
}
func (a *App) recordSent(j types.JID, id string, m *waE2E.Message) {
	d := decodeMessage(m, nil)
	out := Msg{ID: id, Chat: j.String(), Sender: a.ownSender(j), Text: d.Text, Kind: d.Kind, Rich: d.HTML, RichNative: d.Native, RichKind: d.RichKind, Media: d.Media, Advanced: decodeAdvanced(m), Mine: true, localEcho: true, Time: time.Now().Unix()}
	out.ExpiresAt = messageExpiry(m, out.Time)
	out.Link = messageLink(m, out.Text)
	if out.ExpiresAt > 0 {
		if out.Advanced == nil {
			out.Advanced = &AdvancedMetadata{}
		}
		out.Advanced.Ephemeral = true
	}
	out.raw = mediaRaw(m, out)
	a.push(out)
}
func (a *App) registerBasic(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	post := func(path string, limit int64, handler func(http.ResponseWriter, *http.Request)) {
		mux.HandleFunc(path, func(w http.ResponseWriter, r *http.Request) {
			if r.Method != "POST" {
				http.Error(w, "Método inválido", 405)
				return
			}
			r.Body = http.MaxBytesReader(w, r.Body, limit)
			handler(w, r)
		})
	}
	post("/action", 32768, func(w http.ResponseWriter, r *http.Request) {
		var p struct{ Chat, ID, Action, Text, Emoji, Destination string }
		if json.NewDecoder(r.Body).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		j, e := types.ParseJID(p.Chat)
		if e != nil || !chatAllowed(j) {
			http.Error(w, "Chat inválido", 400)
			return
		}
		m, ok := a.lookup(j.String(), p.ID)
		if !ok || temporary(m) || m.Kind == "deleted" || m.Kind == "protocol" || m.Kind == "unsupported" {
			http.Error(w, "Mensaje no disponible", 404)
			return
		}
		if !a.canSend() {
			http.Error(w, "WhatsApp no conectado", 409)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 90*time.Second)
		defer cancel()
		var out *waE2E.Message
		switch p.Action {
		case "react":
			if len([]rune(p.Emoji)) > 16 || len(p.Emoji) > 64 {
				http.Error(w, "Reacción inválida", 400)
				return
			}
			sender := types.EmptyJID
			if !m.Mine {
				sender, e = types.ParseJID(m.Sender)
				if e != nil || sender.User == "" {
					http.Error(w, "Autor no disponible", 409)
					return
				}
			}
			out = a.cli.BuildReaction(j, sender, types.MessageID(m.ID), p.Emoji)
		case "edit":
			if !m.Mine || m.Kind != "text" || strings.TrimSpace(p.Text) == "" || len(p.Text) > 8000 {
				http.Error(w, "Solo puedes editar tus propios mensajes de texto", 403)
				return
			}
			if time.Since(time.Unix(m.Time, 0)) > 15*time.Minute {
				http.Error(w, "El plazo de edición terminó", 409)
				return
			}
			content := &waE2E.Message{Conversation: proto.String(p.Text)}
			if m.Advanced != nil && m.Advanced.Reply != nil {
				content = &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{Text: proto.String(p.Text), ContextInfo: &waE2E.ContextInfo{StanzaID: proto.String(m.Advanced.Reply.ID), Participant: proto.String(m.Advanced.Reply.Participant), QuotedMessage: &waE2E.Message{Conversation: proto.String(m.Advanced.Reply.Preview)}}}}
			}
			out = a.cli.BuildEdit(j, types.MessageID(m.ID), content)
		case "delete":
			if !m.Mine {
				http.Error(w, "Solo puedes eliminar tus propios mensajes para todos", 403)
				return
			}
			out = a.cli.BuildRevoke(j, types.EmptyJID, types.MessageID(m.ID))
		case "forward":

			dest, err := types.ParseJID(p.Destination)
			if err != nil || !chatAllowed(dest) {
				http.Error(w, "Destino inválido", 400)
				return
			}
			j = dest
			if m.Kind == "text" {
				out = &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{Text: proto.String(m.Text), ContextInfo: &waE2E.ContextInfo{IsForwarded: proto.Bool(true), ForwardingScore: proto.Uint32(1)}}}
			} else {
				out, e = a.forwardMedia(ctx, m)
				if e != nil {
					http.Error(w, e.Error(), 502)
					return
				}
			}
		default:
			http.Error(w, "Acción desconocida", 400)
			return
		}
		if p.Action == "forward" {
			a.prepareTimed(ctx, j, out)
		}
		res, e := a.cli.SendMessage(ctx, j, out)
		if e != nil {
			log.Printf("acción de mensaje: %v", e)
			http.Error(w, "WhatsApp no aceptó la acción", 502)
			return
		}
		a.recordSent(j, string(res.ID), out)
		respond(w, map[string]bool{"ok": true})
	})
	post("/rich/get", 4096, func(w http.ResponseWriter, r *http.Request) {
		var p struct{ Chat, ID string }
		if json.NewDecoder(r.Body).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		m, ok := a.lookup(p.Chat, p.ID)
		if !ok || temporary(m) || (m.Rich == "" && len(m.RichNative) == 0) {
			http.Error(w, "Contenido Rich no disponible", 404)
			return
		}
		respond(w, map[string]any{"html": m.Rich, "native": m.RichNative, "kind": m.RichKind})
	})
	post("/media/get", 4096, func(w http.ResponseWriter, r *http.Request) {
		var p struct {
			Chat, ID, Sender string
			GroupStatus      bool
			Download         bool
		}
		if json.NewDecoder(r.Body).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		var m Msg
		var ok bool
		if p.GroupStatus {
			m, ok = a.sectionLookup(p.Chat, p.ID, p.Sender)
			ok = ok && m.GroupStatus
		} else {
			m, ok = a.lookup(p.Chat, p.ID)
			if !ok {
				m, ok = a.sectionLookup(p.Chat, p.ID, p.Sender)
				ok = ok && !m.GroupStatus
			}
		}
		if !ok || unavailableMessage(m) || (p.Download && temporary(m)) || len(m.raw) == 0 || m.Media == nil {
			http.Error(w, "Archivo no disponible", 404)
			return
		}
		if m.Media.Size <= 0 || m.Media.Size > mediaLimit {
			http.Error(w, "Archivo demasiado grande o tamaño desconocido", 413)
			return
		}
		var node waE2E.Message
		if proto.Unmarshal(m.raw, &node) != nil {
			http.Error(w, "Archivo no disponible", 404)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 60*time.Second)
		defer cancel()
		data, e := a.cli.DownloadAny(ctx, &node)
		if e != nil || len(data) > mediaLimit {
			http.Error(w, "No se pudo descargar el archivo", 502)
			return
		}
		if expiredMessage(m, time.Now()) {
			http.Error(w, "Mensaje caducado", 404)
			return
		}
		respond(w, map[string]any{"data": data, "mime": m.Media.Mime, "name": m.Media.Filename, "kind": m.Kind})
	})
	post("/media/send", 36*1024*1024, func(w http.ResponseWriter, r *http.Request) {
		var p struct {
			Chat, Filename, Caption, ReplyTo string
			Data                             []byte
		}
		if json.NewDecoder(r.Body).Decode(&p) != nil || len(p.Data) == 0 || len(p.Data) > mediaLimit || len(p.Caption) > 8000 {
			http.Error(w, "Archivo inválido (máximo 25 MiB)", 400)
			return
		}
		j, e := types.ParseJID(p.Chat)
		if e != nil || !chatAllowed(j) {
			http.Error(w, "Chat inválido", 400)
			return
		}
		if !a.canSend() {
			http.Error(w, "WhatsApp no conectado", 409)
			return
		}
		var quote *waE2E.ContextInfo
		if p.ReplyTo != "" {
			q, e := a.buildReply(j.String(), p.ReplyTo, "archivo")
			if e != nil {
				http.Error(w, e.Error(), 409)
				return
			}
			quote = q.GetExtendedTextMessage().GetContextInfo()
		}
		ctx, cancel := context.WithTimeout(r.Context(), 90*time.Second)
		defer cancel()
		out, e := a.uploadFile(ctx, p.Data, p.Filename, p.Caption, quote)
		if e != nil {
			log.Printf("subida de archivo: %v", e)
			http.Error(w, "No se pudo subir el archivo", 502)
			return
		}
		a.prepareTimed(ctx, j, out)
		res, e := a.cli.SendMessage(ctx, j, out)
		if e != nil {
			http.Error(w, "No se pudo enviar el archivo", 502)
			return
		}
		a.recordSent(j, string(res.ID), out)
		respond(w, map[string]bool{"ok": true})
	})
}
func (a *App) uploadFile(ctx context.Context, data []byte, name, caption string, quote *waE2E.ContextInfo) (*waE2E.Message, error) {
	name = filepath.Base(name)
	if name == "." || name == "/" || name == "" {
		name = "archivo"
	}
	if len(name) > 250 {
		return nil, errors.New("nombre de archivo demasiado largo")
	}
	mime := http.DetectContentType(data)
	kind := whatsmeow.MediaDocument
	switch mime {
	case "image/jpeg", "image/png":
		kind = whatsmeow.MediaImage
	case "video/mp4":
		kind = whatsmeow.MediaVideo
	case "audio/mpeg", "audio/ogg", "audio/wave", "audio/wav":
		kind = whatsmeow.MediaAudio
	}
	if kind == whatsmeow.MediaAudio && caption != "" {
		kind = whatsmeow.MediaDocument
	}
	u, e := a.cli.Upload(ctx, data, kind)
	if e != nil {
		return nil, e
	}
	switch kind {
	case whatsmeow.MediaImage:
		return &waE2E.Message{ImageMessage: &waE2E.ImageMessage{URL: proto.String(u.URL), DirectPath: proto.String(u.DirectPath), Mimetype: proto.String(mime), FileSHA256: u.FileSHA256, FileEncSHA256: u.FileEncSHA256, FileLength: proto.Uint64(u.FileLength), MediaKey: u.MediaKey, Caption: proto.String(caption), ContextInfo: quote}}, nil
	case whatsmeow.MediaVideo:
		return &waE2E.Message{VideoMessage: &waE2E.VideoMessage{URL: proto.String(u.URL), DirectPath: proto.String(u.DirectPath), Mimetype: proto.String(mime), FileSHA256: u.FileSHA256, FileEncSHA256: u.FileEncSHA256, FileLength: proto.Uint64(u.FileLength), MediaKey: u.MediaKey, Caption: proto.String(caption), ContextInfo: quote}}, nil
	case whatsmeow.MediaAudio:
		return &waE2E.Message{AudioMessage: &waE2E.AudioMessage{URL: proto.String(u.URL), DirectPath: proto.String(u.DirectPath), Mimetype: proto.String(mime), FileSHA256: u.FileSHA256, FileEncSHA256: u.FileEncSHA256, FileLength: proto.Uint64(u.FileLength), MediaKey: u.MediaKey, ContextInfo: quote}}, nil
	case whatsmeow.MediaDocument:
		return &waE2E.Message{DocumentMessage: &waE2E.DocumentMessage{URL: proto.String(u.URL), DirectPath: proto.String(u.DirectPath), Mimetype: proto.String(mime), FileSHA256: u.FileSHA256, FileEncSHA256: u.FileEncSHA256, FileLength: proto.Uint64(u.FileLength), MediaKey: u.MediaKey, FileName: proto.String(name), Caption: proto.String(caption), ContextInfo: quote}}, nil
	}
	return nil, fmt.Errorf("tipo de archivo desconocido")
}

func (a *App) canSend() bool {
	a.mu.RLock()
	linked := a.linked
	a.mu.RUnlock()
	return linked && a.cli.IsConnected()
}

// Directory fetch uses the local contact store and one joined-group request per connection.
func (a *App) refreshDirectory() {
	if !a.canSend() {
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	if a.cli.Store.Contacts != nil {
		if contacts, e := a.cli.Store.Contacts.GetAllContacts(ctx); e == nil {
			for j, info := range contacts {
				if !chatAllowed(j) {
					continue
				}
				for _, n := range []string{info.FullName, info.FirstName, info.PushName, info.BusinessName} {
					if strings.TrimSpace(n) != "" {
						a.setName(j.ToNonAD().String(), n)
						break
					}
				}
			}
		}
	}
	if groups, e := a.cli.GetJoinedGroups(ctx); e == nil {
		a.updateGroups(groups)
		for _, g := range groups {
			if g != nil && chatAllowed(g.JID) {
				a.setName(g.JID.String(), g.Name)
			}
		}
	}

	_ = a.refreshChannels(ctx)
}
