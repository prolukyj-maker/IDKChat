package main

import (
	"database/sql"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"testing"
	"time"
)

func TestStatusCacheRestoreAndExpiry(t *testing.T) {
	db, err := sql.Open("sqlite", ":memory:")
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if _, err = db.Exec(statusSchema); err != nil {
		t.Fatal(err)
	}
	now := time.Now()
	chat := types.StatusBroadcastJID.String()
	sender := "123@s.whatsapp.net"
	m := Msg{Chat: chat, Sender: sender, ID: "s1", Kind: "text", Text: "prueba", Time: now.Add(-time.Hour).Unix(), StatusSeen: true, StatusReaction: "❤️"}
	a := App{linked: true, history: db, statuses: map[string]Msg{sender + "|s1": m}}
	a.saveStatusLocked(sender+"|s1", m)
	group := m
	group.Chat = "456@g.us"
	group.ID = "g1"
	group.GroupStatus = true
	gkey := groupStatusKey(group.Chat, group.Sender, group.ID)
	a.saveStatusLocked(gkey, group)
	b := App{linked: true, history: db}
	b.restoreStatusesLocked()
	if got, ok := b.statuses[sender+"|s1"]; !ok || !got.StatusSeen || got.StatusReaction != "❤️" {
		t.Fatal("no restauró interacción")
	}
	if _, ok := b.statuses[gkey]; !ok {
		t.Fatal("no restauró estado grupal")
	}
	b.revokeStatusLocked(sender + "|s1")
	b.saveStatusLocked(sender+"|s1", m)
	c := App{linked: true, history: db}
	c.restoreStatusesLocked()
	if _, ok := c.statuses[sender+"|s1"]; ok {
		t.Fatal("restauró estado retirado")
	}
	c.pruneStatusesLocked(now.Add(25 * time.Hour))
	if len(c.statuses) != 0 {
		t.Fatal("estado vencido visible")
	}
	var n int
	if err = db.QueryRow(`SELECT COUNT(*) FROM status_cache`).Scan(&n); err != nil || n != 0 {
		t.Fatalf("caché caducada: %d %v", n, err)
	}
}

func TestStatusReadFromOwnDevice(t *testing.T) {
	now := time.Now()
	chat := types.StatusBroadcastJID
	sender := types.NewJID("123", types.DefaultUserServer)
	key := sender.String() + "|s1"
	a := App{linked: true, statuses: map[string]Msg{key: {Chat: chat.String(), Sender: sender.String(), ID: "s1", Time: now.Unix()}}}
	ev := &events.Receipt{MessageSource: types.MessageSource{Chat: chat}, Type: types.ReceiptTypeRead, MessageIDs: []types.MessageID{"s1"}, MessageSender: sender}
	a.syncStatusReceipt(ev)
	if a.statuses[key].StatusSeen {
		t.Fatal("recibo ajeno marcó visto")
	}
	ev.Type = types.ReceiptTypeReadSelf
	a.syncStatusReceipt(ev)
	if !a.statuses[key].StatusSeen {
		t.Fatal("no sincronizó visto propio")
	}
}

func TestHistoryStatusChat(t *testing.T) {
	for _, tc := range []struct {
		remote string
		ok     bool
		group  bool
	}{
		{"", true, false}, {"status@broadcast", true, false},
		{"123@g.us", true, true}, {"123@s.whatsapp.net", false, false},
	} {
		j, ok := historyStatusChat(tc.remote)
		if ok != tc.ok || (ok && (j.Server == types.GroupServer) != tc.group) {
			t.Fatalf("ruta de historial inválida para %q", tc.remote)
		}
	}
}
