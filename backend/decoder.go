package main

import (
	"encoding/json"
	"fmt"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"google.golang.org/protobuf/reflect/protoreflect"
	"strings"
)

// MediaMetadata contains public, UI-facing metadata, never keys, direct paths,
// encrypted URLs, thumbnails or ciphertext.
type MediaMetadata struct {
	Mime       string `json:"mime,omitempty"`
	Filename   string `json:"filename,omitempty"`
	Caption    string `json:"caption,omitempty"`
	Duration   int64  `json:"duration,omitempty"`
	Width      int64  `json:"width,omitempty"`
	Height     int64  `json:"height,omitempty"`
	Size       int64  `json:"size,omitempty"`
	IsVoice    bool   `json:"isVoice,omitempty"`
	IsAnimated bool   `json:"isAnimated,omitempty"`
}
type DecodedMessage struct {
	Text     string
	Kind     string
	HTML     string
	Native   json.RawMessage
	RichKind string
	Media    *MediaMetadata
}

// decodeMessage also handles nested ephemeral, view-once, edited and forwarded
// wrappers. All decoding here is offline, with no network or media download.
func decodeMessage(msg, raw *waE2E.Message) DecodedMessage {
	decoded := decodeOne(msg, 0)
	if decoded.Kind == "unsupported" && raw != nil && raw != msg {
		if fallback := decodeOne(raw, 0); fallback.Kind != "unsupported" {
			decoded = fallback
		}
	}
	return decoded
}
func decodeOne(msg *waE2E.Message, depth int) DecodedMessage {
	if msg == nil || depth > 8 {
		return DecodedMessage{Kind: "unsupported", Text: "Mensaje no compatible todavía"}
	}
	rich := richPayload(msg)
	if rich.Kind != "" {
		return DecodedMessage{Kind: "rich", RichKind: rich.Kind, HTML: rich.HTML, Native: rich.Native, Text: rich.Summary}
	}
	if protocol := msg.GetProtocolMessage(); protocol != nil && protocol.GetEditedMessage() != nil {
		return decodeOne(protocol.GetEditedMessage(), depth+1)
	}
	if text := msg.GetConversation(); text != "" {
		return DecodedMessage{Kind: "text", Text: text}
	}
	if ext := msg.GetExtendedTextMessage(); ext != nil && ext.GetText() != "" {
		return DecodedMessage{Kind: "text", Text: ext.GetText()}
	}
	for _, child := range wrapped(msg) {
		result := decodeOne(child, depth+1)
		if result.Kind != "unsupported" {
			return result
		}
	}
	// Probe protocol message fields by protobuf reflection so the decoder
	// continues to compile even when Whatsmeow adds further message types.
	pm := msg.ProtoReflect()
	preferred := []struct{ field, kind, defaultText string }{
		{"imageMessage", "image", "📷 Imagen"},
		{"videoMessage", "video", "🎞️ Video"},
		{"audioMessage", "audio", "🎵 Audio"},
		{"stickerMessage", "sticker", "Sticker"},
		{"documentMessage", "document", "📄 Documento"},
		{"documentWithCaptionMessage", "document", "📄 Documento"},
		{"contactMessage", "contact", "👤 Contacto"},
		{"contactsArrayMessage", "contact", "👥 Contactos"},
		{"locationMessage", "location", "📍 Ubicación"},
		{"liveLocationMessage", "location", "📍 Ubicación en tiempo real"},
		{"pollCreationMessage", "poll", "📊 Encuesta"},
		{"pollCreationMessageV2", "poll", "📊 Encuesta"},
		{"pollCreationMessageV3", "poll", "📊 Encuesta"},
		{"pollUpdateMessage", "poll_update", "📊 Voto en encuesta"},
		{"reactionMessage", "reaction", "Reacción"},
		{"buttonsMessage", "interactive", "Mensaje con botones"},
		{"buttonsResponseMessage", "interactive", "Respuesta a botón"},
		{"listMessage", "interactive", "Lista interactiva"},
		{"listResponseMessage", "interactive", "Respuesta a lista"},
		{"interactiveMessage", "interactive", "Mensaje interactivo"},
		{"protocolMessage", "protocol", "Mensaje del sistema"},
	}
	for _, candidate := range preferred {
		field := pm.Descriptor().Fields().ByJSONName(candidate.field)
		if field == nil || !pm.Has(field) || field.Kind() != protoreflect.MessageKind {
			continue
		}
		nested := pm.Get(field).Message()
		m := extractMetadata(nested)
		text := firstString(nested, "caption", "text", "title", "name", "displayName", "selectedDisplayText", "description")
		if text == "" {
			text = candidate.defaultText
		}
		if candidate.field == "locationMessage" {
			if loc := msg.GetLocationMessage(); loc != nil {
				text += fmt.Sprintf(" · %.6f, %.6f", loc.GetDegreesLatitude(), loc.GetDegreesLongitude())
			}
		}
		if candidate.field == "videoMessage" && firstBool(nested, "gifPlayback") {
			if text == candidate.defaultText {
				text = "GIF"
			}
		}
		if m != nil && m.Filename != "" && candidate.kind == "document" && text == candidate.defaultText {
			text = m.Filename
		}
		return DecodedMessage{Kind: candidate.kind, Text: text, Media: m}
	}
	return DecodedMessage{Kind: "unsupported", Text: "Mensaje no compatible todavía"}
}
func extractMetadata(m protoreflect.Message) *MediaMetadata {
	if !m.IsValid() {
		return nil
	}
	r := &MediaMetadata{
		Mime:     firstString(m, "mimetype", "mimeType"),
		Filename: firstString(m, "fileName", "filename"),
		Caption:  firstString(m, "caption"),
		Duration: firstInt(m, "seconds", "duration"),
		Width:    firstInt(m, "width"), Height: firstInt(m, "height"),
		Size:    firstInt(m, "fileLength", "fileSize"),
		IsVoice: firstBool(m, "ptt"), IsAnimated: firstBool(m, "isAnimated"),
	}
	if r.Mime == "" && r.Filename == "" && r.Duration == 0 && r.Width == 0 && r.Height == 0 && r.Size == 0 && r.Caption == "" && !r.IsVoice && !r.IsAnimated {
		return nil
	}
	return r
}
func firstString(m protoreflect.Message, names ...string) string {
	for _, name := range names {
		f := m.Descriptor().Fields().ByJSONName(name)
		if f != nil && f.Kind() == protoreflect.StringKind && m.Has(f) {
			return strings.TrimSpace(m.Get(f).String())
		}
	}
	return ""
}
func firstInt(m protoreflect.Message, names ...string) int64 {
	for _, name := range names {
		f := m.Descriptor().Fields().ByJSONName(name)
		if f == nil || !m.Has(f) {
			continue
		}
		switch f.Kind() {
		case protoreflect.Int32Kind, protoreflect.Int64Kind, protoreflect.Sint32Kind, protoreflect.Sint64Kind, protoreflect.Sfixed32Kind, protoreflect.Sfixed64Kind:
			return m.Get(f).Int()
		case protoreflect.Uint32Kind, protoreflect.Uint64Kind, protoreflect.Fixed32Kind, protoreflect.Fixed64Kind:
			return int64(m.Get(f).Uint())
		}
	}
	return 0
}
func firstBool(m protoreflect.Message, names ...string) bool {
	for _, name := range names {
		f := m.Descriptor().Fields().ByJSONName(name)
		if f != nil && f.Kind() == protoreflect.BoolKind && m.Has(f) {
			return m.Get(f).Bool()
		}
	}
	return false
}
