package main

import (
	"go.mau.fi/whatsmeow/types"
	"testing"
	"time"
)

func TestStatusRecoveryReferences(t *testing.T) {
	now := time.Now()
	sender := types.NewJID("123", types.DefaultUserServer)
	info := types.MessageInfo{MessageSource: types.MessageSource{Chat: types.StatusBroadcastJID, Sender: sender}, ID: "known", Timestamp: now.Add(-time.Hour)}
	a := App{linked: true}
	a.rememberMissingStatus(info)
	a.rememberMissingStatus(info)
	if len(a.statusMissing) != 1 {
		t.Fatal("referencia duplicada o ausente")
	}
	if anchor, ok := a.statusHistoryAnchorLocked(now); !ok || anchor.ID != info.ID {
		t.Fatal("no encontró referencia real")
	}
	if len(a.takeMissingStatusesLocked(now, 5)) != 1 || len(a.takeMissingStatusesLocked(now, 5)) != 0 {
		t.Fatal("límite de reintentos inválido")
	}
	if len(a.takeMissingStatusesLocked(now.Add(3*time.Minute), 5)) != 1 || len(a.takeMissingStatusesLocked(now.Add(6*time.Minute), 5)) != 0 {
		t.Fatal("máximo de reintentos inválido")
	}
	a.forgetMissingStatus(info)
	if len(a.statusMissing) != 0 {
		t.Fatal("referencia recibida no retirada")
	}
	info.Timestamp = now.Add(-25 * time.Hour)
	a.rememberMissingStatus(info)
	if len(a.statusMissing) != 0 {
		t.Fatal("referencia vencida aceptada")
	}
	info.Timestamp = now
	info.Chat = sender
	a.rememberMissingStatus(info)
	if len(a.statusMissing) != 0 {
		t.Fatal("chat privado aceptado como estado")
	}
}
func TestStatusRecoveryRevoked(t *testing.T) {
	now := time.Now()
	sender := types.NewJID("123", types.DefaultUserServer)
	info := types.MessageInfo{MessageSource: types.MessageSource{Chat: types.StatusBroadcastJID, Sender: sender}, ID: "known", Timestamp: now}
	a := App{linked: true}
	a.rememberMissingStatus(info)
	key, _ := statusRecoveryKey(info, now)
	a.revokeStatusLocked(key)
	a.rememberMissingStatus(info)
	if len(a.statusMissing) != 0 {
		t.Fatal("estado retirado recuperable")
	}
}
