# Decisions: builder-shell

Step 1 of the notch plan: triggers and the wake word.

- fn alone is Dictation mode, fn and Control is Agent mode. Reason: the owner's words; Control is reported by the existing key tap in both orders, so only the routing changed.
- Control pressed after fn, during a dictation, switches that whole session to Agent mode; releasing Control changes nothing, releasing fn ends it and sends the request. Reason: fingers seldom land at the same moment, and it matches "Hey Flow" switching a session.
- Control pressed mid-hold sends everything said in the session to Flow (no split). Reason: in practice it comes within a moment of fn; to keep dictated words, say "Hey Flow" instead, which splits.
- The modifier routing lives in `flowship_core::bindings::modifier_function` (primary and secondary modifier, platform-neutral). Reason: Windows (Step 10) maps its own keys to the same two modes.
- Voice edits move from fn and Control to fn and Option on a Mac; the Mac key tap now reports Option (`OptionWithTrigger`). Reason: Control is Agent mode now, and the existing "fn + Option" setting never worked because the tap only watched Control.
- A user who sets voice edits to Control gets voice edits there and no Agent key. Reason: their explicit choice wins; the Keyboard settings say so.
- The default fn and A for Flow is removed for new installs, and once for earlier installs when it was the unconfirmed default. A key the user added stays. Reason: one key per mode, and fn and A is a macOS shortcut (focus the Dock).
- Earlier installs migrate once (`Settings::agent_keys_v1`): voice edits Control to Option on a Mac. Option and Off stay. Reason: the brief makes these keys the defaults for existing users unless they chose their own; a saved Control cannot be told from the old default, so it moves.
- Windows keeps Alt for voice edits and gets no Agent key yet. Reason: Step 10 sets Windows keys; Windows behavior does not change now.
- "Hey Flow" switches live: each live pass is checked with the same careful rules as before (`wake::heard_live` uses `find_wake`), so talking about the wake word never switches. Reason: a stray switch would send dictation to Flow.
- After a live switch, the final words decide the split (`wake::after_switch`): careful rules first, then the wake word anywhere, then everything as the request. Reason: the final pass may write words differently from the live pass, and the person saw Agent mode start.
- Hands-free dictation stays hands-free after "Hey Flow" (tap to finish) and only the popup says Flow is listening. Reason: making it a hold-mode Agent session would end it on the next key up it never gets.
- Without live words (setting off, or a small Mac) there is no live switch; the existing release-time split gives the same result. Reason: no extra recognizer pass on small Macs.
