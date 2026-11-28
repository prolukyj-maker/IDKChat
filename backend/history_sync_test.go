package main

import (
	"database/sql"
	"go.mau.fi/whatsmeow/proto/waHistorySync"
	"go.mau.fi/whatsmeow/proto/waWeb"
	"go.mau.fi/whatsmeow/types/events"
	"path/filepath"
	"testing"
)

func TestHistoryBeyondMemory(t *testing.T) {
	db, err := sql.Open("sqlite", filepath.Join(t.TempDir(), "history.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	if _, err = db.Exec(historySchema); err != nil {
		t.Fatal(err)
	}
	a := &App{history: db}
	old := Msg{Chat: "111@g.us", ID: "old", Sender: "123@s.whatsapp.net", Kind: "text", Text: "original", Time: 1, historical: true}
	a.push(old)
	a.push(Msg{Chat: "222@g.us", ID: "other", Kind: "text", Text: "otro chat", Time: 2})
	a.msgs = nil // Simulate eviction from the bounded memory cache.
	if m, ok := a.lookup(old.Chat, old.ID); !ok || m.Text != "original" {
		t.Fatal("lost stored message")
	}
	if _, ok := a.lookup("222@g.us", old.ID); ok {
		t.Fatal("cross-chat lookup")
	}
	chats, err := a.historyViewLocked("", 300)
	if err != nil || len(chats) != 2 {
		t.Fatalf("chat list: %v %v", chats, err)
	}
	a.push(Msg{Chat: old.Chat, ID: "edit", Kind: "text", Text: "editado", Time: 3, Advanced: &AdvancedMetadata{Edited: true, EditTarget: old.ID}})
	a.push(old) // Historical duplicates must not replace a stored edit.
	got, err := a.historyViewLocked(old.Chat, 300)
	if err != nil || len(got) != 1 || got[0].Text != "editado" {
		t.Fatalf("old edit: %v %v", got, err)
	}
	if anchor, ok := a.oldestHistoryLocked(old.Chat); !ok || anchor.ID != old.ID {
		t.Fatal("missing history anchor")
	}
	a.push(Msg{Chat: old.Chat, ID: "delete", Kind: "protocol", Time: 4, Advanced: &AdvancedMetadata{Deleted: true, DeleteTarget: old.ID}})
	a.push(old)
	if m, ok := a.lookup(old.Chat, old.ID); !ok || m.Kind != "deleted" {
		t.Fatal("revoked message restored")
	}
}

func TestPartialHistoryOnlyIndexesChats(t *testing.T) {
	db, err := sql.Open("sqlite", filepath.Join(t.TempDir(), "history.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if _, err = db.Exec(historySchema); err != nil {
		t.Fatal(err)
	}
	a := &App{history: db, linked: true}
	chat := "123@g.us"
	data := &waHistorySync.HistorySync{Conversations: []*waHistorySync.Conversation{{ID: &chat, Messages: []*waHistorySync.HistorySyncMsg{{Message: &waWeb.WebMessageInfo{MessageTimestamp: new(uint64(50))}}}}}}
	a.importHistory(&events.HistorySync{Data: data})
	data.Conversations[0].LastMsgTimestamp = new(uint64(20))
	a.importHistory(&events.HistorySync{Data: data})
	list, err := a.historyViewLocked("", 300)
	if err != nil || len(list) != 1 || list[0].Chat != chat || list[0].Time != 50 {
		t.Fatal(list, err)
	}
	items, err := a.historyViewLocked(chat, 300)
	if err != nil || len(items) != 0 {
		t.Fatal(items, err)
	}
	a.push(Msg{Chat: chat, ID: "new", Kind: "text", Text: "Hola", Time: 51})
	list, err = a.historyViewLocked("", 300)
	if err != nil || len(list) != 1 || list[0].ID != "new" {
		t.Fatal(list, err)
	}
}
