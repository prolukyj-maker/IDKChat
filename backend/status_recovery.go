package main

import (
	"sort"
	"time"

	"go.mau.fi/whatsmeow/types"
)

// References originate exclusively in events received by this linked account.
// No guessed message IDs, contacts, or attempts to fetch expired content.
type statusRecoveryRef struct {
	Info        types.MessageInfo
	Attempts    int
	LastAttempt time.Time
}

func statusRecoveryKey(info types.MessageInfo, now time.Time) (string, bool) {
	sender := info.Sender.ToNonAD()
	if info.Chat != types.StatusBroadcastJID || info.ID == "" || sender.User == "" || (sender.Server != types.DefaultUserServer && sender.Server != types.HiddenUserServer) || !statusAlive(Msg{Time: info.Timestamp.Unix()}, now) {
		return "", false
	}
	return sender.String() + "|" + string(info.ID), true
}
func (a *App) rememberMissingStatus(info types.MessageInfo) {
	now := time.Now()
	key, ok := statusRecoveryKey(info, now)
	if !ok {
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if !a.linked || a.statusRevoked[key] > now.Unix() {
		return
	}
	if _, ok := a.statuses[key]; ok {
		return
	}
	a.pruneMissingStatusesLocked(now)
	if a.statusMissing == nil {
		a.statusMissing = map[string]statusRecoveryRef{}
	}
	if _, ok := a.statusMissing[key]; ok {
		return
	}
	if len(a.statusMissing) >= 500 {
		return
	}
	a.statusMissing[key] = statusRecoveryRef{Info: info}
}
func (a *App) forgetMissingStatus(info types.MessageInfo) {
	key, ok := statusRecoveryKey(info, time.Now())
	if !ok {
		return
	}
	a.mu.Lock()
	delete(a.statusMissing, key)
	a.mu.Unlock()
}
func (a *App) pruneMissingStatusesLocked(now time.Time) {
	for key, ref := range a.statusMissing {
		_, valid := statusRecoveryKey(ref.Info, now)
		_, received := a.statuses[key]
		if !valid || received || a.statusRevoked[key] > now.Unix() {
			delete(a.statusMissing, key)
		}
	}
}

// Choose only observed, still-live references, with a bounded number of retries.
// Caller holds a.mu. Manual retries are separated by at least two minutes.
func (a *App) takeMissingStatusesLocked(now time.Time, limit int) []statusRecoveryRef {
	a.pruneMissingStatusesLocked(now)
	keys := make([]string, 0, len(a.statusMissing))
	for key, ref := range a.statusMissing {
		if ref.Attempts < 2 && now.Sub(ref.LastAttempt) >= 2*time.Minute {
			keys = append(keys, key)
		}
	}
	sort.Slice(keys, func(i, j int) bool {
		return a.statusMissing[keys[i]].Info.Timestamp.After(a.statusMissing[keys[j]].Info.Timestamp)
	})
	if len(keys) > limit {
		keys = keys[:limit]
	}
	result := make([]statusRecoveryRef, 0, len(keys))
	for _, key := range keys {
		ref := a.statusMissing[key]
		ref.Attempts++
		ref.LastAttempt = now
		a.statusMissing[key] = ref
		result = append(result, ref)
	}
	return result
}

// A history request needs a real reference. Start at the latest known personal
// update rather than the oldest, so gaps in the active window can be returned.
func (a *App) statusHistoryAnchorLocked(now time.Time) (types.MessageInfo, bool) {
	var best types.MessageInfo
	consider := func(info types.MessageInfo) {
		if _, ok := statusRecoveryKey(info, now); ok && (best.ID == "" || info.Timestamp.After(best.Timestamp)) {
			best = info
		}
	}
	for _, m := range a.statuses {
		if m.GroupStatus || m.Chat != types.StatusBroadcastJID.String() {
			continue
		}
		sender, err := types.ParseJID(m.Sender)
		if err != nil {
			continue
		}
		consider(types.MessageInfo{MessageSource: types.MessageSource{Chat: types.StatusBroadcastJID, Sender: sender, IsFromMe: m.Mine}, ID: types.MessageID(m.ID), Timestamp: time.Unix(m.Time, 0)})
	}
	for _, ref := range a.statusMissing {
		consider(ref.Info)
	}
	return best, best.ID != ""
}
