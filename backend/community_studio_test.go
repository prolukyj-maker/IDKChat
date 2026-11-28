package main

import (
	"os"
	"testing"
)

func TestStudioWebP(t *testing.T) {
	for _, tc := range []struct {
		file     string
		animated bool
	}{{"testdata/studio-static.webp", false}, {"testdata/studio-animated.webp", true}} {
		b, e := os.ReadFile(tc.file)
		if e != nil {
			t.Fatal(e)
		}
		if !validStudioSticker(b, tc.animated) {
			t.Fatalf("rejected %s", tc.file)
		}
		if validStudioSticker(b, !tc.animated) {
			t.Fatal("accepted incorrect animation flag")
		}
		if validStudioSticker(b[:len(b)-1], tc.animated) {
			t.Fatal("accepted truncated WebP")
		}
	}
}
func TestCommunityJID(t *testing.T) {
	if _, e := groupJID("120363000000000000@g.us"); e != nil {
		t.Fatal(e)
	}
	for _, bad := range []string{"", "status@broadcast", "573001234567@s.whatsapp.net", "123@newsletter"} {
		if _, e := groupJID(bad); e == nil {
			t.Fatalf("accepted %s", bad)
		}
	}
}
