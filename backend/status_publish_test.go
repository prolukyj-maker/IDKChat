package main

import (
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	"testing"
	"time"
)

func TestStatusViewerReceiptsScoped(t *testing.T) {
	now := time.Now()
	owner := types.NewJID("100", types.DefaultUserServer)
	actor := types.NewJID("200", types.DefaultUserServer)
	key := owner.String() + "|own"
	a := &App{linked: true, statuses: map[string]Msg{key: {ID: "own", Sender: owner.String(), Chat: types.StatusBroadcastJID.String(), Time: now.Unix(), Mine: true}, "other": {ID: "other", Time: now.Unix(), Mine: false}}}
	e := &events.Receipt{MessageSource: types.MessageSource{Chat: types.StatusBroadcastJID, Sender: actor}, MessageIDs: []types.MessageID{"own", "other"}, Timestamp: now, Type: types.ReceiptTypeRead}
	a.statusViewerReceipt(e)
	a.statusViewerReceipt(e)
	if len(a.statuses[key].StatusViewers) != 1 || a.statuses[key].StatusViewers[actor.String()] != now.Unix() || len(a.statuses["other"].StatusViewers) != 0 {
		t.Fatal("confirmaciones sin ámbito o duplicadas")
	}
}
