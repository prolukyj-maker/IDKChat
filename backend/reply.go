package main

import (
	"errors"
	"strings"

	"go.mau.fi/whatsmeow/proto/waE2E"
	"go.mau.fi/whatsmeow/types"
	"google.golang.org/protobuf/proto"
)

// buildReply resolves the target exclusively from the selected conversation.
// The client supplies only a message ID, never an arbitrary participant or payload.
func (a *App) buildReply(chat, id, text string) (*waE2E.Message, error) {
	if id == "" {
		return &waE2E.Message{Conversation: proto.String(text)}, nil
	}
	if m, ok := a.lookup(chat, id); ok {
		if m.Kind == "deleted" || m.Kind == "protocol" || m.Kind == "reaction" || m.Kind == "poll_update" || (m.Advanced != nil && m.Advanced.Deleted) {
			return nil, errors.New("Este mensaje ya no se puede citar")
		}
		sender, err := types.ParseJID(m.Sender)
		if err != nil || sender.User == "" || (sender.Server != types.DefaultUserServer && sender.Server != types.HiddenUserServer) {
			return nil, errors.New("No se pudo identificar al autor del mensaje")
		}
		preview := m.Text
		// Never copy temporary/view-once content or media keys into a new message.
		if m.Advanced != nil && (m.Advanced.ViewOnce || m.Advanced.Ephemeral) {
			preview = "Mensaje temporal"
		}
		if strings.TrimSpace(preview) == "" {
			preview = "Mensaje"
		}
		// For non-text messages the quote is a safe textual preview; the stanza ID
		// still references the original message, without resending its attachment.
		return &waE2E.Message{ExtendedTextMessage: &waE2E.ExtendedTextMessage{
			Text: proto.String(text), ContextInfo: &waE2E.ContextInfo{
				StanzaID: proto.String(m.ID), Participant: proto.String(sender.ToNonAD().String()),
				QuotedMessage: &waE2E.Message{Conversation: proto.String(shorten(preview, 1000))},
			},
		}}, nil
	}
	return nil, errors.New("El mensaje citado ya no está disponible en el chat")
}
