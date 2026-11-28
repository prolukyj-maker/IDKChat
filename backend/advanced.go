package main

import (
	"strings"

	"go.mau.fi/whatsmeow/proto/waE2E"
	"google.golang.org/protobuf/reflect/protoreflect"
)

// AdvancedMetadata is a public, transport-neutral view of WhatsApp's
// interaction structures. It deliberately excludes protobuf blobs, device
// identities, media encryption keys and internal sync metadata.
type AdvancedMetadata struct {
	Reply           *ReplyMetadata       `json:"reply,omitempty"`
	Mentions        []string             `json:"mentions,omitempty"`
	Forwarded       bool                 `json:"forwarded,omitempty"`
	ForwardingScore int64                `json:"forwardingScore,omitempty"`
	Edited          bool                 `json:"edited,omitempty"`
	EditTarget      string               `json:"editTarget,omitempty"`
	Deleted         bool                 `json:"deleted,omitempty"`
	DeleteTarget    string               `json:"deleteTarget,omitempty"`
	Reaction        *ReactionMetadata    `json:"reaction,omitempty"`
	Poll            *PollMetadata        `json:"poll,omitempty"`
	Interactive     *InteractiveMetadata `json:"interactive,omitempty"`
	ViewOnce        bool                 `json:"viewOnce,omitempty"`
	Ephemeral       bool                 `json:"ephemeral,omitempty"`
}

type ReplyMetadata struct {
	ID          string `json:"id"`
	Participant string `json:"participant,omitempty"`
	Chat        string `json:"chat,omitempty"`
	Preview     string `json:"preview,omitempty"`
}
type ReactionMetadata struct {
	TargetID string `json:"targetId"`
	Emoji    string `json:"emoji"`
	Actor    string `json:"actor,omitempty"`
}
type PollMetadata struct {
	Name            string   `json:"name,omitempty"`
	Options         []string `json:"options,omitempty"`
	SelectableCount int64    `json:"selectableCount,omitempty"`
	TargetID        string   `json:"targetId,omitempty"`
	EncryptedVote   bool     `json:"encryptedVote,omitempty"`
}
type InteractiveMetadata struct {
	Type  string `json:"type,omitempty"`
	Title string `json:"title,omitempty"`
	ID    string `json:"id,omitempty"`
}

func field(msg protoreflect.Message, name string) protoreflect.FieldDescriptor {
	if !msg.IsValid() {
		return nil
	}
	return msg.Descriptor().Fields().ByJSONName(name)
}
func nested(msg protoreflect.Message, name string) protoreflect.Message {
	f := field(msg, name)
	if f == nil || f.Kind() != protoreflect.MessageKind || !msg.Has(f) {
		return nil
	}
	return msg.Get(f).Message()
}
func listStrings(msg protoreflect.Message, name string, limit int) []string {
	f := field(msg, name)
	if f == nil || !f.IsList() || f.Kind() != protoreflect.StringKind || !msg.Has(f) {
		return nil
	}
	l := msg.Get(f).List()
	out := make([]string, 0, min(l.Len(), limit))
	for i := 0; i < l.Len() && i < limit; i++ {
		if s := strings.TrimSpace(l.Get(i).String()); s != "" {
			out = append(out, s)
		}
	}
	return out
}
func enumString(msg protoreflect.Message, name string) string {
	f := field(msg, name)
	if f == nil || f.Kind() != protoreflect.EnumKind || !msg.Has(f) {
		return ""
	}
	v := f.Enum().Values().ByNumber(msg.Get(f).Enum())
	if v == nil {
		return ""
	}
	return string(v.Name())
}
func messageKey(msg protoreflect.Message) (id, chat, sender string) {
	if msg == nil || !msg.IsValid() {
		return "", "", ""
	}
	return firstString(msg, "id"), firstString(msg, "remoteJID", "remoteJid"), firstString(msg, "participant")
}
func containsMessage(m *waE2E.Message, depth int, name string) bool {
	if m == nil || depth > 8 {
		return false
	}
	if f := field(m.ProtoReflect(), name); f != nil && m.ProtoReflect().Has(f) {
		return true
	}
	for _, w := range wrapped(m) {
		if containsMessage(w, depth+1, name) {
			return true
		}
	}
	return false
}
func contextOf(m *waE2E.Message, depth int) protoreflect.Message {
	if m == nil || depth > 8 {
		return nil
	}
	pm := m.ProtoReflect()
	// ContextInfo is attached to the actual content, not the top-level message.
	for i := 0; i < pm.Descriptor().Fields().Len(); i++ {
		f := pm.Descriptor().Fields().Get(i)
		if f.Kind() != protoreflect.MessageKind || f.IsList() || f.IsMap() || !pm.Has(f) {
			continue
		}
		if ctx := nested(pm.Get(f).Message(), "contextInfo"); ctx != nil {
			return ctx
		}
	}
	for _, w := range wrapped(m) {
		if ctx := contextOf(w, depth+1); ctx != nil {
			return ctx
		}
	}
	return nil
}
func decodeAdvanced(m *waE2E.Message) *AdvancedMetadata {
	if m == nil {
		return nil
	}
	a := &AdvancedMetadata{}
	a.ViewOnce = containsMessage(m, 0, "viewOnceMessage") || containsMessage(m, 0, "viewOnceMessageV2") || containsMessage(m, 0, "viewOnceMessageV2Extension")
	a.Ephemeral = containsMessage(m, 0, "ephemeralMessage")
	a.Edited = containsMessage(m, 0, "editedMessage")
	if ctx := contextOf(m, 0); ctx != nil {
		if id := firstString(ctx, "stanzaID", "stanzaId"); id != "" {
			r := &ReplyMetadata{ID: id, Participant: firstString(ctx, "participant"), Chat: firstString(ctx, "remoteJID", "remoteJid")}
			if quoted := nested(ctx, "quotedMessage"); quoted != nil {
				// Quoted message previews are intentionally short; never disclose raw protobuf.
				r.Preview = quotedPreview(quoted)
			}
			a.Reply = r
		}
		a.Mentions = listStrings(ctx, "mentionedJID", 100)
		a.Forwarded = firstBool(ctx, "isForwarded")
		a.ForwardingScore = firstInt(ctx, "forwardingScore")
		if a.ForwardingScore > 0 {
			a.Forwarded = true
		}
	}
	decodeAdvancedPayload(m, 0, a)
	if a.Reply == nil && len(a.Mentions) == 0 && !a.Forwarded && !a.Edited && !a.Deleted && a.Reaction == nil && a.Poll == nil && a.Interactive == nil && !a.ViewOnce && !a.Ephemeral {
		return nil
	}
	return a
}
func quotedPreview(m protoreflect.Message) string {
	if m == nil || !m.IsValid() {
		return "Mensaje citado"
	}
	if v := firstString(m, "conversation"); v != "" {
		return shorten(v, 180)
	}
	for _, name := range []string{"extendedTextMessage", "imageMessage", "videoMessage", "documentMessage", "audioMessage"} {
		if n := nested(m, name); n != nil {
			if v := firstString(n, "text", "caption", "fileName"); v != "" {
				return shorten(v, 180)
			}
			return map[string]string{"imageMessage": "📷 Imagen", "videoMessage": "🎞️ Video", "documentMessage": "📄 Documento", "audioMessage": "🎵 Audio"}[name]
		}
	}
	return "Mensaje citado"
}
func shorten(s string, limit int) string {
	runes := []rune(strings.TrimSpace(s))
	if len(runes) > limit {
		return string(runes[:limit]) + "…"
	}
	return string(runes)
}
func decodeAdvancedPayload(m *waE2E.Message, depth int, a *AdvancedMetadata) {
	if m == nil || depth > 8 {
		return
	}
	p := m.ProtoReflect()
	if react := nested(p, "reactionMessage"); react != nil {
		id, _, sender := messageKey(nested(react, "key"))
		a.Reaction = &ReactionMetadata{TargetID: id, Emoji: firstString(react, "text"), Actor: sender}
	}
	if protocol := nested(p, "protocolMessage"); protocol != nil {
		typ := strings.ToUpper(enumString(protocol, "type"))
		id, _, _ := messageKey(nested(protocol, "key"))
		if strings.Contains(typ, "REVOKE") {
			a.Deleted = true
			a.DeleteTarget = id
		}
		if strings.Contains(typ, "EDIT") || nested(protocol, "editedMessage") != nil {
			a.Edited = true
			a.EditTarget = id
		}
	}
	for _, variant := range []string{"pollCreationMessage", "pollCreationMessageV2", "pollCreationMessageV3"} {
		if poll := nested(p, variant); poll != nil {
			detail := &PollMetadata{Name: firstString(poll, "name"), SelectableCount: firstInt(poll, "selectableOptionsCount")}
			if f := field(poll, "options"); f != nil && f.IsList() && f.Kind() == protoreflect.MessageKind && poll.Has(f) {
				l := poll.Get(f).List()
				for i := 0; i < l.Len() && i < 40; i++ {
					detail.Options = append(detail.Options, firstString(l.Get(i).Message(), "optionName"))
				}
			}
			a.Poll = detail
		}
	}
	if update := nested(p, "pollUpdateMessage"); update != nil {
		id, _, _ := messageKey(nested(update, "pollCreationMessageKey"))
		a.Poll = &PollMetadata{TargetID: id, EncryptedVote: true}
	}
	for _, variant := range []string{"buttonsResponseMessage", "listResponseMessage", "templateButtonReplyMessage"} {
		if response := nested(p, variant); response != nil {
			a.Interactive = &InteractiveMetadata{Type: variant, Title: firstString(response, "selectedDisplayText", "selectedButtonID", "selectedButtonId", "title"), ID: firstString(response, "selectedRowID", "selectedButtonID", "selectedID", "selectedRowId", "selectedButtonId", "selectedId")}
		}
	}
	for _, w := range wrapped(m) {
		decodeAdvancedPayload(w, depth+1, a)
	}
}
