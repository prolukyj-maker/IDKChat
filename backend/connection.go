package main

import (
	"fmt"
	"log"
	"net/http"
	"time"

	"go.mau.fi/whatsmeow/types/events"
)

type connectionEvent struct {
	At     int64  `json:"at"`
	Reason string `json:"reason"`
	Action string `json:"action"`
	Paused bool   `json:"paused"`
	Until  int64  `json:"until,omitempty"`
}

func (a *App) loadConnectionLog() error {
	if _, err := a.connectionDB.Exec(`CREATE TABLE IF NOT EXISTS events(id INTEGER PRIMARY KEY, at INTEGER, reason TEXT, action TEXT, paused INTEGER, until_ts INTEGER);
 CREATE TRIGGER IF NOT EXISTS trim_events AFTER INSERT ON events BEGIN DELETE FROM events WHERE id<=NEW.id-50; END`); err != nil {
		return err
	}
	rows, err := a.connectionDB.Query("SELECT at,reason,action,paused,until_ts FROM events ORDER BY id")
	if err != nil {
		return err
	}
	defer rows.Close()
	for rows.Next() {
		var e connectionEvent
		if err := rows.Scan(&e.At, &e.Reason, &e.Action, &e.Paused, &e.Until); err != nil {
			return err
		}
		a.connectionLog = append(a.connectionLog, e)
	}
	return rows.Err()
}

// Caller holds a.mu. Only internally generated descriptions enter this log.
func (a *App) connectionLocked(reason, action string, paused bool, until int64) {
	e := connectionEvent{time.Now().Unix(), reason, action, paused, until}
	if a.connectionDB != nil {
		if _, err := a.connectionDB.Exec("INSERT INTO events(at,reason,action,paused,until_ts) VALUES(?,?,?,?,?)", e.At, reason, action, paused, until); err != nil {
			log.Printf("Diagnóstico de conexión: %v", err)
		}
	}
	a.connectionLog = append(a.connectionLog, e)
	if len(a.connectionLog) > 50 {
		a.connectionLog = a.connectionLog[1:]
	}
}
func (a *App) lastConnectionLocked() connectionEvent {
	if len(a.connectionLog) == 0 {
		return connectionEvent{}
	}
	return a.connectionLog[len(a.connectionLog)-1]
}
func (a *App) pauseConnection(reason string, until int64) {
	a.mu.Lock()
	defer a.mu.Unlock()
	a.connected = false
	a.pairing = false
	a.code = ""
	a.connectionLocked(reason, "Reconexión en pausa", true, until)
}
func (a *App) connectionFailure(ev any) bool {
	switch v := ev.(type) {
	case *events.TemporaryBan:
		var until int64
		if v.Expire > 0 {
			until = time.Now().Add(v.Expire).Unix()
		}
		a.pauseConnection(fmt.Sprintf("Restricción temporal comunicada por WhatsApp (código %d)", v.Code), until)
	case *events.ClientOutdated:
		a.pauseConnection("WhatsApp requiere actualizar el cliente", 0)
	case *events.StreamReplaced:
		a.pauseConnection("Otra conexión reemplazó esta sesión", 0)
	case *events.ConnectFailure:
		a.pauseConnection(fmt.Sprintf("WhatsApp rechazó la conexión (código %d)", v.Reason), 0)
	default:
		return false
	}
	return true
}

func (a *App) registerConnection(mux *http.ServeMux, respond func(http.ResponseWriter, any)) {
	mux.HandleFunc("POST /connection/resume", func(w http.ResponseWriter, r *http.Request) {
		a.mu.Lock()
		last := a.lastConnectionLocked()
		if !last.Paused || time.Now().Unix() < last.Until {
			a.mu.Unlock()
			http.Error(w, "No se puede reanudar en este momento.", 409)
			return
		}
		linked := a.linked
		action := "Vinculación disponible"
		if linked {
			action = "Iniciando conexión"
		}
		a.connectionLocked("Reanudación solicitada por el usuario", action, false, 0)
		a.mu.Unlock()
		if linked {
			if err := a.cli.Connect(); err != nil {
				a.pauseConnection("No se pudo iniciar la conexión", 0)
				http.Error(w, "Error al reanudar la conexión.", 502)
				return
			}
		}
		respond(w, map[string]bool{"ok": true})
	})
}
