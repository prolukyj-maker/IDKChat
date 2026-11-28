package main

import "sync"

// A single importer keeps SQLite writes ordered; small turns give other chats
// a chance to run. The queue never drops work because of a length limit.
const syncQuantum = 16
const syncAgingTurns = 24

type syncLane[T any] struct {
	items  []T
	head   int
	last   uint64
	unread bool
	busy   bool
}
type syncQueue[T any] struct {
	mu                          sync.Mutex
	wake                        chan struct{}
	lanes                       map[string]*syncLane[T]
	focus                       string
	turn, epoch                 uint64
	pending, running, processed int
}
type syncSnapshot struct {
	Pending   int `json:"pending"`
	Running   int `json:"running"`
	Processed int `json:"processed"`
	Chats     int `json:"chats"`
}

func newSyncQueue[T any]() *syncQueue[T] {
	return &syncQueue[T]{wake: make(chan struct{}, 1), lanes: make(map[string]*syncLane[T])}
}
func (q *syncQueue[T]) signal() {
	select {
	case q.wake <- struct{}{}:
	default:
	}
}
func (q *syncQueue[T]) generation() uint64   { q.mu.Lock(); defer q.mu.Unlock(); return q.epoch }
func (q *syncQueue[T]) setFocus(chat string) { q.mu.Lock(); q.focus = chat; q.mu.Unlock(); q.signal() }
func (q *syncQueue[T]) submit(epoch uint64, chat string, items []T, unread bool) bool {
	q.mu.Lock()
	defer q.mu.Unlock()
	if epoch != q.epoch {
		return false
	}
	if len(items) == 0 {
		return true
	}
	l := q.lanes[chat]
	if l == nil {
		l = &syncLane[T]{last: q.turn}
		q.lanes[chat] = l
	}
	l.unread = l.unread || unread
	l.items = append(l.items, items...)
	q.pending += len(items)
	q.signal()
	return true
}

// Mutations arriving while a chat is importing must not overtake its base
// messages. Ordinary live messages still bypass this queue entirely.
func (q *syncQueue[T]) deferIfBusy(chat string, item T) bool {
	q.mu.Lock()
	defer q.mu.Unlock()
	l := q.lanes[chat]
	if l == nil || (!l.busy && l.head == len(l.items)) {
		return false
	}
	l.items = append(l.items, item)
	l.unread = true
	q.pending++
	q.signal()
	return true
}
func (q *syncQueue[T]) take() (string, []T, uint64) {
	q.mu.Lock()
	defer q.mu.Unlock()
	best := ""
	bestPriority := 4
	var bestAge uint64
	for chat, l := range q.lanes {
		if l.busy || l.head == len(l.items) {
			continue
		}
		age := q.turn - l.last
		p := 2
		if l.unread {
			p = 1
		}
		if chat == q.focus {
			p = 0
		}
		if age >= syncAgingTurns {
			p = -1
		}
		if best == "" || p < bestPriority || (p == bestPriority && (age > bestAge || (age == bestAge && chat < best))) {
			best, bestPriority, bestAge = chat, p, age
		}
	}
	if best == "" {
		return "", nil, q.epoch
	}
	l := q.lanes[best]
	n := min(syncQuantum, len(l.items)-l.head)
	items := append([]T(nil), l.items[l.head:l.head+n]...)
	clear(l.items[l.head : l.head+n])
	l.head += n
	if l.head == len(l.items) {
		l.items = nil
		l.head = 0
	} else if l.head >= 1024 && l.head >= len(l.items)/2 {
		l.items = append([]T(nil), l.items[l.head:]...)
		l.head = 0
	}
	q.turn++
	l.last = q.turn
	l.busy = true
	q.pending -= n
	q.running += n
	return best, items, q.epoch
}
func (q *syncQueue[T]) finish(chat string, epoch uint64, n int) {
	q.mu.Lock()
	defer q.mu.Unlock()
	if epoch != q.epoch {
		return
	}
	q.running -= n
	q.processed += n
	if l := q.lanes[chat]; l != nil {
		l.busy = false
		if l.head == len(l.items) {
			delete(q.lanes, chat)
		}
	}
	q.signal()
}
func (q *syncQueue[T]) snapshot() syncSnapshot {
	q.mu.Lock()
	defer q.mu.Unlock()
	return syncSnapshot{q.pending, q.running, q.processed, len(q.lanes)}
}
func (q *syncQueue[T]) reset() {
	q.mu.Lock()
	defer q.mu.Unlock()
	q.epoch++
	q.lanes = make(map[string]*syncLane[T])
	q.focus = ""
	q.turn = 0
	q.pending = 0
	q.running = 0
	q.processed = 0
	q.signal()
}
