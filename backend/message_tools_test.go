package main

import (
	"database/sql"
	"encoding/json"
	"testing"
)

func TestPollValidation(t *testing.T) {
	for _, c := range []struct {
		q    string
		o    []string
		n    int
		want bool
	}{{"Pregunta", []string{"Sí", "No"}, 1, true}, {"Pregunta", []string{"Sí", "Sí"}, 1, false}, {"", []string{"Sí", "No"}, 1, false}, {"Pregunta", []string{"Sí", "No"}, 3, false}, {"Pregunta", []string{"Sí"}, 1, false}} {
		if got := pollOptionsValid(c.q, c.o, c.n); got != c.want {
			t.Errorf("poll validation got %v want %v", got, c.want)
		}
	}
	if optionHash("a") != "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb" {
		t.Fatal("hash mismatch")
	}
}
func TestMarksAndVotes(t *testing.T) {
	db, e := sql.Open("sqlite", ":memory:")
	if e != nil {
		t.Fatal(e)
	}
	defer db.Close()
	db.SetMaxOpenConns(1)
	if _, e = db.Exec(toolsSchema); e != nil {
		t.Fatal(e)
	}
	a := &App{history: db}
	a.markMessage("chat", "id", "star", 1, 100)
	a.markMessage("chat", "id", "star", 0, 200)
	a.markMessage("chat", "id", "star", 1, 150)
	var value int
	if e = db.QueryRow(`SELECT value FROM message_marks WHERE chat='chat'`).Scan(&value); e != nil || value != 0 {
		t.Fatalf("stale star: %d %v", value, e)
	}
	a.storeVote("chat", "poll", "self", []string{"a"}, 100)
	a.storeVote("chat", "poll", "self", []string{}, 200)
	a.storeVote("chat", "poll", "self", []string{"b"}, 150)
	var b []byte
	var choices []string
	if e = db.QueryRow(`SELECT choices FROM poll_votes`).Scan(&b); e != nil || json.Unmarshal(b, &choices) != nil || len(choices) != 0 {
		t.Fatal("stale vote")
	}
}
