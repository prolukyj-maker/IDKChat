package main

import (
	"database/sql"
	"encoding/json"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"google.golang.org/protobuf/proto"
	"path/filepath"
	"testing"
)

func TestHistoryPersistsAndRedacts(t *testing.T) {
	path := filepath.Join(t.TempDir(), "history.db")
	db, err := sql.Open("sqlite", path)
	if err != nil {
		t.Fatal(err)
	}
	if _, err = db.Exec(historySchema); err != nil {
		t.Fatal(err)
	}
	a := &App{history: db}
	m := Msg{ID: "one", Chat: "123@g.us", Text: "hola", Kind: "text", Time: 1, historical: true}
	a.push(m)
	m.Text = "duplicado antiguo"
	a.push(m)
	a.push(Msg{ID: "edit", Chat: m.Chat, Kind: "text", Text: "editado", Time: 2, historical: true, Advanced: &AdvancedMetadata{Edited: true, EditTarget: "one"}})
	a.push(Msg{ID: "once", Chat: m.Chat, Kind: "image", Text: "privado", Time: 3, Advanced: &AdvancedMetadata{ViewOnce: true}})
	if err = db.Close(); err != nil {
		t.Fatal(err)
	}
	db, err = sql.Open("sqlite", path)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	var body []byte
	if err = db.QueryRow(`SELECT body FROM messages WHERE id='one'`).Scan(&body); err != nil {
		t.Fatal(err)
	}
	var got Msg
	if err = json.Unmarshal(body, &got); err != nil || got.Text != "editado" {
		t.Fatalf("no guardó edición: %v %s", err, body)
	}
	var count int
	if err = db.QueryRow(`SELECT COUNT(*) FROM messages WHERE id='once'`).Scan(&count); err != nil || count != 0 {
		t.Fatal("guardó temporal")
	}
}
func TestMediaRawNoContextOrTemporary(t *testing.T) {
	node := &waE2E.Message{ImageMessage: &waE2E.ImageMessage{Mimetype: proto.String("image/png"), FileLength: proto.Uint64(123), ContextInfo: &waE2E.ContextInfo{StanzaID: proto.String("cita")}}}
	raw := mediaRaw(node, Msg{Kind: "image"})
	var got waE2E.Message
	if len(raw) == 0 || proto.Unmarshal(raw, &got) != nil || got.GetImageMessage().GetContextInfo() != nil {
		t.Fatal("media no aislado")
	}
	if len(mediaRaw(node, Msg{Advanced: &AdvancedMetadata{ViewOnce: true}})) != 0 {
		t.Fatal("guardó archivo de una sola vista")
	}
}
