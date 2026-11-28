package main

import (
	"database/sql"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"testing"
	"time"

	"go.mau.fi/whatsmeow/types/events"
)

func TestConnectionPauseSurvivesRestart(t *testing.T) {
	db, err := sql.Open("sqlite", filepath.Join(t.TempDir(), "connection.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	a := &App{linked: true, connectionDB: db}
	if err = a.loadConnectionLog(); err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 52; i++ {
		a.event(&events.Disconnected{})
	}
	a.event(&events.TemporaryBan{Expire: time.Hour})
	a.event(&events.Disconnected{})
	b := &App{connectionDB: db}
	if err = b.loadConnectionLog(); err != nil {
		t.Fatal(err)
	}
	if len(b.connectionLog) != 50 || !b.lastConnectionLocked().Paused {
		t.Fatal("missing persistent pause or retention limit")
	}
	mux := http.NewServeMux()
	b.registerConnection(mux, func(w http.ResponseWriter, v any) {})
	request := func() int {
		w := httptest.NewRecorder()
		mux.ServeHTTP(w, httptest.NewRequest("POST", "/connection/resume", nil))
		return w.Code
	}
	if request() != 409 {
		t.Fatal("resumed before deadline")
	}
	b.connectionLog[49].Until = time.Now().Add(-time.Minute).Unix()
	if request() != 200 || b.lastConnectionLocked().Paused {
		t.Fatal("manual resume failed")
	}
}
