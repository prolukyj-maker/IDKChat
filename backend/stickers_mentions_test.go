package main

import (
	"database/sql"
	"fmt"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"google.golang.org/protobuf/proto"
	"path/filepath"
	"testing"
)

func TestSavedStickerDedup(t *testing.T) {
	db, e := sql.Open("sqlite", filepath.Join(t.TempDir(), "test.db"))
	if e != nil {
		t.Fatal(e)
	}
	defer db.Close()
	if _, e = db.Exec(stickerSchema); e != nil {
		t.Fatal(e)
	}
	data := []byte("RIFF\x0c\x00\x00\x00WEBPVP8 \x00\x00\x00\x00")
	id, e := storeSticker(db, data, false, 512, 512)
	if e != nil {
		t.Fatal(e)
	}
	id2, e := storeSticker(db, data, false, 512, 512)
	if e != nil || id != id2 {
		t.Fatal("duplicado", e)
	}
	var n int
	if e = db.QueryRow("SELECT COUNT(*) FROM saved_stickers").Scan(&n); e != nil || n != 1 {
		t.Fatal(n, e)
	}
	if _, e = storeSticker(db, []byte("html"), false, 0, 0); e == nil {
		t.Fatal("aceptó no WebP")
	}
}
func TestMentionValidationAndReply(t *testing.T) {
	members := []mentionMember{{"123@lid", "Ana", "@123"}, {"456@s.whatsapp.net", "Luis", "@456"}}
	ids, e := checkedMentions("hola @123 y @4567", []string{"123@lid", "456@s.whatsapp.net", "123@lid"}, members)
	if e != nil || len(ids) != 1 || ids[0] != "123@lid" {
		t.Fatal(ids, e)
	}
	if _, e = checkedMentions("@999", []string{"999@lid"}, members); e == nil {
		t.Fatal("aceptó ajeno")
	}
	m := &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{Text: proto.String("hola @123"), ContextInfo: &waE2E.ContextInfo{StanzaID: proto.String("quoted")}}}
	applyMentions(m, "hola @123", ids)
	if m.GetExtendedTextMessage().GetContextInfo().GetStanzaID() != "quoted" || len(m.GetExtendedTextMessage().GetContextInfo().GetMentionedJID()) != 1 {
		t.Fatal("perdió cita o mención")
	}
	m = &waE2E.Message{Conversation: proto.String("@123")}
	applyMentions(m, "@123", ids)
	if m.GetConversation() != "" || m.GetExtendedTextMessage().GetText() != "@123" {
		t.Fatal("no convirtió texto")
	}
}

func TestAllGroupMentions(t *testing.T) {
	participants := []types.GroupParticipant{}
	for _, raw := range []string{"123@lid", "123@lid", "456@s.whatsapp.net", "789@g.us"} {
		j, err := types.ParseJID(raw)
		if err != nil {
			t.Fatal(err)
		}
		participants = append(participants, types.GroupParticipant{JID: j})
	}
	ids := allGroupMentions(participants)
	if len(ids) != 2 || ids[0] != "123@lid" || ids[1] != "456@s.whatsapp.net" {
		t.Fatal(ids)
	}
	for i := 0; i < 1000; i++ {
		participants = append(participants, types.GroupParticipant{JID: types.NewJID(fmt.Sprint(i+10000), types.DefaultUserServer)})
	}
	if len(allGroupMentions(participants)) != 1002 {
		t.Fatal("no debe aplicar límite de 50 a una mención general")
	}
}

func TestStickerRecommendations(t *testing.T) {
	db, err := sql.Open("sqlite", filepath.Join(t.TempDir(), "history.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	if _, err = db.Exec(stickerSchema); err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 12; i++ {
		if _, err = db.Exec("INSERT INTO saved_stickers VALUES(?,x'00',0,1,1,1)", fmt.Sprint(i)); err != nil {
			t.Fatal(err)
		}
	}
	for _, emoji := range []string{"😂", "😂", "❤️"} {
		if _, err = db.Exec(recordStickerPick, emoji, "7"); err != nil {
			t.Fatal(err)
		}
	}
	var picks int
	if err = db.QueryRow("SELECT picks FROM sticker_picks WHERE sticker='7' AND emoji='😂'").Scan(&picks); err != nil || picks != 2 {
		t.Fatal(picks, err)
	}
	rows, err := db.Query(suggestedStickers, "😂", "😂")
	if err != nil {
		t.Fatal(err)
	}
	defer rows.Close()
	seen := map[string]bool{}
	for rows.Next() {
		var s savedSticker
		if err = rows.Scan(&s.ID, &s.Animated, &s.Width, &s.Height, &s.Size); err != nil {
			t.Fatal(err)
		}
		if len(seen) == 0 && s.ID != "7" || seen[s.ID] {
			t.Fatalf("unexpected suggestion %s", s.ID)
		}
		seen[s.ID] = true
	}
	if rows.Err() != nil || len(seen) != 8 {
		t.Fatal(len(seen), rows.Err())
	}
	if _, err = db.Exec("DELETE FROM saved_stickers WHERE id='7'"); err != nil {
		t.Fatal(err)
	}
	if err = db.QueryRow("SELECT COUNT(*) FROM sticker_picks").Scan(&picks); err != nil || picks != 0 {
		t.Fatal(picks, err)
	}
}
