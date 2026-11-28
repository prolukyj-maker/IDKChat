package main

import (
	"fmt"
	"testing"

	"go.mau.fi/whatsmeow/store"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
)

func TestSessionResetOnRevocation(t *testing.T) {
	id := types.NewJID("123", types.DefaultUserServer)
	var resets []types.JID
	a := &App{deviceID: id, linked: true, connected: true, restartUnlinked: func(old types.JID) error {
		resets = append(resets, old)
		return nil
	}}
	a.event(&events.Disconnected{})
	if len(resets) != 0 || !a.linked || a.revoked {
		t.Fatal("disconnect discarded the linked session")
	}
	a.event(&events.LoggedOut{})
	if len(resets) != 1 || resets[0] != id || !a.revoked || a.linked || a.connected || a.pairing {
		t.Fatal("logout did not retire the revoked session")
	}
	a.fail(fmt.Errorf("connect: %w", store.ErrDeviceDeleted))
	if len(resets) != 2 || resets[1] != id {
		t.Fatal("deleted device did not trigger recovery")
	}
}
