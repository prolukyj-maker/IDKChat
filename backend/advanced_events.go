package main

import "strings"

// applyAdvanced applies mutations to the in-memory message snapshot. Events
// also remain representable as ordinary messages when their target is absent.
// Caller holds a.mu.
func (a *App) applyAdvanced(m Msg) bool {
	adv := m.Advanced
	if adv == nil {
		return false
	}
	if adv.Reaction != nil && adv.Reaction.TargetID != "" {
		for i := len(a.msgs) - 1; i >= 0; i-- {
			target := &a.msgs[i]
			if target.Chat != m.Chat || target.ID != adv.Reaction.TargetID {
				continue
			}
			if target.Reactions == nil {
				target.Reactions = map[string]int{}
			}
			// Preserve individual actor state to handle removals correctly.
			if a.reactionActors == nil {
				a.reactionActors = make(map[string]map[string]string)
			}
			key := m.Chat + "|" + target.ID
			if a.reactionActors[key] == nil {
				a.reactionActors[key] = map[string]string{}
			}
			actor := m.Sender
			if m.Mine {
				actor = "self"
			}
			if actor == "" {
				actor = adv.Reaction.Actor
			}
			if actor == "" {
				break
			}
			if old := a.reactionActors[key][actor]; old != "" {
				if target.Reactions[old] <= 1 {
					delete(target.Reactions, old)
				} else {
					target.Reactions[old]--
				}
			}
			delete(a.reactionActors[key], actor)
			if emoji := adv.Reaction.Emoji; emoji != "" {
				a.reactionActors[key][actor] = emoji
				target.Reactions[emoji]++
			}
			return true
		}
	}
	if adv.Deleted && adv.DeleteTarget != "" {
		for i := len(a.msgs) - 1; i >= 0; i-- {
			target := &a.msgs[i]
			if target.Chat == m.Chat && target.ID == adv.DeleteTarget {
				target.Kind = "deleted"
				target.Text = "Este mensaje fue eliminado"
				target.Rich = ""
				target.RichNative = nil
				target.RichKind = ""
				target.raw = nil
				target.Media = nil
				target.Advanced = &AdvancedMetadata{Deleted: true, Ephemeral: target.ExpiresAt > 0}
				target.Reactions = nil
				return true
			}
		}
	}
	if adv.Edited && adv.EditTarget != "" {
		for i := len(a.msgs) - 1; i >= 0; i-- {
			target := &a.msgs[i]
			if target.Chat == m.Chat && target.ID == adv.EditTarget {
				if hiddenMessage(*target) || hiddenMessage(m) {
					return true
				}
				target.Text = m.Text
				target.Kind = m.Kind
				target.Rich = m.Rich
				target.RichNative = m.RichNative
				target.RichKind = m.RichKind
				target.raw = m.raw
				target.Media = m.Media
				if target.Advanced == nil {
					target.Advanced = &AdvancedMetadata{}
				}
				target.Advanced.Edited = true
				return true
			}
		}
	}
	// Unknown edits and revocations should not reveal raw protocol identifiers.
	if adv.Deleted && adv.DeleteTarget != "" {
		return true
	}
	if adv.Reaction != nil && adv.Reaction.TargetID != "" {
		return true
	}
	if adv.Edited && adv.EditTarget != "" && strings.TrimSpace(m.Text) == "" {
		return true
	}
	return false
}
