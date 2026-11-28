package main

import (
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"net/http"
	"strings"
	"time"

	"go.mau.fi/whatsmeow"
	"go.mau.fi/whatsmeow/types"
)

func groupJID(s string) (types.JID, error) {
	j, e := types.ParseJID(s)
	if e != nil || j.Server != types.GroupServer || j.User == "" {
		return types.EmptyJID, errors.New("Grupo inválido")
	}
	return j, nil
}
func (a *App) isGroupAdmin(g *types.GroupInfo) bool {
	if g == nil || a.cli.Store.ID == nil {
		return false
	}
	own := a.cli.Store.ID.ToNonAD()
	lid := a.cli.Store.LID.ToNonAD()
	for _, p := range g.Participants {
		for _, j := range []types.JID{p.JID, p.PhoneNumber, p.LID} {
			if !j.IsEmpty() && (j.ToNonAD() == own || (!lid.IsEmpty() && j.ToNonAD() == lid)) {
				if p.IsAdmin || p.IsSuperAdmin {
					return true
				}
			}
		}
	}
	return false
}
func (a *App) registerCommunityStudio(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("/community/action", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		if !a.canSend() {
			http.Error(w, "WhatsApp no conectado", 409)
			return
		}
		var p struct {
			Action, Community, Child, Name, Text, Target string
			Value                                        bool
		}
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 16384)).Decode(&p) != nil {
			http.Error(w, "Solicitud inválida", 400)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 45*time.Second)
		defer cancel()
		fail := func(e error) { http.Error(w, e.Error(), 400) }
		refresh := func() { go a.refreshDirectory() }
		name := strings.TrimSpace(p.Name)
		if p.Action == "create" {
			if len([]rune(name)) < 1 || len([]rune(name)) > 25 {
				http.Error(w, "Nombre de 1 a 25 caracteres", 400)
				return
			}
			g, e := a.cli.CreateGroup(ctx, whatsmeow.ReqCreateGroup{Name: name, GroupParent: types.GroupParent{IsParent: true}})
			if e != nil {
				fail(e)
				return
			}
			if g == nil {
				http.Error(w, "Sin confirmación de creación", 502)
				return
			}
			a.setName(g.JID.String(), g.Name)
			refresh()
			respond(w, groupEntry(g))
			return
		}
		j, e := groupJID(p.Community)
		if e != nil {
			fail(e)
			return
		}
		g, e := a.cli.GetGroupInfo(ctx, j)
		if e != nil {
			fail(e)
			return
		}
		if g == nil || !g.IsParent {
			http.Error(w, "No es una comunidad disponible", 404)
			return
		}
		admin := a.isGroupAdmin(g)
		if p.Action == "info" {
			children, e := a.cli.GetSubGroups(ctx, j)
			if e != nil {
				fail(e)
				return
			}
			out := []GroupEntry{}
			for _, c := range children {
				if c != nil && c.JID.Server == types.GroupServer {
					out = append(out, GroupEntry{ID: c.JID.String(), Name: c.Name, Parent: j.String(), Announcements: c.IsDefaultSubGroup})
				}
			}
			respond(w, map[string]any{"community": groupEntry(g), "description": g.Topic, "admin": admin, "children": out, "participants": len(g.Participants)})
			return
		}
		if !admin {
			http.Error(w, "Se requieren permisos de administrador de la comunidad", 403)
			return
		}
		switch p.Action {
		case "name":
			if len([]rune(name)) < 1 || len([]rune(name)) > 25 {
				fail(errors.New("Nombre de 1 a 25 caracteres"))
				return
			}
			e = a.cli.SetGroupName(ctx, j, name)
		case "description":
			if len([]rune(p.Text)) > 2048 {
				fail(errors.New("Descripción demasiado larga"))
				return
			}
			e = a.cli.SetGroupDescription(ctx, j, p.Text)
		case "members":
			members := []map[string]any{}
			for _, m := range g.Participants {
				if !m.JID.IsEmpty() {
					members = append(members, map[string]any{"id": m.JID.String(), "admin": m.IsAdmin || m.IsSuperAdmin, "owner": m.IsSuperAdmin})
				}
			}
			respond(w, members)
			return
		case "requests":
			requests, err := a.cli.GetGroupRequestParticipants(ctx, j)
			if err != nil {
				fail(err)
				return
			}
			out := []map[string]string{}
			for _, m := range requests {
				if !m.JID.IsEmpty() {
					out = append(out, map[string]string{"id": m.JID.String()})
				}
			}
			respond(w, out)
			return
		case "approve", "reject", "promote", "demote", "remove":
			target, err := types.ParseJID(p.Target)
			if err != nil || target.User == "" || (target.Server != types.DefaultUserServer && target.Server != types.HiddenUserServer) {
				fail(errors.New("Participante inválido"))
				return
			}
			if p.Action == "approve" || p.Action == "reject" {
				requests, err := a.cli.GetGroupRequestParticipants(ctx, j)
				if err != nil {
					fail(err)
					return
				}
				found := false
				for _, m := range requests {
					if m.JID == target {
						found = true
						break
					}
				}
				if !found {
					fail(errors.New("Solicitud ya no disponible"))
					return
				}
				result, err := a.cli.UpdateGroupRequestParticipants(ctx, j, []types.JID{target}, whatsmeow.ParticipantRequestChange(p.Action))
				if err != nil {
					fail(err)
					return
				}
				if len(result) == 0 || result[0].Error != 0 {
					fail(errors.New("WhatsApp no confirmó la operación"))
					return
				}
			} else {
				found := false
				for _, m := range g.Participants {
					if m.JID == target && !m.IsSuperAdmin {
						found = true
						break
					}
				}
				if !found || target.ToNonAD() == a.cli.Store.ID.ToNonAD() || target.ToNonAD() == a.cli.Store.LID.ToNonAD() {
					fail(errors.New("Participante no modificable"))
					return
				}
				result, err := a.cli.UpdateGroupParticipants(ctx, j, []types.JID{target}, whatsmeow.ParticipantChange(p.Action))
				if err != nil {
					fail(err)
					return
				}
				if len(result) == 0 || result[0].Error != 0 {
					fail(errors.New("WhatsApp no confirmó la operación"))
					return
				}
			}
		case "locked":
			e = a.cli.SetGroupLocked(ctx, j, p.Value)
		case "invite":
			var link string
			link, e = a.cli.GetGroupInviteLink(ctx, j, p.Value)
			if e == nil {
				respond(w, map[string]string{"link": link})
				return
			}
		case "create_child":
			if len([]rune(name)) < 1 || len([]rune(name)) > 25 {
				fail(errors.New("Nombre de 1 a 25 caracteres"))
				return
			}
			child, err := a.cli.CreateGroup(ctx, whatsmeow.ReqCreateGroup{Name: name, GroupLinkedParent: types.GroupLinkedParent{LinkedParentJID: j}})
			if err != nil {
				fail(err)
				return
			}
			if child == nil {
				http.Error(w, "Sin confirmación de creación", 502)
				return
			}
			a.setName(child.JID.String(), child.Name)
			refresh()
			respond(w, groupEntry(child))
			return
		case "link", "unlink":
			c, err := groupJID(p.Child)
			if err != nil || c == j {
				fail(errors.New("Subgrupo inválido"))
				return
			}
			ci, err := a.cli.GetGroupInfo(ctx, c)
			if err != nil {
				fail(err)
				return
			}
			if ci == nil || ci.IsParent || ci.IsDefaultSubGroup {
				fail(errors.New("No se puede vincular o quitar un grupo de avisos u otra comunidad"))
				return
			}
			if p.Action == "link" {
				if !ci.LinkedParentJID.IsEmpty() || !a.isGroupAdmin(ci) {
					fail(errors.New("Debes administrar un grupo que no esté vinculado a otra comunidad"))
					return
				}
				e = a.cli.LinkGroup(ctx, j, c)
			} else {
				if ci.LinkedParentJID != j {
					fail(errors.New("El grupo no pertenece a esta comunidad"))
					return
				}
				e = a.cli.UnlinkGroup(ctx, j, c)
			}
		default:
			fail(errors.New("Acción desconocida"))
			return
		}
		if e != nil {
			fail(e)
			return
		}
		refresh()
		respond(w, map[string]bool{"ok": true})
	})
	mux.HandleFunc("/sticker/studio", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "Método inválido", 405)
			return
		}
		if !a.canSend() {
			http.Error(w, "WhatsApp no conectado", 409)
			return
		}
		var p struct {
			Data     []byte
			Animated bool
		}
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 1500000)).Decode(&p) != nil || !validStudioSticker(p.Data, p.Animated) {
			http.Error(w, "WebP de estudio inválido", 400)
			return
		}
		a.mu.Lock()
		defer a.mu.Unlock()
		if a.history == nil || !a.linked {
			http.Error(w, "Colección no disponible", 409)
			return
		}
		id, e := storeSticker(a.history, p.Data, p.Animated, 512, 512)
		if e != nil {
			http.Error(w, e.Error(), 400)
			return
		}
		respond(w, map[string]string{"id": id})
	})
}

// Validate generated WebP structure, canvas, and animation flag before storing it.
func validStudioSticker(b []byte, animated bool) bool {
	limit := 100 * 1024
	if animated {
		limit = 1000000
	}
	if !validWebP(b) || len(b) > limit || uint64(binary.LittleEndian.Uint32(b[4:8]))+8 != uint64(len(b)) {
		return false
	}
	frames, images, extended, animHeaders := 0, 0, 0, 0
	flag := false
	for off := 12; off < len(b); {
		if len(b)-off < 8 {
			return false
		}
		n := uint64(binary.LittleEndian.Uint32(b[off+4 : off+8]))
		if n > uint64(len(b)-off-8) {
			return false
		}
		end := off + 8 + int(n)
		next := end + int(n&1)
		if next > len(b) {
			return false
		}
		v := b[off+8 : end]
		switch string(b[off : off+4]) {
		case "VP8X":
			if off != 12 || len(v) != 10 || v[4] != 255 || v[5] != 1 || v[6] != 0 || v[7] != 255 || v[8] != 1 || v[9] != 0 {
				return false
			}
			extended++
			flag = v[0]&2 != 0
		case "ANIM":
			if len(v) != 6 {
				return false
			}
			animHeaders++
		case "ANMF":
			if len(v) < 24 {
				return false
			}
			frames++
		case "VP8 ", "VP8L":
			images++
		}
		off = next
	}
	if extended != 1 || flag != animated {
		return false
	}
	if animated {
		return frames >= 1 && animHeaders == 1 && images == 0
	}
	return frames == 0 && animHeaders == 0 && images == 1
}
