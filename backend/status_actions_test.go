package main

import (
	"go.mau.fi/whatsmeow/types"
	"testing"
	"time"
)

func TestStatusReplyReference(t *testing.T) {
	m := Msg{Chat: types.StatusBroadcastJID.String(), Sender: "123@s.whatsapp.net", ID: "test", Time: time.Now().Unix(), Kind: "text", Text: "hola"}
	dest, out, err := statusReply(m, "hola de vuelta")
	if err != nil || dest.String() != m.Sender {
		t.Fatalf("destino inválido: %v", err)
	}
	ci := out.GetExtendedTextMessage().GetContextInfo()
	if ci.GetStanzaID() != m.ID || ci.GetParticipant() != m.Sender || ci.GetRemoteJID() != m.Chat {
		t.Fatal("referencia incorrecta")
	}
	m.Mine = true
	if _, _, err = statusReply(m, "hola"); err == nil {
		t.Fatal("estado propio permitido")
	}
	m.Mine = false
	m.Time = time.Now().Add(-25 * time.Hour).Unix()
	if _, _, err = statusReply(m, "hola"); err == nil {
		t.Fatal("estado caducado permitido")
	}
}

func TestGroupStatusReplyReference(t *testing.T) {
	m := Msg{GroupStatus: true, Chat: "123@g.us", Sender: "456@lid", ID: "s1", Time: time.Now().Unix(), Kind: "text", Text: "hola"}
	dest, out, err := statusReply(m, "respuesta")
	if err != nil || dest.String() != m.Chat {
		t.Fatalf("destino grupal incorrecto: %v", err)
	}
	ci := out.GetExtendedTextMessage().GetContextInfo()
	if ci.GetStanzaID() != m.ID || ci.GetParticipant() != m.Sender || ci.GetRemoteJID() != m.Chat || !ci.GetIsGroupStatus() || ci.GetQuotedMessage().GetGroupStatusMessageV2().GetMessage().GetConversation() != m.Text {
		t.Fatal("cita grupal incorrecta")
	}
	if _, found := groupStatusPayload(out, 0); found {
		t.Fatal("respuesta confundida con publicación")
	}
	m.GroupStatus = false
	if _, _, err := statusReply(m, "hola"); err == nil {
		t.Fatal("destino inválido aceptado")
	}
	m.GroupStatus = true
	m.Time = time.Now().Add(-25 * time.Hour).Unix()
	if _, _, err := statusReply(m, "hola"); err == nil {
		t.Fatal("estado vencido aceptado")
	}
}
