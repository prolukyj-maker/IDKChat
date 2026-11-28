package main

import (
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"google.golang.org/protobuf/proto"
	"testing"
	"time"
)

func TestGroupStatusReception(t *testing.T) {
	a := &App{linked: true}
	group := types.NewJID("123", types.GroupServer)
	sender := types.NewJID("456", types.DefaultUserServer)
	text := &waE2E.Message{Conversation: proto.String("estado grupal")}
	m := &waE2E.Message{GroupStatusMessageV2: &waE2E.FutureProofMessage{Message: text}}
	ev := &events.Message{Info: types.MessageInfo{MessageSource: types.MessageSource{Chat: group, Sender: sender}, ID: "s1", Timestamp: time.Now()}, Message: text, RawMessage: m}
	a.ingestMessage(ev, false)
	got, ok := a.sectionLookup(group.String(), "s1", sender.String())
	if !ok || !got.GroupStatus || got.Text != "estado grupal" || len(a.msgs) != 0 {
		t.Fatal("estado no separado del historial")
	}
	if _, ok := a.sectionLookup(group.String(), "s1", "other"); ok {
		t.Fatal("autor incorrecto")
	}
	got.StatusSeen = true
	got.StatusReaction = "❤️"
	a.statuses[groupStatusKey(group.String(), sender.String(), "s1")] = got
	a.ingestMessage(ev, false)
	updated, _ := a.sectionLookup(group.String(), "s1", sender.String())
	if !updated.StatusSeen || updated.StatusReaction != "❤️" {
		t.Fatal("duplicado perdió interacción")
	}
	if len(a.statuses) != 1 {
		t.Fatal("duplicado")
	}
	ev.Info.ID = "s2"
	ev.IsViewOnce = true
	a.ingestMessage(ev, false)
	if len(a.statuses) != 1 {
		t.Fatal("una sola vista aceptada")
	}
	ev.IsViewOnce = false
	ev.Info.Timestamp = time.Now().Add(-25 * time.Hour)
	a.ingestMessage(ev, false)
	if len(a.statuses) != 1 {
		t.Fatal("estado caducado aceptado")
	}
}
func TestGroupStatusMarkerDoesNotAcceptReply(t *testing.T) {
	m := &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{Text: proto.String("respuesta"), ContextInfo: &waE2E.ContextInfo{IsGroupStatus: proto.Bool(true), StanzaID: proto.String("otro"), QuotedMessage: &waE2E.Message{GroupStatusMessageV2: &waE2E.FutureProofMessage{Message: &waE2E.Message{Conversation: proto.String("estado")}}}}}}
	if _, ok := groupStatusPayload(m, 0); ok {
		t.Fatal("confundió una cita con el estado original")
	}
	m.ExtendedTextMessage.ContextInfo.StanzaID = nil
	m.ExtendedTextMessage.ContextInfo.QuotedMessage = nil
	if _, ok := groupStatusPayload(m, 0); !ok {
		t.Fatal("no reconoció marcador directo")
	}
}
