# Hand-test checklist

Some behavior needs a person, a microphone, and real apps. Automated tests cover the text pipeline, the dictation state machine, update channels, the Agent policy, and the UI in the browser; this list covers the rest. Run it on a release candidate before merging into master, and note the macOS version and Mac model.

## Setup

- [ ] Fresh install from the DMG opens after "Open Anyway" in System Settings, Privacy and Security.
- [ ] Onboarding asks for Microphone and Accessibility, shows Input Monitoring as optional, and reflects each grant within a second.
- [ ] Onboarding detects the Globe key setting and the deep link opens Keyboard settings; after choosing "Do Nothing", the step turns complete.
- [ ] Rebuilding a dev build signed with the self-signed identity keeps the Microphone and Accessibility grants (`pnpm dev:app` twice).

## Scribe

- [ ] Hold fn in TextEdit, say a sentence, release: text appears at the cursor within about a second; start and stop sounds play once each.
- [ ] A quick tap of fn shows nothing and inserts nothing.
- [ ] Double-tap fn latches hands-free (lock sound); tapping fn again inserts.
- [ ] fn plus Space latches hands-free while holding.
- [ ] Esc while recording cancels; the bubble offers Undo for 3 seconds and Undo inserts the text.
- [ ] Esc is passed through normally when not dictating.
- [ ] fn plus another key within the first second (for example fn plus an arrow) cancels quietly.
- [ ] With no text field focused (Finder desktop), the bubble says the text is on the clipboard and Cmd+V pastes it.
- [ ] A password field (Safari login form, System Settings password prompt) never receives text and is never read.
- [ ] The previous clipboard contents come back after a paste, and Maccy, Raycast, or Paste do not record the dictated text.
- [ ] Insertion works in: Notes, Mail, Messages, Slack, Safari text area, Chrome text area, VS Code, Terminal, Microsoft Word.
- [ ] The bubble never takes focus: typing continues in the front app while it is visible, including over a full-screen app and on a second display.
- [ ] Smart mode: writing to a Mail recipient named Ashlee, saying "Ashley" types "Ashlee".
- [ ] Smart mode: in ChatGPT or Claude (app or browser), a long rambling request becomes a structured prompt and the bubble shows "prompt".
- [ ] Self-correction: "let's meet at three, actually four" types "Let's meet at four."
- [ ] Spoken list: "three things first milk second eggs third bread" types a numbered list.
- [ ] Named lists (D84): in Notes, say "grocery list, eggs, milk, bread, butter" with short pauses: it types "Grocery list:" and four "- " lines. "My to do list is call mom, pay rent, and book the flights" types "My to-do list:" and three lines. "We went through the list of options and picked one" stays one sentence.
- [ ] English punctuation with Medium cleanup (D84): "I need three things, eggs, milk and bread" types "I need three things: eggs, milk, and bread."; "we visited Paris France Rome Italy and Berlin Germany" gets semicolons between the cities; "I wanted to finish the report however the data wasn't ready" gets "; however,".
- [ ] Voice edit: select a sentence, hold fn plus Control, say "make this more formal", release: the selection is replaced.
- [ ] Learning: fix a misspelled name right after inserting it; within about 10 seconds it appears in the dictionary as learned.
- [ ] Quiet speech at a whisper is transcribed (auto gain), and the level meter still moves.
- [ ] Networking off (Wi-Fi disabled): all of the above still works.

## Agent and Code

- [ ] "Use my settings and install an extension that is the best ad blocker": Flow finds the default browser, names uBlock Origin Lite with a reason, opens the official store page, and waits for approval before the install step.
- [ ] Code mode: pasting an Anthropic key stores it in the Keychain (Keychain Access shows "FlowShip Code"), the UI shows only a masked hint, and a session in a test folder asks before editing a file or running a command.
- [ ] Smart Detection (D81): "Open my Downloads folder" plans on the Mac ("Flow's on-device model" under the plan); "Do the DeltaMath assignment in Safari" goes straight to a screen task ("Claude, with your Anthropic key") without mentioning the key. With no key saved, the second request answers in one line and shows Add a key.
- [ ] Whole-task ring (D82): during a screen task the yellow ring stays up between actions, in Watch and in Ninja; on a MacBook with a notch it bends down around the notch, and the banner sits just under the notch. After five minutes it turns rainbow and the colours step around the screen.
- [ ] The banner's Stop and Tell Flow take clicks; everything else on screen still gets your clicks during the task.
- [ ] Notes: while the task runs, the Ask box says "Tell Flow something while it works". Type "wait, undo that" and press Send (or hold the mic and say it): it shows in the feed as yours, Flow says what it will do, undoes its last change, and keeps working. "Hold on" makes Flow wait for your next note.
- [ ] Activity page: with more than a page of actions it shows a full page and holds still (it used to flip between 1 and 5 rows).
- [ ] What Flow knows (D83): Home asks once ("Choose what Flow learns", "Not now"). On the page, Allow with every source on: macOS asks for Contacts and for the Desktop, Documents, and Downloads folders; after a few seconds the page lists people, apps, folders, and sites. Without Full Disk Access a line says Safari's history was not read, with a button that opens the right Settings page.
- [ ] Dictate "open delta math and check the git hub repo" in Notes: it types "DeltaMath" and "GitHub". Dictate "Hey Ashley" with an Ashlee in Contacts: it types "Ashlee". Dictate "I will mark it" and "take notes": nothing changes to a name.
- [ ] Agent: "open DeltaMath" opens deltamath.com in the browser you use it in, with "FlowShip built-in plan" under the plan. "Check my grades on DeltaMath" goes to a screen task with your key. "Text Ashlee that I'm late" goes to a screen task. "Quit Spotify" stays on the Mac.
- [ ] Remove a name: it disappears, Undo brings it back, and Look again does not add a removed name. Sources, turn Sites off: the sites go. Stop and forget: the list empties and the page asks again.
- [ ] Wake word (D85): in a new Mail message, dictate "Hey Ashlee, the deck is ready. Hey Flow, in ninja mode send this email to Ashlee." The greeting and sentence are typed, the bubble says "Inserted. Flow is on it", a screen task starts in Ninja mode, and before sending it asks for your OK (Auto) with the Agent screen in front.
- [ ] "Hey Flow, open DeltaMath" on its own types nothing and opens the site. "Hey Flow, fix the failing test in the Flowship repo" opens Code with the task (and starts it when a folder is chosen). "I said hey Flow and nothing happened" is typed as words. Settings, Agent, Wake word: set "Computer" and say "Computer, open Calendar".
- [ ] Wake word routing (D87): "Hey Flow, do the CodeHS in Safari" runs a screen task in Safari, not Code, and so do "...in safar" and "...the Code HS...". "Hey Flow, play my liked songs in Spotify" stays in Agent. "Hey Flow, fix the failing test in the Flowship repo" still opens Code.
- [ ] Tell Flow (D89): start a screen task in Watch mode, press Tell Flow on the banner. FlowShip comes up with the cursor in the note box and "Flow is waiting for your note"; Flow makes no move until you send the note, then reads it and carries on. Press Tell Flow again and click back into the task's app without sending: Flow carries on. FlowShip does not quit at any point.
- [ ] Corrections (D90): in a text field, say "Hey Colin, never mind, Leo, the meeting is at 4, I mean 4 a.m." and get "Hey Leo, the meeting is at 4 a.m."; say "We need to make the call before Monday 3 p.m. Never mind, I mean Tuesday 4 p.m. and call Priya." and get the sentence with Tuesday 4 p.m. and the call to Ashley.
- [ ] Looking at windows (D91): during a screen task, minimize the task's window; the log shows no "speech engine exited" line and Flow carries on.
- [ ] First release (D92): on a Mac that never had FlowShip, download from the website, drag FlowShip to Applications, open it with Open Anyway, and finish setup. The checksum matches `SHA256SUMS.txt`.
- [ ] Any key (D95): paste a free Google AI Studio key in Code, Key and folder, press Show models (it picks a Gemini model), and save. Ask Flow to do something in Safari: the log shows the screen task on Google Gemini, and Flow uses what it sees. Add a second key, press Use this key on the other one, and the next task uses it. A GitHub token is refused with the reason.
- [ ] Trigger keys on a new Mac (D96): on a Mac that never had FlowShip (or after `tccutil reset All io.github.nealrau.flowship`), install, turn FlowShip on under Accessibility during setup without reopening it, and hold fn: dictation starts within a few seconds. The log shows "key listener started after N s". Turn Accessibility off and on again: the bubble says FlowShip lost the keyboard, and fn works again without reopening.

## Updates

- [ ] On Stable, a newer stable release shows the "Update FlowShip" button; one click relaunches into the new version with permissions intact.
- [ ] Switching to Dev offers the newest dev build; switching back to Stable offers the newest stable even though its number is lower.

## Windows (experimental)

- [ ] The installer runs after SmartScreen "More info", "Run anyway".
- [ ] Holding Ctrl+Win dictates into Notepad, and the bubble does not take focus.
