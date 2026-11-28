package main

import (
	"testing"

	"go.mau.fi/whatsmeow/proto/waE2E"
	"google.golang.org/protobuf/proto"
)

func TestAdvancedCitationAndForward(t *testing.T) {
	message := &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{
		Text: proto.String("Respuesta"), ContextInfo: &waE2E.ContextInfo{
			StanzaID: proto.String("msg-1"), Participant: proto.String("123@s.whatsapp.net"),
			IsForwarded: proto.Bool(true), MentionedJID: []string{"456@s.whatsapp.net"},
			QuotedMessage: &waE2E.Message{Conversation: proto.String("Hola")},
		},
	}}
	a := decodeAdvanced(message)
	if a == nil || a.Reply == nil || a.Reply.ID != "msg-1" || a.Reply.Preview != "Hola" || !a.Forwarded || len(a.Mentions) != 1 {
		t.Fatalf("metadata lost: %#v", a)
	}
}
func TestReactionUpdateAndRemoval(t *testing.T) {
	a := &App{msgs: []Msg{{ID: "x", Chat: "g@g.us", Text: "hola"}}}
	a.applyAdvanced(Msg{Chat: "g@g.us", Sender: "me", Advanced: &AdvancedMetadata{Reaction: &ReactionMetadata{TargetID: "x", Emoji: "👍"}}})
	if a.msgs[0].Reactions["👍"] != 1 {
		t.Fatalf("reaction not applied: %#v", a.msgs[0])
	}
	a.applyAdvanced(Msg{Chat: "g@g.us", Sender: "me", Advanced: &AdvancedMetadata{Reaction: &ReactionMetadata{TargetID: "x", Emoji: ""}}})
	if a.msgs[0].Reactions["👍"] != 0 {
		t.Fatalf("reaction not removed: %#v", a.msgs[0])
	}
}
func TestDeleteAndEdit(t *testing.T) {
	a := &App{msgs: []Msg{{ID: "x", Chat: "g@g.us", Text: "original"}}}
	a.applyAdvanced(Msg{Chat: "g@g.us", Text: "nuevo", Kind: "text", Advanced: &AdvancedMetadata{Edited: true, EditTarget: "x"}})
	if a.msgs[0].Text != "nuevo" || !a.msgs[0].Advanced.Edited {
		t.Fatal(a.msgs[0])
	}
	a.applyAdvanced(Msg{Chat: "g@g.us", Advanced: &AdvancedMetadata{Deleted: true, DeleteTarget: "x"}})
	if a.msgs[0].Kind != "deleted" || a.msgs[0].Text != "Este mensaje fue eliminado" {
		t.Fatal(a.msgs[0])
	}
}
