package main

import (
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"log"
	"time"
)

// Do not inspect quotedMessage: a reply to a status isn't the original post.
// The bool distinguishes a recognized envelope without usable content.
func groupStatusPayload(m *waE2E.Message, depth int) (*waE2E.Message, bool) {
	if m == nil || depth > 8 {
		return nil, false
	}
	for _, name := range []string{"groupStatusMessageV2", "groupStatusMessage"} {
		if w := nested(m.ProtoReflect(), name); w != nil {
			if child := nested(w, "message"); child != nil {
				if p, ok := child.Interface().(*waE2E.Message); ok {
					return p, true
				}
			}
			return nil, true
		}
	}
	for _, child := range wrapped(m) {
		if p, ok := groupStatusPayload(child, depth+1); ok {
			return p, true
		}
	}
	// Some producers mark the content directly. A quoted reply may also
	// have this flag, so require no quote or stanza reference.
	if ci := contextOf(m, 0); ci != nil && firstBool(ci, "isGroupStatus") && firstString(ci, "stanzaID", "stanzaId") == "" && nested(ci, "quotedMessage") == nil {
		return m, true
	}
	return nil, false
}
func groupStatusKey(chat, sender, id string) string                 { return chat + "|" + sender + "|" + id }
func knownStatusGroup(groups map[string]GroupEntry, id string) bool { _, ok := groups[id]; return ok }

// Only use the group identified by WhatsApp's actual message event. A
// status mention or an embedded quote isn't evidence of the original post.
func (a *App) ingestGroupStatus(v *events.Message) bool {
	if v == nil {
		return false
	}
	p, found := groupStatusPayload(v.RawMessage, 0)
	if !found || p == nil {
		if pp, ok := groupStatusPayload(v.Message, 0); ok {
			p, found = pp, true
		}
	}
	if !found {
		// Revocations can arrive outside the original status envelope. Only
		// consume them if they match a known group status and its author.
		if v.Info.Chat.Server == types.GroupServer && !v.Info.Sender.IsEmpty() {
			for _, source := range []*waE2E.Message{v.Message, v.RawMessage} {
				if adv := decodeAdvanced(source); adv != nil && adv.Deleted && adv.DeleteTarget != "" {
					key := groupStatusKey(v.Info.Chat.String(), v.Info.Sender.ToNonAD().String(), adv.DeleteTarget)
					a.mu.Lock()
					_, ok := a.statuses[key]
					if ok && a.linked {
						a.revokeStatusLocked(key)
					}
					a.mu.Unlock()
					if ok {
						return true
					}
				}
			}
		}
		return false
	}
	if v.Info.Chat.Server != types.GroupServer || v.Info.Chat.User == "" || v.Info.Sender.IsEmpty() || v.Info.ID == "" || p == nil {
		log.Print("estados de grupo: evento sin grupo, autor o contenido confirmado")
		return true
	}
	if v.IsViewOnce || v.IsViewOnceV2 || v.IsViewOnceV2Extension || statusViewOnce(v.Message, 0) || statusViewOnce(v.RawMessage, 0) || statusViewOnce(p, 0) {
		return true
	}
	d := decodeMessage(p, nil)
	switch d.Kind {
	case "text", "image", "video", "audio":
	default:
		log.Printf("estados de grupo: contenido no compatible (%s)", d.Kind)
		return true
	}
	m := Msg{GroupStatus: true, Chat: v.Info.Chat.String(), Sender: v.Info.Sender.ToNonAD().String(), ID: string(v.Info.ID), Time: v.Info.Timestamp.Unix(), Mine: v.Info.IsFromMe, Kind: d.Kind, Text: d.Text, Media: d.Media}
	if !statusAlive(m, time.Now()) {
		return true
	}
	m.raw = mediaRaw(p, m)
	a.mu.Lock()
	if !a.linked || (a.groupsKnown && !knownStatusGroup(a.groups, m.Chat)) {
		a.mu.Unlock()
		return true
	}
	if a.statuses == nil {
		a.statuses = map[string]Msg{}
	}
	a.pruneStatusesLocked(time.Now())
	key := groupStatusKey(m.Chat, m.Sender, m.ID)
	if a.statusRevoked[key] > time.Now().Unix() {
		a.mu.Unlock()
		return true
	}
	old, exists := a.statuses[key]
	if exists {
		m.StatusSeen = old.StatusSeen
		m.StatusReaction = old.StatusReaction
	}
	if exists && len(m.raw) == 0 && old.Kind == m.Kind {
		m.raw = old.raw
	}
	if !exists && len(a.statuses) >= 500 {
		var oldest string
		var ts int64
		for k, v := range a.statuses {
			if oldest == "" || v.Time < ts {
				oldest, ts = k, v.Time
			}
		}
		a.deleteStatusLocked(oldest)
	}
	a.statuses[key] = m
	a.saveStatusLocked(key, m)
	a.mu.Unlock()
	if v.Info.PushName != "" && !m.Mine {
		a.setName(m.Sender, v.Info.PushName)
	}
	if a.cli != nil {
		a.resolveNameLater(m.Chat)
	}
	if !exists {
		log.Printf("estados de grupo: actualización recibida (%s)", d.Kind)
	}
	return true
}
