package main

import (
	"context"
	"encoding/json"
	"fmt"
	"math"
	"net/http"
	"regexp"
	"strings"
	"time"

	"go.mau.fi/whatsmeow"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"google.golang.org/protobuf/proto"
)

var channelCodeRE = regexp.MustCompile(`^[A-Za-z0-9_-]{8,128}$`)
var contactNumberRE = regexp.MustCompile(`^[1-9][0-9]{7,14}$`)

func channelCode(s string) string {
	s = strings.TrimSpace(s)
	s = strings.TrimPrefix(s, "https://www.whatsapp.com/channel/")
	s = strings.TrimPrefix(s, "https://whatsapp.com/channel/")
	s = strings.SplitN(s, "?", 2)[0]
	if !channelCodeRE.MatchString(s) {
		return ""
	}
	return s
}
func channelMetadata(c *types.NewsletterMetadata) ChannelEntry {
	out := ChannelEntry{ID: c.ID.String(), Name: c.ThreadMeta.Name.Text, Description: c.ThreadMeta.Description.Text, Subscribers: c.ThreadMeta.SubscriberCount, Invite: c.ThreadMeta.InviteCode}
	if c.ViewerMeta != nil {
		out.Role = string(c.ViewerMeta.Role)
		out.Muted = c.ViewerMeta.Mute == types.NewsletterMuteOn
	}
	return out
}
func privacyAllowed(field, value string) bool {
	var choices string
	switch field {
	case "last", "profile", "status":
		choices = "all contacts none"
	case "groupadd":
		choices = "all contacts"
	case "readreceipts":
		choices = "all none"
	case "online":
		choices = "all match_last_seen"
	default:
		return false
	}
	for _, v := range strings.Fields(choices) {
		if v == value {
			return true
		}
	}
	return false
}
func (a *App) registerAccountMediaChannels(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	post := func(route string, limit int64, fn func(http.ResponseWriter, *http.Request, context.Context)) {
		mux.HandleFunc(route, func(w http.ResponseWriter, r *http.Request) {
			if r.Method != "POST" {
				http.Error(w, "Método inválido", 405)
				return
			}
			if !a.canSend() {
				http.Error(w, "WhatsApp no conectado", 409)
				return
			}
			r.Body = http.MaxBytesReader(w, r.Body, limit)
			ctx, cancel := context.WithTimeout(r.Context(), 90*time.Second)
			defer cancel()
			fn(w, r, ctx)
		})
	}
	fail := func(w http.ResponseWriter, e error) {
		http.Error(w, fmt.Sprintf("WhatsApp no completó la operación: %v", e), 502)
	}
	post("/channel/action", 16384, func(w http.ResponseWriter, r *http.Request, ctx context.Context) {
		var p struct {
			Action, Chat, Code, ID, Emoji, Text, Name string
			Value                                     bool
		}
		if json.NewDecoder(r.Body).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		if p.Action == "create" {
			name := strings.TrimSpace(p.Name)
			if len([]rune(name)) < 1 || len([]rune(name)) > 100 || len([]rune(p.Text)) > 500 {
				http.Error(w, "Nombre o descripción inválidos", 400)
				return
			}
			c, e := a.cli.CreateNewsletter(ctx, whatsmeow.CreateNewsletterParams{Name: name, Description: p.Text})
			if e != nil {
				fail(w, e)
				return
			}
			if c == nil || c.ID.Server != types.NewsletterServer {
				http.Error(w, "WhatsApp no devolvió el canal", 502)
				return
			}
			_ = a.refreshChannels(ctx)
			respond(w, channelMetadata(c))
			return
		}
		if p.Action == "discover" || p.Action == "follow" {
			code := channelCode(p.Code)
			if code == "" {
				http.Error(w, "Enlace de canal inválido", 400)
				return
			}
			c, e := a.cli.GetNewsletterInfoWithInvite(ctx, code)
			if e != nil {
				fail(w, e)
				return
			}
			if c == nil || c.ID.Server != types.NewsletterServer {
				http.Error(w, "Canal no disponible", 404)
				return
			}
			if p.Action == "follow" {
				if e = a.cli.FollowNewsletter(ctx, c.ID); e != nil {
					fail(w, e)
					return
				}
				_ = a.refreshChannels(ctx)
			}
			respond(w, channelMetadata(c))
			return
		}
		j, e := types.ParseJID(p.Chat)
		a.mu.RLock()
		c, ok := a.channels[p.Chat]
		a.mu.RUnlock()
		if e != nil || j.Server != types.NewsletterServer || !ok {
			http.Error(w, "Canal no seguido", 404)
			return
		}
		switch p.Action {
		case "unfollow":
			e = a.cli.UnfollowNewsletter(ctx, j)
		case "mute":
			e = a.cli.NewsletterToggleMute(ctx, j, p.Value)
		case "publish":
			if c.Role != "admin" && c.Role != "owner" {
				http.Error(w, "No eres administrador del canal", 403)
				return
			}
			if strings.TrimSpace(p.Text) == "" || len(p.Text) > 16000 {
				http.Error(w, "Texto inválido", 400)
				return
			}
			_, e = a.cli.SendMessage(ctx, j, &waE2E.Message{Conversation: proto.String(p.Text)})
		case "react":
			m, found := a.sectionLookup(p.Chat, p.ID, "")
			if !found || m.ChannelServerID <= 0 {
				http.Error(w, "Publicación no disponible", 404)
				return
			}
			sid := types.MessageServerID(m.ChannelServerID)
			{
				if len(p.Emoji) > 64 {
					http.Error(w, "Emoji inválido", 400)
					return
				}
				e = a.cli.NewsletterSendReaction(ctx, j, sid, p.Emoji, "")
			}
		default:
			http.Error(w, "Acción desconocida", 400)
			return
		}
		if e != nil {
			fail(w, e)
			return
		}
		if p.Action == "mute" || p.Action == "unfollow" {
			_ = a.refreshChannels(ctx)
		}
		respond(w, map[string]bool{"ok": true})
	})
	post("/account/action", 4*1024*1024, func(w http.ResponseWriter, r *http.Request, ctx context.Context) {
		var p struct {
			Action, Field, Value, Text, Target string
			Data                               []byte
		}
		if json.NewDecoder(r.Body).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		if a.cli.Store.ID == nil {
			http.Error(w, "Cuenta no disponible", 409)
			return
		}
		own := a.cli.Store.ID.ToNonAD()
		var e error
		switch p.Action {
		case "info":
			out := map[string]any{"jid": own.String()}
			if infos, err := a.cli.GetUserInfo(ctx, []types.JID{own}); err == nil {
				if info, ok := infos[own]; ok {
					out["about"] = info.Status
				}
			}
			if photo, err := a.cli.GetProfilePictureInfo(ctx, own, nil); err == nil && photo != nil {
				out["photoAvailable"] = true
			}
			respond(w, out)
			return
		case "privacy":
			s, err := a.cli.TryFetchPrivacySettings(ctx, true)
			if err != nil {
				fail(w, err)
				return
			}
			respond(w, s)
			return
		case "privacy_set":
			if !privacyAllowed(p.Field, p.Value) {
				http.Error(w, "Ajuste inválido", 400)
				return
			}
			_, e = a.cli.SetPrivacySetting(ctx, types.PrivacySettingType(p.Field), types.PrivacySetting(p.Value))
		case "about":
			if len([]rune(p.Text)) > 139 {
				http.Error(w, "Información demasiado larga", 400)
				return
			}
			e = a.cli.SetStatusMessage(ctx, types.SetStatusInput{Text: proto.String(p.Text)})
		case "blocked":
			list, err := a.cli.GetBlocklist(ctx, "")
			if err != nil {
				fail(w, err)
				return
			}
			out := []string{}
			if list != nil {
				for _, item := range list.Items {
					if !item.Active {
						continue
					}
					j := item.PN
					if j.IsEmpty() {
						j = item.LID
					}
					if !j.IsEmpty() {
						out = append(out, j.ToNonAD().String())
					}
				}
			}
			respond(w, out)
			return
		case "block", "unblock":
			j, err := types.ParseJID(p.Target)
			if err != nil || j.User == "" || (j.Server != types.DefaultUserServer && j.Server != types.HiddenUserServer) || j.ToNonAD() == own || j.ToNonAD() == a.cli.Store.LID.ToNonAD() {
				http.Error(w, "Contacto inválido", 400)
				return
			}
			_, e = a.cli.UpdateBlocklist(ctx, j.ToNonAD(), events.BlocklistChangeAction(p.Action), "")
		case "photo":
			if len(p.Data) == 0 || len(p.Data) > 2*1024*1024 || http.DetectContentType(p.Data) != "image/jpeg" {
				http.Error(w, "Selecciona una foto JPEG", 400)
				return
			}
			_, e = a.cli.SetGroupPhoto(ctx, own, p.Data)
		default:
			http.Error(w, "Acción desconocida", 400)
			return
		}
		if e != nil {
			fail(w, e)
			return
		}
		respond(w, map[string]bool{"ok": true})
	})
	post("/media/extra", 36*1024*1024, func(w http.ResponseWriter, r *http.Request, ctx context.Context) {
		var p struct {
			Action, Chat, Name, Number, Caption string
			Data                                []byte
			Latitude, Longitude                 *float64
		}
		if json.NewDecoder(r.Body).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		j, e := types.ParseJID(p.Chat)
		if e != nil || !chatAllowed(j) {
			http.Error(w, "Chat inválido", 400)
			return
		}
		var out *waE2E.Message
		switch p.Action {
		case "contact":
			name := strings.TrimSpace(p.Name)
			if len(name) == 0 || len(name) > 160 || strings.ContainsAny(name, "\r\n") || !contactNumberRE.MatchString(p.Number) {
				http.Error(w, "Contacto inválido", 400)
				return
			}
			name = strings.NewReplacer(`\`, `\\`, ";", `\;`, ",", `\,`).Replace(name)
			vcard := "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:" + name + "\r\nTEL;TYPE=CELL;waid=" + p.Number + ":+" + p.Number + "\r\nEND:VCARD"
			out = &waE2E.Message{ContactMessage: &waE2E.ContactMessage{DisplayName: proto.String(p.Name), Vcard: proto.String(vcard)}}
		case "location":
			if p.Latitude == nil || p.Longitude == nil || math.Abs(*p.Latitude) > 90 || math.Abs(*p.Longitude) > 180 || len(p.Name) > 200 {
				http.Error(w, "Coordenadas inválidas", 400)
				return
			}
			out = &waE2E.Message{LocationMessage: &waE2E.LocationMessage{DegreesLatitude: proto.Float64(*p.Latitude), DegreesLongitude: proto.Float64(*p.Longitude), Name: proto.String(p.Name)}}
		case "sticker":
			if !validWebP(p.Data) {
				http.Error(w, "Sticker WebP inválido", 400)
				return
			}
			u, err := a.cli.Upload(ctx, p.Data, whatsmeow.MediaImage)
			if err != nil {
				fail(w, err)
				return
			}
			out = &waE2E.Message{StickerMessage: &waE2E.StickerMessage{URL: proto.String(u.URL), DirectPath: proto.String(u.DirectPath), MediaKey: u.MediaKey, FileSHA256: u.FileSHA256, FileEncSHA256: u.FileEncSHA256, FileLength: proto.Uint64(u.FileLength), Mimetype: proto.String("image/webp"), Width: proto.Uint32(512), Height: proto.Uint32(512)}}
		case "gif":
			if len(p.Data) == 0 || len(p.Data) > mediaLimit || http.DetectContentType(p.Data) != "video/mp4" || len(p.Caption) > 8000 {
				http.Error(w, "GIF convertido inválido", 400)
				return
			}
			out, e = a.uploadFile(ctx, p.Data, "gif.mp4", p.Caption, nil)
			if e != nil {
				fail(w, e)
				return
			}
			if out.GetVideoMessage() == nil {
				http.Error(w, "Video GIF inválido", 400)
				return
			}
			out.VideoMessage.GifPlayback = proto.Bool(true)
		default:
			http.Error(w, "Acción desconocida", 400)
			return
		}
		a.prepareTimed(ctx, j, out)
		res, e := a.cli.SendMessage(ctx, j, out)
		if e != nil {
			fail(w, e)
			return
		}
		a.recordSent(j, string(res.ID), out)
		respond(w, map[string]bool{"ok": true})
	})
}
