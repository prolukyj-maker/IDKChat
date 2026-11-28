package main

import (
	"encoding/json"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"google.golang.org/protobuf/proto"
	"strings"
	"testing"
)

func TestNativePingRich(t *testing.T) {
	input := []byte(`{"response_id":"ping","sections":[{"view_model":{"__typename":"GenAISingleLayoutViewModel","primitive":{"__typename":"GenAIMarkdownTextUXPrimitive","text":"## 🏓 IDKBOT · PONG"}}}]}`)
	got := decodeRichData(input)
	if got.Kind != "native" || !strings.Contains(got.Summary, "PONG") || !json.Valid(got.Native) {
		t.Fatalf("native ping lost: %#v", got)
	}
}
func TestHTMLRich(t *testing.T) {
	got := decodeRichData([]byte(`{"sections":[{"view_model":{"primitive":{"html":"<html><body>Juego</body></html>"}}}]}`))
	if got.Kind != "html" || !strings.Contains(got.HTML, "Juego") {
		t.Fatalf("HTML lost: %#v", got)
	}
}
func TestHTMLNestedInRichScreen(t *testing.T) {
	input := []byte(`{"response_id":"game","sections":[{"view_model":{"primitive":{"__typename":"GenAIMarkdownTextUXPrimitive","text":"Super Mario"}}}],"embedded_screens":[{"content":[{"__typename":"FOAIDNixelButtonSheets","tabs":[{"sections":[{"view_model":{"__typename":"GenAISingleLayoutViewModel","primitive":{"__typename":"GenAIaeacdsnwHtmlPrimitive","payload":"<main>GAME</main>"}}}]}]}]}]}`)
	got := decodeRichData(input)
	if got.Kind != "html" || !strings.Contains(got.HTML, "GAME") {
		t.Fatalf("nested embedded HTML not decoded: %#v", got)
	}
}
func TestTextAndImage(t *testing.T) {
	msg := &waE2E.Message{Conversation: proto.String("Hola")}
	if got := decodeMessage(msg, nil); got.Kind != "text" || got.Text != "Hola" {
		t.Fatal(got)
	}
	img := &waE2E.Message{ImageMessage: &waE2E.ImageMessage{Caption: proto.String("Una foto")}}
	if got := decodeMessage(img, nil); got.Kind != "image" || got.Text != "Una foto" {
		t.Fatal(got)
	}
}
func TestOversizedRich(t *testing.T) {
	if got := decodeRichData([]byte(strings.Repeat("x", 2*1024*1024+1))); got.Kind != "" {
		t.Fatal("oversized payload accepted")
	}
}
