package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"go.mau.fi/whatsmeow"
	"go.mau.fi/whatsmeow/appstate"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"google.golang.org/protobuf/proto"
	"google.golang.org/protobuf/reflect/protoreflect"
	"log"
	"net/http"
	"strings"
	"time"
)

const toolsSchema = `CREATE TABLE IF NOT EXISTS message_marks(chat TEXT,id TEXT,kind TEXT, value INTEGER NOT NULL, ts INTEGER NOT NULL, PRIMARY KEY(chat,id,kind)); CREATE TABLE IF NOT EXISTS poll_votes(chat TEXT,id TEXT,actor TEXT,choices BLOB,ts INTEGER NOT NULL,PRIMARY KEY(chat,id,actor));`

func (a *App) markMessage(chat, id, kind string, value, ts int64) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.history == nil {
		return
	}
	_, e := a.history.Exec(`INSERT INTO message_marks VALUES(?,?,?,?,?) ON CONFLICT(chat,id,kind) DO UPDATE SET value=excluded.value,ts=excluded.ts WHERE excluded.ts>=message_marks.ts`, chat, id, kind, value, ts)
	if e != nil {
		log.Print("No se pudo guardar marca de mensaje")
	}
}
func (a *App) storeVote(chat, id, actor string, choices []string, ts int64) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.history == nil || id == "" || actor == "" {
		return
	}
	b, _ := json.Marshal(choices)
	_, e := a.history.Exec(`INSERT INTO poll_votes VALUES(?,?,?,?,?) ON CONFLICT(chat,id,actor) DO UPDATE SET choices=excluded.choices,ts=excluded.ts WHERE excluded.ts>=poll_votes.ts`, chat, id, actor, b, ts)
	if e != nil {
		log.Print("No se pudo guardar voto")
	}
}
func optionHash(s string) string { h := sha256.Sum256([]byte(s)); return hex.EncodeToString(h[:]) }
func (a *App) consumeInteraction(v *events.Message, m *waE2E.Message) bool {
	if v.IsViewOnce || v.IsEphemeral {
		return false
	}
	chat := v.Info.Chat.String()
	if !chatAllowed(v.Info.Chat) {
		return false
	}
	if p := m.GetPinInChatMessage(); p != nil {
		if p.GetType() != waE2E.PinInChatMessage_PIN_FOR_ALL && p.GetType() != waE2E.PinInChatMessage_UNPIN_FOR_ALL {
			return true
		}
		key := p.GetKey()
		if key == nil || key.GetID() == "" || (key.GetRemoteJID() != "" && key.GetRemoteJID() != chat) {
			return true
		}
		ts := p.GetSenderTimestampMS()
		if ts <= 0 {
			ts = v.Info.Timestamp.UnixMilli()
		}
		value := int64(0)
		if p.GetType() == waE2E.PinInChatMessage_PIN_FOR_ALL {
			d := m.GetMessageContextInfo().GetMessageAddOnDurationInSecs()
			if d == 0 {
				d = 86400
			}
			value = ts/1000 + int64(d)
		}
		a.markMessage(chat, key.GetID(), "pin", value, ts)
		return true
	}
	if p := m.GetPollUpdateMessage(); p != nil {
		key := p.GetPollCreationMessageKey()
		if key == nil || key.GetID() == "" || (key.GetRemoteJID() != "" && key.GetRemoteJID() != chat) {
			return true
		}
		ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		vote, e := a.cli.DecryptPollVote(ctx, v)
		if e != nil || vote == nil {
			log.Print("encuesta: voto no descifrado (puede faltar la clave original)")
			return true
		}
		actor := v.Info.Sender.ToNonAD().String()
		if v.Info.IsFromMe {
			actor = "self"
		}
		choices := []string{}
		for _, h := range vote.GetSelectedOptions() {
			if len(h) == 32 {
				choices = append(choices, hex.EncodeToString(h))
			}
		}
		a.storeVote(chat, key.GetID(), actor, choices, v.Info.Timestamp.UnixMilli())
		return true
	}
	return false
}

// Re-upload the original file, retaining the media subtype, captions, animation and PTT.
func (a *App) forwardMedia(ctx context.Context, m Msg) (*waE2E.Message, error) {
	if temporary(m) || m.Media == nil || len(m.raw) == 0 || m.Media.Size <= 0 || m.Media.Size > mediaLimit {
		return nil, errors.New("Archivo no disponible o demasiado grande")
	}
	var out waE2E.Message
	if proto.Unmarshal(m.raw, &out) != nil {
		return nil, errors.New("Archivo inválido")
	}
	var kind whatsmeow.MediaType
	var node proto.Message
	switch m.Kind {
	case "image":
		kind = whatsmeow.MediaImage
		node = out.GetImageMessage()
	case "video":
		kind = whatsmeow.MediaVideo
		node = out.GetVideoMessage()
	case "audio":
		kind = whatsmeow.MediaAudio
		node = out.GetAudioMessage()
	case "sticker":
		kind = whatsmeow.MediaImage
		node = out.GetStickerMessage()
	case "document":
		kind = whatsmeow.MediaDocument
		node = out.GetDocumentMessage()
	default:
		return nil, errors.New("Tipo no compatible")
	}
	if node == nil || !node.ProtoReflect().IsValid() {
		return nil, errors.New("Archivo inválido")
	}
	data, e := a.cli.DownloadAny(ctx, &out)
	if e != nil || len(data) == 0 || len(data) > mediaLimit {
		return nil, errors.New("No se pudo descargar el original")
	}
	u, e := a.cli.Upload(ctx, data, kind)
	if e != nil {
		return nil, e
	}
	p := node.ProtoReflect()
	set := func(n string, v protoreflect.Value) {
		if f := field(p, n); f != nil {
			p.Set(f, v)
			return
		}
		for i := 0; i < p.Descriptor().Fields().Len(); i++ {
			f := p.Descriptor().Fields().Get(i)
			if strings.EqualFold(f.JSONName(), n) || strings.EqualFold(string(f.Name()), n) {
				p.Set(f, v)
				return
			}
		}
	}
	set("URL", protoreflect.ValueOfString(u.URL))
	set("url", protoreflect.ValueOfString(u.URL))
	set("directPath", protoreflect.ValueOfString(u.DirectPath))
	set("mediaKey", protoreflect.ValueOfBytes(u.MediaKey))
	set("fileSHA256", protoreflect.ValueOfBytes(u.FileSHA256))
	set("fileEncSHA256", protoreflect.ValueOfBytes(u.FileEncSHA256))
	set("fileLength", protoreflect.ValueOfUint64(u.FileLength))
	if f := field(p, "mediaKeyTimestamp"); f != nil {
		p.Clear(f)
	}
	if f := field(p, "contextInfo"); f != nil {
		p.Set(f, protoreflect.ValueOfMessage((&waE2E.ContextInfo{IsForwarded: proto.Bool(true), ForwardingScore: proto.Uint32(1)}).ProtoReflect()))
	}
	return &out, nil
}
func pollOptionsValid(question string, options []string, max int) bool {
	if strings.TrimSpace(question) == "" || len([]rune(question)) > 255 || len(options) < 2 || len(options) > 12 || max < 1 || max > len(options) {
		return false
	}
	seen := map[string]bool{}
	for _, s := range options {
		if strings.TrimSpace(s) == "" || s != strings.TrimSpace(s) || len([]rune(s)) > 100 || seen[s] {
			return false
		}
		seen[s] = true
	}
	return true
}
func (a *App) registerMessageTools(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/message/tools", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		var p struct {
			Chat, ID, Action, Question string
			Options                    []string
			Max, Duration              int
			Starred                    bool
			Data                       []byte
		}
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 36*1024*1024)).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		j, e := types.ParseJID(p.Chat)
		if e != nil || !chatAllowed(j) || !a.canSend() {
			http.Error(w, "Chat no disponible", 409)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 90*time.Second)
		defer cancel()
		var out *waE2E.Message
		var m Msg
		if p.Action != "poll" && p.Action != "voice" {
			var ok bool
			m, ok = a.lookup(p.Chat, p.ID)
			if !ok || temporary(m) || m.Kind == "deleted" || m.Kind == "unsupported" {
				http.Error(w, "Mensaje no disponible", 404)
				return
			}
		}
		now := time.Now()
		switch p.Action {
		case "poll":
			if !pollOptionsValid(p.Question, p.Options, p.Max) {
				http.Error(w, "Pregunta u opciones inválidas", 400)
				return
			}
			out = a.cli.BuildPollCreation(p.Question, p.Options, p.Max)
		case "vote":
			if m.Advanced == nil || m.Advanced.Poll == nil || m.Advanced.Poll.EncryptedVote {
				http.Error(w, "Encuesta no disponible", 400)
				return
			}
			poll := m.Advanced.Poll
			max := int(poll.SelectableCount)
			if max <= 0 {
				max = len(poll.Options)
			}
			valid := map[string]bool{}
			for _, s := range poll.Options {
				valid[s] = true
			}
			if len(p.Options) > max {
				http.Error(w, "Demasiadas opciones", 400)
				return
			}
			for _, s := range p.Options {
				if !valid[s] {
					http.Error(w, "Opción inválida o repetida", 400)
					return
				}
				delete(valid, s)
			}
			sender, err := types.ParseJID(m.Sender)
			if err != nil || sender.IsEmpty() {
				http.Error(w, "Autor no disponible", 409)
				return
			}
			info := types.MessageInfo{MessageSource: types.MessageSource{Chat: j, Sender: sender, IsFromMe: m.Mine, IsGroup: j.Server == types.GroupServer}, ID: types.MessageID(m.ID), Timestamp: time.Unix(m.Time, 0)}
			out, e = a.cli.BuildPollVote(ctx, &info, p.Options)
		case "star":
			sender, err := types.ParseJID(m.Sender)
			if err != nil || sender.IsEmpty() {
				http.Error(w, "Autor no disponible", 409)
				return
			}
			e = a.cli.SendAppState(ctx, appstate.BuildStar(j, sender, types.MessageID(m.ID), m.Mine, p.Starred))
			if e == nil {
				v := int64(0)
				if p.Starred {
					v = 1
				}
				a.markMessage(p.Chat, p.ID, "star", v, now.UnixMilli())
				respond(w, map[string]bool{"ok": true})
				return
			}
		case "pin", "unpin":
			sender, err := types.ParseJID(m.Sender)
			if err != nil || sender.IsEmpty() {
				http.Error(w, "Autor no disponible", 409)
				return
			}
			if m.Mine {
				sender = types.EmptyJID
			}
			if p.Action == "pin" && p.Duration != 86400 && p.Duration != 604800 && p.Duration != 2592000 {
				http.Error(w, "Duración inválida", 400)
				return
			}
			typ := waE2E.PinInChatMessage_PIN_FOR_ALL
			if p.Action == "unpin" {
				typ = waE2E.PinInChatMessage_UNPIN_FOR_ALL
				p.Duration = 0
			}
			out = &waE2E.Message{PinInChatMessage: &waE2E.PinInChatMessage{Key: a.cli.BuildMessageKey(j, sender, types.MessageID(m.ID)), Type: typ.Enum(), SenderTimestampMS: proto.Int64(now.UnixMilli())}, MessageContextInfo: &waE2E.MessageContextInfo{MessageAddOnExpiryType: waE2E.MessageContextInfo_STATIC.Enum(), MessageAddOnDurationInSecs: proto.Uint32(uint32(p.Duration))}}
		case "voice":
			if len(p.Data) < 4 || len(p.Data) > mediaLimit || string(p.Data[:4]) != "OggS" || p.Duration < 1 || p.Duration > 300 {
				http.Error(w, "Nota de voz inválida", 400)
				return
			}
			u, err := a.cli.Upload(ctx, p.Data, whatsmeow.MediaAudio)
			if err != nil {
				e = err
				break
			}
			out = &waE2E.Message{AudioMessage: &waE2E.AudioMessage{URL: proto.String(u.URL), DirectPath: proto.String(u.DirectPath), Mimetype: proto.String("audio/ogg; codecs=opus"), FileSHA256: u.FileSHA256, FileEncSHA256: u.FileEncSHA256, FileLength: proto.Uint64(u.FileLength), MediaKey: u.MediaKey, PTT: proto.Bool(true), Seconds: proto.Uint32(uint32(p.Duration))}}
		default:
			http.Error(w, "Acción desconocida", 400)
			return
		}
		if e != nil || out == nil {
			http.Error(w, "No se pudo preparar la acción (puede faltar la clave original de la encuesta)", 502)
			return
		}
		if p.Action == "voice" || p.Action == "poll" {
			a.prepareTimed(ctx, j, out)
		}
		res, e := a.cli.SendMessage(ctx, j, out)
		if e != nil {
			http.Error(w, "WhatsApp no aceptó la acción", 502)
			return
		}
		switch p.Action {
		case "pin", "unpin":
			value := int64(0)
			if p.Action == "pin" {
				value = now.Unix() + int64(p.Duration)
			}
			a.markMessage(p.Chat, p.ID, "pin", value, now.UnixMilli())
		case "vote":
			hashes := []string{}
			for _, s := range p.Options {
				hashes = append(hashes, optionHash(s))
			}
			a.storeVote(p.Chat, p.ID, "self", hashes, now.UnixMilli())
		default:
			a.recordSent(j, string(res.ID), out)
		}
		respond(w, map[string]bool{"ok": true})
	})
	// Metadata is read in one request, including marks on messages outside the visible window.
	mux.HandleFunc("/message/marks", func(w http.ResponseWriter, r *http.Request) {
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
		a.mu.RLock()
		defer a.mu.RUnlock()
		stars := map[string]bool{}
		pins := map[string]int64{}
		counts := map[string]map[string]int{}
		own := map[string][]string{}
		if a.history != nil {
			rows, e := a.history.Query(`SELECT id,kind,value FROM message_marks WHERE chat=? AND value>0`, p.Chat)
			if e == nil {
				for rows.Next() {
					var id, k string
					var val int64
					if rows.Scan(&id, &k, &val) == nil {
						if k == "star" {
							stars[id] = true
						} else if k == "pin" && val > time.Now().Unix() {
							pins[id] = val
						}
					}
				}
				rows.Close()
			}
			rows, e = a.history.Query(`SELECT id,actor,choices FROM poll_votes WHERE chat=?`, p.Chat)
			if e == nil {
				for rows.Next() {
					var id, actor string
					var b []byte
					var choices []string
					if rows.Scan(&id, &actor, &b) == nil && json.Unmarshal(b, &choices) == nil {
						if counts[id] == nil {
							counts[id] = map[string]int{}
						}
						for _, h := range choices {
							counts[id][h]++
						}
						if actor == "self" {
							own[id] = choices
						}
					}
				}
				rows.Close()
			}
		}
		respond(w, map[string]any{"stars": stars, "pins": pins, "counts": counts, "own": own})
	})
}
