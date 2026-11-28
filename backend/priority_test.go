package main

import (
	"database/sql"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"google.golang.org/protobuf/proto"
	"testing"
)

func TestPriorityExpiration(t *testing.T) {
	m := &waE2E.Message{Conversation: proto.String("hola")}
	addExpiration(m, 86400)
	if m.GetExtendedTextMessage().GetText() != "hola" || messageExpiry(m, 100) != 86500 {
		t.Fatal("timer not applied")
	}
}
func TestPriorityLink(t *testing.T) {
	m := &waE2E.Message{Conversation: proto.String("https://example.org/x")}
	addLink(m, m.GetConversation())
	l := messageLink(m, "https://example.org/x")
	if l == nil || l.URL != "https://example.org/x" {
		t.Fatal("missing link")
	}
	if linkURL("https://name:pass@example.org") == "https://name:pass@example.org" {
		t.Fatal("credentials accepted")
	}
}
func TestPriorityDeletion(t *testing.T) {
	db, e := sql.Open("sqlite", ":memory:")
	if e != nil {
		t.Fatal(e)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if _, e = db.Exec(historySchema + ";" + toolsSchema + ";" + clientSchema + ";" + prioritySchema); e != nil {
		t.Fatal(e)
	}
	a := &App{history: db}
	m := Msg{Chat: "123@s.whatsapp.net", ID: "a", Time: 100}
	a.saveMsgLocked(m)
	if e = a.removeLocal(m.Chat, m.ID, 0, false); e != nil {
		t.Fatal(e)
	}
	if !a.suppressedLocked(m) {
		t.Fatal("deleted message can return")
	}
	if _, _, ok := a.readStoredLocked(m.Chat, m.ID); ok {
		t.Fatal("row not deleted")
	}
	if e = a.removeLocal(m.Chat, "", 200, false); e != nil {
		t.Fatal(e)
	}
	if !a.suppressedLocked(Msg{Chat: m.Chat, ID: "b", Time: 199}) || a.suppressedLocked(Msg{Chat: m.Chat, ID: "c", Time: 201}) {
		t.Fatal("incorrect cutoff")
	}
}
