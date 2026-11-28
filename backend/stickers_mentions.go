package main

import (
	"context"
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"encoding/json"
	"errors"
	"log"
	"net/http"
	"regexp"
	"sort"
	"strings"
	"time"

	"go.mau.fi/whatsmeow"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"google.golang.org/protobuf/proto"
)

const stickerLimit = 2 * 1024 * 1024
const stickerCountLimit = 200
const stickerSchema = `CREATE TABLE IF NOT EXISTS saved_stickers(id TEXT PRIMARY KEY, data BLOB NOT NULL, animated INTEGER NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL, saved INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sticker_picks(sticker TEXT NOT NULL, emoji TEXT NOT NULL, picks INTEGER NOT NULL, PRIMARY KEY(sticker,emoji));
CREATE TRIGGER IF NOT EXISTS remove_sticker_picks AFTER DELETE ON saved_stickers BEGIN DELETE FROM sticker_picks WHERE sticker=OLD.id; END`

// Six familiar choices leave at least two discovery slots in a full set.
const suggestedStickers = `WITH favorites AS (
 SELECT sticker FROM sticker_picks WHERE emoji=? ORDER BY picks DESC, random() LIMIT 6
)
SELECT id,animated,width,height,length(data) FROM saved_stickers
LEFT JOIN favorites ON favorites.sticker=id
LEFT JOIN sticker_picks p ON p.sticker=id AND p.emoji=?
ORDER BY favorites.sticker IS NULL, CASE WHEN favorites.sticker IS NOT NULL THEN p.picks END DESC, random() LIMIT 8`

const recordStickerPick = `INSERT INTO sticker_picks(sticker,emoji,picks)
SELECT id,?,1 FROM saved_stickers WHERE id=?
ON CONFLICT(sticker,emoji) DO UPDATE SET picks=picks+1`

type savedSticker struct {
	ID       string `json:"id"`
	Animated bool   `json:"animated"`
	Width    uint32 `json:"width"`
	Height   uint32 `json:"height"`
	Size     int    `json:"size"`
}

func validWebP(data []byte) bool {
	return len(data) >= 20 && len(data) <= stickerLimit && string(data[:4]) == "RIFF" && string(data[8:12]) == "WEBP" && http.DetectContentType(data) == "image/webp"
}
func stickerDigest(data []byte) string { sum := sha256.Sum256(data); return hex.EncodeToString(sum[:]) }
func storeSticker(db *sql.DB, data []byte, animated bool, width, height uint32) (string, error) {
	if !validWebP(data) {
		return "", errors.New("El sticker no es un WebP compatible")
	}
	id := stickerDigest(data)
	var existing int
	if e := db.QueryRow(`SELECT COUNT(*) FROM saved_stickers WHERE id=?`, id).Scan(&existing); e != nil {
		return "", e
	}
	if existing > 0 {
		return id, nil
	}
	var count int
	if e := db.QueryRow(`SELECT COUNT(*) FROM saved_stickers`).Scan(&count); e != nil {
		return "", e
	}
	if count >= stickerCountLimit {
		return "", errors.New("Colección llena (200 stickers). Elimina uno antes de guardar otro.")
	}
	_, e := db.Exec(`INSERT INTO saved_stickers(id,data,animated,width,height,saved) VALUES(?,?,?,?,?,?)`, id, data, animated, width, height, time.Now().UnixNano())
	return id, e
}

// Use the current group member's primary JID, not arbitrary numbers from the UI.
type mentionMember struct {
	ID    string `json:"id"`
	Name  string `json:"name"`
	Token string `json:"token"`
}

func (a *App) groupMembers(ctx context.Context, group types.JID) ([]mentionMember, error) {
	if group.Server != types.GroupServer {
		return nil, errors.New("Las menciones están disponibles en grupos")
	}
	info, e := a.cli.GetGroupInfo(ctx, group)
	if e != nil {
		return nil, e
	}
	if info == nil {
		return nil, errors.New("Grupo no disponible")
	}
	a.mu.RLock()
	known := make(map[string]string, len(a.names))
	for k, v := range a.names {
		known[k] = v
	}
	a.mu.RUnlock()
	out := make([]mentionMember, 0, len(info.Participants))
	seen := map[string]bool{}
	for _, p := range info.Participants {
		j := p.JID.ToNonAD()
		if j.User == "" || (j.Server != types.DefaultUserServer && j.Server != types.HiddenUserServer) || seen[j.String()] {
			continue
		}
		seen[j.String()] = true
		name := known[j.String()]
		if name == "" && !p.PhoneNumber.IsEmpty() {
			name = known[p.PhoneNumber.ToNonAD().String()]
		}
		if name == "" && !p.LID.IsEmpty() {
			name = known[p.LID.ToNonAD().String()]
		}
		if name == "" {
			name = p.DisplayName
		}
		if name == "" {
			if j.Server == types.HiddenUserServer {
				name = "Contacto " + j.User
			} else {
				name = "+" + j.User
			}
		}
		out = append(out, mentionMember{j.String(), name, "@" + j.User})
	}
	sort.SliceStable(out, func(i, k int) bool { return strings.ToLower(out[i].Name) < strings.ToLower(out[k].Name) })
	return out, nil
}

var mentionTokenRE = regexp.MustCompile(`@[0-9]+`)

func checkedMentions(text string, requested []string, members []mentionMember) ([]string, error) {
	if len(requested) > 50 {
		return nil, errors.New("Máximo 50 menciones por mensaje")
	}
	tokens := map[string]bool{}
	for _, t := range mentionTokenRE.FindAllString(text, -1) {
		tokens[t] = true
	}
	allowed := map[string]string{}
	for _, m := range members {
		allowed[m.ID] = m.Token
	}
	out := []string{}
	seen := map[string]bool{}
	for _, id := range requested {
		token, ok := allowed[id]
		if !ok {
			return nil, errors.New("Un participante mencionado ya no pertenece al grupo")
		}
		if tokens[token] && !seen[id] {
			out = append(out, id)
			seen[id] = true
		}
	}
	return out, nil
}
func applyMentions(m *waE2E.Message, text string, ids []string) {
	if len(ids) == 0 {
		return
	}
	if m.ExtendedTextMessage == nil {
		m.Conversation = nil
		m.ExtendedTextMessage = &waE2E.ExtendedTextMessage{Text: proto.String(text)}
	}
	if m.ExtendedTextMessage.ContextInfo == nil {
		m.ExtendedTextMessage.ContextInfo = &waE2E.ContextInfo{}
	}
	m.ExtendedTextMessage.ContextInfo.MentionedJID = ids
}

func (a *App) registerStickerMentions(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/participants", func(w http.ResponseWriter, r *http.Request) {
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
		if e != nil || j.Server != types.GroupServer {
			http.Error(w, "Grupo inválido", 400)
			return
		}
		if !a.canSend() {
			http.Error(w, "WhatsApp no conectado", 409)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 15*time.Second)
		defer cancel()
		members, e := a.groupMembers(ctx, j)
		if e != nil {
			http.Error(w, "No se pudieron cargar los participantes", 502)
			return
		}
		respond(w, members)
	})
	mux.HandleFunc("/stickers", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		var p struct{ Action, Chat, ID, ReplyTo, Emoji string }
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		a.mu.RLock()
		db := a.history
		linked := a.linked
		a.mu.RUnlock()
		if db == nil || !linked {
			http.Error(w, "Colección no disponible", 409)
			return
		}
		switch p.Emoji {
		case "", "😂", "❤️", "🥰", "😎", "😭", "😡", "🥳", "👍":
		default:
			http.Error(w, "Emoji no disponible", 400)
			return
		}
		switch p.Action {
		case "list":
			a.mu.RLock()
			defer a.mu.RUnlock()
			if a.history != db {
				http.Error(w, "Sesión modificada", 409)
				return
			}
			query := "SELECT id,animated,width,height,length(data) FROM saved_stickers ORDER BY saved DESC"
			var args []any
			if p.Emoji != "" {
				query = suggestedStickers
				args = []any{p.Emoji, p.Emoji}
			}
			rows, e := db.Query(query, args...)
			if e != nil {
				http.Error(w, "No se pudo leer la colección", 500)
				return
			}
			defer rows.Close()
			out := []savedSticker{}
			for rows.Next() {
				var s savedSticker
				if rows.Scan(&s.ID, &s.Animated, &s.Width, &s.Height, &s.Size) == nil {
					out = append(out, s)
				}
			}
			if rows.Err() != nil {
				http.Error(w, "No se pudo leer la colección", 500)
				return
			}
			respond(w, out)
		case "save":
			m, ok := a.lookup(p.Chat, p.ID)
			if !ok || m.Kind != "sticker" || temporary(m) || m.GroupStatus || len(m.raw) == 0 {
				http.Error(w, "Sticker no disponible", 404)
				return
			}
			if m.Media == nil || m.Media.Size <= 0 || m.Media.Size > stickerLimit {
				http.Error(w, "Tamaño de sticker no compatible", 413)
				return
			}
			var node waE2E.Message
			if proto.Unmarshal(m.raw, &node) != nil || node.GetStickerMessage() == nil {
				http.Error(w, "Sticker no disponible", 404)
				return
			}
			st := node.GetStickerMessage()
			if st.GetIsLottie() {
				http.Error(w, "Por ahora solo se admiten stickers WebP", 400)
				return
			}
			ctx, cancel := context.WithTimeout(r.Context(), 45*time.Second)
			defer cancel()
			data, e := a.cli.DownloadAny(ctx, &node)
			if e != nil {
				http.Error(w, "No se pudo descargar el sticker", 502)
				return
			}
			a.mu.Lock()
			defer a.mu.Unlock()
			if a.history != db || !a.linked {
				http.Error(w, "Sesión modificada", 409)
				return
			}
			id, e := storeSticker(db, data, st.GetIsAnimated(), st.GetWidth(), st.GetHeight())
			if e != nil {
				http.Error(w, "No se pudo guardar: "+e.Error(), 400)
				return
			}
			respond(w, map[string]string{"id": id})
		case "get", "send", "remove":
			if len(p.ID) != 64 {
				http.Error(w, "Sticker inválido", 400)
				return
			}
			if _, e := hex.DecodeString(p.ID); e != nil {
				http.Error(w, "Sticker inválido", 400)
				return
			}
			a.mu.Lock()
			if a.history != db || !a.linked {
				a.mu.Unlock()
				http.Error(w, "Sesión modificada", 409)
				return
			}
			if p.Action == "remove" {
				_, e := db.Exec(`DELETE FROM saved_stickers WHERE id=?`, p.ID)
				a.mu.Unlock()
				if e != nil {
					http.Error(w, "No se pudo eliminar", 500)
					return
				}
				respond(w, map[string]bool{"ok": true})
				return
			}
			var data []byte
			var animated bool
			var width, height uint32
			e := db.QueryRow(`SELECT data,animated,width,height FROM saved_stickers WHERE id=?`, p.ID).Scan(&data, &animated, &width, &height)
			a.mu.Unlock()
			if e != nil || !validWebP(data) {
				http.Error(w, "Sticker no disponible", 404)
				return
			}
			if p.Action == "get" {
				respond(w, map[string]any{"data": data, "mime": "image/webp"})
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
				q, e := a.buildReply(j.String(), p.ReplyTo, "Sticker")
				if e != nil {
					http.Error(w, e.Error(), 409)
					return
				}
				quote = q.GetExtendedTextMessage().GetContextInfo()
			}
			ctx, cancel := context.WithTimeout(r.Context(), 60*time.Second)
			defer cancel()
			u, e := a.cli.Upload(ctx, data, whatsmeow.MediaImage)
			if e != nil {
				http.Error(w, "No se pudo subir el sticker", 502)
				return
			}
			a.mu.RLock()
			same := a.history == db && a.linked
			a.mu.RUnlock()
			if !same {
				http.Error(w, "Sesión modificada", 409)
				return
			}
			out := &waE2E.Message{StickerMessage: &waE2E.StickerMessage{URL: proto.String(u.URL), DirectPath: proto.String(u.DirectPath), MediaKey: u.MediaKey, FileSHA256: u.FileSHA256, FileEncSHA256: u.FileEncSHA256, FileLength: proto.Uint64(u.FileLength), Mimetype: proto.String("image/webp"), IsAnimated: proto.Bool(animated), Width: proto.Uint32(width), Height: proto.Uint32(height), ContextInfo: quote}}
			a.prepareTimed(ctx, j, out)
			res, e := a.cli.SendMessage(ctx, j, out)
			if e != nil {
				http.Error(w, "WhatsApp no aceptó el sticker", 502)
				return
			}
			a.recordSent(j, string(res.ID), out)
			if p.Emoji != "" {
				if _, err := db.Exec(recordStickerPick, p.Emoji, p.ID); err != nil {
					log.Printf("No se pudo guardar la preferencia de sticker: %v", err)
				}
			}
			respond(w, map[string]bool{"ok": true})
		default:
			http.Error(w, "Acción desconocida", 400)
		}
	})
}

// Use the primary participant JIDs returned by WhatsApp, never client-supplied IDs.
func allGroupMentions(participants []types.GroupParticipant) []string {
	ids := []string{}
	seen := map[string]bool{}
	for _, p := range participants {
		j := p.JID.ToNonAD()
		if j.User == "" || (j.Server != types.DefaultUserServer && j.Server != types.HiddenUserServer) || seen[j.String()] {
			continue
		}
		seen[j.String()] = true
		ids = append(ids, j.String())
	}
	return ids
}
