package main

import "testing"

func TestBuildReply(t *testing.T) {
	a := &App{msgs: []Msg{{ID: "abc", Chat: "123@g.us", Sender: "456@s.whatsapp.net", Text: "Hola", Kind: "text"}}}
	msg, err := a.buildReply("123@g.us", "abc", "Respuesta")
	if err != nil {
		t.Fatal(err)
	}
	ext := msg.GetExtendedTextMessage()
	c := ext.GetContextInfo()
	if ext.GetText() != "Respuesta" || c.GetStanzaID() != "abc" || c.GetParticipant() != "456@s.whatsapp.net" || c.GetQuotedMessage().GetConversation() != "Hola" {
		t.Fatal("cita incorrecta")
	}
	if _, err = a.buildReply("999@g.us", "abc", "Respuesta"); err == nil {
		t.Fatal("permitió citar otro chat")
	}
	if _, err = a.buildReply("123@g.us", "unknown", "Respuesta"); err == nil {
		t.Fatal("permitió citar mensaje inexistente")
	}
	a.msgs[0].Kind = "deleted"
	if _, err = a.buildReply("123@g.us", "abc", "Respuesta"); err == nil {
		t.Fatal("permitió citar eliminado")
	}
	a.msgs[0].Kind = "text"
	a.msgs[0].Advanced = &AdvancedMetadata{ViewOnce: true}
	msg, err = a.buildReply("123@g.us", "abc", "Respuesta")
	if err != nil || msg.GetExtendedTextMessage().GetContextInfo().GetQuotedMessage().GetConversation() != "Mensaje temporal" {
		t.Fatal("cita temporal no protegida")
	}
	plain, err := a.buildReply("123@g.us", "", "normal")
	if err != nil || plain.GetConversation() != "normal" {
		t.Fatal("envío normal alterado")
	}
}
