# Wispr Flow (macOS) dictation core: behavior-level teardown for FlowShip parity

> Research date: 2026-12-02. Tag key: **[verified]** = stated in an official or primary Wispr source (help center at docs.wisprflow.ai, the wisprflow.ai changelog, blog or research pages); **[inferred]** = taken from third-party or secondary sources, or from my own reasoning (the reason is given).
>
> **Dating:** docs.wisprflow.ai articles show only relative stamps ("Last updated N days ago"). Every help-center article cited here showed a stamp between 1 day and about 1 month old when fetched on 2026-12-02, so they describe roughly Nov 2026 behavior unless flagged as legacy. The changelog (wisprflow.ai/whats-new) has absolute dates; its newest entry is Nov 27, 2026.
>
> **Wording:** Notice and UI text is paraphrased on purpose, because FlowShip must write its own copy, sounds and assets. Verbatim text is limited to names of controls and settings that are needed to map structure.
>
> **Indirect sources:** A few facts could only be reached through search-engine summaries, because the target page returned 403 or 404 or is JS-only. Those facts are flagged.

## 1. What exactly happens, step by step and with timings, from pressing Fn to text appearing, and in each cancel/error path?

### Takeaway
Push-to-talk is a hold-gesture state machine built around **0.5 s thresholds**:
- **Normal path:** hold Fn, the mic opens, the start sound plays and the Flow bar shows a waveform. Release after at least 0.5 s while Flow is listening, and the text is processed and pasted through the clipboard into whatever field is focused at that moment.
- **Short release:** releasing in under 0.5 s opens a further about 0.5 s window. A second press in that window converts to hands-free; otherwise the dictation is cancelled.
- **Interrupted start:** extra recognized shortcut keys in the first 1 s cancel the dictation.
- **Esc:** cancels with a short-lived Undo that re-transcribes the saved audio.
- **Failures:** every failure path keeps audio of at least 0.5 s for Retry or Recover, for up to 14 days.

### Cited Findings

**Happy path (push-to-talk)**
1. The user clicks into a text field so the cursor is visible, then presses and holds the push-to-talk shortcut (default Fn) and speaks. [verified] — [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation)
2. The start sound plays once the microphone is actually recording, not on key-down. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)
3. The docs tell users to wait for the Flow bar's waveform to show that recording has started before speaking. No mic-startup duration is published. [verified] — [Why your dictation was cancelled: tap vs. hold](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)
4. Older help-center wording, quoted by a third-party UX reference dated 2026-05-03, told users to start speaking when they hear a ping or see white bars moving. [inferred — a secondary quote of an older official page; the old docs URL now returns 404] — [Wispr Flow UX Reference (third-party)](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)
5. When Fn alone is bound, Flow prevents Fn's usual macOS system action. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
6. Releasing after 0.5 s while Flow is listening stops and transcribes normally. Releasing after 0.5 s but before the mic has started still cancels. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
7. After release, the Flow bar shows a processing state. The bar is described as showing resting, recording or processing status. [verified] — [Move and Dock the Flow Bar on Desktop](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
8. The official latency target (Sept 2025) is full transcription plus LLM formatting within 700 ms of the user stopping speaking. [verified] — [Technical challenges and breakthroughs behind Flow](https://wisprflow.ai/post/technical-challenges)
9. The text goes into the field that is focused at that moment. Desktop insertion briefly uses the clipboard and then restores the previous clipboard. [verified] — [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation)
10. On Mac, Flow waits up to about 1 s for the target app to take the pasted text, and restores the saved clipboard about 0.5 s after the app takes it. [verified] — [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation)
11. A paste sound is part of Flow's sound set (listed alongside start and stop sounds). [verified] — [Using Wispr Flow Discreetly: Microphone Guide](https://docs.wisprflow.ai/articles/9192039587-using-wispr-flow-discreetly-microphone-guide)
12. Very long dictations can stay in processing for up to 5 minutes. [verified] — [Fix text not pasting after dictation](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
13. There is no overlap or queueing. A new dictation can't start while the previous one is starting, stopping, processing or retrying. A press during that time shows a "Flow was processing your last transcript" notice for 6 s that names the cancel shortcut, and a press within 0.5 s of the previous action may show no notice. [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation); [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes)
14. Shortcuts are ignored while Flow is stopping, processing, retrying or testing the microphone. Rapid repeat presses may produce no notice. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)

**Accidental-trigger guards (tap vs. hold, interrupted starts)**
- **Tap:** releasing within 0.5 s makes Flow wait about another 0.5 s for a second press, which would start hands-free. Without one, Flow cancels and nothing is pasted. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Don't-tap reminder:** a notice tells the user to hold the shortcut, not tap it, and to release to see text. It shows for 6 s and may play an alert sound. It appears at most twice a day and stops for good once the account's lifetime dictated words exceed 50,000. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Interrupted start:** during the first 1 s of a push-to-talk hold, an extra key that completes a recognized non-Flow shortcut cancels the dictation.
  - If the combination matches a Flow action, that action runs instead.
  - Ordinary typing does not cancel.
  - The rule doesn't apply to hands-free or to keys pressed after 1 s.
  - [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows); [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation)
- **Fn combinations:**
  - Fn with arrows, Home, End, Page Up/Down, Backspace or F1–F12 cancels silently.
  - Other Fn combinations (for example Fn plus a letter) show a "Dictation cancelled" card. The card explains that another key was pressed while starting, has no buttons and no sound, shows for 6 s, and appears at most once per 60 s.
  - [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)
- **Conflicting-app detection:** if Granola's voice typing starts listening during a Flow dictation, so one press dictates twice, Flow shows a notice with a button to Granola's settings. Limits: one per dictation, three per app per day, auto-close after 60 s. This happens most often with Fn alone on Mac. [verified] — [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Turning reminders off:** these reminders can be turned off with Settings → System → Notifications → `Suggestions` (on by default). Cancellation behavior doesn't change. Critical microphone and permission alerts can't be muted this way. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Customize notification preferences](https://docs.wisprflow.ai/articles/2250194357-customize-notification-preferences-by-category)
- **When reminders are withheld:** before setup finishes, while the Instruct chat panel is open, or while another message occupies the notification area. [verified] — [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Stuck-key watchdog:** Flow clears keys still reported as held after more than 10 s. Automatic recovery after a long hold can take about 10–15 s. [verified] — [Fix Flow shortcuts blocked by macOS Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input); [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)

**Cancel paths**
- **Esc:** Esc (the default Cancel shortcut, also called the "Dismiss" shortcut) cancels recording or processing. It works even when other keys are held. It has been fully rebindable since v1.4.661 (Mar 31, 2026). [verified] — [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows); [What's new](https://wisprflow.ai/whats-new)
- **Esc is swallowed only during dictation:** on Mac, Flow withholds Esc from the frontmost app only while dictating, so it dismisses Flow rather than reaching the app. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Feedback after cancel:** normally a silent "Transcript cancelled" card offers **Undo** for 3 s. For a user's first few cancels, a card about recovering the cancelled transcript offers **Undo** and **Open History** for 8 s (at most 3 times in total, at most once a day). [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)
- **Undo:** re-transcribes the saved audio and pastes the result. Recordings under 0.5 s aren't saved and can't be recovered. Neither can audio covered by an enterprise no-audio-storage policy. Desktop cancellations with under 0.5 s of audio are not saved to History. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation)
- **No cancel button for plain push-to-talk:** the Flow bar shows no stop or cancel button while holding, so cancel is keyboard-only. Cancelling via the settings button ends dictation with no card. [verified] — [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation); [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)
- **Paste last transcript during processing:** this cancels the in-flight transcription first. [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation); [Retry and recover a failed transcription](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions)

**Error paths**
- **No audio in a dictation of at least 0.5 s:** a card names the selected mic, or says "your microphone" if none is selected, and offers **Select microphone** and **Troubleshoot**. Nothing is transcribed or pasted. Under 0.5 s with no audio, the hold reminder may show instead. [verified] — [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Release-time mute warnings:** these ask whether the mic is muted or say Flow couldn't hear the user, and offer the same two buttons. If no sound was captured, nothing is sent for transcription. [verified] — [Fix a microphone that is silent or unavailable](https://docs.wisprflow.ai/articles/4351452717-troubleshooting-mic-issues)
- **Live silence warnings:** complete silence after speech triggers a "no audio received" warning at 5 s and a "microphone not working" warning at 15 s. Both clear when audio returns. Faint or noise-suppressed pauses don't trigger them. [verified] — [Fix a microphone that is silent or unavailable](https://docs.wisprflow.ai/articles/4351452717-troubleshooting-mic-issues)
- **Immediate no-sound warning:** since Oct 9, 2026, Flow warns right away if the mic registers no sound when dictation starts. [verified] — [What's new](https://wisprflow.ai/whats-new)
- **Mic access stall:** if mic access stalls for 8 s, an "unable to access mic" card appears with **Restart App**. "Flow is getting audio ready" can also cancel an attempt. [verified] — [Fix a microphone that is silent or unavailable](https://docs.wisprflow.ai/articles/4351452717-troubleshooting-mic-issues); [Fix missing first words](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions)
- **Mic unplugged mid-dictation:**
  - Dictation stops with a "Microphone disconnected" message. **Insert** on that message recovers text recorded before the disconnect.
  - Plugging in a higher-priority mic mid-dictation doesn't interrupt; Flow uses it next time.
  - Opening the mic test ends an active dictation.
  - [verified] — [Fix a microphone that is silent or unavailable](https://docs.wisprflow.ai/articles/4351452717-troubleshooting-mic-issues); [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation); [Fix missing first words](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions)
- **No internet:** a silent notice asks whether the internet is connected and lasts 6 s. Transcription requires an internet connection; Wispr Flow has no offline mode. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [What is Wispr Flow?](https://docs.wisprflow.ai/articles/2772472373-what-is-flow)
- **Transcription failure:**
  - A notification offers **Retry**, which retries and pastes, and **Open History**.
  - A "Something's not right" notice with **Retry** signals a failure or stall.
  - "Taking longer than usual…" appears when processing stalls or produces no text.
  - [verified] — [Retry and recover a failed transcription](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions); [Fix slow or failed transcription](https://docs.wisprflow.ai/articles/4984532368-fix-taking-longer-than-usual-and-transcription-errors)
- **Stalled stop:** if stopping stalls at the end of a session, Flow cancels the dictation and shows a transcription-error notice instead of pasting. [verified] — [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes)
- **Quit or restart mid-dictation:** the audio is saved automatically (since v1.5.113, May 1, 2026). [verified] — [What's new](https://wisprflow.ai/whats-new)
- **Session length:**
  - At 19 minutes a sound plays and a notice near the Flow bar warns that less than a minute remains.
  - At 20 minutes recording ends, the audio is transcribed rather than discarded, and **Recover text** is offered for 10 s.
  - A backstop stop happens at about 21 minutes if recording somehow continues.
  - [verified] — [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes); [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)

**Hands-free path**
- **Start:** use the hands-free shortcut (default Fn+Space), double-tap push-to-talk with the second press within 0.5 s of the original start, or click the resting Flow bar. Speak after the start sound. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)
- **Stop and paste:** press the hands-free shortcut again (or press push-to-talk again for a double-tap start), or click the stop (■) icon on the Flow bar. The transcript pastes into the active field. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Cancel:** click **X** on the Flow bar or press Esc. The cancellation notice offers **Undo**. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)
- **Accidental-start guard:** pressing the hands-free shortcut or clicking the bar again within 0.5 s of starting cancels instead of pasting, and can show the hold reminder. A third quick push-to-talk press within that initial 0.5 s cancels silently. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Auto-end:** Flow ends the session when no audio is detected; nothing is pasted if there was no audio. A microphone failure also ends the session. No silence threshold is published. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)
- **Under Secure Event Input:** double-pressing Fn within 500 ms still starts hands-free even when Fn+Space is blocked. [verified] — [Fix Flow shortcuts blocked by macOS Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input)

### Inferences
- [inferred] **State machine for FlowShip**, derived from the thresholds above:

  | From state | Event | Next state / action |
  |---|---|---|
  | `idle` | push-to-talk down | `arming`: start capture now; play start sound and show waveform only once audio frames arrive (`recording`) |
  | `recording` | up at 0.5 s or later, mic live | `processing` |
  | `arming` or `recording` | up before 0.5 s | `tap_pending` (0.5 s timer) |
  | `tap_pending` | second press | `handsfree` |
  | `tap_pending` | timer expires | `cancelled` (no paste); rate-limited hold reminder |
  | `arming` | up at 0.5 s or later, mic not ready | `cancelled` |
  | `recording` | recognized other shortcut within 1 s of key-down | `cancelled` |
  | `handsfree` | toggle or click within 0.5 s of start, or third press | `cancelled` |
  | `handsfree` | toggle shortcut, ■, silence or limit | `processing` |
  | any active state | Esc | `cancelled` with 3 s Undo |
  | `processing` | done | `inserting`, then `idle` |

  Basis: the "release after 0.5 s but before the mic has started still cancels" rule ([source](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)) implies capture starts at key-down, mic readiness is asynchronous, and the 0.5 s timer runs from key-down.
- [inferred] **Persist audio before transcribing.** Undo after cancel and Retry from History mean every dictation of at least 0.5 s must be written to local storage before or while it is transcribed, including cancelled ones. A local-first clone gets this almost for free (WAV in the app-data dir, 14-day pruning). Basis: [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts), [Retry and recover](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions).
- [inferred] **Swallow Esc only while active.** Withholding Esc only during dictation implies a global CGEventTap that returns NULL for Esc key events only while state ≠ idle, and passes them through otherwise. Fn suppression needs the same tap on flagsChanged events. Basis: [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts).
- [inferred] **Stop sound only if the start sound played.** One search-engine summary attributed this to the Wispr docs, but I could not find it on a fetched page. It is consistent with the start sound being gated on the mic recording ([Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)).
- [inferred] **Map cloud error paths to local failures.** For a local-first clone, Wispr's network error paths (no internet, server busy) become model-not-loaded, out-of-memory or inference-timeout paths, but the UX contract should stay the same: keep the audio, offer Retry, never lose text. Wispr's retry-time estimate of about 4 s per minute of audio for recordings over 2 minutes is a useful upper bound for the progress UI ([Retry and recover](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions)).

### Gaps
- No published time from key-down to mic-ready, and no exact rule for whether the 0.5 s tap threshold is measured from key-down or from mic-ready. The docs only say to wait for the waveform.
- No published silence threshold for hands-free auto-end. The 5 s and 15 s values are warnings, not stops.
- No published Flow-bar animation durations, processing-indicator design, or exact moment the stop sound fires on release.
- I could not confirm whether a distinct cancel sound plays on Mac. The documented "no sound on cancel" note is iOS-specific.

## 2. What are all default shortcuts and their configurable alternatives?

### Takeaway
Defaults on a Mac with an Apple Fn key are:
- **Fn hold:** push-to-talk.
- **Fn+Space, or double-tap Fn:** hands-free.
- **Fn+Ctrl:** Command Mode.
- **Ctrl+Cmd+V:** paste last transcript.
- **Ctrl+Cmd+C:** copy last transcript.
- **Esc:** cancel.
- **Opt+S:** Scratchpad.

Macs without an Apple Fn key get Ctrl+Opt, Ctrl+Opt+Space and Cmd+Ctrl+Opt instead. Every action can be rebound (up to 4 bindings per action; Cancel allows only 1). A binding has at most 3 keys and needs a modifier or a non-primary mouse button; modifier-only bindings and Caps Lock (push-to-talk and hands-free only) are allowed. Bindings are stored per device.

### Cited Findings

**Default bindings**

| Action | Mac with Apple Fn key | Mac without Fn key | Windows (context only) | Tag / source |
|---|---|---|---|---|
| Push to talk (hold) | Fn | Ctrl+Opt | Ctrl+Win | [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide) |
| Hands-free toggle | Fn+Space (also double-tap Fn) | Ctrl+Opt+Space | Ctrl+Win+Space | [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free) |
| Command Mode (hold) | Fn+Ctrl | Cmd+Ctrl+Opt | Ctrl+Win+Alt | [verified] — [How to use Command Mode](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode) |
| Paste last transcript | Ctrl+Cmd+V | (same) | Alt+Shift+Z | [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation) |
| Copy last transcript | Ctrl+Cmd+C | (same) | Alt+Shift+X | [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation) |
| Cancel / Dismiss | Esc | Esc | Esc | [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows) |
| Open Scratchpad | Opt+S | (same) | Win+Alt+S | [verified for Mac] — [What's new (v1.5.113, May 1, 2026)](https://wisprflow.ai/whats-new); [inferred for Windows — third-party] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md) |
| Transform/Polish selected text; View Diff | Fn+P; Fn+D | — | Ctrl+Win+P; Ctrl+Win+D | [inferred — third-party table only] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md). The feature itself ("highlight any text, press a shortcut, and have Flow rewrite it") is [verified] — [What's new](https://wisprflow.ai/whats-new) |

**Fallback detection and fallback behavior**
- **Keyboards without an Apple Fn key:** if onboarding detects no Apple Fn key, Flow assigns Ctrl+Opt hold-to-talk, Ctrl+Opt+Space hands-free and Esc cancel. [verified] — [Fix Flow shortcuts blocked by Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input); [Setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)
- **Legacy docs on external keyboards:** older docs said the Fn key on external or Microsoft keyboards isn't recognized even if the keyboard has one, and recommended setting a new hotkey. [verified — legacy official page, seen only via search snippet; the URL now returns 404; probably 2024–25] — [docs.wisprflow.ai/customize/keyboards (legacy)](https://docs.wisprflow.ai/customize/keyboards)
- **Secure Event Input:** when another app (or a focused password field) holds macOS Secure Event Input, key-based shortcuts stop working, such as Fn+Space, Ctrl+Opt+Space and Esc. Modifier-only holds (Fn, Ctrl+Opt) keep working. Flow shows no alert for this. [verified] — [Fix Flow shortcuts blocked by macOS Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input)
  - Named culprits: Terminal or iTerm2 Secure Keyboard Entry, 1Password, a password field left focused when its window closed, and Flow's own sign-in window.
  - Fixes in order: switch fields or apps, turn off Terminal's Secure Keyboard Entry, quit the app, lock and unlock, log out.

**Customization rules**
- **Where to change shortcuts:**
  - Menu-bar icon → Shortcuts.
  - Settings → General → Shortcuts → Change (Cmd+, opens Settings).
  - Help → Shortcuts.
  - Changes take effect immediately, with no save, discard or undo.
  - "Reset to default" restores platform defaults without confirmation or undo.
  - A "Done" button was added to the dialog in v1.6.580 (Aug 21, 2026).
  - [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts); [What's new](https://wisprflow.ai/whats-new)
- **Storage:** custom shortcuts are saved per device, don't sync across devices, and survive updates. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
- **Bindings per action:** each action allows up to 4 bindings; Cancel allows 1. Push to talk, Command Mode, Paste last, Copy last and Cancel must keep at least one binding; Hands-free can be left empty, and an emptied Hands-free stays removed across restarts. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts); [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)
- **Recording a binding:**
  - Click the binding, or "add", and press the combination.
  - Keyboard bindings save on key release; mouse bindings save on press.
  - Recording ends at the first key release, so the user must hold the modifier, press and release the other key, then release the modifier last.
  - Recording is cancelled by X, Escape alone, or a left or right click.
  - Escape alone saves only on the Cancel row.
  - A "Shortcut saved" confirmation appears.
  - [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
- **Validity rules:**
  - At most 3 keys.
  - Must include a modifier (Ctrl, Cmd, Opt, Shift or Fn on Mac) or a supported mouse button.
  - Standalone letters, numbers and punctuation are not allowed.
  - Left and right versions of the same modifier can't be combined.
  - A shortcut already used by another Flow action is rejected.
  - Reserved system combinations are rejected with a "not allowed" message.
  - A modifier alone (for example Fn) is allowed.
  - Caps Lock alone is allowed only for Push to talk or Hands-free, where it starts dictation instead of toggling caps.
  - [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Reserved on Mac:**
  - Blocked: Cmd+C, V, X, Z, A and Q; Cmd+Tab; Cmd+comma; Cmd+arrows; Ctrl+A, E and K; Ctrl+arrows; Fn+F11; Fn+F12.
  - Not blocked: Cmd+Opt combinations with Space, Esc, D, P, F or arrows, and Opt+Backspace or Delete.
  - [verified] — [Customize keyboard and mouse shortcuts (reserved lists)](https://docs.wisprflow.ai/articles/2612050838-supported-unsupported-keyboard-hotkey-shortcuts)
- **Overlap warning:** if the Hands-free binding is part of the Push-to-talk binding, Flow warns but still saves. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
- **Mac side effects:** Fn alone suppresses its system action, and Esc is withheld from apps only during dictation. A Flow chord such as Ctrl+A+B can block another app's Ctrl+A. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
- **Changelog for shortcuts (v1.4.661, Mar 31, 2026):** Escape became fully rebindable; "Enter" can be assigned to a different key (meaning unclear, see Gaps); and any non-primary mouse button can trigger dictation. The Aug 21, 2026 note says double-tapping push-to-talk "has always" toggled hands-free. [verified] — [What's new](https://wisprflow.ai/whats-new)

**Mouse buttons**
- **Assignable buttons:** middle click, Mouse 4/5, Mouse 6–10 (Mac only) and supported Aux buttons, alone or with modifiers. Left and right click are never assignable. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
- **Eligible devices:** supported Logitech MX models, or recognized mice with more than 3 buttons; Razer, SteelSeries, HyperX, Corsair, generic and Logitech G mice need no companion software. Apple Magic Mouse, trackpads and mice with 3 or fewer buttons are ineligible. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
- **Behavior:** assigned buttons don't reach other apps, and only one mouse shortcut can be held at a time. On Logitech MX, side buttons mapped to swipe gestures in Logi Options+ can't be used and must be set to "No action" or a keystroke first. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)

**Command Mode (a default shortcut adjacent to core dictation)**
- **Gesture:** hold the shortcut, speak, then release; releasing before Flow is listening cancels.
- **Result:** with text selected, Flow replaces the selection; with nothing selected, it inserts drafted text at the cursor. Search commands open Perplexity in the default browser.
- **Plan gate:** requires a paid plan, an active trial or Enterprise. Otherwise the shortcut does nothing, or shows an upgrade error.
- [verified] — [How to use Command Mode](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode)

### Inferences
- [inferred] **Modifier-only and Fn bindings need flags monitoring.** Detecting a Fn-only press (secondary-fn flag) or a Ctrl+Opt chord needs a session event tap on flagsChanged plus keyDown and keyUp. The "interrupted start" rule means the tap must also watch other keyDowns during the first second. Basis: the documented rules above.
- [inferred] **Caps Lock may need Input Monitoring.** Wispr may lean on Input Monitoring or IOHID only for Caps Lock: a search summary claimed the docs make Input Monitoring optional and only for Caps Lock bindings, but no fetched page confirmed it (see section 4 Gaps). Caps Lock is a toggle key at the system level, so intercepting it as hold-to-talk usually needs lower-level HID access. That is why it's plausible.
- [inferred] **Detect the keyboard before suggesting Fn.** Wispr detects "Apple Fn key present" during onboarding. FlowShip should likewise detect it, for example by observing a Fn flags event during the shortcut test or by checking the keyboard vendor, before defaulting to Fn, and fall back to Ctrl+Opt.

### Gaps
- Official default bindings for Transform/Polish and View Diff were not found in first-party docs (third-party only).
- The meaning of "You can now assign Enter to a different key" (Mar 2026) is unclear; it may be an auto-send or "press Enter" feature, not core dictation.
- Whether hold-to-talk on a mouse button follows the same 0.5 s tap and double-tap rules is not stated.

## 3. What are the Flow bar's visual states and interactions?

### Takeaway
The Flow bar is a small floating pill that is always visible at rest by default. It sits on the bottom edge by default and can be dragged and docked to the left or right edge (since Jul 2026); it follows the display the cursor is on and avoids the Dock and menu bar.
- **States:** resting (small), recording (waveform), processing, and hands-free (adds ■ stop and X cancel).
- **Clicks:** clicking the resting bar starts hands-free.
- **Right-click at rest:** opens a menu with "Hide for 1 hour", and per another doc also Paste last transcript.
- **Hiding indefinitely:** a Settings switch.
- **Other controls:** the bar hosts a language picker and a mic switcher, and notification cards and toasts pop near it.

### Cited Findings

**Form and position**
- **Shape and size:** a small floating bubble showing dictation status (resting, recording or processing). Resting is its small size. No pixel dimensions are published. [verified] — [Move and Dock the Flow Bar on Desktop](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Default position:** the bottom edge. Flow remembers the edge the user chooses. [verified] — [Move and Dock the Flow Bar on Desktop](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Horizontal centering:** bottom-center of the screen. [inferred — third-party description, consistent with a reviewer describing a small bar "at the bottom of the screen"] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md); [Podfeet blog (via search summary; the page returned 403 to my fetcher)](https://www.podfeet.com/blog/?p=35585)
- **Moving it (since Jul 9, 2026):** drag the bar, and a full-screen overlay shows bottom, left and right drop zones. Release snaps the bar to the zone nearest the cursor; Escape during the drag cancels. The Jul 2026 changelog notes that on Mac this means the bar no longer sits on top of the Dock (it was previously bottom-only). [verified] — [Move and Dock the Flow Bar on Desktop](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop); [What's new (Jul 9, 2026)](https://wisprflow.ai/whats-new)
- **Mac placement rules:**
  - The bar stays clear of the menu bar and the Dock on whichever edge the Dock is.
  - With the Dock hidden, including in a full-screen Space, it sits at the screen edge, and it returns beside the Dock when leaving full screen.
  - It stays put when switching Spaces or using Cmd+Tab.
  - [verified] — [Move and Dock the Flow Bar on Desktop](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Multiple displays:** the bar follows the display the cursor is on, not the focused window. An open right-click menu closes when the bar changes displays. [verified] — [Move and Dock the Flow Bar on Desktop](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Locked Mac:** dictation, toasts and reminders appear at full size at the login window; after unlock the bar returns to its small size. [verified] — [Move and Dock the Flow Bar on Desktop](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)

**States and the live visualization**
- **Resting:** small. Hovering enlarges it and shows a tooltip telling the user to click or hold their configured shortcut to start dictating. A screenshot caption describes a dark pill with light-colored text. [inferred — single third-party blog seen through a search summary; the page returned 403; possibly pre-2026] — [Podfeet blog](https://www.podfeet.com/blog/?p=35585)
- **Recording:** the bar shows a waveform; users are told to wait for it before speaking. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)
  - Third-party detail: the waveform is a row of white vertical bars that rise and fall with input volume, like a minimal VU meter, and the same meter appears in the onboarding mic test. [inferred — third-party reference quoting older help-center text] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)
- **Processing:** a processing indicator animates, and keeps animating even with Reduce Motion on. [verified] — [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop); [Keyboard navigation and screen reader accessibility](https://docs.wisprflow.ai/articles/3941699399-keyboard-and-screen-reader-accessibility-in-wispr-flow)
- **Hands-free:** the bar shows a stop (■) control and an X cancel control. Plain push-to-talk shows neither. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation)
- **Error:** while an error shows, the right-click menu is unavailable. The visual design of the error state is not documented. [verified] — [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Messages near the bar:**
  - Notices such as the 19-minute warning, cancellation cards and no-textbox cards appear near or above the Flow bar.
  - Compact status notifications show a dismiss button on hover or focus; hovering keeps them on screen.
  - Toasts usually disappear after 3 s, have no close button, and ignore Escape.
  - Labeled toast actions such as Undo are keyboard-operable.
  - [verified] — [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes); [Keyboard navigation and screen reader accessibility](https://docs.wisprflow.ai/articles/3941699399-keyboard-and-screen-reader-accessibility-in-wispr-flow)

**Interactions**
- **Clicks:** clicking the resting bar starts hands-free dictation, and clicking during a held dictation stops it. Clicking again within 0.5 s of a hands-free start cancels it. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts); [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)
- **Right-click:** the menu opens only at rest while hovering the bar. It doesn't open during dictation or processing, while an error shows, or while the bar is hidden.
  - One doc lists "Hide for 1 hour".
  - Another doc says Paste last transcript is also in the "Flow Bar context menu".
  - A 2024 changelog (via search summary; that URL now redirects to wisprflow.ai/whats-new) said right-click offered common settings such as language and microphone.
  - Sources partly conflict on the full menu contents.
  - [verified] — [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop); [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation); [inferred for the 2024 item] — [roadmap changelog (legacy)](https://roadmap.wisprflow.ai/changelog/pointup2-new-flow-bar-flow-pro)
- **Menu accessibility:** the Flow-bar menu's rows can't be reached by keyboard. Submenus open on hover, and clicking outside dismisses the menu but Escape does not. [verified] — [Keyboard navigation and screen reader accessibility](https://docs.wisprflow.ai/articles/3941699399-keyboard-and-screen-reader-accessibility-in-wispr-flow)
- **Controls on the bar:**
  - The bar has a language picker; it is disabled until setup finishes.
  - A mic switcher is on the Flow bar (v1.6.580, Aug 21, 2026), along with support for virtual and routing audio devices.
  - Before setup finishes, only the cancel and confirm buttons respond, and dragging is disabled.
  - [verified] — [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop); [What's new](https://wisprflow.ai/whats-new)

**Hiding and visibility**
- **Permanent hide:** Settings → System → App settings → turn off "Show Flow Bar at all times". [verified] — [Troubleshooting the Flow Bar](https://docs.wisprflow.ai/articles/5002934560-why-is-the-wispr-bar-is-not-appearing-or-disappearing)
- **Temporary hide:** right-click → "Hide for 1 hour". A notification confirms it, and its Undo ends the snooze; the Settings switch then reads "Hidden for one hour". Turning the switch back on clears both kinds of hide immediately. [verified] — [Troubleshooting the Flow Bar](https://docs.wisprflow.ai/articles/5002934560-why-is-the-wispr-bar-is-not-appearing-or-disappearing); [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Hidden at rest:** clicks pass through to the app underneath, yet tooltips can still appear on hover. The menu-bar, Dock and app menus have no show, hide or move controls for the bar. [verified] — [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **When it appears:** after sign-in, setup and app start. An active Notetaker meeting forces it visible. It isn't shown for enterprise IT-admin accounts. [verified] — [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Screen capture:** by default the bar appears in screen shares and screenshots. It is excluded only while a Notetaker meeting is recording, and only if that option is on. [verified] — [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Onboarding introduction:** setup includes a prompt introducing the Flow Bar, advanced with Continue. [verified] — [Keyboard navigation and screen reader accessibility](https://docs.wisprflow.ai/articles/3941699399-keyboard-and-screen-reader-accessibility-in-wispr-flow)
- **Reduce Motion:** Flow follows the system Reduce Motion setting live. Feature-tip movement and resizing stop, but processing indicators, switches and toasts still animate. [verified] — [Keyboard navigation and screen reader accessibility](https://docs.wisprflow.ai/articles/3941699399-keyboard-and-screen-reader-accessibility-in-wispr-flow)

### Inferences
- [inferred] **A non-activating panel.** Clicking the bar starts dictation, but the text must still land in the previously focused field. So the bar must be a non-activating, always-on-top panel that never becomes key or main. In Tauri v2 that means a transparent, undecorated, always-on-top window with focus disabled, converted to an NSPanel with the non-activating style (for example via a panel plugin or a small Objective-C/Swift shim). Basis: [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts), [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation).
- [inferred] **Pass-through when hidden.** "Clicks pass through when hidden at rest" implies toggling ignore-mouse-events on the panel rather than destroying it. The tooltip-on-hover-while-hidden note suggests a hover tracking area remains.
- [inferred] **Placement logic.** "Stays clear of menu bar and Dock" maps to positioning within the screen's visible frame. "Follows the cursor's display" implies polling or observing the mouse location and moving the panel between screens.
- [inferred] **Login-window display.** Showing at the login window while locked likely needs a window that can become visible without login and a high window level. This is a nice-to-have for FlowShip, not core parity.
- [inferred] **Original assets.** For FlowShip, the bar, waveform and icons must be original designs; only the state model is needed for parity.

### Gaps
- Pixel dimensions, corner radius, colors, the enlarged hover size, and the animation durations and easing are not published.
- Whether the bar's layout rotates when docked on the left or right edge is not documented.
- The official hover tooltip text and the complete current right-click menu contents are not confirmed by a primary source (they conflict across pages).
- The visual design of the error state, and how the hands-free controls are laid out (which side X and ■ are on), are not documented.

## 4. What does onboarding ask for, in what order, and how does it handle the Globe key conflict?

### Takeaway
**Onboarding order on Mac:**
1. Install to /Applications.
2. First launch: the menu-bar icon appears and launch at login is enabled.
3. Browser sign-in.
4. Welcome and attribution.
5. Product choice (Dictation, Notetaker or Both).
6. About-you questions and a privacy/training choice.
7. Permissions: Accessibility and Microphone, both required.
8. Mic test.
9. Shortcut test.
10. Languages.
11. Practice dictations, plus app demos that can be skipped.
12. Time-savings screens.
13. The Flow Hub opens.

**Globe key:** current docs show no step that edits macOS "Press 🌐 key to". Instead, Flow suppresses Fn's system action when Fn alone is bound, and swaps in Ctrl+Opt defaults when no Apple Fn key is detected. Legacy Wispr help told users to set the 🌐 key to "Do Nothing".

### Cited Findings

**Install and first launch**
- **Install:** download the Apple Silicon or Intel build (there is no universal build), open the .dmg, and drag the app to Applications. The app must stay directly in /Applications or ~/Applications and must not be renamed or nested. Requires macOS 12 or later. [verified] — [How to install Wispr Flow on Mac](https://docs.wisprflow.ai/articles/7682075140-how-to-install-wispr-flow-on-mac); [Deploy Wispr Flow via MDM](https://docs.wisprflow.ai/articles/9363440133-deploy-wispr-flow-via-mdm)
- **First launch:** the menu-bar icon is placed on the right on fresh installs, launch at login is enabled automatically, and the Permissions page always appears. [verified] — [How to install Wispr Flow on Mac](https://docs.wisprflow.ai/articles/7682075140-how-to-install-wispr-flow-on-mac)

**Setup steps in order**
- **Steps 1–2:**
  1. "Sign in via browser" with Google, Apple, Microsoft, SSO, or email and password.
  2. Welcome screen, which can ask how the user heard about Flow.
  - [verified] — [Set up Wispr Flow for your first dictation](https://docs.wisprflow.ai/articles/3152211871-setup-guide); [Product-aware onboarding](https://docs.wisprflow.ai/articles/5926242953-product-aware-onboarding-choosing-dictation-notetaker-or-both-macos)
- **Steps 3–4:**
  3. Product choice: Dictation, Notetaker or Both. Notetaker needs macOS 13 or later.
  4. About yourself and Privacy. Privacy is a choice between letting data improve the model for everyone or not using it for training; an organization policy can lock it.
  - The setup questions cover typing habits, personal and work use, language, attribution and privacy consent. Answers given on another device can be skipped.
  - [verified] — [Product-aware onboarding](https://docs.wisprflow.ai/articles/5926242953-product-aware-onboarding-choosing-dictation-notetaker-or-both-macos); [Setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)
- **Step 5, Permissions:** Accessibility and Microphone are both required; Continue appears only after both are granted. A meeting-audio row is added for Notetaker and never blocks Continue. [verified] — [How to install Wispr Flow on Mac](https://docs.wisprflow.ai/articles/7682075140-how-to-install-wispr-flow-on-mac); [Product-aware onboarding](https://docs.wisprflow.ai/articles/5926242953-product-aware-onboarding-choosing-dictation-notetaker-or-both-macos)
- **Steps 6–9 (dictation):**
  6. Mic test ("Test your microphone"). The built-in mic is selected by default, "Change microphone" picks another, and built-in or wired mics are recommended over Bluetooth.
  7. Shortcut test. The user presses the displayed keys: fn and fn+Space, or Ctrl+Opt and Ctrl+Opt+Space without an Apple fn key.
  8. Languages. Several can be selected, and this step may come before the shortcut test.
  9. Practice. Hold, speak and release, then try hands-free's tap-to-finish. App demos each have a Skip.
  - Setup ends when the Flow Hub opens.
  - Product-aware onboarding also lists typing questions and time-savings screens among the dictation steps, without giving their order.
  - [verified] — [Setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide); [Product-aware onboarding](https://docs.wisprflow.ai/articles/5926242953-product-aware-onboarding-choosing-dictation-notetaker-or-both-macos)
- **Practice content (third-party description):** a sandbox with simulated Gmail and Notion, a before/after cleanup demo, then the Flow Hub home screen. [inferred — third-party summary of the setup flow] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)
- **Flow Bar introduction:** setup includes a prompt introducing the Flow Bar with a Continue button. [verified] — [Keyboard navigation and screen reader accessibility](https://docs.wisprflow.ai/articles/3941699399-keyboard-and-screen-reader-accessibility-in-wispr-flow)

**Permissions and the reasons shown**
- **Onboarding cards:** the Accessibility card explains that it lets Flow insert spoken words. The Microphone card asks to let Flow use the microphone. [verified] — [How to install Wispr Flow on Mac](https://docs.wisprflow.ai/articles/7682075140-how-to-install-wispr-flow-on-mac)
- **System microphone prompt:** the macOS prompt's purpose string says mic access is used to transcribe the user's speech. [verified] — [Deploy Wispr Flow via MDM](https://docs.wisprflow.ai/articles/9363440133-deploy-wispr-flow-via-mdm)
- **Missing-permission notices:** "Accessibility Permission Required" says Flow needs accessibility access to work properly; the microphone notice says Flow needs microphone access to work. [verified] — [How to install Wispr Flow on Mac](https://docs.wisprflow.ai/articles/7682075140-how-to-install-wispr-flow-on-mac); [Fix Flow shortcuts blocked by Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input)
- **What Accessibility covers:** Mac needs Accessibility to insert text, and Context Awareness reads limited on-screen text through it. [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation); [Context Awareness](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **Permission plumbing:**
  - Repeated mic requests open System Settings instead of showing a dialog.
  - A request with no answer within 10 s shows a timed-out message.
  - Flow re-checks permissions whenever it comes to the foreground.
  - Users must enable the main Wispr Flow app, not a helper.
  - Per Wispr, on macOS 27 the Accessibility pane is named "Device Control and Data Access".
  - [verified] — [Setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide); [Re-verify Wispr Flow permissions after updating](https://docs.wisprflow.ai/articles/5510622673-re-verify-wispr-flow-permissions-after-updating)
- **Mic test during setup:** the error panel retries every 2 s. After 60 s without a working mic it shows a can't-detect-microphone message with Restart Flow. [verified] — [Fix a microphone that is silent or unavailable](https://docs.wisprflow.ai/articles/4351452717-troubleshooting-mic-issues)
- **Notetaker-only permissions:** Screen and System Audio Recording are needed only for Notetaker (macOS 13 or later; a restart is needed on 13–14.3). Apple Events/Automation is needed only for ChatGPT computer use. MDM can pre-grant only Accessibility; macOS doesn't let MDM pre-grant the microphone. [verified] — [Deploy Wispr Flow via MDM](https://docs.wisprflow.ai/articles/9363440133-deploy-wispr-flow-via-mdm); [Product-aware onboarding](https://docs.wisprflow.ai/articles/5926242953-product-aware-onboarding-choosing-dictation-notetaker-or-both-macos)
- **Optional screenshot context:** Context Awareness can send a screenshot only when a separate screen-capture option, off by default, is also enabled. [verified] — [Context Awareness](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **Conflicting third-party wording:** a third-party reference attributes "insert spoken words into other apps" wording to the Microphone prompt. That conflicts with the official install doc, which gives it to Accessibility, and is likely mislabeled. [inferred] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)

**Globe/Fn key conflict**
- **Fn suppression:** when Fn alone is bound, Flow prevents Fn's usual system action. [verified] — [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
- **No-Fn fallback:** the shortcut-test step shows fn defaults only on keyboards with the Apple fn key. Otherwise onboarding switches to Ctrl+Opt, Ctrl+Opt+Space and Cmd+Ctrl+Opt. [verified] — [Setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide); [Fix Flow shortcuts blocked by Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input); [How to use Command Mode](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode)
- **No globe step in current docs:** none of the current setup, install or permission articles mention the macOS "Press 🌐 key to" setting. [verified, by absence] — [Setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide); [How to install Wispr Flow on Mac](https://docs.wisprflow.ai/articles/7682075140-how-to-install-wispr-flow-on-mac); [Re-verify permissions](https://docs.wisprflow.ai/articles/5510622673-re-verify-wispr-flow-permissions-after-updating)
- **Legacy troubleshooting:** the old Wispr knowledge base page for when Flow isn't working on a new Mac said:
  - Wispr Flow must be toggled on in Privacy & Security.
  - Under Keyboard, the 🌐 key should be set to "Do Nothing".
  - Under Modifier Keys, the key should map to Globe.
  - "Use F1, F2… as standard function keys" should be off.
  - [verified — official legacy KB, read only via search snippets because the Notion page is JS-only; probably 2024–25 and possibly superseded] — [wispr.notion.site: I migrated to a new Mac, why isn't Flow working?](https://wispr.notion.site/I-migrated-to-a-new-Mac-why-isn-t-Flow-working-1a52ebdc733480008f3ac8c6681492d3)
- **Apple's options:** the 🌐 key can open Emoji & Symbols, change input source, start Apple Dictation (pressed twice) or do nothing. [inferred — general macOS behavior, via a search summary of TidBITS] — [TidBITS: the hidden secrets of the fn key](https://tidbits.com/2023/11/16/the-hidden-secrets-of-the-fn-key/)

### Inferences
- [inferred] **Minimum permission set for parity:** Microphone plus Accessibility. Accessibility covers the global event tap for Fn, Esc swallowing, synthetic Cmd+V and reading the focused element. Basis: Wispr requires exactly these two for dictation ([install doc](https://docs.wisprflow.ai/articles/7682075140-how-to-install-wispr-flow-on-mac)). Input Monitoring may be needed only if FlowShip supports Caps Lock or IOHID-level capture (unverified for Wispr).
- [inferred] **Handle the 🌐 setting yourself.** FlowShip should read the user's 🌐 setting at onboarding and, if it isn't "Do Nothing", explain the conflict and offer to open Keyboard settings. This is a "both" approach: suppress via the event tap like current Wispr, and also guide like legacy Wispr.
  - "Start Dictation (press twice)" collides directly with double-tap-Fn for hands-free.
  - "Show Emoji & Symbols" can pop the picker on a Fn tap.
  - Basis: legacy Wispr guidance plus Apple's option list above.
  - Unsourced engineering note to verify: the preference is believed to live in the HIToolbox defaults domain (`AppleFnUsageType`, 0 = Do Nothing, 1 = Change Input Source, 2 = Emoji & Symbols, 3 = Start Dictation).
- [inferred] **Suppression may be unreliable.** Wispr moved from asking users to change the 🌐 setting (legacy) to suppressing Fn's action itself (current). Suppression is achievable at least in their implementation, but whether an event tap alone stops the globe action on every macOS version (including 27) must be tested.
- [inferred] **Drop cloud-only steps.** As a local-first app, FlowShip can drop sign-in, the privacy/training choice and attribution. It should keep the order Permissions → Mic test (live meter) → Shortcut test (detect Fn presence) → Language → Practice in a sandbox field → Flow bar intro → done.

### Gaps
- No current first-party screenshot or text shows whether the shortcut-test step detects or warns about the 🌐 setting.
- **Input Monitoring is unverified.** Search-engine summaries claimed docs.wisprflow.ai mentions Input Monitoring, once as "optional, only for a Caps Lock binding" and once alongside Accessibility in the hands-free article. None of the fetched pages contains it: the hands-free, install, setup, re-verify-permissions and MDM pages all list only Accessibility and Microphone for dictation.
- The exact wording and screens of the "typing questions" and "time-savings" steps are not published.

## 5. How does insertion work and what are the fallbacks when there is no focused field?

### Takeaway
On Mac, Flow inserts the whole transcript in one go on release (no streaming):
1. Save the user's clipboard.
2. Put the transcript on the clipboard, marked so clipboard managers skip it.
3. Paste with a layout-aware paste keystroke into the focused field. Accessibility permission is required.
4. Restore the clipboard about 0.5 s after the target app reads it (waiting up to about 1 s, or up to about 7 s for a busy app). The restore is skipped if the user copied something in between.

If there's no usable field, a card shows the transcript with a Copy button and tells the user to select a text box. The transcript is also available through Paste last transcript (Ctrl+Cmd+V) and Copy last transcript (Ctrl+Cmd+C), from the menu-bar menu and the Flow-bar menu. Password fields are excluded from context reading, but Mac paste behavior there is undocumented.

### Cited Findings

**Mechanism**
- **Clipboard-based:** Flow "temporarily uses the clipboard" to insert text, and Mac requires Accessibility access to insert. [verified] — [Fix text not pasting after dictation](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **Save and restore:** Flow saves the clipboard before pasting and restores it after the text lands. A new paste cancels any pending restore. [verified] — [Flow fails to detect text fields or inserts incorrectly on non-QWERTY layouts](https://docs.wisprflow.ai/articles/1621472516-flow-fails-to-detect-text-fields-or-inserts-incorrectly-on-non-qwerty-keyboard-layouts)
- **Mac timing:** Flow waits up to about 1 s for the app to take the text and restores the saved clipboard about 0.5 s after the app takes it. The transcript can stay on the clipboard for up to about 7 s while a busy app accepts the paste. Until the receiving app reads the clipboard, a manual paste would paste the dictation again. [verified] — [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation); [Non-QWERTY layouts](https://docs.wisprflow.ai/articles/1621472516-flow-fails-to-detect-text-fields-or-inserts-incorrectly-on-non-qwerty-keyboard-layouts); [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **Windows timing (context for per-app tuning):** about 0.5 s; 3 s for Outlook, Word and WhatsApp; 5 s for recognized remote-desktop apps. The delay is measured from when the app reads the clipboard. [verified] — [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation)
- **What is restored:**
  - Whatever the user copies during the window is kept.
  - On Mac, file contents, PDF, RTFD and sound flavors are not preserved.
  - A failed insertion can leave the dictation on the clipboard without restoring the prior contents.
  - [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **Clipboard hygiene:** Flow asks clipboard managers (and Windows clipboard history) to skip dictated text, and it preserves password-manager exclusion settings. [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **Keyboard layouts:** pasting follows whichever keyboard layout is active, including right after a layout switch, and supports alternative layouts such as Dvorak–QWERTY ⌘. Flow only inserts into a focused field. [verified] — [Non-QWERTY layouts](https://docs.wisprflow.ai/articles/1621472516-flow-fails-to-detect-text-fields-or-inserts-incorrectly-on-non-qwerty-keyboard-layouts)
- **One paste, not streamed:** the text is inserted in one paste on release, not streamed while speaking; the hold reminder itself tells users to release to see text. [verified for "release to see text"] — [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows); [inferred for "one paste, not streamed" — third-party] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)
- **Rich formatting:** snippets paste with their formatting preserved in any app (v1.6.288, Jul 29, 2026). The Mac Dictation-menu "Copy last transcript" copies the stored text unchanged, while the keyboard copy shortcut strips HTML markup. [verified] — [What's new](https://wisprflow.ai/whats-new); [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **Context read before formatting:**
  - Flow reads limited text around the cursor, plus app identity and category, to format and spell.
  - With Context Awareness off, the text around the cursor is still read, but only on the device.
  - In browsers only the domain is used, and URL bars are excluded.
  - Text before and after a highlight is sent for Command Mode and Polish.
  - [verified] — [Context Awareness](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **Messaging apps:** trailing periods are removed in messaging apps. [inferred — third-party] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)

**No focused field or failed paste**
- **No-textbox card:** a failed paste shows the dictated text with a **Copy** button and tells the user to select a text box first and then dictate. [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation); [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows)
- **Clipboard behavior with that card (sources conflict):**
  - Three articles say the transcript is auto-copied, or stays on the clipboard, when this card appears, and that the clipboard is unchanged otherwise. Its earlier contents are not restored.
  - One article says the notice "doesn't add anything to the clipboard".
  - [verified, conflicting] — auto-copy: [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows), [Retry and recover](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions), [Non-QWERTY layouts](https://docs.wisprflow.ai/articles/1621472516-flow-fails-to-detect-text-fields-or-inserts-incorrectly-on-non-qwerty-keyboard-layouts), [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation); no-copy: [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **Reviewer corroboration:** a reviewer reports that speaking with no text box selected leaves the text held for the user to copy. [inferred — third-party review via search summary] — [tl;dv review](https://tldv.io/blog/wisprflow/)
- **No usable text:** Flow instead tells the user to click a text box and use the paste-last shortcut, naming the user's binding. The card is withheld if the Flow bar is unavailable or Instruct chat is open. [verified] — [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows); [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **Paste last transcript (Ctrl+Cmd+V):**
  - It re-pastes the latest dictation.
  - If that dictation was cancelled, failed or came out unformatted, Flow retries it first.
  - It cancels an in-flight transcription first.
  - An empty final transcript clears the stored "last transcript", after which paste and copy silently do nothing.
  - It is also available from the menu-bar icon menu and the Flow Bar context menu.
  - [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation); [Retry and recover](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions)
- **Copy last transcript (Ctrl+Cmd+C):** copies without pasting; the Mac Dictation menu has the same item. [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **History fallback:** any dictation can be copied from the Hub's History, and a failed one can be retried there. History retries replace the entry's text without auto-pasting, while Retry on the failure notification pastes. [verified] — [Retry and recover](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions)
- **Advice to avoid double pastes:** after a failure, check the field before re-pasting. [verified] — [Non-QWERTY layouts](https://docs.wisprflow.ai/articles/1621472516-flow-fails-to-detect-text-fields-or-inserts-incorrectly-on-non-qwerty-keyboard-layouts)

**Secure and password fields (Mac)**
- **Context:** standard password fields are excluded from context reading on Mac, and audio is still transcribed normally. Custom or web password fields not identified as secure may be read like normal fields. Sensitive and numeric-only fields are excluded, and banking and finance apps skip context. [verified] — [Context Awareness](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **Secure input and shortcuts:** password fields can engage macOS Secure Event Input, which blocks key-based Flow shortcuts but not Fn hold-to-talk. [verified] — [Fix Flow shortcuts blocked by Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input)
- **Android contrast:** on Android, password and sensitive fields hide the bubble, and Flow neither reads nor writes them. [verified, Android only] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)

### Inferences
- [inferred] **Likely Mac pipeline:**
  1. Snapshot all pasteboard items and their types.
  2. Write the transcript as plain text, plus HTML or RTF when formatted, with the transient or concealed markers that clipboard managers honor.
  3. Post a synthetic Cmd+V, resolving the "V" key code for the active input source so Dvorak and AZERTY work.
  4. Detect when the target reads the pasteboard, probably via lazy or promised pasteboard data, which matches the docs' phrasing that the app "takes" or "reads" the clipboard. Time out after about 1 s, extendable to about 7 s.
  5. Restore about 0.5 s later only if the pasteboard change count shows the user hasn't copied anything new.
  - Basis: the timing and behavior statements in [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation), [Non-QWERTY layouts](https://docs.wisprflow.ai/articles/1621472516-flow-fails-to-detect-text-fields-or-inserts-incorrectly-on-non-qwerty-keyboard-layouts) and [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation). Wispr never states "synthetic Cmd+V" outright; the layout-follows-paste wording is the strongest evidence.
- [inferred] **Text-field detection:** "no text box" detection probably checks the focused accessibility element's role (text field, text area, combo box, editable web area) before pasting, or verifies after pasting. FlowShip should do a pre-check and show a no-textbox card with the transcript and a Copy button, auto-copy the transcript (the majority behavior), and keep the Paste-last and Copy-last shortcuts as the recovery path.
- [inferred] **Password fields:** Wispr's Mac paste behavior is undocumented. A privacy-respecting default for FlowShip is to detect the secure-text-field subrole, skip context, and either refuse to paste (copy only, with a notice) or paste as normal. This is a product decision to record explicitly.

### Gaps
- No first-party statement on whether Flow ever types text character by character or sets the accessibility value directly, for example as a fallback for apps that block paste.
- No Mac-specific behavior documented for terminals (the docs only mention Windows terminals' Ctrl+Shift+V).
- How long the no-textbox card stays on screen is not documented.
- Mac behavior when the focused field is a password field (paste or block) is not documented.

## 6. Which events play sounds, and can they be muted? (from objective scope)

### Takeaway
Flow has a full set of interface sounds: start, stop, paste, hands-free lock, achievement, success, error and alert. A single setting, "Dictation and notification sounds" (Settings → System → Sound, on by default), silences all of them. The start sound fires only once the mic is actually recording. A separate "Mute all audio while dictating" setting mutes other playback on the default output device (off by default on Mac).

### Cited Findings
- **The master switch:** "Dictation and notification sounds" lives in Settings → System → Sound, is on by default, and also applies on Windows. Turning it off silences the start, stop, paste, hands-free lock and achievement sounds, plus the success, error and alert notification sounds. Turning it back on immediately plays the start sound. [verified] — [Using Wispr Flow Discreetly: Microphone Guide](https://docs.wisprflow.ai/articles/9192039587-using-wispr-flow-discreetly-microphone-guide)
- **Start sound:** plays once the microphone is recording. [verified] — [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)
- **Alert sound:** the don't-tap reminder may play one. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)
- **Silent notices:** the "Dictation cancelled" interrupted-start card, the "Transcript cancelled" Undo card and the no-internet notice play no sound. [verified] — [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts)
- **Session warning:** a sound plays at the 19-minute warning. [verified] — [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes)
- **Cancel sound:** a Mac cancel sound is not documented. The "cancelling plays no sound" statement applies to iOS. [verified, iOS only] — [Using Wispr Flow Discreetly](https://docs.wisprflow.ai/articles/9192039587-using-wispr-flow-discreetly-microphone-guide)
- **Muting other apps:** "Mute all audio while dictating" lives in Settings → System → Sound and is off by default on Mac.
  - It mutes the entire default output device, and only if playback is detected when dictation starts.
  - If the device has no mute control, Flow falls back to setting the volume to 0 and restores it afterwards.
  - Audio the user had muted beforehand stays muted.
  - Since macOS 14.2, Flow's own sounds are excluded from playback detection.
  - An experimental "Pause music while dictating" is the alternative; the two are mutually exclusive.
  - An organization policy can force muting on.
  - [verified] — [Auto-mute music while dictating on macOS](https://docs.wisprflow.ai/articles/7231650589-auto-mute-music-while-dictating-on-macos-how-audio-detection-works)
- **Third-party note:** a third-party reference describes a start "ping" and says no stop sound is documented. That predates or conflicts with the official sound list above. [inferred — third-party, older] — [UX Reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)

### Inferences
- [inferred] **Sound events for parity**, each with an original FlowShip sound and one master toggle that defaults on:

  | Sound | When it plays |
  |---|---|
  | start | when the mic delivers its first frames |
  | hands-free lock | on double-tap or hands-free engage |
  | stop | on release or toggle-off, only if start played |
  | paste | on confirmed insertion |
  | error / alert | no audio, failure, don't-tap reminder, 19-minute warning |
  | cancel | ideally none or a subtle one, matching the silent Undo card |

- [inferred] **Exclude own sounds.** FlowShip should keep its own sounds out of any "is media playing" detection, as Wispr does on macOS 14.2 and later. It should also ensure the start sound isn't captured into the dictation audio, for example by pre-roll trimming or by playing it before capture frames are kept.

### Gaps
- The exact timing of the stop and paste sounds relative to release and insertion is not published.
- Whether a cancel sound exists on Mac is not documented.
- Sound volume and character are not described (FlowShip must design its own anyway).

## 7. What are the published timings, limits, and latency claims? (from objective scope)

### Takeaway
Nearly every guard rail is 0.5 s (tap, double-tap, re-press cancel, minimum saved audio) or 1 s (interrupted-start window, clipboard wait). Sessions cap at 20 minutes, with a warning at 19 minutes; this rose from about 5 minutes in March 2026. The only official latency figure is a 700 ms budget from end of speech to formatted text, which Wispr reported in July 2026 had fallen 30% since January. There is no offline mode.

### Cited Findings

| Behavior | Value | Tag | Source |
|---|---|---|---|
| Tap threshold (release earlier = tap) | 0.5 s | [verified] | [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts) |
| Extra wait after a tap before cancelling | about 0.5 s | [verified] | [Dictation starts but nothing is recorded](https://docs.wisprflow.ai/articles/4363488655-dictation-starts-but-nothing-is-recorded-cancelled-dictation-and-hold-don-t-tap-notifications-mac-windows) |
| Double-tap to hands-free: second press within | 0.5 s (500 ms) of the first press | [verified] | [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input) |
| Third quick press, or re-press/click within 0.5 s of a hands-free start | cancels | [verified] | [Use Flow hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free) |
| Interrupted-start window (extra keys cancel) | first 1 s of a push-to-talk hold | [verified] | [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts) |
| Minimum audio that is saved or recoverable | 0.5 s | [verified] | [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts) |
| Don't-tap reminder | 6 s; at most 2 per day; stops after 50,000 lifetime words | [verified] | [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts) |
| "Dictation cancelled" card | 6 s; at most 1 per 60 s | [verified] | same |
| Processing-busy and no-internet notices | 6 s each | [verified] | same |
| Cancel Undo card / first-time recover card | 3 s / 8 s (at most 3 times in total, once a day) | [verified] | same |
| Generic toasts | about 3 s | [verified] | [Keyboard navigation and accessibility](https://docs.wisprflow.ai/articles/3941699399-keyboard-and-screen-reader-accessibility-in-wispr-flow) |
| Mac clipboard: wait for app to take text / restore after read / busy-app ceiling | up to about 1 s / about 0.5 s / up to about 7 s | [verified] | [Starting your first dictation](https://docs.wisprflow.ai/articles/6409258247-starting-your-first-dictation); [Non-QWERTY layouts](https://docs.wisprflow.ai/articles/1621472516-flow-fails-to-detect-text-fields-or-inserts-incorrectly-on-non-qwerty-keyboard-layouts) |
| Session warning / hard stop / backstop | 19 min (sound and notice) / 20 min (transcribed) / about 21 min | [verified] | [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes) |
| "Recover text" offer after the 20-minute stop | 10 s | [verified] | [Why your dictation was cancelled](https://docs.wisprflow.ai/articles/2012729330-why-your-dictation-was-cancelled-tap-vs-hold-and-interrupted-starts) |
| Session limit before Mar 31, 2026 | about 5 min (20 min is "4x the previous limit") | [inferred — arithmetic from the changelog] | [What's new](https://wisprflow.ai/whats-new) |
| Session limit by plan | same 20 min on Free and Pro; no setting extends it | [verified] | [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes) |
| Mic access stall before error | 8 s | [verified] | [Fix a microphone that is silent or unavailable](https://docs.wisprflow.ai/articles/4351452717-troubleshooting-mic-issues) |
| Silence-after-speech warnings | 5 s ("no audio received"), 15 s ("mic not working") | [verified] | same |
| Repeat window for mic-failure messages | 2 min | [verified] | same |
| Setup mic retry / give-up | every 2 s / 60 s | [verified] | same |
| Permission-request timeout | 10 s | [verified] | [Re-verify permissions](https://docs.wisprflow.ai/articles/5510622673-re-verify-wispr-flow-permissions-after-updating) |
| Stuck-key clear / shortcut auto-recovery | more than 10 s / about 10–15 s | [verified] | [Secure Keyboard Entry](https://docs.wisprflow.ai/articles/8841649969-fix-flow-shortcuts-blocked-by-macos-secure-keyboard-entry-secure-event-input); [Customize shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts) |
| Long-dictation processing ceiling | up to 5 min | [verified] | [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation) |
| Retry time estimate (recordings over 2 min) | about 4 s per minute of audio | [verified] | [Retry and recover](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions) |
| Audio retention for retry and playback / inline Retry minimum | 14 days / 5 s recording | [verified] | [Retry and recover](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions); [What's new (Aug 5, 2026)](https://wisprflow.ai/whats-new) |
| Flow-bar snooze | 1 hour | [verified] | [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop) |

**Latency claims**
- **Official target (Sept 11, 2025; author Sahaj Garg):** users expect full transcription and LLM formatting within 700 ms of when they stop speaking. The budget splits into end-to-end speech recognition under 200 ms, end-to-end LLM inference under 200 ms, and a 200 ms worldwide network budget. The post makes no p99 claim. [verified, 2025 — possibly superseded] — [Technical challenges and breakthroughs behind Flow](https://wisprflow.ai/post/technical-challenges)
- **Changelog, Jul 9, 2026:** dictation latency is down 30% since the start of the year and still falling. The Mar 31, 2026 entry (v1.4.661) cites improved responsiveness when starting and stopping dictation. [verified] — [What's new](https://wisprflow.ai/whats-new)
- **Canto (Sept 17, 2026):** Wispr's own real-time speech model. The post gives accuracy comparisons only and no latency numbers, and doesn't say whether it runs on-device or in the cloud. [verified] — [Canto](https://wisprflow.ai/canto)
- **Baseten case study:** Baseten, Wispr's inference vendor, says Flow's full pipeline runs end-to-end in under 700 ms. [inferred — vendor marketing seen via search summary, not fetched] — [Baseten case study](https://www.baseten.co/resources/customers/wispr-flow/)
- **No offline mode:** transcription requires an internet connection. [verified] — [What is Wispr Flow?](https://docs.wisprflow.ai/articles/2772472373-what-is-flow)
- **Wireless mics:** the docs advise a brief pause after pressing the hotkey, especially with wireless mics, and warn that AirPods may start slowly. No number is given. [verified] — [Fix missing first words](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions)

### Inferences
- [inferred] **Latency parity target for FlowShip:** text pasted within about 700 ms of release for short utterances (under 15 s) on Apple Silicon. Wispr's own budget assigns about 200 ms to networking that a local stack doesn't pay. Pre-roll buffering is the main lever against the "missing first words" and slow-AirPods problems that Wispr documents.
- [inferred] **Timeouts must scale with audio length.** Wispr's figures (up to 5 min processing for long dictations; retry about 4 s per audio minute) show that fixed short timeouts would break long hands-free sessions.

### Gaps
- No independent, verified end-of-speech-to-paste measurement was found. A competitor (Aqua Voice) benchmark reported via search summary could not be verified (the page returned 404), so it is excluded.
- No published time from key-down to mic-open, and no published hands-free silence auto-stop threshold.

## 8. How are the menu bar item, settings, history, and plan gating structured? (from objective scope)

### Takeaway
- **Menu bar:** a menu-bar icon (tooltip "Wispr Flow") opens a small menu: Open Wispr Flow, Shortcuts, Paste last transcript, Help center and Talk to support.
- **Main window:** the Flow Hub has a sidebar with Settings and Help at the bottom. Home shows History grouped by date, with search.
- **Settings:** General (Shortcuts, Microphone, My languages), System (launch at login, Flow Bar visibility, Sound, Notifications, Show app in dock), Account, Plans and Billing, Data & Privacy, Experimental.
- **History:** searchable and deletable per entry. Audio is kept 14 days for playback and retry. Retention can be "store", "auto-delete every 24 hrs" or "never store".
- **Plans:** Free is capped at 2,000 words a week on desktop. The 20-minute session limit is the same on all plans. Command Mode needs Pro or a trial.

### Cited Findings

**Menu bar and windows**
- **Menu-bar icon:** its tooltip reads "Wispr Flow". The menu offers Open Wispr Flow, Help center and Talk to support. The Shortcuts and Paste last transcript items are documented separately. [verified] — [Troubleshooting the Flow Bar](https://docs.wisprflow.ai/articles/5002934560-why-is-the-wispr-bar-is-not-appearing-or-disappearing); [Navigating the Wispr Flow App](https://docs.wisprflow.ai/articles/5096240724-navigating-the-wispr-flow-app-desktop-ios-and-android); [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts); [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation)
- **App menus:** the Mac app has a Dictation menu (with Copy last transcript) and a Help → Shortcuts item. Cmd+, opens Settings. [verified] — [Fix text not pasting](https://docs.wisprflow.ai/articles/7971211038-fix-text-not-pasting-after-dictation); [Customize keyboard and mouse shortcuts](https://docs.wisprflow.ai/articles/5298382595-route-dictation-directly-to-slack-email-or-calendar-with-keyboard-shortcuts)
- **No bar controls in menus:** none of these menus can show, hide or move the Flow bar. [verified] — [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Notetaker extra:** a separate Notetaker feature shows the next meeting and free time in the menu bar. [verified] — [docs index](https://docs.wisprflow.ai/llms.txt)

**Settings structure**
- **Sections:**
  - General: Shortcuts, Microphone, My languages.
  - System: Launch at login, Flow Bar visibility, notifications, and "Show app in dock" (Mac only).
  - Account: name, sign out, delete account.
  - Plans and Billing.
  - Data & Privacy: data storage, export, Context awareness.
  - [verified] — [Navigating the Wispr Flow App](https://docs.wisprflow.ai/articles/5096240724-navigating-the-wispr-flow-app-desktop-ios-and-android); [Context Awareness](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **Other settings found in individual articles:**
  - System → Sound: "Dictation and notification sounds" and "Mute all audio while dictating".
  - System → App settings: "Show Flow Bar at all times".
  - System → Notifications: category switches.
  - Experimental: "Pause music while dictating".
  - Notetaker: screen-capture exclusion.
  - [verified] — [Using Wispr Flow Discreetly](https://docs.wisprflow.ai/articles/9192039587-using-wispr-flow-discreetly-microphone-guide); [Auto-mute music](https://docs.wisprflow.ai/articles/7231650589-auto-mute-music-while-dictating-on-macos-how-audio-detection-works); [Troubleshooting the Flow Bar](https://docs.wisprflow.ai/articles/5002934560-why-is-the-wispr-bar-is-not-appearing-or-disappearing); [Move and Dock the Flow Bar](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop)
- **Notification categories:** Suggestions, Announcements, Milestones, Team updates and Team leaderboard updates, all on by default and stored per computer. Access, billing, dictation-error and Notetaker failure alerts can't be muted. [verified] — [Customize notification preferences](https://docs.wisprflow.ai/articles/2250194357-customize-notification-preferences-by-category)
- **Microphone picker:**
  - Settings → General → Microphone → Change, with a live level meter.
  - Virtual devices sit under "Show other devices", and collapsing that section reverts to Auto-detect.
  - Unavailable mics are shown disabled with a reason.
  - Lid closed: Flow switches to the highest-ranked external mic (v1.5.751, Jun 24, 2026).
  - A Mar 2026 release added a warning when the user is still on the built-in mic. That release note's intent is ambiguous, since setup recommends built-in or wired mics.
  - [verified] — [Fix a microphone that is silent or unavailable](https://docs.wisprflow.ai/articles/4351452717-troubleshooting-mic-issues); [What's new](https://wisprflow.ai/whats-new); [Setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)

**History**
- **Where it lives:** History sits on the Hub's Home, grouped by date, with search. Home also shows word count, the user's shortcut and stats. [verified] — [Navigating the Wispr Flow App](https://docs.wisprflow.ai/articles/5096240724-navigating-the-wispr-flow-app-desktop-ios-and-android)
- **Deleting one entry:** hover or select the row, open ⋯ → Delete transcript, and confirm. A "Transcript deleted" message confirms it. [verified] — [Delete transcripts and history](https://docs.wisprflow.ai/articles/4465314211-delete-transcripts-and-history-in-wispr-flow)
- **Retention options** (Settings → Data and Privacy → Local data storage):
  - "Store data locally" applies immediately.
  - "Auto-delete local data every 24hrs" asks for confirmation.
  - "Never store data locally" deletes everything and stops saving. The Hub then shows "History disabled".
  - Cloud copies are controlled separately.
  - Signing out clears local history.
  - Organizations can lock these options.
  - [verified] — [Delete transcripts and history](https://docs.wisprflow.ai/articles/4465314211-delete-transcripts-and-history-in-wispr-flow)
- **Audio, retry and recovery:**
  - Audio playback for the last 14 days on Mac (v1.6.399, Aug 5, 2026).
  - Retry or Recover from History (v1.4.661, Mar 31, 2026).
  - The ⋯ → Retry transcript item has no minimum length.
  - Expired audio produces a "no longer available" message.
  - Retrying is blocked while dictating.
  - [verified] — [What's new](https://wisprflow.ai/whats-new); [Retry and recover](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions)
- **Usage stats:** words today, words per minute, streaks and most-used app. These counters keep running under the deletion options without storing transcript text. [verified] — [Delete transcripts and history](https://docs.wisprflow.ai/articles/4465314211-delete-transcripts-and-history-in-wispr-flow)

**Plan gating that touches core dictation**
- **Free:** 2,000 words per week on Mac and Windows, up to 5,000 with bonus words. It resets Sunday 12 a.m. PT, and hitting the cap shows a "Weekly dictation limit reached" notice with an upgrade option. [verified] — [Flow plans and what's included](https://docs.wisprflow.ai/articles/9559327591-flow-plans-and-what-s-included); [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes)
- **Pro and trials:** Pro is $15 per user per month or $144 per year, with unlimited dictation. Trials last 14 days (30 for referrals, 90 for students). [verified] — [Flow plans and what's included](https://docs.wisprflow.ai/articles/9559327591-flow-plans-and-what-s-included)
- **Command Mode:** requires a paid plan, an active trial or Enterprise. Otherwise the shortcut does nothing, or shows an error saying commands are Pro-only. [verified] — [How to use Command Mode](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode)
- **Session length:** the 20-minute limit is identical on Free and Pro. [verified] — [Longer dictation sessions](https://docs.wisprflow.ai/articles/4841123325-longer-dictation-sessions-now-up-to-20-minutes)

### Inferences
- [inferred] **Lean menu bar.** FlowShip's menu-bar menu should be a superset of Wispr's small menu: open app, shortcuts, paste last, copy last, mic and language quick-switch, sounds toggle, and quit. Wispr deliberately keeps Flow-bar visibility out of the menus (Settings only), which FlowShip need not copy.
- [inferred] **No gates.** FlowShip is free and local, so no plan gating applies. History search, per-entry delete, retention modes and 14-day audio retention are the parity features to replicate.

### Gaps
- The full Mac menu-bar menu list is not documented in one place. Items had to be assembled from several articles, so the list may be incomplete (for example Quit or Check for updates).
- How long transcript text, as opposed to audio, is retained by default is not stated. One article says "older History records are removed" next to the 14-day audio window, which is ambiguous.
- The per-entry History contents on desktop (timestamp, source app, duration) are not documented.
