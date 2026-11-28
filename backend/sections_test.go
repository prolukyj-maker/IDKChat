package main

import (
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"google.golang.org/protobuf/proto"
	"testing"
	"time"
)

func TestStatusLifetime(t *testing.T) {
	now := time.Now()
	if !statusAlive(Msg{Time: now.Add(-time.Hour).Unix()}, now) {
		t.Fatal("estado vigente descartado")
	}
	if statusAlive(Msg{Time: now.Add(-24 * time.Hour).Unix()}, now) {
		t.Fatal("estado caducado visible")
	}
	if statusAlive(Msg{Time: now.Add(time.Hour).Unix()}, now) {
		t.Fatal("fecha futura inválida")
	}
	a := App{linked: true, statuses: map[string]Msg{"old": {Time: now.Add(-25 * time.Hour).Unix()}, "new": {Time: now.Unix()}}}
	a.pruneStatusesLocked(now)
	if len(a.statuses) != 1 {
		t.Fatal("no se depuraron estados")
	}
}
func TestGroupEntry(t *testing.T) {
	parent := types.NewJID("100", types.GroupServer)
	g := &types.GroupInfo{JID: types.NewJID("200", types.GroupServer)}
	g.Name = "Avisos"
	g.LinkedParentJID = parent
	g.IsDefaultSubGroup = true
	entry := groupEntry(g)
	if entry.Parent != parent.String() || !entry.Announcements || entry.Community {
		t.Fatalf("grupo incorrecto: %+v", entry)
	}
}
func TestSectionsDoNotAllowNormalSending(t *testing.T) {
	if chatAllowed(types.StatusBroadcastJID) || chatAllowed(types.NewJID("123", types.NewsletterServer)) {
		t.Fatal("secciones de lectura no deben usar envío normal")
	}
}
func TestSectionLookupExpiresAndRequiresAuthor(t *testing.T) {
	now := time.Now()
	chat := types.StatusBroadcastJID.String()
	a := App{linked: true, statuses: map[string]Msg{"author|x": {ID: "x", Time: now.Unix()}, "author|old": {ID: "old", Time: now.Add(-25 * time.Hour).Unix()}}}
	if _, ok := a.sectionLookup(chat, "x", "other"); ok {
		t.Fatal("autor incorrecto")
	}
	if _, ok := a.sectionLookup(chat, "x", "author"); !ok {
		t.Fatal("estado disponible no encontrado")
	}
	if _, ok := a.sectionLookup(chat, "old", "author"); ok {
		t.Fatal("estado caducado")
	}
}

func TestStatusReceptionNormalAndViewOnce(t *testing.T) {
	a := &App{linked: true}
	sender := types.NewJID("123", types.DefaultUserServer)
	text := &waE2E.Message{Conversation: proto.String("estado de prueba")}
	event := &events.Message{Info: types.MessageInfo{MessageSource: types.MessageSource{Chat: types.StatusBroadcastJID, Sender: sender}, ID: "status-1", Timestamp: time.Now()}, Message: text, IsEphemeral: true}
	a.ingestStatus(event)
	if got, ok := a.sectionLookup(types.StatusBroadcastJID.String(), "status-1", sender.String()); !ok || got.Text != "estado de prueba" {
		t.Fatal("estado normal no recibido")
	}
	a.ingestStatus(event)
	if len(a.statuses) != 1 {
		t.Fatal("estado duplicado")
	}
	event.Info.ID = "status-2"
	event.IsViewOnce = true
	a.ingestStatus(event)
	if len(a.statuses) != 1 {
		t.Fatal("se aceptó una sola vista")
	}
	event.IsViewOnce = false
	event.RawMessage = &waE2E.Message{ViewOnceMessage: &waE2E.FutureProofMessage{Message: text}}
	a.ingestStatus(event)
	if len(a.statuses) != 1 {
		t.Fatal("se aceptó envoltura de una sola vista")
	}
	event.RawMessage = nil
	event.Info.Timestamp = time.Now().Add(-25 * time.Hour)
	a.ingestStatus(event)
	if len(a.statuses) != 1 {
		t.Fatal("se aceptó estado caducado")
	}
}
