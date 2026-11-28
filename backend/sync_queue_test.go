package main

import "testing"

func TestSyncPriorityChangesAndFIFO(t *testing.T) {
	q := newSyncQueue[int]()
	e := q.generation()
	q.submit(e, "other", []int{1, 2}, false)
	q.submit(e, "unread", []int{3, 4}, true)
	q.submit(e, "active", []int{5, 6}, false)
	q.setFocus("active")
	chat, items, epoch := q.take()
	if chat != "active" || len(items) != 2 || items[0] != 5 {
		t.Fatal(chat, items)
	}
	q.finish(chat, epoch, len(items))
	q.setFocus("other")
	chat, items, epoch = q.take()
	if chat != "other" || items[0] != 1 || items[1] != 2 {
		t.Fatal(chat, items)
	}
	q.finish(chat, epoch, len(items))
	chat, items, epoch = q.take()
	if chat != "unread" || items[0] != 3 {
		t.Fatal(chat, items)
	}
	q.finish(chat, epoch, len(items))
	if s := q.snapshot(); s.Pending != 0 || s.Running != 0 || s.Processed != 6 || s.Chats != 0 {
		t.Fatal(s)
	}
}
func TestSyncNoStarvationOrDroppedEntries(t *testing.T) {
	q := newSyncQueue[int]()
	e := q.generation()
	const n = 100000
	items := make([]int, n)
	for i := range items {
		items[i] = i
	}
	q.submit(e, "active", items, false)
	q.submit(e, "old", []int{n}, false)
	q.setFocus("active")
	seen := 0
	oldAt := -1
	for turn := 0; ; turn++ {
		chat, batch, epoch := q.take()
		if len(batch) == 0 {
			break
		}
		if len(batch) > syncQuantum {
			t.Fatal("quantum")
		}
		if chat == "old" {
			oldAt = turn
		} else {
			for _, x := range batch {
				if x != seen {
					t.Fatalf("expected %d got %d", seen, x)
				}
				seen++
			}
		}
		q.finish(chat, epoch, len(batch))
	}
	if seen != n || oldAt < 0 || oldAt > syncAgingTurns || q.snapshot().Processed != n+1 {
		t.Fatal(seen, oldAt, q.snapshot())
	}
}
func TestSyncDeferredMutationAndAccountReset(t *testing.T) {
	q := newSyncQueue[int]()
	e := q.generation()
	q.submit(e, "chat", []int{1, 2}, false)
	chat, batch, epoch := q.take()
	if !q.deferIfBusy("chat", 3) || q.deferIfBusy("unknown", 4) {
		t.Fatal("defer")
	}
	q.finish(chat, epoch, len(batch))
	chat, batch, epoch = q.take()
	if len(batch) != 1 || batch[0] != 3 {
		t.Fatal(batch)
	}
	q.reset()
	q.finish(chat, epoch, len(batch))
	if q.submit(e, "chat", []int{9}, false) {
		t.Fatal("accepted stale generation")
	}
	if s := q.snapshot(); s.Pending != 0 || s.Running != 0 || s.Processed != 0 {
		t.Fatal(s)
	}
}
func TestSyncUnreadBeforeBackground(t *testing.T) {
	q := newSyncQueue[int]()
	e := q.generation()
	q.submit(e, "a", []int{1}, false)
	q.submit(e, "z", []int{2}, true)
	chat, _, _ := q.take()
	if chat != "z" {
		t.Fatal(chat)
	}
}
