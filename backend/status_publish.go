package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"go.mau.fi/whatsmeow"
	"net/http"
	"sort"
	"strings"
	"time"

	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"google.golang.org/protobuf/proto"
	"google.golang.org/protobuf/reflect/protoreflect"
)

// The library sends status broadcasts using the account's configured audience.
// Never replace a restricted audience with all contacts on an error.
func statusAudience(ctx context.Context, a *App) (map[string]any, string, error) {
	p, err := a.cli.GetStatusPrivacy(ctx)
	if err != nil {
		return nil, "", err
	}
	if len(p) == 0 {
		return nil, "", fmt.Errorf("audiencia desconocida")
	}
	mode := string(p[0].Type)
	if mode != "contacts" && mode != "blacklist" && mode != "whitelist" {
		return nil, "", fmt.Errorf("audiencia desconocida")
	}
	ids := make([]string, 0, len(p[0].List))
	for _, j := range p[0].List {
		ids = append(ids, j.ToNonAD().String())
	}
	sort.Strings(ids)
	token := fmt.Sprintf("%x", sha256.Sum256([]byte(mode+"\n"+strings.Join(ids, "\n"))))
	return map[string]any{"mode": mode, "count": len(ids), "token": token}, token, nil
}
func (a *App) statusViewerReceipt(v *events.Receipt) {
	if v == nil || v.Chat != types.StatusBroadcastJID || v.IsFromMe || v.Sender.IsEmpty() || (string(v.Type) != "read" && string(v.Type) != "played") {
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if !a.linked {
		return
	}
	a.pruneStatusesLocked(time.Now())
	for k, m := range a.statuses {
		if !m.Mine || m.GroupStatus {
			continue
		}
		for _, id := range v.MessageIDs {
			if m.ID != string(id) {
				continue
			}
			viewers := make(map[string]int64, len(m.StatusViewers)+1)
			for j, t := range m.StatusViewers {
				viewers[j] = t
			}
			actor := v.Sender.ToNonAD().String()
			if _, ok := viewers[actor]; !ok && len(viewers) < 5000 {
				viewers[actor] = v.Timestamp.Unix()
				m.StatusViewers = viewers
				a.statuses[k] = m
				a.saveStatusLocked(k, m)
			}
		}
	}
}
func (a *App) registerStatusPublish(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/statuses/manage", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		r.Body = http.MaxBytesReader(w, r.Body, 36*1024*1024)
		var p struct {
			Action, Sender, ID, Text, Filename, Audience string
			Data                                         []byte
			Color                                        uint32
			Muted                                        bool
		}
		if json.NewDecoder(r.Body).Decode(&p) != nil || len(p.Data) > mediaLimit || len(p.Text) > 8000 {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		if !a.canSend() {
			http.Error(w, "WhatsApp no conectado", 409)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 90*time.Second)
		defer cancel()
		switch p.Action {
		case "audience":
			info, _, err := statusAudience(ctx, a)
			if err != nil {
				http.Error(w, "No se pudo consultar la audiencia", 502)
				return
			}
			respond(w, info)
		case "publish":
			_, token, err := statusAudience(ctx, a)
			if err != nil || p.Audience == "" || token != p.Audience {
				http.Error(w, "La audiencia cambió o no está disponible. Revísala antes de publicar.", 409)
				return
			}
			j := types.StatusBroadcastJID
			var out *waE2E.Message
			if len(p.Data) == 0 {
				if strings.TrimSpace(p.Text) == "" {
					http.Error(w, "Escribe un estado", 400)
					return
				}
				out = &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{Text: proto.String(p.Text)}}
				// Set color only if the pinned schema supports it.
				ref := out.ExtendedTextMessage.ProtoReflect()
				fd := ref.Descriptor().Fields().ByName("backgroundArgb")
				if fd != nil && fd.Kind() == protoreflect.Uint32Kind {
					ref.Set(fd, protoreflect.ValueOfUint32(p.Color))
				}
			} else {
				mime := http.DetectContentType(p.Data)
				if mime == "application/ogg" && bytes.HasPrefix(p.Data, []byte("OggS")) && bytes.Contains(p.Data[:min(len(p.Data), 256)], []byte("OpusHead")) {
					u, uploadErr := a.cli.Upload(ctx, p.Data, whatsmeow.MediaAudio)
					if uploadErr != nil {
						http.Error(w, "No se pudo subir el audio", 502)
						return
					}
					out = &waE2E.Message{AudioMessage: &waE2E.AudioMessage{URL: proto.String(u.URL), DirectPath: proto.String(u.DirectPath), Mimetype: proto.String("audio/ogg; codecs=opus"), FileSHA256: u.FileSHA256, FileEncSHA256: u.FileEncSHA256, FileLength: proto.Uint64(u.FileLength), MediaKey: u.MediaKey, PTT: proto.Bool(true)}}
				} else {
					if mime != "image/jpeg" && mime != "image/png" && mime != "video/mp4" {
						http.Error(w, "Formato de estado no compatible", 400)
						return
					}
					out, err = a.uploadFile(ctx, p.Data, p.Filename, p.Text, nil)
					if err != nil {
						http.Error(w, "No se pudo subir el estado", 502)
						return
					}
				}
			}
			// Check again after uploading, immediately before sending.
			_, latest, err := statusAudience(ctx, a)
			if err != nil || latest != token {
				http.Error(w, "La audiencia cambió. No se publicó el estado.", 409)
				return
			}
			res, err := a.cli.SendMessage(ctx, j, out)
			if err != nil {
				http.Error(w, "WhatsApp no confirmó la publicación", 502)
				return
			}
			sender, err := types.ParseJID(a.ownSender(j))
			if err == nil {
				a.ingestStatus(&events.Message{Info: types.MessageInfo{MessageSource: types.MessageSource{Chat: j, Sender: sender, IsFromMe: true}, ID: res.ID, Timestamp: time.Now()}, Message: out})
			}
			respond(w, map[string]any{"ok": true, "id": string(res.ID)})
		case "mute":
			m, ok := a.sectionLookup(types.StatusBroadcastJID.String(), p.ID, p.Sender)
			if !ok || m.Mine || m.GroupStatus {
				http.Error(w, "Estado no disponible", 404)
				return
			}
			a.mu.Lock()
			defer a.mu.Unlock()
			if a.history == nil {
				http.Error(w, "Historial no disponible", 409)
				return
			}
			var err error
			if p.Muted {
				_, err = a.history.Exec(`INSERT OR IGNORE INTO status_mutes(sender) VALUES(?)`, m.Sender)
			} else {
				_, err = a.history.Exec(`DELETE FROM status_mutes WHERE sender=?`, m.Sender)
			}
			if err != nil {
				http.Error(w, "No se pudo guardar el ajuste local", 500)
				return
			}
			respond(w, map[string]bool{"ok": true})
		case "viewers", "delete":
			m, ok := a.sectionLookup(types.StatusBroadcastJID.String(), p.ID, p.Sender)
			if !ok || !m.Mine || m.GroupStatus {
				http.Error(w, "Estado propio no disponible", 404)
				return
			}
			if p.Action == "viewers" {
				respond(w, map[string]any{"viewers": m.StatusViewers, "complete": false})
				return
			}
			_, err := a.cli.SendMessage(ctx, types.StatusBroadcastJID, a.cli.BuildRevoke(types.StatusBroadcastJID, types.EmptyJID, types.MessageID(m.ID)))
			if err != nil {
				http.Error(w, "WhatsApp no confirmó la eliminación", 502)
				return
			}
			a.mu.Lock()
			a.revokeStatusLocked(m.Sender + "|" + m.ID)
			a.mu.Unlock()
			respond(w, map[string]bool{"ok": true})
		default:
			http.Error(w, "Acción desconocida", 400)
		}
	})
}
