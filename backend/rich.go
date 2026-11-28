package main

import (
	"encoding/json"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"strings"
)

// unwrapMessage follows the actual WhatsApp message envelopes without
// collapsing native Rich into plain text or losing the original message.
func wrapped(m *waE2E.Message) []*waE2E.Message {
	if m == nil {
		return nil
	}
	var out []*waE2E.Message
	for _, f := range []*waE2E.FutureProofMessage{
		m.GetBotForwardedMessage(), m.GetBotInvokeMessage(), m.GetEphemeralMessage(),
		m.GetViewOnceMessage(), m.GetViewOnceMessageV2(), m.GetViewOnceMessageV2Extension(),
		m.GetDocumentWithCaptionMessage(), m.GetEditedMessage(), m.GetGroupMentionedMessage(),
		m.GetAssociatedChildMessage(),
	} {
		if f != nil && f.GetMessage() != nil {
			out = append(out, f.GetMessage())
		}
	}
	if d := m.GetDeviceSentMessage(); d != nil && d.GetMessage() != nil {
		out = append(out, d.GetMessage())
	}
	return out
}

// RichPayload is a neutral representation of the native and HTML variants.
// Raw JSON is intentionally retained for the future dedicated Rich renderer.
type RichPayload struct {
	HTML    string
	Native  json.RawMessage
	Kind    string
	Summary string
}

func richPayload(m *waE2E.Message) RichPayload {
	var result RichPayload
	var walk func(*waE2E.Message, int)
	walk = func(msg *waE2E.Message, depth int) {
		if msg == nil || depth > 8 || result.Kind != "" {
			return
		}
		if rich := msg.GetRichResponseMessage(); rich != nil {
			for _, data := range [][]byte{
				rich.GetUnifiedResponse().GetData(),
				rich.GetOriginalRecipientMetadata().GetData(),
			} {
				if len(data) == 0 || len(data) > 2*1024*1024 {
					continue
				}
				candidate := decodeRichData(data)
				if candidate.Kind != "" {
					result = candidate
					return
				}
			}
			result.Kind = "unknown"
			result.Summary = "✦ Mensaje Rich (estructura pendiente de interpretar)"
			return
		}
		for _, child := range wrapped(msg) {
			walk(child, depth+1)
		}
	}
	walk(m, 0)
	return result
}

func decodeRichData(data []byte) RichPayload {
	if len(data) == 0 || len(data) > 2*1024*1024 {
		return RichPayload{}
	}
	raw := strings.TrimSpace(string(data))
	if looksHTML(raw) && len(raw) <= 1024*1024 {
		return RichPayload{HTML: raw, Kind: "html", Summary: "✦ HTML interactivo"}
	}
	var tree any
	if json.Unmarshal(data, &tree) != nil {
		return RichPayload{}
	}
	// JSON strings often contain text that merely mentions HTML or carries a
	// nested payload. Only accept an explicitly HTML primitive as executable.
	if html := walkJSONHTML(tree, 0); html != "" && len(html) <= 1024*1024 {
		return RichPayload{HTML: html, Kind: "html", Summary: "✦ HTML interactivo"}
	}
	// JSON native UI primitives (Markdown, tables, grids, sections) must not
	// be discarded just because they don't contain HTML.
	if _, ok := tree.(map[string]any); ok {
		summary := nativeSummary(tree)
		return RichPayload{Native: append(json.RawMessage(nil), data...), Kind: "native", Summary: summary}
	}
	return RichPayload{}
}
func walkJSONHTML(value any, depth int) string {
	if depth > 24 {
		return ""
	}
	switch x := value.(type) {
	case string:
		if looksHTML(x) {
			return x
		}
	case []any:
		for _, v := range x {
			if text := walkJSONHTML(v, depth+1); text != "" {
				return text
			}
		}
	case map[string]any:
		typ := strings.ToLower(stringField(x, "__typename"))
		if strings.Contains(typ, "htmlprimitive") {
			for _, key := range []string{"html", "html_content", "htmlContent", "markup", "content", "payload"} {
				if s, ok := x[key].(string); ok && looksHTML(s) {
					return s
				}
			}
		}
		// Explicit HTML-bearing keys first; keep stable behavior across map iteration.
		for _, key := range []string{"html", "html_content", "htmlContent", "markup", "content", "body", "data"} {
			if value, ok := x[key]; ok {
				if text := walkJSONHTML(value, depth+1); text != "" {
					return text
				}
			}
		}
		for _, v := range x {
			if text := walkJSONHTML(v, depth+1); text != "" {
				return text
			}
		}
	}
	return ""
}
func looksHTML(s string) bool {
	s = strings.ToLower(strings.TrimSpace(s))
	if len(s) < 12 || len(s) > 1024*1024 || !strings.Contains(s, "<") || !strings.Contains(s, ">") {
		return false
	}
	for _, prefix := range []string{"<!doctype html", "<html", "<head", "<body", "<div", "<main", "<section", "<article", "<style", "<script", "<svg", "<canvas", "<table", "<form", "<iframe", "<button", "<meta", "<link", "<title"} {
		if strings.HasPrefix(s, prefix) {
			return true
		}
	}
	return strings.Contains(s, "</")
}

func nativeSummary(tree any) string {
	var parts []string
	var scan func(any, int)
	scan = func(value any, depth int) {
		if depth > 18 || len(parts) >= 18 {
			return
		}
		switch x := value.(type) {
		case map[string]any:
			if typ, _ := x["__typename"].(string); strings.Contains(typ, "Markdown") || strings.Contains(typ, "TextUX") {
				if text, _ := x["text"].(string); text != "" {
					parts = append(parts, text)
					return
				}
			}
			if strings.Contains(stringField(x, "__typename"), "Table") {
				if rows, ok := x["rows"].([]any); ok {
					for _, row := range rows {
						if r, ok := row.(map[string]any); ok {
							if cells, ok := r["cells"].([]any); ok {
								var line []string
								for _, cell := range cells {
									if str, ok := cell.(string); ok {
										line = append(line, str)
									}
								}
								if len(line) > 0 {
									parts = append(parts, strings.Join(line, " | "))
								}
							}
						}
						if len(parts) >= 18 {
							break
						}
					}
					return
				}
			}
			for _, key := range []string{"sections", "footer_sections", "view_model", "primitive", "primitives", "children"} {
				if child, found := x[key]; found {
					scan(child, depth+1)
				}
			}
		case []any:
			for _, child := range x {
				scan(child, depth+1)
			}
		}
	}
	scan(tree, 0)
	if len(parts) == 0 {
		return "✦ Mensaje Rich nativo"
	}
	text := strings.TrimSpace(strings.Join(parts, "\n"))
	if len(text) > 2000 {
		text = string([]rune(text)[:min(700, len([]rune(text)))]) + "…"
	}
	return text
}
func stringField(m map[string]any, key string) string { v, _ := m[key].(string); return v }
