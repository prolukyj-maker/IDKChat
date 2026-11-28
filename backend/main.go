package main

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"

	"go.mau.fi/whatsmeow"
	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/store"
	"go.mau.fi/whatsmeow/store/sqlstore"
	"go.mau.fi/whatsmeow/types"
	"go.mau.fi/whatsmeow/types/events"
	waLog "go.mau.fi/whatsmeow/util/log"
	_ "modernc.org/sqlite"
)

type Msg struct {
	StatusViewers   map[string]int64  `json:"statusViewers,omitempty"`
	Link            *LinkCard         `json:"link,omitempty"`
	ChannelServerID int64             `json:"channelServerId,omitempty"`
	ChannelViews    int               `json:"channelViews,omitempty"`
	GroupStatus     bool              `json:"groupStatus,omitempty"`
	StatusSeen      bool              `json:"statusSeen,omitempty"`
	StatusReaction  string            `json:"statusReaction,omitempty"`
	ID              string            `json:"id"`
	Chat            string            `json:"chat"`
	Sender          string            `json:"sender"`
	Text            string            `json:"text"`
	Kind            string            `json:"kind,omitempty"`
	Rich            string            `json:"rich,omitempty"`
	HasRich         bool              `json:"hasRich,omitempty"`
	RichNative      json.RawMessage   `json:"richNative,omitempty"`
	RichKind        string            `json:"richKind,omitempty"`
	Media           *MediaMetadata    `json:"media,omitempty"`
	Advanced        *AdvancedMetadata `json:"advanced,omitempty"`
	Reactions       map[string]int    `json:"reactions,omitempty"`
	Time            int64             `json:"time"`
	ExpiresAt       int64             `json:"expiresAt,omitempty"`
	localEcho       bool
	raw             []byte
	historical      bool
	Mine            bool `json:"mine"`
}

// Electron starts a new backend on this exit code, giving the next pairing
// fresh keys and isolating it from outstanding work for the revoked session.
const revokedSessionExitCode = 75

type App struct {
	connectionDB               *sql.DB
	connectionLog              []connectionEvent
	fullHistory                bool
	deviceID                   types.JID
	restartUnlinked            func(types.JID) error
	revoked                    bool
	syncQueue                  *syncQueue[syncEntry]
	syncSessionMu              sync.Mutex
	typing                     map[string]typingState
	mu                         sync.RWMutex
	cli                        *whatsmeow.Client
	msgs                       []Msg
	linked                     bool
	connected                  bool
	pairing                    bool
	code                       string
	errs                       string
	names                      map[string]string
	namePending                map[string]bool
	reactionActors             map[string]map[string]string
	history                    *sql.DB
	historyRequests            map[string]time.Time
	historyBatches             int
	historyReceived            int
	historyLast                int64
	dataDir                    string
	archived                   map[string]bool
	groups                     map[string]GroupEntry
	channels                   map[string]ChannelEntry
	statuses                   map[string]Msg
	statusRevoked              map[string]int64
	statusRequest              time.Time
	statusMissing              map[string]statusRecoveryRef
	channelPosts               map[string][]Msg
	groupsKnown, channelsKnown bool
}

// resolveName uses local contacts first and only makes remote group requests
// once per observed chat. Never exposes a session token or JID in logs.
func (a *App) resolveName(chat string) {
	jid, err := types.ParseJID(chat)
	if err != nil {
		return
	}
	ctx, cancel := context.WithTimeout(context.Background(), 6*time.Second)
	defer cancel()
	name := ""
	if jid.Server == types.GroupServer {
		if info, err := a.cli.GetGroupInfo(ctx, jid); err == nil && info != nil {
			name = strings.TrimSpace(info.Name)
		}
	} else if a.cli.Store.Contacts != nil {
		if info, err := a.cli.Store.Contacts.GetContact(ctx, jid.ToNonAD()); err == nil {
			for _, n := range []string{info.FullName, info.FirstName, info.PushName, info.BusinessName} {
				if strings.TrimSpace(n) != "" {
					name = strings.TrimSpace(n)
					break
				}
			}
		}
	}
	a.mu.Lock()
	if name != "" && a.names[chat] != name {
		a.names[chat] = name
		a.saveNameLocked(chat, name)
	}
	delete(a.namePending, chat)
	a.mu.Unlock()
}
func (a *App) resolveNameLater(chat string) {
	if chat == "" {
		return
	}
	a.mu.Lock()
	if a.names == nil {
		a.names = make(map[string]string)
	}
	if a.namePending == nil {
		a.namePending = make(map[string]bool)
	}
	if a.names[chat] != "" || a.namePending[chat] {
		a.mu.Unlock()
		return
	}
	a.namePending[chat] = true
	a.mu.Unlock()
	go a.resolveName(chat)
}
func (a *App) setName(jid, name string) {
	if jid == "" || strings.TrimSpace(name) == "" {
		return
	}
	a.mu.Lock()
	if a.names == nil {
		a.names = make(map[string]string)
	}
	if a.names[jid] != strings.TrimSpace(name) {
		a.names[jid] = strings.TrimSpace(name)
		a.saveNameLocked(jid, a.names[jid])
	}
	a.mu.Unlock()
}
func (a *App) push(m Msg) {
	if m.ID == "" {
		return
	}
	if !m.historical && a.cli != nil {
		a.resolveNameLater(m.Chat)
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.suppressedLocked(m) {
		return
	}
	if expiredMessage(m, time.Now()) {
		// A phone echo can reveal that an earlier local echo was temporary.
		for i := len(a.msgs) - 1; i >= 0; i-- {
			if a.msgs[i].Chat == m.Chat && a.msgs[i].ID == m.ID {
				a.msgs[i].ExpiresAt = m.ExpiresAt
			}
		}
		if a.history != nil {
			_, _ = a.history.Exec(`UPDATE messages SET expires=? WHERE chat=? AND id=?`, m.ExpiresAt, m.Chat, m.ID)
		}
		a.pruneMessagesLocked(time.Now())
		return
	}
	if m.historical && hiddenMessage(m) {
		return
	}
	for i := len(a.msgs) - 1; i >= 0; i-- {
		old := a.msgs[i]
		if old.Chat == m.Chat && old.ID == m.ID {
			if old.Advanced != nil && old.Advanced.ViewOnce {
				return
			}
			if (m.historical && !(old.Kind == "temporary" && !hiddenMessage(m)) && !(m.ExpiresAt > 0 && old.ExpiresAt == 0)) || m.localEcho || old.Kind == "deleted" || (old.Advanced != nil && old.Advanced.Edited) {
				return
			}
			m.Reactions = old.Reactions
			if old.ExpiresAt > 0 && (m.ExpiresAt == 0 || m.ExpiresAt > old.ExpiresAt) {
				m.ExpiresAt = old.ExpiresAt
				if m.Advanced == nil {
					m.Advanced = &AdvancedMetadata{}
				}
				m.Advanced.Ephemeral = true
			}
			if len(m.raw) == 0 && !unavailableMessage(m) {
				m.raw = old.raw
			}
			a.msgs[i] = m
			a.saveMsgLocked(m)
			return
		}
	}
	if a.applyStoredMutationLocked(m) {
		return
	}
	if a.applyAdvanced(m) {
		id := ""
		if m.Advanced != nil {
			if m.Advanced.Reaction != nil {
				id = m.Advanced.Reaction.TargetID
			} else if m.Advanced.Deleted {
				id = m.Advanced.DeleteTarget
			} else if m.Advanced.Edited {
				id = m.Advanced.EditTarget
			}
		}
		for i := range a.msgs {
			if a.msgs[i].Chat == m.Chat && a.msgs[i].ID == id {
				if a.msgs[i].Kind == "deleted" {
					a.msgs[i].raw = nil
					delete(a.reactionActors, m.Chat+"|"+id)
				}
				a.saveMsgLocked(a.msgs[i])
				break
			}
		}
		return
	}
	if m.Kind == "protocol" || m.Kind == "reaction" || m.Kind == "poll_update" {
		return
	}
	if m.historical || m.localEcho {
		if old, _, ok := a.readStoredLocked(m.Chat, m.ID); ok && !(m.ExpiresAt > 0 && old.ExpiresAt == 0 && !m.localEcho && old.Kind != "deleted") {
			return
		}
	} else if old, actors, ok := a.readStoredLocked(m.Chat, m.ID); ok {
		if old.Kind == "deleted" || (old.Advanced != nil && old.Advanced.Edited) {
			return
		}
		if old.ExpiresAt > 0 && (m.ExpiresAt == 0 || m.ExpiresAt > old.ExpiresAt) {
			m.ExpiresAt = old.ExpiresAt
			if m.Advanced == nil {
				m.Advanced = &AdvancedMetadata{}
			}
			m.Advanced.Ephemeral = true
		}
		if !unavailableMessage(m) {
			m.Reactions = old.Reactions
			if len(actors) > 0 {
				if a.reactionActors == nil {
					a.reactionActors = map[string]map[string]string{}
				}
				a.reactionActors[m.Chat+"|"+m.ID] = actors
			}
			if len(m.raw) == 0 {
				m.raw = old.raw
			}
		}
	}
	if !m.historical && !m.localEcho && !m.Mine && !unavailableMessage(m) {
		if _, _, exists := a.readStoredLocked(m.Chat, m.ID); !exists {
			a.newUnreadLocked(m)
		}
	}
	// Old history is already available through SQLite. Do not copy and sort
	// the entire memory cache for every imported record.
	saved := a.saveMsgLocked(m)
	if len(a.msgs) >= historyLimit {
		oldest := 0
		for i := 1; i < len(a.msgs); i++ {
			if messageLess(a.msgs[i], a.msgs[oldest]) {
				oldest = i
			}
		}
		if m.historical && saved && !messageLess(a.msgs[oldest], m) {
			return
		}
		old := a.msgs[oldest]
		delete(a.reactionActors, old.Chat+"|"+old.ID)
		copy(a.msgs[oldest:], a.msgs[oldest+1:])
		a.msgs[len(a.msgs)-1] = Msg{}
		a.msgs = a.msgs[:len(a.msgs)-1]
	}
	a.msgs = append(a.msgs, m)
}
func (a *App) event(ev any) {
	if a.connectionFailure(ev) {
		return
	}
	a.clientEvent(ev)
	a.priorityEvent(ev)
	switch v := ev.(type) {
	case *events.Connected:
		a.mu.Lock()
		a.connectionLocked("Conexión establecida", "Sesión activa", false, 0)
		a.connected = true
		a.errs = ""
		a.mu.Unlock()
		go a.refreshDirectory()
	case *events.Disconnected:
		a.mu.Lock()
		if a.linked && !a.lastConnectionLocked().Paused {
			a.connectionLocked("Conexión perdida; motivo desconocido", "Esperando reconexión automática", false, 0)
		}
		a.connected = false
		a.mu.Unlock()
	case *events.LoggedOut:
		a.syncSessionMu.Lock()
		if a.syncQueue != nil {
			a.syncQueue.reset()
		}
		a.mu.Lock()
		a.linked = false
		a.connected = false
		a.pairing = false
		a.code = ""
		a.revoked = true
		reason := "WhatsApp cerró la sesión; motivo desconocido"
		switch v.Reason {
		case events.ConnectFailureLoggedOut:
			reason = "Dispositivo desvinculado"
		case events.ConnectFailureMainDeviceGone:
			reason = "WhatsApp informó que el dispositivo principal perdió su sesión"
		}
		a.connectionLocked(fmt.Sprintf("%s (código %d)", reason, v.Reason), "Esperando vinculación manual", false, 0)
		id := a.deviceID
		a.errs = "La sesión fue desvinculada. Preparando una nueva vinculación…"
		a.typing = nil
		a.msgs = nil
		a.names = nil
		a.namePending = nil
		a.reactionActors = nil
		a.archived = nil
		a.groups = nil
		a.channels = nil
		a.statuses = nil
		a.statusRevoked = nil
		a.statusRequest = time.Time{}
		a.statusMissing = nil
		if a.history != nil {
			_, _ = a.history.Exec(`DELETE FROM status_cache`)
		}
		a.channelPosts = nil
		a.historyRequests = nil
		a.historyBatches = 0
		a.historyReceived = 0
		a.historyLast = 0
		a.groupsKnown = false
		a.channelsKnown = false
		if a.history != nil {
			a.history.Close()
			a.history = nil
		}
		a.mu.Unlock()
		a.syncSessionMu.Unlock()
		a.resetRevokedSession(id)
	case *events.PairSuccess:
		a.mu.Lock()
		a.deviceID = v.ID
		a.linked = true
		a.pairing = false
		a.code = ""
		a.mu.Unlock()
		if err := a.openHistory(); err != nil {
			log.Printf("historial: %v", err)
		}
	case *events.Archive:
		if v.Action != nil {
			a.setArchived(v.JID, v.Action.GetArchived())
		}
	case *events.Star:
		if v.Action != nil {
			var value int64
			if v.Action.GetStarred() {
				value = 1
			}
			a.markMessage(v.ChatJID.String(), v.MessageID, "star", value, v.Timestamp.UnixMilli())
		}
	case *events.Receipt:
		a.statusViewerReceipt(v)
		a.syncStatusReceipt(v)
		a.clientReceipt(v)
	case *events.HistorySync:
		a.importHistory(v)
	case *events.UndecryptableMessage:
		if v.Info.Chat == types.StatusBroadcastJID {
			a.rememberMissingStatus(v.Info)
			log.Print("estados: WhatsApp entregó un evento sin contenido descifrable todavía")
		}
	case *events.Message:
		if v.Info.IsFromMe {
			for _, msg := range []*waE2E.Message{v.Message, v.RawMessage} {
				if n := msg.GetProtocolMessage().GetHistorySyncNotification(); n != nil {
					log.Printf("sincronización: notificación recibida (%s)", n.GetSyncType().String())
					break
				}
			}
		}
		if v.Info.Chat == types.StatusBroadcastJID {
			if !a.ingestGroupStatus(v) {
				a.ingestStatus(v)
			}
		} else if !a.shouldDeferLive(v) {
			a.ingestMessage(v, false)
		}
	}
}
func (a *App) ingestMessage(v *events.Message, historical bool) {
	if a.ingestGroupStatus(v) {
		return
	}
	if !chatAllowed(v.Info.Chat) {
		return
	}
	msg := v.Message
	if msg == nil {
		msg = v.RawMessage
	}
	if msg == nil {
		return
	}
	a.timerProtocol(v.Info.Chat, msg, v.Info.Timestamp.Unix())
	if a.consumeInteraction(v, msg) {
		return
	}
	decoded := decodeMessage(msg, v.RawMessage)
	advanced := decodeAdvanced(msg)
	if v.RawMessage != nil {
		rawAdvanced := decodeAdvanced(v.RawMessage)
		if advanced == nil {
			advanced = rawAdvanced
		} else if rawAdvanced != nil {
			if rawAdvanced.Edited && rawAdvanced.EditTarget != "" {
				advanced.Edited = true
				advanced.EditTarget = rawAdvanced.EditTarget
			}
			if rawAdvanced.Deleted {
				advanced.Deleted = true
				advanced.DeleteTarget = rawAdvanced.DeleteTarget
			}
			advanced.ViewOnce = advanced.ViewOnce || rawAdvanced.ViewOnce
			advanced.Ephemeral = advanced.Ephemeral || rawAdvanced.Ephemeral
		}
	}

	if v.IsViewOnce || v.IsViewOnceV2 || v.IsViewOnceV2Extension || v.IsEphemeral || statusViewOnce(msg, 0) || statusViewOnce(v.RawMessage, 0) {
		if advanced == nil {
			advanced = &AdvancedMetadata{}
		}
		advanced.ViewOnce = advanced.ViewOnce || v.IsViewOnce || v.IsViewOnceV2 || v.IsViewOnceV2Extension || statusViewOnce(msg, 0) || statusViewOnce(v.RawMessage, 0)
		advanced.Ephemeral = advanced.Ephemeral || v.IsEphemeral
	}
	if ctx := contextOf(msg, 0); ctx != nil && firstInt(ctx, "expiration") > 0 {
		if advanced == nil {
			advanced = &AdvancedMetadata{}
		}
		advanced.Ephemeral = true
	}
	if im := msg.GetImageMessage(); im != nil && firstBool(im.ProtoReflect(), "viewOnce") {
		if advanced == nil {
			advanced = &AdvancedMetadata{}
		}
		advanced.ViewOnce = true
	}
	if vm := msg.GetVideoMessage(); vm != nil && firstBool(vm.ProtoReflect(), "viewOnce") {
		if advanced == nil {
			advanced = &AdvancedMetadata{}
		}
		advanced.ViewOnce = true
	}
	sender := v.Info.Sender.ToNonAD().String()
	if sender == "" && !v.Info.IsFromMe && v.Info.Chat.Server != types.GroupServer {
		sender = v.Info.Chat.ToNonAD().String()
	}
	if v.Info.Chat.Server != types.GroupServer && !v.Info.IsFromMe && v.Info.PushName != "" {
		a.setName(v.Info.Chat.String(), v.Info.PushName)
	}
	if v.Info.PushName != "" && !v.Info.IsFromMe {
		a.setName(sender, v.Info.PushName)
	}
	m := Msg{ID: string(v.Info.ID), Chat: v.Info.Chat.String(), Sender: sender, Text: decoded.Text, Kind: decoded.Kind, Rich: decoded.HTML, RichNative: decoded.Native, RichKind: decoded.RichKind, Media: decoded.Media, Advanced: advanced, Mine: v.Info.IsFromMe, Time: v.Info.Timestamp.Unix(), historical: historical}
	if !unavailableMessage(m) && !v.IsViewOnce && !v.IsEphemeral {
		m.Link = messageLink(msg, m.Text)
	}
	m.ExpiresAt = messageExpiry(msg, m.Time)
	if m.ExpiresAt == 0 {
		m.ExpiresAt = messageExpiry(v.RawMessage, m.Time)
	}
	if m.ExpiresAt > 0 {
		if m.Advanced == nil {
			m.Advanced = &AdvancedMetadata{}
		}
		m.Advanced.Ephemeral = true
	}
	if expiredMessage(m, time.Now()) {
		a.push(m)
		return
	}
	if hiddenMessage(m) {
		m.Text = "Mensaje temporal sin plazo disponible"
		if m.Advanced.ViewOnce {
			m.Text = "Mensaje de una sola vista (abre WhatsApp para verlo)"
		}
		m.Rich = ""
		m.RichNative = nil
		m.RichKind = ""
		m.Media = nil
		m.Advanced = &AdvancedMetadata{ViewOnce: m.Advanced.ViewOnce, Ephemeral: m.Advanced.Ephemeral}
		m.Kind = "temporary"
	}
	m.raw = mediaRaw(msg, m)
	a.push(m)
}
func main() {
	token := os.Getenv("IDKCHAT_TOKEN")
	if len(token) < 24 {
		log.Fatal("IDKCHAT_TOKEN debe ser un secreto aleatorio de al menos 24 caracteres")
	}
	data := os.Getenv("IDKCHAT_DATA_DIR")
	if data == "" {
		home, _ := os.UserHomeDir()
		data = filepath.Join(home, ".local", "share", "idkchat")
	}
	if err := os.MkdirAll(data, 0700); err != nil {
		log.Fatal(err)
	}
	dsn := "file:" + filepath.Join(data, "session.db") + "?_pragma=foreign_keys(1)&_pragma=busy_timeout(10000)&_pragma=journal_mode(WAL)"
	container, err := sqlstore.New(context.Background(), "sqlite", dsn, waLog.Stdout("idkchat-db", "WARN", false))
	if err != nil {
		log.Fatal(err)
	}
	defer container.Close()
	device, err := container.GetFirstDevice(context.Background())
	if err != nil {
		log.Fatal(err)
	}
	fullHistory := os.Getenv("IDKCHAT_FULL_SYNC") == "1"
	if !fullHistory {
		store.DeviceProps.HistorySyncConfig.InitialSyncMaxMessagesPerChat = new(uint32(1))
	}
	if fullHistory {
		if device.ID == nil {
			enabled := true
			store.DeviceProps.RequireFullSync = &enabled
			log.Print("sincronización inicial: solicitud ampliada habilitada para dispositivo nuevo")
		} else {
			log.Print("sincronización inicial: sesión existente; se conserva sin cambios")
		}
	}
	app := &App{fullHistory: fullHistory, linked: device.ID != nil, dataDir: data, syncQueue: newSyncQueue[syncEntry]()}
	diagnostics, err := sql.Open("sqlite", filepath.Join(data, "connection.db"))
	if err != nil {
		log.Fatal(err)
	}
	defer diagnostics.Close()
	app.connectionDB = diagnostics
	if err = app.loadConnectionLog(); err != nil {
		log.Fatal(err)
	}
	if err = os.Chmod(filepath.Join(data, "connection.db"), 0600); err != nil {
		log.Fatal(err)
	}
	if device.ID != nil {
		app.deviceID = *device.ID
	}
	app.restartUnlinked = func(id types.JID) error {
		// LoggedOut is dispatched alongside whatsmeow's Store.Delete. Use
		// the saved ID so either deletion order commits the same result.
		if !id.IsEmpty() {
			if err := container.DeleteDevice(context.Background(), &store.Device{ID: &id}); err != nil {
				return err
			}
		}
		os.Exit(revokedSessionExitCode)
		return nil
	}
	go app.runHistoryQueue()

	app.cli = whatsmeow.NewClient(device, waLog.Stdout("idkchat", "WARN", false))
	app.cli.AutomaticMessageRerequestFromPhone = true
	app.cli.EnableAutoReconnect = true
	app.cli.InitialAutoReconnect = true
	if err := app.openHistory(); err != nil {
		log.Printf("historial: %v", err)
	}
	app.cli.AddEventHandler(app.event)
	go func() {
		ticker := time.NewTicker(5 * time.Second)
		defer ticker.Stop()
		for now := range ticker.C {
			app.mu.Lock()
			app.pruneStatusesLocked(now)
			app.pruneMessagesLocked(now)
			app.mu.Unlock()
		}
	}()
	if app.linked && !app.lastConnectionLocked().Paused {
		if err = app.cli.Connect(); err != nil {
			log.Println("Conexión inicial:", err)
		}
	}
	defer app.cli.Disconnect()
	mux := http.NewServeMux()
	respond := func(w http.ResponseWriter, v any) {
		w.Header().Set("Content-Type", "application/json")
		w.Header().Set("Cache-Control", "no-store")
		_ = json.NewEncoder(w).Encode(v)
	}
	app.registerConnection(mux, respond)
	mux.HandleFunc("/status", func(w http.ResponseWriter, r *http.Request) {
		app.mu.RLock()
		defer app.mu.RUnlock()
		respond(w, map[string]any{"connectionLog": app.connectionLog, "connection": app.lastConnectionLocked(), "syncQueueSupported": true, "syncQueue": app.syncQueue.snapshot(), "readingPositionSupported": true, "retryTextSupported": true, "linked": app.linked, "connected": app.connected, "pairing": app.pairing, "code": app.code, "error": app.errs, "statusPublishSupported": true, "prioritySupported": true, "replySupported": true, "basicSupported": true, "clientFeaturesSupported": true, "accountMediaChannelsSupported": true, "messageToolsSupported": true, "sectionsSupported": true, "statusActionsSupported": true, "groupStatusActionsSupported": true, "stickersMentionsSupported": true, "historySupported": true, "ephemeralReceiveSupported": true, "statusSyncSupported": true, "historyBatches": app.historyBatches, "historyReceived": app.historyReceived, "historyLast": app.historyLast})
	})
	mux.HandleFunc("/messages", func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Query().Get("focus") == "1" {
			chat := r.URL.Query().Get("chat")
			if chat == "" {
				app.syncQueue.setFocus("")
			} else if j, e := types.ParseJID(chat); e == nil && chatAllowed(j) {
				app.syncQueue.setFocus(j.String())
			}
		}
		app.mu.RLock()
		defer app.mu.RUnlock()
		chat := r.URL.Query().Get("chat")
		limit := 300
		if n, e := strconv.Atoi(r.URL.Query().Get("limit")); e == nil && n > 0 {
			limit = min(historyViewLimit, n)
		}
		out, err := app.historyViewLocked(chat, limit)
		if err != nil {
			log.Printf("historial: consulta fallida: %v", err)
			http.Error(w, "No se pudo leer el historial", 500)
			return
		}
		respond(w, out)
	})
	mux.HandleFunc("/chats", func(w http.ResponseWriter, r *http.Request) {
		app.mu.RLock()
		names := make(map[string]string, len(app.names))
		for k, v := range app.names {
			names[k] = v
		}
		app.mu.RUnlock()
		respond(w, names)
	})
	mux.HandleFunc("/pair", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "method", 405)
			return
		}
		var p struct {
			Phone string `json:"phone"`
		}
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&p) != nil {
			http.Error(w, "json", 400)
			return
		}
		phone := regexp.MustCompile(`\D`).ReplaceAllString(p.Phone, "")
		if len(phone) < 8 || len(phone) > 15 {
			http.Error(w, "Número internacional inválido", 400)
			return
		}
		app.mu.Lock()
		if app.lastConnectionLocked().Paused {
			app.mu.Unlock()
			http.Error(w, "Conexión en pausa. Consulta el diagnóstico.", 409)
			return
		}
		if app.linked || app.pairing {
			app.mu.Unlock()
			http.Error(w, "Sesión vinculada o emparejamiento activo", 409)
			return
		}
		app.pairing = true
		app.code = ""
		app.errs = ""
		app.mu.Unlock()
		go func() {
			ctx, cancel := context.WithTimeout(context.Background(), 90*time.Second)
			defer cancel()
			app.mu.RLock()
			revoked, id := app.revoked, app.deviceID
			app.mu.RUnlock()
			if revoked {
				app.resetRevokedSession(id)
				return
			}
			if !app.cli.IsConnected() {
				if e := app.cli.Connect(); e != nil {
					app.fail(e)
					return
				}
			}
			// PairPhone usa un codigo de telefono, nunca un QR visible para el usuario.
			// Tras Connect, deja que WhatsApp termine de preparar la sesion anonima.
			select {
			case <-ctx.Done():
				app.fail(ctx.Err())
				return
			case <-time.After(time.Second):
			}
			// La identidad del cliente debe seguir la convencion de navegador/SO.
			// El nombre comercial IDKChat se conserva en la interfaz local.
			app.mu.RLock()
			allowed := app.pairing && !app.lastConnectionLocked().Paused && !app.revoked
			app.mu.RUnlock()
			if !allowed {
				return
			}
			code, e := app.cli.PairPhone(ctx, phone, true, whatsmeow.PairClientChrome, "Chrome (Linux)")
			if e != nil {
				log.Printf("No se pudo solicitar el codigo de vinculacion: %v", e)
				app.fail(fmt.Errorf("WhatsApp rechazo la solicitud de codigo. Comprueba la conexion y vuelve a intentarlo"))
				return
			}
			app.mu.Lock()
			if !app.linked && !app.lastConnectionLocked().Paused {
				app.code = code
				app.errs = ""
			}
			app.mu.Unlock()
			time.AfterFunc(3*time.Minute, func() {
				app.mu.Lock()
				defer app.mu.Unlock()
				if !app.linked && app.code == code {
					app.code = ""
					app.pairing = false
					app.errs = "El código caducó. Solicita uno nuevo."
				}
			})
		}()
		respond(w, map[string]any{"started": true})
	})
	mux.HandleFunc("/send", func(w http.ResponseWriter, r *http.Request) {
		if r.Method != "POST" {
			http.Error(w, "method", 405)
			return
		}
		var p struct {
			Chat       string   `json:"chat"`
			Text       string   `json:"text"`
			ReplyTo    string   `json:"replyTo,omitempty"`
			Mentions   []string `json:"mentions,omitempty"`
			MentionAll bool     `json:"mentionAll,omitempty"`
			ClientID   string   `json:"clientId,omitempty"`
		}
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 32768)).Decode(&p) != nil {
			http.Error(w, "json", 400)
			return
		}
		if strings.TrimSpace(p.Text) == "" || len(p.Text) > 8000 {
			http.Error(w, "texto inválido", 400)
			return
		}
		jid, e := types.ParseJID(p.Chat)
		if e != nil || (jid.Server != "s.whatsapp.net" && jid.Server != "g.us" && jid.Server != "lid") {
			http.Error(w, "chat inválido", 400)
			return
		}
		if !app.canSend() {
			http.Error(w, "no conectado", 409)
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 20*time.Second)
		defer cancel()
		outgoing, e := app.buildReply(jid.String(), p.ReplyTo, p.Text)
		if e != nil {
			http.Error(w, e.Error(), 409)
			return
		}
		if p.MentionAll {
			if jid.Server != types.GroupServer || len(p.Mentions) != 0 {
				http.Error(w, "Mención general inválida", 400)
				return
			}
			group, err := app.cli.GetGroupInfo(ctx, jid)
			if err != nil || group == nil {
				http.Error(w, "No se pudo verificar el grupo", 502)
				return
			}
			if !app.isGroupAdmin(group) {
				http.Error(w, "Solo administradores pueden mencionar a todos", 403)
				return
			}
			ids := allGroupMentions(group.Participants)
			if len(ids) == 0 {
				http.Error(w, "Grupo sin participantes disponibles", 409)
				return
			}
			applyMentions(outgoing, p.Text, ids)
		} else if len(p.Mentions) > 0 {
			if len(p.Mentions) > 50 || jid.Server != types.GroupServer {
				http.Error(w, "Menciones inválidas", 400)
				return
			}
			members, err := app.groupMembers(ctx, jid)
			if err != nil {
				http.Error(w, "No se pudieron verificar las menciones", 502)
				return
			}
			ids, err := checkedMentions(p.Text, p.Mentions, members)
			if err != nil {
				http.Error(w, err.Error(), 400)
				return
			}
			applyMentions(outgoing, p.Text, ids)
		}
		addLink(outgoing, p.Text)
		app.prepareTimed(ctx, jid, outgoing)
		var result whatsmeow.SendResponse
		if p.ClientID != "" {
			if matched, _ := regexp.MatchString(`^[A-F0-9]{32}$`, p.ClientID); !matched {
				http.Error(w, "Identificador inválido", 400)
				return
			}
			if existing, ok := app.lookup(jid.String(), p.ClientID); ok && existing.Mine {
				respond(w, map[string]any{"sent": true})
				return
			}
			result, e = app.cli.SendMessage(ctx, jid, outgoing, whatsmeow.SendRequestExtra{ID: types.MessageID(p.ClientID)})
		} else {
			result, e = app.cli.SendMessage(ctx, jid, outgoing)
		}
		if e != nil {
			http.Error(w, "envío fallido", 502)
			return
		}
		sender := ""
		if app.cli.Store.ID != nil {
			sender = app.cli.Store.ID.ToNonAD().String()
		}
		if jid.Server == types.HiddenUserServer && !app.cli.Store.LID.IsEmpty() {
			sender = app.cli.Store.LID.ToNonAD().String()
		}
		local := Msg{ID: string(result.ID), Chat: jid.String(), Sender: sender, Text: p.Text, Kind: "text", Advanced: decodeAdvanced(outgoing), localEcho: true, Mine: true, Time: time.Now().Unix()}
		local.ExpiresAt = messageExpiry(outgoing, local.Time)
		local.Link = messageLink(outgoing, p.Text)
		if local.ExpiresAt > 0 {
			if local.Advanced == nil {
				local.Advanced = &AdvancedMetadata{}
			}
			local.Advanced.Ephemeral = true
		}
		app.push(local)
		respond(w, map[string]any{"sent": true})
	})
	app.registerPriority(mux, respond)
	app.registerClientFeatures(mux, respond)
	app.registerAccountMediaChannels(mux, respond)
	app.registerCommunityStudio(mux, respond)
	app.registerHistory(mux, respond)
	app.registerBasic(mux, respond)
	app.registerMessageTools(mux, respond)
	app.registerStickerMentions(mux, respond)
	app.registerSections(mux, respond)
	app.registerStatusActions(mux, respond)
	app.registerStatusSync(mux, respond)
	app.registerStatusPublish(mux, respond)
	listener, e := net.Listen("tcp", "127.0.0.1:0")
	if e != nil {
		log.Fatal(e)
	}
	srv := &http.Server{Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("X-IDKChat-Token") != token {
			http.Error(w, "unauthorized", 401)
			return
		}
		if r.Header.Get("Origin") != "" {
			http.Error(w, "cross-origin denied", 403)
			return
		}
		mux.ServeHTTP(w, r)
	}), ReadHeaderTimeout: 4 * time.Second}
	fmt.Printf("IDKCHAT_PORT=%d\n", listener.Addr().(*net.TCPAddr).Port)
	if e := srv.Serve(listener); !errors.Is(e, http.ErrServerClosed) {
		log.Fatal(e)
	}
}
func (a *App) resetRevokedSession(id types.JID) {
	if a.restartUnlinked != nil {
		if err := a.restartUnlinked(id); err != nil {
			log.Printf("No se pudo limpiar la sesión desvinculada: %v", err)
			a.fail(errors.New("No se pudo limpiar la sesión anterior. Solicita el código para reintentar."))
		}
	}
}

func (a *App) fail(err error) {
	if errors.Is(err, store.ErrDeviceDeleted) {
		a.mu.Lock()
		if !a.revoked {
			a.connectionLocked("El dispositivo local ya fue eliminado", "Esperando vinculación manual", false, 0)
		}
		a.revoked = true
		id := a.deviceID
		a.mu.Unlock()
		a.resetRevokedSession(id)
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	a.errs = err.Error()
	a.pairing = false
}
