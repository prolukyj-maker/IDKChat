package main

import (
	"go.mau.fi/whatsmeow/types/events"
	"log"
	"time"
)

type syncEntry struct {
	event      *events.Message
	historical bool
}

func (a *App) runHistoryQueue() {
	q := a.syncQueue
	for {
		chat, batch, epoch := q.take()
		if len(batch) == 0 {
			<-q.wake
			continue
		}
		historical := 0
		for _, item := range batch {
			// Logout resets the epoch under this same gate. No queued old-account
			// content may be imported into a new account after the reset.
			a.syncSessionMu.Lock()
			if q.generation() != epoch {
				a.syncSessionMu.Unlock()
				break
			}
			a.ingestMessage(item.event, item.historical)
			if item.historical {
				historical++
			}
			a.syncSessionMu.Unlock()
		}
		a.syncSessionMu.Lock()
		if q.generation() == epoch {
			a.mu.Lock()
			if a.linked {
				a.historyReceived += historical
				a.historyLast = time.Now().Unix()
			}
			a.mu.Unlock()
			q.finish(chat, epoch, len(batch))
			if s := q.snapshot(); s.Pending == 0 && s.Running == 0 {
				log.Printf("sincronización: cola vacía, %d entradas procesadas", s.Processed)
			}
		}
		a.syncSessionMu.Unlock()
	}
}

func (a *App) shouldDeferLive(v *events.Message) bool {
	if a.syncQueue == nil || !chatAllowed(v.Info.Chat) {
		return false
	}
	m := v.Message
	if m == nil {
		m = v.RawMessage
	}
	if m == nil {
		return false
	}
	adv := decodeAdvanced(m)
	raw := decodeAdvanced(v.RawMessage)
	mutation := func(x *AdvancedMetadata) bool { return x != nil && (x.Reaction != nil || x.Edited || x.Deleted) }
	if !mutation(adv) && !mutation(raw) && m.GetPollUpdateMessage() == nil && m.GetPinInChatMessage() == nil {
		return false
	}
	return a.syncQueue.deferIfBusy(v.Info.Chat.String(), syncEntry{event: v})
}
