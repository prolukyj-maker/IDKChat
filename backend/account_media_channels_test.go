package main

import "testing"

func TestChannelCode(t *testing.T) {
	for _, s := range []string{"https://whatsapp.com/channel/Abcdef1234?foo=bar", "https://www.whatsapp.com/channel/Abcdef1234", "Abcdef1234"} {
		if channelCode(s) != "Abcdef1234" {
			t.Errorf("valid channel code rejected: %s", s)
		}
	}
	for _, s := range []string{"https://example.com/channel/Abcdef1234", "abc", "Abcdef1234/123", "<script>"} {
		if channelCode(s) != "" {
			t.Errorf("invalid code accepted: %s", s)
		}
	}
}
func TestPrivacyAllowed(t *testing.T) {
	if !privacyAllowed("readreceipts", "none") || !privacyAllowed("online", "match_last_seen") || !privacyAllowed("profile", "contacts") {
		t.Fatal("valid privacy rejected")
	}
	if privacyAllowed("readreceipts", "contacts") || privacyAllowed("online", "none") || privacyAllowed("unknown", "all") {
		t.Fatal("invalid privacy accepted")
	}
}
