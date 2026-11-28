package main

import (
	"database/sql"
	"log"
	"time"

	"go.mau.fi/whatsmeow/proto/waE2E"
)

// Expiration is relative to the original message timestamp, never to the
// time the linked client happens to receive or restore the message.
func messageExpiry(m *waE2E.Message, ts int64) int64 {
	if m == nil || ts <= 0 {
		return 0
	}
	ctx := contextOf(m, 0)
	if ctx == nil {
		return 0
	}
	seconds := firstInt(ctx, "expiration")
	if seconds <= 0 || seconds > 90*86400 {
		return 0
	}
	return ts + seconds
}
func expiredMessage(m Msg, now time.Time) bool { return m.ExpiresAt > 0 && m.ExpiresAt <= now.Unix() }
func hiddenMessage(m Msg) bool {
	return m.Advanced != nil && (m.Advanced.ViewOnce || (m.Advanced.Ephemeral && m.ExpiresAt == 0))
}
func unavailableMessage(m Msg) bool { return hiddenMessage(m) || expiredMessage(m, time.Now()) }

func migrateExpiry(db *sql.DB) error {
	rows, err := db.Query(`PRAGMA table_info(messages)`)
	if err != nil {
		return err
	}
	found := false
	for rows.Next() {
		var cid, notnull, pk int
		var name, typ string
		var def any
		if err = rows.Scan(&cid, &name, &typ, &notnull, &def, &pk); err != nil {
			rows.Close()
			return err
		}
		if name == "expires" {
			found = true
		}
	}
	err = rows.Err()
	rows.Close()
	if err != nil {
		return err
	}
	if !found {
		if _, err = db.Exec(`ALTER TABLE messages ADD COLUMN expires INTEGER NOT NULL DEFAULT 0`); err != nil {
			return err
		}
	}
	_, err = db.Exec(`CREATE INDEX IF NOT EXISTS messages_expiry ON messages(expires) WHERE expires>0`)
	return err
}

// Caller holds a.mu. Remove cached content and associated local indexes.
func (a *App) pruneMessagesLocked(now time.Time) {
	kept := a.msgs[:0]
	for _, m := range a.msgs {
		if expiredMessage(m, now) {
			delete(a.reactionActors, m.Chat+"|"+m.ID)
			continue
		}
		kept = append(kept, m)
	}
	clear(a.msgs[len(kept):])
	a.msgs = kept
	if a.history == nil {
		return
	}
	if err := purgeExpiredRows(a.history, now.Unix()); err != nil {
		log.Printf("caducidad: %v", err)
	}
}
func purgeExpiredRows(db *sql.DB, now int64) error {
	tx, err := db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	for _, table := range []string{"unread_messages", "message_marks", "poll_votes", "delivery"} {
		// Some test/minimal databases have only the messages table.
		var exists int
		if err = tx.QueryRow(`SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?`, table).Scan(&exists); err != nil {
			return err
		}
		if exists == 0 {
			continue
		}
		if _, err = tx.Exec(`DELETE FROM `+table+` WHERE (chat,id) IN (SELECT chat,id FROM messages WHERE expires>0 AND expires<=?)`, now); err != nil {
			return err
		}
	}
	if _, err = tx.Exec(`DELETE FROM messages WHERE expires>0 AND expires<=?`, now); err != nil {
		return err
	}
	return tx.Commit()
}
