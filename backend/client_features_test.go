package main

import (
	"database/sql"
	"go.mau.fi/whatsmeow/types"
	"testing"
)

func TestClientOptions(t *testing.T) {
	db, e := sql.Open("sqlite", ":memory:")
	if e != nil {
		t.Fatal(e)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if _, e = db.Exec(clientSchema); e != nil {
		t.Fatal(e)
	}
	a := &App{history: db}
	j := types.NewJID("123456789", types.DefaultUserServer)
	a.chatOptionLocked(j.String(), "pinned", 1)
	a.newUnreadLocked(Msg{Chat: j.String(), ID: "1"})
	a.newUnreadLocked(Msg{Chat: j.String(), ID: "1"})
	a.newUnreadLocked(Msg{Chat: j.String(), ID: "2", historical: true})
	o := a.clientState("")["chats"].(map[string]chatOption)[j.String()]
	if !o.Pinned || o.Unread != 1 {
		t.Fatalf("unexpected: %+v", o)
	}
	a.markChatLocal(j, true)
	o = a.clientState("")["chats"].(map[string]chatOption)[j.String()]
	if !o.Pinned || o.Unread != 0 {
		t.Fatalf("unexpected: %+v", o)
	}
}
func TestReceiptRank(t *testing.T) {
	for s, want := range map[string]int{"": 1, "read": 2, "played": 3, "retry": 0, "read-self": 0} {
		if got := receiptRank(types.ReceiptType(s)); got != want {
			t.Fatalf("%s: %d", s, got)
		}
	}
}
