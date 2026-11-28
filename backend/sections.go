package main

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"sort"
	"strings"
	"time"

	"go.mau.fi/whatsmeow"
	"go.mau.fi/whatsmeow/appstate"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
)

type GroupEntry struct {
	ID            string `json:"id"`
	Name          string `json:"name"`
	Parent        string `json:"parent,omitempty"`
	Community     bool   `json:"community"`
	Announcements bool   `json:"announcements"`
}
type ChannelEntry struct {
	ID          string `json:"id"`
	Name        string `json:"name"`
	Description string `json:"description"`
	Role        string `json:"role,omitempty"`
	Muted       bool   `json:"muted"`
	Subscribers int    `json:"subscribers"`
	Invite      string `json:"invite,omitempty"`
}
type SectionState struct {
	StatusMutes   map[string]bool `json:"statusMutes"`
	Archived      map[string]bool `json:"archived"`
	Groups        []GroupEntry    `json:"groups"`
	Channels      []ChannelEntry  `json:"channels"`
	Statuses      []Msg           `json:"statuses"`
	GroupsKnown   bool            `json:"groupsKnown"`
	ChannelsKnown bool            `json:"channelsKnown"`
}

func groupEntry(g *types.GroupInfo) GroupEntry {
	out := GroupEntry{ID: g.JID.String(), Name: g.Name, Community: g.IsParent, Announcements: g.IsDefaultSubGroup}
	if !g.LinkedParentJID.IsEmpty() {
		out.Parent = g.LinkedParentJID.String()
	}
	return out
}
func (a *App) setArchived(j types.JID, value bool) {
	if !chatAllowed(j) {
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if !a.linked {
		return
	}
	if a.archived == nil {
		a.archived = map[string]bool{}
	}
	a.archived[j.String()] = value
	if a.history != nil {
		_, _ = a.history.Exec(`INSERT INTO archived(jid,value) VALUES(?,?) ON CONFLICT(jid) DO UPDATE SET value=excluded.value`, j.String(), value)
	}
}
func (a *App) updateGroups(groups []*types.GroupInfo) {
	out := map[string]GroupEntry{}
	for _, g := range groups {
		if g != nil && chatAllowed(g.JID) {
			out[g.JID.String()] = groupEntry(g)
			a.saveTimer(g.JID.String(), int64(g.DisappearingTimer), time.Now().Unix())
		}
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.linked {
		a.groups = out
		a.groupsKnown = true
		a.pruneStatusesLocked(time.Now())
	}
}
func (a *App) refreshChannels(ctx context.Context) error {
	list, err := a.cli.GetSubscribedNewsletters(ctx)
	if err != nil {
		return err
	}
	out := map[string]ChannelEntry{}
	for _, c := range list {
		if c != nil && c.ID.Server == types.NewsletterServer {
			out[c.ID.String()] = channelMetadata(c)
		}
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if !a.linked {
		return fmt.Errorf("sesión desconectada")
	}
	a.channels = out
	a.channelsKnown = true
	for id := range a.channelPosts {
		if _, ok := out[id]; !ok {
			delete(a.channelPosts, id)
		}
	}
	return nil
}
func statusAlive(m Msg, now time.Time) bool {
	return m.Time > 0 && m.Time <= now.Add(5*time.Minute).Unix() && m.Time > now.Add(-24*time.Hour).Unix()
}
func (a *App) pruneStatusesLocked(now time.Time) {
	a.pruneMissingStatusesLocked(now)
	for k, m := range a.statuses {
		if !statusAlive(m, now) || (m.GroupStatus && a.groupsKnown && !knownStatusGroup(a.groups, m.Chat)) {
			a.deleteStatusLocked(k)
		}
	}
	for k, expires := range a.statusRevoked {
		if expires <= now.Unix() {
			delete(a.statusRevoked, k)
		}
	}
	if a.history != nil {
		_, _ = a.history.Exec(`DELETE FROM status_cache WHERE expires<=?`, now.Unix())
	}
}
func publicMsg(m Msg) Msg {
	m.HasRich = false
	m.Rich = ""
	m.RichNative = nil
	m.StatusViewers = nil
	return m
}

// Statuses are ordinary contact updates, not view-once attachments. They
// have their own lifetime and are kept outside permanent chat history.
func statusViewOnce(m *waE2E.Message, depth int) bool {
	if m == nil {
		return false
	}
	if depth > 8 {
		return true
	}
	if m.GetViewOnceMessage() != nil || m.GetViewOnceMessageV2() != nil || m.GetViewOnceMessageV2Extension() != nil {
		return true
	}
	if im := m.GetImageMessage(); im != nil && firstBool(im.ProtoReflect(), "viewOnce") {
		return true
	}
	if vm := m.GetVideoMessage(); vm != nil && firstBool(vm.ProtoReflect(), "viewOnce") {
		return true
	}
	for _, child := range wrapped(m) {
		if statusViewOnce(child, depth+1) {
			return true
		}
	}
	return false
}

func (a *App) ingestStatus(v *events.Message) {
	if v == nil || v.Info.Chat != types.StatusBroadcastJID {
		return
	}
	if v.Info.Sender.IsEmpty() || v.Info.ID == "" {
		log.Print("estados: actualización sin autor o identificador; omitida")
		return
	}
	if v.IsViewOnce || v.IsViewOnceV2 || v.IsViewOnceV2Extension || statusViewOnce(v.Message, 0) || statusViewOnce(v.RawMessage, 0) {
		a.forgetMissingStatus(v.Info)
		log.Print("estados: actualización de una sola vista omitida")
		return
	}
	msg := v.Message
	if msg == nil {
		msg = v.RawMessage
	}
	if msg == nil {
		a.rememberMissingStatus(v.Info)
		log.Print("estados: evento sin contenido")
		return
	}
	a.forgetMissingStatus(v.Info)
	sender := v.Info.Sender.ToNonAD().String()
	// Use either envelope for revocations. Keep the author scope intact.
	for _, source := range []*waE2E.Message{msg, v.RawMessage} {
		if adv := decodeAdvanced(source); adv != nil && adv.Deleted && adv.DeleteTarget != "" {
			a.mu.Lock()
			if a.linked {
				a.revokeStatusLocked(sender + "|" + adv.DeleteTarget)
			}
			a.mu.Unlock()
			log.Print("estados: actualización retirada")
			return
		}
	}
	d := decodeMessage(msg, v.RawMessage)
	if d.Kind != "text" && d.Kind != "image" && d.Kind != "video" && d.Kind != "audio" {
		log.Printf("estados: tipo de actualización no compatible (%s)", d.Kind)
		return
	}
	m := Msg{ID: string(v.Info.ID), Chat: types.StatusBroadcastJID.String(), Sender: sender, Text: d.Text, Kind: d.Kind, Media: d.Media, Time: v.Info.Timestamp.Unix(), Mine: v.Info.IsFromMe}
	if !statusAlive(m, time.Now()) {
		log.Print("estados: actualización caducada o fecha inválida")
		return
	}
	m.raw = mediaRaw(msg, m)
	if len(m.raw) == 0 {
		m.raw = mediaRaw(v.RawMessage, m)
	}
	a.mu.Lock()
	if !a.linked {
		a.mu.Unlock()
		return
	}
	if a.statuses == nil {
		a.statuses = map[string]Msg{}
	}
	a.pruneStatusesLocked(time.Now())
	key := sender + "|" + m.ID
	if a.statusRevoked[key] > time.Now().Unix() {
		a.mu.Unlock()
		return
	}
	if m.Mine { // Deduplicate own status echoes across PN/LID representations.
		for k, candidate := range a.statuses {
			if k != key && candidate.Mine && !candidate.GroupStatus && candidate.ID == m.ID {
				m.StatusViewers = candidate.StatusViewers
				a.deleteStatusLocked(k)
			}
		}
	}
	old, exists := a.statuses[key]
	if exists {
		m.StatusSeen = old.StatusSeen
		m.StatusReaction = old.StatusReaction
		m.StatusViewers = old.StatusViewers
	}
	if exists && len(m.raw) == 0 && old.Kind == m.Kind {
		m.raw = old.raw
	}
	if !exists && len(a.statuses) >= 500 {
		var oldest string
		var ts int64
		for k, v := range a.statuses {
			if oldest == "" || v.Time < ts {
				oldest = k
				ts = v.Time
			}
		}
		a.deleteStatusLocked(oldest)
	}
	a.statuses[key] = m
	a.saveStatusLocked(key, m)
	a.mu.Unlock()
	if v.Info.PushName != "" && !m.Mine {
		a.setName(sender, v.Info.PushName)
	}
	if !exists {
		log.Printf("estados: actualización recibida (%s)", d.Kind)
	}
}
func (a *App) sections(ctx context.Context) SectionState {
	a.mu.Lock()
	a.pruneStatusesLocked(time.Now())
	s := SectionState{StatusMutes: map[string]bool{}, Archived: map[string]bool{}, Groups: []GroupEntry{}, Channels: []ChannelEntry{}, Statuses: []Msg{}, GroupsKnown: a.groupsKnown, ChannelsKnown: a.channelsKnown}
	ids := map[string]bool{}
	for id, v := range a.archived {
		s.Archived[id] = v
		ids[id] = true
	}
	for _, m := range a.msgs {
		ids[m.Chat] = true
	}

	for _, g := range a.groups {
		s.Groups = append(s.Groups, g)
		ids[g.ID] = true
	}
	for _, c := range a.channels {
		s.Channels = append(s.Channels, c)
	}
	if a.history != nil {
		if rows, err := a.history.Query(`SELECT sender FROM status_mutes`); err == nil {
			for rows.Next() {
				var sender string
				if rows.Scan(&sender) == nil {
					s.StatusMutes[sender] = true
				}
			}
			rows.Close()
		}
	}
	for _, m := range a.statuses {
		s.Statuses = append(s.Statuses, publicMsg(m))
	}
	linked := a.linked
	a.mu.Unlock()
	if linked && a.cli != nil && a.cli.Store.ChatSettings != nil {
		for id := range ids {
			j, e := types.ParseJID(id)
			if e != nil || !chatAllowed(j) {
				continue
			}
			if ctx.Err() != nil {
				break
			}
			if v, e := a.cli.Store.ChatSettings.GetChatSettings(ctx, j); e == nil && v.Found {
				s.Archived[id] = v.Archived
			}
		}
	}
	sort.Slice(s.Groups, func(i, j int) bool { return s.Groups[i].Name < s.Groups[j].Name })
	sort.Slice(s.Channels, func(i, j int) bool { return s.Channels[i].Name < s.Channels[j].Name })
	sort.Slice(s.Statuses, func(i, j int) bool { return s.Statuses[i].Time > s.Statuses[j].Time })
	return s
}
func (a *App) sectionLookup(chat, id, sender string) (Msg, bool) {
	a.mu.Lock()
	defer a.mu.Unlock()
	if !a.linked {
		return Msg{}, false
	}
	if chat == types.StatusBroadcastJID.String() {
		a.pruneStatusesLocked(time.Now())
		m, ok := a.statuses[sender+"|"+id]
		return m, ok
	}
	if j, err := types.ParseJID(chat); err == nil && j.Server == types.GroupServer {
		a.pruneStatusesLocked(time.Now())
		m, ok := a.statuses[groupStatusKey(chat, sender, id)]
		return m, ok && m.GroupStatus
	}
	if _, ok := a.channels[chat]; ok {
		for _, m := range a.channelPosts[chat] {
			if m.ID == id {
				return m, true
			}
		}
	}
	return Msg{}, false
}
func (a *App) registerSections(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/sections", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "GET" {
			http.Error(w, "Método inválido", 405)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 5*time.Second)
		defer cancel()
		respond(w, a.sections(ctx))
	})
	post := func(path string, fn func(http.ResponseWriter, *http.Request)) {
		mux.HandleFunc(path, func(w http.ResponseWriter, r *http.Request) {
			if r.Method != "POST" {
				http.Error(w, "Método inválido", 405)
				return
			}
			if !a.canSend() {
				http.Error(w, "WhatsApp no conectado", 409)
				return
			}
			r.Body = http.MaxBytesReader(w, r.Body, 8192)
			fn(w, r)
		})
	}
	post("/sections/refresh", func(w http.ResponseWriter, r *http.Request) {
		ctx, cancel := context.WithTimeout(r.Context(), 25*time.Second)
		defer cancel()
		g, ge := a.cli.GetJoinedGroups(ctx)
		if ge == nil {
			a.updateGroups(g)
			for _, x := range g {
				if x != nil {
					a.setName(x.JID.String(), x.Name)
				}
			}
		}
		ce := a.refreshChannels(ctx)
		respond(w, map[string]bool{"groups": ge == nil, "channels": ce == nil})
	})
	post("/archive", func(w http.ResponseWriter, r *http.Request) {
		var p struct {
			Chat     string
			Archived *bool
		}
		if json.NewDecoder(r.Body).Decode(&p) != nil || p.Archived == nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		j, e := types.ParseJID(p.Chat)
		if e != nil || !chatAllowed(j) {
			http.Error(w, "Chat inválido", 400)
			return
		}
		a.mu.RLock()
		_, known := a.names[p.Chat]
		for _, m := range a.msgs {
			if m.Chat == p.Chat {
				known = true
				break
			}
		}
		if !known && a.history != nil {
			var exists int
			if a.history.QueryRow(`SELECT EXISTS(SELECT 1 FROM messages WHERE chat=? AND (expires=0 OR expires>?))`, p.Chat, time.Now().Unix()).Scan(&exists) == nil {
				known = exists != 0
			}
		}
		a.mu.RUnlock()
		if !known {
			http.Error(w, "Chat desconocido", 404)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 20*time.Second)
		defer cancel()
		if e = a.cli.SendAppState(ctx, appstate.BuildArchive(j, *p.Archived, time.Time{}, nil)); e != nil {
			http.Error(w, "No se pudo sincronizar el archivado", 502)
			return
		}
		a.setArchived(j, *p.Archived)
		respond(w, map[string]bool{"ok": true})
	})
	post("/channels/messages", func(w http.ResponseWriter, r *http.Request) {
		var p struct{ Chat string }
		if json.NewDecoder(r.Body).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		a.mu.RLock()
		_, ok := a.channels[p.Chat]
		a.mu.RUnlock()
		j, e := types.ParseJID(p.Chat)
		if !ok || e != nil || j.Server != types.NewsletterServer {
			http.Error(w, "Canal no seguido", 404)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 25*time.Second)
		defer cancel()
		posts, e := a.cli.GetNewsletterMessages(ctx, j, &whatsmeow.GetNewsletterMessagesParams{Count: 50})
		if e != nil {
			http.Error(w, "No se pudieron cargar las publicaciones", 502)
			return
		}
		out := []Msg{}
		for _, p := range posts {
			if p == nil || p.Message == nil {
				continue
			}
			d := decodeMessage(p.Message, nil)
			adv := decodeAdvanced(p.Message)
			if adv != nil && (adv.ViewOnce || adv.Ephemeral) {
				continue
			}
			id := string(p.MessageID)
			if strings.TrimSpace(id) == "" {
				id = fmt.Sprint(p.MessageServerID)
			}
			m := Msg{ID: id, Chat: j.String(), Sender: j.String(), Text: d.Text, Kind: d.Kind, Time: p.Timestamp.Unix(), Media: d.Media, Reactions: p.ReactionCounts, ChannelServerID: int64(p.MessageServerID), ChannelViews: p.ViewsCount}
			m.raw = mediaRaw(p.Message, m)
			out = append(out, m)
		}
		sort.Slice(out, func(i, j int) bool { return out[i].Time < out[j].Time })
		a.mu.Lock()
		if _, ok := a.channels[j.String()]; !a.linked || !ok {
			a.mu.Unlock()
			http.Error(w, "Canal no disponible", 409)
			return
		}
		if a.channelPosts == nil {
			a.channelPosts = map[string][]Msg{}
		}
		if len(a.channelPosts) >= 20 {
			for k := range a.channelPosts {
				delete(a.channelPosts, k)
				break
			}
		}
		a.channelPosts[j.String()] = append([]Msg(nil), out...)
		a.mu.Unlock()
		for i := range out {
			out[i] = publicMsg(out[i])
		}
		respond(w, out)
	})
}
