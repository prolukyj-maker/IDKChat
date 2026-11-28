package main

import (
	"database/sql"
	"path/filepath"
	"testing"
	"time"

	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"google.golang.org/protobuf/proto"
)

func TestTemporaryMessageIngestAndPurge(t *testing.T) {
	db, err := sql.Open("sqlite", filepath.Join(t.TempDir(), "history.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	if _, err = db.Exec(historySchema + ";" + clientSchema + ";" + toolsSchema); err != nil {
		t.Fatal(err)
	}
	a := &App{history: db}
	now := time.Now().Truncate(time.Second)
	msg := &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{Text: proto.String("mensaje vigente"), ContextInfo: &waE2E.ContextInfo{Expiration: proto.Uint32(86400)}}}
	event := &events.Message{Info: types.MessageInfo{MessageSource: types.MessageSource{Chat: types.NewJID("123", types.GroupServer), Sender: types.NewJID("456", types.DefaultUserServer)}, ID: "temp", Timestamp: now.Add(-time.Hour)}, Message: msg, IsEphemeral: true}
	a.ingestMessage(event, true)
	m, ok := a.lookup(event.Info.Chat.String(), "temp")
	if !ok || m.Kind != "text" || m.Text != "mensaje vigente" || m.ExpiresAt != now.Add(23*time.Hour).Unix() {
		t.Fatalf("mensaje no decodificado: %+v", m)
	}
	a.msgs = nil
	if restored, ok := a.lookup(m.Chat, m.ID); !ok || restored.ExpiresAt != m.ExpiresAt {
		t.Fatal("no conservó plazo en SQLite")
	}
	a.pruneMessagesLocked(now.Add(24 * time.Hour))
	if _, ok = a.lookup(m.Chat, m.ID); ok {
		t.Fatal("mensaje caducado no eliminado")
	}
	event.Info.Timestamp = now.Add(-25 * time.Hour)
	event.Info.ID = "expired"
	a.ingestMessage(event, true)
	if _, ok = a.lookup(m.Chat, "expired"); ok {
		t.Fatal("historial caducado recuperado")
	}
	event.Info.Timestamp = now
	event.Info.ID = "once"
	event.IsViewOnce = true
	a.ingestMessage(event, false)
	if got, ok := a.lookup(m.Chat, "once"); !ok || got.Text == "mensaje vigente" || got.Kind != "temporary" || len(got.raw) > 0 {
		t.Fatal("se expuso mensaje de una sola vista")
	}
}
func TestExpiryMigration(t *testing.T) {
	db, err := sql.Open("sqlite", filepath.Join(t.TempDir(), "old.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	if _, err = db.Exec(`CREATE TABLE messages(chat TEXT,id TEXT,ts INTEGER,body BLOB,raw BLOB,actors BLOB,PRIMARY KEY(chat,id)); INSERT INTO messages(chat,id,ts,body) VALUES('a','b',1,'original')`); err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 2; i++ {
		if err = migrateExpiry(db); err != nil {
			t.Fatal(err)
		}
	}
	if err = purgeExpiredRows(db, time.Now().Unix()); err != nil {
		t.Fatal(err)
	}
	var body string
	var expiry int64
	if err = db.QueryRow(`SELECT body,expires FROM messages WHERE id='b'`).Scan(&body, &expiry); err != nil || body != "original" || expiry != 0 {
		t.Fatal("migración alteró historial previo")
	}
}
func TestTemporaryMediaRaw(t *testing.T) {
	node := &waE2E.Message{ImageMessage: &waE2E.ImageMessage{Mimetype: proto.String("image/jpeg"), FileLength: proto.Uint64(123)}}
	m := Msg{ExpiresAt: time.Now().Add(time.Hour).Unix(), Advanced: &AdvancedMetadata{Ephemeral: true}}
	if len(mediaRaw(node, m)) == 0 {
		t.Fatal("multimedia temporal vigente no disponible")
	}
	m.Advanced.ViewOnce = true
	if len(mediaRaw(node, m)) != 0 {
		t.Fatal("multimedia de una sola vista disponible")
	}
	m.Advanced.ViewOnce = false
	m.ExpiresAt = time.Now().Add(-time.Second).Unix()
	if len(mediaRaw(node, m)) != 0 {
		t.Fatal("multimedia caducada disponible")
	}
}
