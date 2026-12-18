# Changelog

All notable changes to FlowShip are recorded here.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/),
and this project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
FlowShip is a preview, so expect rough edges before 1.0.

## [Unreleased]

## [0.3.0] - 2026-12-18

### Added

- Lessons. Say "Hey Flow, teach me what polyatomic ions are" and Flow opens a window and teaches on one long board: it talks, and its pencil writes and draws while it does. It builds 3D models you can turn (molecules whose shape is worked out from their electrons, atoms, solids, surfaces, orbits, DNA, simple physics), writes equations, plots and diagrams, points at the part it is talking about, and asks you a question on the way. Type or talk at any moment and it stops and answers on the same board. Works with your own key or Premium. Switch: Settings, Flow, Abilities.
- Scheduled sessions. "Every weekday at 9, summarize the tech news" or "Upload this video tonight at 11": Flow saves it and does it then, on this Mac in Ghost mode, or in the cloud on your own Anthropic key (web search only, at most 50 cents a run). A session waits for the internet, for battery, and for Flow to be free. "Keep working with the lid closed" is there too, off until you turn it on with your Mac's password. Agent, Scheduled lists them with their results.
- The emergency stop. Tap right Command three times, quickly, and everything Flow does stops at once, in whatever app you are: its tasks, what other agents do through it, Code, a lesson, a dictation, its voice, and anything waiting for your OK; the microphone is let go and the notch says "Stopped everything." It works even when part of FlowShip hangs, and if something still does not stop, the notch offers the Kill Switch. Shortcuts such as Command-C never set it off, and your apps see every key as before. Settings, Flow, Emergency stop picks another key (right Option, right Control, right Shift or Esc) and two to four taps, and has a place to practice that stops nothing. The menu bar menu has Stop everything too. Windows has the menu item only for now.
- Flow pauses for exams and kiosks. When an app turns off app switching, Flow stops cleanly, reads nothing on the screen, does nothing in your apps and takes its overlays down until that app lets go; the menu bar menu says why. Dictation with your own key keeps working. A task that was cut off is offered again afterwards and never restarts by itself. Ordinary full screen changes nothing.
- Settings, Permissions and safety, Mac access shows what macOS lets FlowShip do: each permission, the app in front, secure typing, the network and its proxy, and device management, what each one affects, and a button to fix it. If an app Apple has not checked takes over your Mac, it shows what macOS says about that app and, separately, Apple's ways out.
- When you take Accessibility or Screen Recording away while Flow works, the task stops cleanly, the notch says what is missing with a button to the right page, and Flow offers to go on once it is back.
- FlowShip works behind a school's or an office's network: it follows the system's HTTP, HTTPS and SOCKS proxy and proxy files, and trusts the certificates your Mac trusts.
- Obvious mode does much more by itself. "Write a warm greeting to Ashlee", "draft a polite decline", "make a short apology for being late" or "write three subject lines about the bake sale": the model on your Mac writes it and it goes in where your cursor is, in about a second, with a greeting and your name in an email and a line or two in a chat. It is never sent, one Undo takes it out, and with no text field in front it is copied and shown. Select text and say "rewrite this to be friendlier", "fix the grammar in this" or "translate this to Spanish". Sums, percentages, tips, units, dates, the time in another city and spellings are worked out on the spot, with no model. And "turn on dark mode", "take a screenshot", "lock the screen", "open the Bluetooth settings", "new note saying milk and eggs" and "remind me to call Dad at 5" just happen, under your permission mode as always. Anything that sends, buys, deletes, needs the web or a page, or is long still goes to the full agent.
- Flow's voice has tones. Each sentence is said the way its words ask for: warm for a greeting or good news, calmer and slower for a problem, a lift for a question, brighter for praise, and with room around the key term when Flow explains something. The changes are small, and Expressiveness sets how far they go.
- Flow can click, drag and draw on web canvases and drawings in Safari: a music staff, a graph, a piano, drag-to-match words. When a page ignores Flow's own clicks, Flow runs the click inside the page with the page's own script (when Safari allows JavaScript from Apple Events; if it does not, Flow tells you once how to turn it on and never changes it itself), and in Watch mode it can borrow your pointer for a split second, only while you are not moving it, and put it straight back. It checks that something changed after each try and tells the model which way worked. Turn the pointer part off in Settings, Flow, Abilities: "Let Flow use the pointer for a moment when an app needs it".
- See at a glance what Flow is doing. Flow's cursor now plays a short pixel animation for each kind of action: a press with a small ripple for a click (two for a double click, a lit right button for a right click), a text caret with tiny keys tapping while it types (and a flicker under the field), the shortcut it presses shown as key caps such as cmd + S, a tick running down a list when it chooses, a hand that grabs, moves and lets go for a drag, a turning wheel with motion lines for scrolling, a lens when it looks closely, a lens over a globe when it searches the web, a page rolling by when it reads one, sound arcs into an ear when it listens to the Mac, a pencil when it draws, an hourglass when it waits, an open hand when it waits for you, a check when it is done and a short shake when a step fails. On its way to a target the cursor already hints at what comes next. The notch shows the same small icon beside Flow's step line ("Typing", "Scrolling", "Searching the web"), and Flow beside your pointer shows it in its bubble. The animations run beside the action and never slow Flow down, last well under half a second (loops stop on their own after a few seconds), and Reduce Motion shows still icons instead
- Flow can ask you a question mid-task when a choice is truly yours: which of several matching files, which account, a preference the request did not say. The notch opens a card with the question, up to four choices labelled A to D in key caps and a "Type your own" field, with a tap on the trackpad when the notch's taps are on; the Agent screen shows the same card. Click a choice any time, or press Tab (once the card has been up a third of a second, and after any approval that waits) to answer from the keyboard without FlowShip taking the focus: then A to D or 1 to 4 pick, typing goes into the field and Return sends it, and Esc skips. While Flow listens during a task you can also just say "B", "option two" or the choice's words, matched on your Mac. The keyboard goes back to your app as soon as you answer. Flow never asks what it can find out itself, never asks permission this way (approvals do that), and stops asking after 5 minutes, saying what it is waiting for.
- Dictating, Flow and Editing look different everywhere. While you talk, the notch's wings and the dictation popup show what your voice is for: Dictating with a text-caret icon and a white waveform, Flow with Flow's own mark in yellow and a yellow waveform, and Editing with a pen over a line of text. Saying "Hey Flow" while dictating cross-fades the badge from Dictating to Flow (at once with Reduce Motion). The notch's panel and the Agent screen show "Hold fn to dictate · fn + Control for Flow" in key caps, the popup shows it on your first five recordings only, and the same icons sit beside each shortcut in Settings, Keyboard and in Home, How to dictate.
- Answer Flow's questions from the keyboard. When Flow asks for your OK, Tab allows the question on top of the queue and Esc denies it, from whatever app you are in, without FlowShip taking the focus; the next question is next in line. The key is taken only once the card has been on screen for about a third of a second, so a Tab you were already typing never counts as a yes, and every other key, Command-Tab and Shift-Tab included, goes to your app as before. Payments and installs still need a click to allow (Esc still says no). The card and the notch show "Tab to allow · Esc to deny" in key caps, the notch says "Allowed" or "Denied" for a moment after, and an allow taps the trackpad when the notch's taps are on. While a question waits, the first Esc answers it instead of counting toward the double Esc that stops a task. Turn it off in Settings, Permissions ("Answer Flow's questions with Tab and Esc"). Mac only for now; on Windows the queue is answered with its buttons.
- An interaction course for Flow: `flowship --course` (or `flowship --course <page>`) runs Flow on 18 local pages and native sidebars in Watch mode with your model: buttons and icon-only buttons, native and custom dropdowns, a combo box, radio, checkbox and picture choices, sliders, a stepper, a date picker, shortcuts and key-only lists, a piano, a music staff (treble and bass), a graph, drag and drop, rich text, a math editor, a long virtual list, a dialog and a form, a pointer-only game, a chord dictation by ear, a whole homework assignment, and the System Settings and Finder sidebars. Each page checks itself; the course prints a table of passes, steps, tool calls, tokens, questions and time with the reason for each failure, and saves it to FlowShip's logs folder. The pages are served only on 127.0.0.1 for the run, and questions are answered only for actions on those pages; nothing else is sent, deleted, bought or changed.
- Flow works visual controls exactly. A new locate step measures a drawing's pixels: a music staff's lines (treble, bass, alto, tenor) and where each note goes, ledger lines and sharps or flats included, and the notes already written on it; a graph's axes and the scale its numbers give, so a point like (3, -2) lands on its exact pixel; and a piano's keys by name. zoom shows part of a window up close with a grid labelled in the same pixels Flow clicks with. set_slider sets a slider to an exact value, by its value or by arrow keys with the step measured, and checks it. Keys can repeat (down*5), a click can hold Shift or Command, and after a click or drag on a drawing Flow checks the picture to see whether anything changed.
- Stop truly stops. Pressing Stop in the notch, on the Agent screen or on the Ghost indicator, saying "stop", or pressing Esc twice now ends a task within about a tenth of a second: the model's reply is cut off mid-stream, the action in progress is let go (typing stops mid-word, a cursor move stops), Flow stops speaking and listening, and nothing that was queued runs afterwards. The task ends with "Stopped after N actions" and what it was working toward.
- The Kill Switch. A red button with a skull sits right next to every Stop. It asks nothing: it keeps a small note of what Flow was doing (your request, the goal, how far it got and its last few lines; no screenshots, no audio, no keys) and ends every FlowShip process at once, its helpers included, so nothing of FlowShip stays on screen and the microphone goes off. When you open FlowShip again, the notch shows "Flow was stopped with the Kill Switch while: ..." with Continue, which starts the task again from what is on screen now, and Discard. The note is deleted when you continue or discard it, or after 24 hours.
- Flow works to a goal. At the start of every task Flow writes down the goal from your request: the outcome, checks that will show on screen when it is done, and what is not part of it. The notch's card and the Agent screen show it, with how many checks are met. Flow works until every check is met and ends only when it can show each one on screen; Flow reads the screen again to check, and keeps going when something is missing. It no longer stops because a task is long, stops when only you can take the next step (a sign-in, a payment, a choice) and says what is needed, does nothing beyond the goal, and when an action keeps giving the same result it tries another way instead of repeating it, then says what is in the way.
- Flow works the way you ask. Say how you want Flow to work in your request, such as "pace yourself at a human pace", "explain each step", "stay in this tab", "ask before submitting" or "don't use the web", and Flow follows it for that task; the notch shows it next to the goal. Settings, Flow, Behavior has a Pace setting: Fast (as before), Balanced, or Deliberate, a pace you can follow with a slower cursor, a short look at each new page and one action at a time. Add "from now on" to a request to change the setting; the notch says "Saved". Flow will not disguise its work as yours (no mistakes on purpose, no human-looking timing) and says so in one sentence if asked.

- Prompt Mode refinement in the cloud. With a provider key or Premium set up, Prompt Mode sends the words of that one dictation (cleaned on this Mac, and nothing else: no screen, no field text, no names from your Mac) to your provider's fast model, which shapes them into a clear prompt for the assistant you are in, keeping your wording and every detail. If it does not answer within about 2.5 seconds of the stop, or its prompt drops or adds anything, FlowShip's own layout goes in instead. Choose On device in Settings to keep the words on this Mac; the privacy page and the data map say where they go.
- Flow's answers are formatted. Bold, italics, lists, headings, quotes and code in what Flow writes now show as formatting in the notch, its card and Flow's bubble beside the pointer, instead of the raw marks. New words fade in one after another with a small pulsing dot after the last while Flow is still writing, and an answer that arrives whole is revealed over about a second. With Reduce Motion on, every word shows at once.
- Flow searches the web. When a task or a question needs facts Flow does not have, like the weather, a score or opening hours, Flow looks them up by itself and answers in the notch, with the pages it used as short source links under the answer; no browser opens. It searches DuckDuckGo with no account and no key, and reads a few pages as plain text without running their scripts, or uses Anthropic's own web search with an Anthropic key. Only the words of your request are searched, never what is on your screen. The notch shows "Searching the web" and "Reading" lines while it happens. Plain questions typed or said to Flow ("who won the game last night?") go to it too.
- Settings, Agent has a new switch, "Flow can search the web", on.
- Flow can hear your Mac. When a task depends on a sound, such as a note on an ear-training page, a recording or a video's words, Flow listens for a few seconds to what the Mac plays (not the microphone) and works with what it heard instead of asking you to listen: tones as notes with their octave and how far off pitch they are, the interval from one to the next, chords, speech written down with times, other sounds by their shape and loudness, or silence. It can press a Play button just as it starts listening, so it hears the sound from the start. The sound stays on your Mac and is never saved; only a short text of what Flow heard goes to the model you chose. The notch says "Listening to the Mac" with the sound's level while it listens. It uses the Screen Recording permission, and you can turn it off in Settings, Agent, Permissions. `flowship --hear-test` plays two quiet tones and prints what Flow heard.
- Feel the notch. On a Mac with a Force Touch trackpad, the notch taps your finger: a crisp tick when your pointer reaches it, a softer one when it leaves, a firmer tap when Flow starts listening, a rising double tap when Flow's answer is ready, and three taps when Flow stopped. Quick passes along its edge never buzz. Turn it off in Settings, Agent.
- Flow works like a quick, careful person at your Mac. A request typed in the notch goes straight to work, with no separate planning step and no waiting on the question about personal details, and the first words of Flow's answer show as it writes them, about a second after you send it. Flow runs each action as soon as the model has written it, waits for the screen only as long as it takes to change, pastes longer text instead of typing it key by key, and keeps one model for the whole task so its replies get faster after the first. It reads each window as a short summary within a fixed size, adds a picture from a live view only when the text leaves it blind (a canvas, a game, a map), and can click, drag, scroll and point anywhere in a window, judged by what is under the pointer like any other action. When it asks about sending personal details, you can answer Always for that provider; Settings, Privacy lists those answers and removes them. `flowship --perception-test` measures the summary against the old reading and runs a few read-only tasks with your model.
- Flow acts with its own cursor. Its cursor on screen moves like a skilled hand: quick hops and longer reaches timed by how far and how small the target is, a slight curve, a small settle at the end of a long move, and a new target taken mid-move without stopping. It moves at the display's own rate, to fractions of a point, and Flow's click lands only once its cursor is there. Your pointer never moves; if you move it while Flow is about to click, Flow waits. `flowship --motion-test` times Flow's cursor frame by frame and checks your pointer stayed put.
- The notch. On a Mac, Flow shows what it is doing at the top of the screen: a black shape that grows out of the notch, or a small box at the top centre on a display without one. It listens while you talk, shows Flow's voice while it speaks, and shows the app and what Flow is doing while it works. Point at it to open it: Stop, Use it now, and a field to type to Flow, with Flow's answers and steps under it. Pointing at it never takes the keyboard from your app. When Flow starts a task, a small card grows out of the notch by itself with the task, its status, what Flow is doing and its progress; when the task ends the card shows how it went for a few seconds, then the notch goes quiet. The open panel also lists your recent tasks and has a Settings button.
- `flowship --layers` prints the windows on screen front to back and checks that every FlowShip surface is above every other app; `flowship --layers 5` watches for 5 seconds first.
- Agent mode fades in. When Agent mode starts, what Flow shows comes in one part after another, in under half a second: Flow's ring (while it works on a task), then the notch's content, then Flow beside the pointer; and they leave the other way round, quicker. Starting again mid-fade carries on from where it is, so quick presses never flash. With Reduce Motion on it is a short plain cross-fade. The fade never delays Flow listening or working. `flowship --fade-test` times every frame of the fade on your screen, once, and says PASS when none dropped.
- Talk to Flow while it works. Once Flow starts a task it keeps listening until the task ends, so you can just speak: what you say goes to the task as a note and shows on the notch as your words, and Flow holds its next action while you talk so your words come first. Say "stop", "cancel" or "never mind" to stop it, "wait" or "hold on" to pause it, and "go on" or "continue" to let it carry on; these act at once, with no model. Your voice is turned into words on this Mac by the speech model you already use, and nothing leaves the computer for it. Flow never hears its own voice as yours, and talking over it cuts it off. The notch's card shows the microphone's level while Flow listens, and its open panel has a mic toggle. Holding fn and Control while a task runs now adds what you say to that task instead of starting a second one. Turn listening off in Settings, Agent, Permissions.
- Take the Mac back any time in Watch mode. Moving the mouse, clicking, scrolling or typing pauses Flow before its next action and the notch says "Paused: you're using the Mac"; Flow takes over again by itself a moment and a half after you stop, or at once with Resume on the notch. Flow's own clicks and keys never count. Ghost mode keeps its own way of waiting for you.
- Spoken progress. Flow can say a short word now and then on how a task is going, such as a new app it moved to. Off by default; turn it on in Settings, Agent, Permissions.
- Flow beside the pointer. While Flow listens, works or speaks, its ghost mark sits beside your pointer, with its short answers in a small bubble, and it can fly to a place on screen to show where it acts. It never takes a click. Turn it off in Settings, Agent.

### Changed

- Flow is as fast as it can be unless you ask for a human pace. Fast has no wait that is only for show: Flow's cursor is quicker, short text is typed as fast as apps take it, its goal is a line instead of a paragraph, it talks less between steps, and a question it answered without touching anything ends there instead of being checked again. Say "at a human pace", "slow down" or "so I can follow" and it works the way a person does, for that task, or from now on if you say so.
- The app's pages are organized. What Flow knows has one home (Agent), what Flow can do is with its abilities, Flow's settings are four tabs, the emergency stop, rules and Mac access are together under Permissions and safety, the models are together under Models and speed, and every switch is on the right. Old addresses and searches still find their page.

### Removed

- Drawings: Flow no longer draws arrows, circles and notes over your apps. Lessons replace them.

### Fixed

- A web search Flow makes in the same step as another action no longer ends the task with "Anthropic did not accept the request", and no longer turns web search off for the rest of it.
- When Flow cannot reach your AI provider, it says why: offline, the address could not be looked up, the proxy wants a sign-in, a Wi-Fi sign-in page or a filter answered instead, the network blocked it, or no answer in time.
- A database that is only busy, or on a full disk, is no longer taken for a broken one and replaced by an empty one. A damaged one goes aside with its log.
- Selecting an item in System Settings' sidebar, or a pane from its View or Window menus, no longer asks first: looking at a setting is not changing it. Turning something on or off, a slider or a pop-up's choice still asks as your mode says.
- The interaction course answers fairly: a course page counts in a Safari window with a profile's name in its title, Flow's own questions are skipped so it decides for itself, Flow hears no room speech during it, and only the person's own pointer movement (never Flow's) fails a task.
- Your music keeps playing cleanly while Flow listens. The microphone opens once for a whole task and stays on the Mac's own microphone when AirPods or another Bluetooth headset is your default input, so the headset never switches to call audio. Putting AirPods in or taking them out mid-task leaves the microphone where it is, with no error and no sound. Interface sounds and Flow's voice share one audio output that opens once instead of per sound, and nothing is turned down. `flowship --audio-check` watches every audio device while FlowShip plays a sound, records, listens to the Mac and speaks, and fails on any glitch.
- Talk in the room no longer slows Flow down or reaches its task. While Flow works it listens only for words addressed to it: words that name it ("Flow, use the blue one" or your wake word), a reply within 8 seconds of Flow speaking to you or asking you something, or anything you say while holding the Agent keys. Conversations, a television, a call or song lyrics are ignored: never a note to the task and never a pause. When you answer Flow, it waits at most about a second for your words. The notch's Stop, Esc twice and the Kill Switch always stop Flow.
- Typing in another app no longer pauses Flow. In Watch mode Flow pauses only when you touch what it is working in: a key while its app is in front, or a click, a scroll or the pointer over its window. It goes on about a second after you stop, and the log says why it paused.
- Video plays smoothly with FlowShip open. FlowShip no longer keeps a see-through window over the whole screen: Agent mode's overlay is on screen only while Flow shows something on it and leaves a moment after, and at rest the notch's window shrinks to the camera housing, which full-screen video never reaches, and grows back before your pointer reaches the notch, with nothing on it moving. Nothing in the notch or the overlay runs while they are at rest.
- Flow selects items in sidebars and lists. Clicking a row of a table, an outline or a source list (the System Settings sidebar, Finder's sidebar, a mail list, a file list) now selects it the way the app expects, checks that it took, and falls back to a click at the row's centre with Flow's own cursor; it never opens a context menu instead. Asked to open an item, Flow opens it like a double click. Anything with no press of its own (a picture, a label) is clicked at its centre. Before, these steps failed with "does not support press".
- Flow's cursor, the notch and its ring move at your display's full frame rate (120 a second on a ProMotion Mac) instead of the 60 that web pages in apps get by default.
- With Bluetooth headphones, Flow and dictation listen through the Mac's own microphone when you have not picked one, so your headphones keep their music quality instead of switching to call audio while Flow listens.
- Prompt Mode follows the shape of a good prompt. The request comes first as a clear goal (several asks as a list), then the background, then the requirements and what done means as lists, in the labels the assistant reads best, from every sentence you said and nothing else. It no longer puts tags such as `<task>` in your text, and no prompt delimiter or template token from a model can reach your app: one last check removes them, and never touches words you said.
- Prompt Mode no longer makes you wait. The prompt is in the app as soon as your words are, instead of after about four seconds of waiting for the on-device model, which was slow and often answered or invented parts of the request.
- Long dictations keep every word. Phrases that only looked like corrections no longer delete text: "delete that old file", "ignore that warning", "don't forget that", "can you make that button blue", "never mind the cost" and "sorry about that" stay as you said them, and "the first thing is" no longer turns your sentences into a broken list. A cleanup by Flow's model that shortens, summarizes or adds words is not used.
- Dictation lands within about a second of the stop. With Medium cleanup, Flow's model tidies a dictation only when it can finish in time on your Mac, and the rules' cleanup goes in otherwise; the model is loaded while you speak. The log says how many milliseconds after the stop each text reached the app.
- The notch no longer slides away from the camera when you swipe between desktops or into a full-screen app. It used to move with the sliding desktop and its menu bar while the real notch stayed put, so for the length of the swipe there were two notches. Flow's ring, Flow beside the pointer, the dictation popup and the approval queue hold still the same way.
- The notch no longer stays stuck open after you type in it. A click anywhere off its black shape now closes it at once and gives the keyboard back to your app, and the click still reaches what you clicked. Switching apps or Spaces, sleep and lock close it too, wherever the pointer is, and Esc closes it. Words you typed but did not send are still there when you open it again. It also waits a little longer before it opens, so a pointer passing on its way to the menu bar no longer opens it.
- The notch no longer glitches when you point on and off it or hold the dictation key. Its window used to be resized twice for every change, around the animation, so the shape could stretch, shift or blank for a frame, and quick hovers stacked those resizes. Now the window is made once, large enough for every state, and never moves: only the black shape inside it changes. Pointing on and off quickly turns the shape back from where it is, with one animation at a time. At rest on a notched Mac the shape sits inside the camera housing, so no sliver or outline shows beside it. Clicks anywhere but the black shape go to the app or menu bar under it. Each finished change writes one short line to FlowShip's log, with its time, frames and longest frame.
- `flowship --fade-test` runs one pass, whatever number you give it, ends by itself after about four seconds and takes down what it showed.

### Changed

- Flow reads out what it writes the way a person would: numbers, dates, times, money, units, formulas ("x^2", "SO4 2-"), file names, shortcuts, web addresses, acronyms and short forms like "Dr." and "e.g.". Hard words the voices got wrong, such as hypotenuse, isosceles, cosine and cation, are now said right. The caption still shows the text as written.
- Flow talks without long silences. The next sentence is made while the last one plays and follows it after a short natural pause, and a long first sentence starts before Flow has finished writing it. Stop still cuts the sound at once.
- Flow leaves when it is done. When a task ends, the companion beside the pointer goes with the overlay at once instead of staying up for the result; only the notch keeps the result card for its four seconds. `flowship --transition-test` now requires the overlay and the companion to be gone within about a second of the end, and judges the notch once its result card and settle are over.
- Flow starts talking at its first sentence. Spoken replies now begin as soon as the first whole sentence of Flow's answer is written, and the rest follows sentence by sentence while it is still being written, instead of after the whole reply and the end of the task; a reply already said this way is not said again, and Esc, Stop or talking over Flow still silences it at once. When Flow's own voices are not downloaded, the Mac voice that stands in is made ready at launch instead of on the first reply.
- Flow sets up faster and says where the time goes. The window in front is read while the key is read and the connection opens, instead of after, and every task logs its latency from the moment the request was sent: the set-up, the first byte of the reply, the first action and the first spoken words, with the size of the first request.
- Flow answers sooner. A question that needs no action on the screen is answered in the one reply that writes it, with no second round trip only to close the task, and a task that acts sets its goal, takes its first steps and, when that is all it needs, finishes in its first reply.

- Submitting always asks. Any action that hands work in or makes something public or final for other people (submit, turn in, send, post, publish, check out, an answer that locks once given) now waits for your OK in every permission mode, Rogue and Custom included. When your own request says to submit it ("and submit it"), a single submit runs under your mode's usual rule, but handing in a whole assignment, test or quiz still asks once.

- Flow arrives and leaves like a person. Its cursor comes out of the notch when a task starts and glides back into it when the task ends, then fades, instead of vanishing where it stopped. After a Watch task the app you were in comes back to the front with its focus as you left it, unless you asked Flow to open or show you something. `flowship --transition-test` starts and ends a pretend task on the running app (no model, no action) and checks that everything comes up and then goes: the overlay off the screen, the microphone closed, the live view and the Mac's sound capture stopped, nothing listening, and the notch at rest.
- FlowShip is ready the moment it is open. At launch it brings everything up in the background, in order and never during your first dictation: the speech helper and model, the sounds, the permission states, a connection to your AI provider (so the first Agent request skips the connection set-up, about 30 to 60 ms and up to a second on a slow network), then Flow's on-device model and its voice. The log says "ready in N ms" with each part's time. Flow's model and voice now stay loaded while your Mac has memory to spare, instead of closing after a few idle minutes, and let go when memory gets tight; the log says which and why.
- Flow gets on with it. A task no longer starts with "On it. I'll work in your open apps", and Flow is told never to hand you a step it can take itself or open with "Got it" or "Sure": its first words are what it is doing.
- Esc stops a task when you press it twice within a second. The first press quiets Flow's voice and the notch says "Press Esc again to stop", so a stray Esc meant for your app never ends a task. While Flow only speaks, one Esc still stops it, and Esc still cancels a dictation and closes the note field. The Stop button on the notch is unchanged.
- On a Mac, FlowShip stays on top of everything: the notch, Flow's ring and cursor, Flow beside the pointer, the dictation popup and the approval queue now sit above full-screen apps, the Dock, the menu bar and other apps' floating panels, on every Space. macOS 27's own menu bar window could cover the notch before. The screen saver and the lock screen still cover FlowShip, and nothing takes focus from your app.
- On a Mac, the banner under the top edge in Watch mode and Ghost mode's indicator are now part of the notch, so there is one thing at the top of the screen. Tell Flow is the notch's field while Flow works. Windows keeps the banner and the indicator for now.

- Two modes, two keys. Hold fn to dictate. Hold fn and Control for Agent mode: what you say goes to Flow. Pressing Control while you already dictate switches that dictation to Agent mode. Voice edits of selected text move to fn and Option, and fn and A no longer asks Flow, so it is the Mac's shortcut again. Settings you saved move once; a key you chose yourself stays. Windows keeps its keys for now.
- Saying "Hey Flow" while you dictate now switches to Agent mode as you speak: the popup says Flow is listening as soon as it hears the wake word and the start of a request. What you said before it is typed, "Hey Flow" is not, and the rest goes to Flow.

### Added

- Flow chooses in dropdowns in one step, by the option's words: pop-up buttons and menu buttons in apps (System Settings, TextEdit's format bar), a web page's pop-up menu in Safari or Chrome, and dropdowns pages build themselves. It opens the dropdown, picks the option, and checks it took, in Watch and Ghost mode. When the option is not there, Flow hears which options are.
- Flow types the way a person does, key by key with an uneven rhythm, so pages react to each key. Long or multi-line text still goes in at once, so a line break never sends a chat message.
- Math answers: Flow types math into math editors (DeltaMath, Desmos, IXL and the like) from its written form, building fractions, exponents and roots the way the editor expects.

### Fixed

- Voice edits set to fn and Option now start with Option. Before, the Mac listened only for Control, so that setting did nothing.
- An open menu or dropdown list now shows its options when Flow reads the screen. Before, Flow opened a menu and then could not see what was in it.
- Flow no longer presses a web page's pop-up menu open in Safari. The menu Safari draws for it is out of Flow's reach and held Safari until it closed; Flow now chooses the option without opening it.
- In Chrome, the FlowShip extension presses controls the way a mouse click arrives, so dropdowns that only react to the mouse going down open and choose.

## [0.2.5] - 2026-12-09

Tell Flow takes your note right on the overlay, so you can steer Flow without leaving the app it is working in.

### Fixed

- Tell Flow on the screen overlay brought up FlowShip's window, which took the focus from the app Flow was working in and interrupted the task. It now opens a text box in the overlay's banner: type your note there (for example, which option to pick from a menu) and press Return. The app Flow works in stays in front, Flow waits while you type and then acts on the note, and Esc or Cancel closes the box without stopping Flow.

## [0.2.4] - 2026-12-08

Flow finishes long screen tasks instead of offering to keep going, and FlowShip no longer shows a second copy of itself in the Dock.

### Fixed

- Flow stopped part way through a long screen task, such as a 33-question formative, and offered to "keep going" instead of finishing. It now works until the whole task is done. A reply that stops early with work left is sent back to the model to carry on; Flow still stops for a step only you can take, such as a sign-in, a payment, or the final Submit.
- A second FlowShip appeared in the Dock the first time Flow looked at the screen during a task. That was the speech engine, which lives inside the app and was shown as an app of its own once FlowShip got its Dock icon. It now always stays in the background.

## [0.2.3] - 2026-12-07

Flow tells a request from dictation without the wake word, reads a browser's tabs while a video plays in full screen, and no longer opens an app that is already open.

### Added

- Smart parsing. Say a request while you dictate, without the wake word, and Flow tells it from words to type. "Flow, open Safari" always goes to Flow. A command about your computer, like "open Safari" or "do my DeltaMath homework", goes to Flow when no text field is selected. When it could be either, such as "close the window" said into a chat box, a card at the edge of the screen asks, with Ask Flow and Type it. With no answer in 12 seconds the words are typed. In an AI chat, a code editor, or a terminal, only "Flow" at the start hands a command over, because commands are what you type there. Turn it off in Settings, Agent, Wake word. [Starting Flow](docs/wake-word.md).

### Fixed

- Flow could not read Safari's tabs while a video played in full screen, so a request about a tab failed. macOS then lists only the video's window; Flow now also reads the browser's main window, where the tab bar is. The same holds for every browser, and reading the screen now gives the page instead of the video's cover.
- After a failed read, Flow tried to open an app that was already running, which could start a second copy or a new window. An app that is running with a window is now brought up and never started again, and Flow never opens FlowShip itself. When a browser's tabs cannot be read, Flow is told to read the page in front and to say what it found, not to open the browser again.

## [0.2.2] - 2026-12-06

Obvious mode for plain requests, voices you can shape, a Prompt Mode that fits each request and assistant, names Flow keeps learning from your folders, and fixes for the overlays, the Dock icon and the wake word microphone.

### Added

- Obvious mode. A plain request, like "Hey Flow, play some Christmas music", "open Safari", "pause the music" or "set the volume to 40 percent", runs at once from a fixed recipe on your Mac instead of being planned by a model, so it is done in a second or two and uses no key. In a longer request ("play some Christmas music, and then tidy my Downloads folder") the plain part runs first and the rest goes to Flow as before, in the order you said it. Music plays in Apple Music: a kind of music, an artist or a song from its catalog, or one of your own playlists. To find it, FlowShip sends only the search words to Apple's public search. Anything that sends, buys, deletes or changes a setting, and anything with a condition or a time in it, still goes to the full agent. Your permission mode, Watch and Ghost, the approval queue and the rules for a request Flow only heard apply as before. The bubble shows one line when it is done, such as "Playing Christmas music in Apple Music". The switch is in Settings, Agent, Permissions, and it is on by default. [Obvious mode](docs/obvious-mode.md).
- You can shape how Flow sounds. Settings, Agent, Voice now shows the five voices with a line on each one's character and a Preview, and four sliders for the chosen voice: Pace, Pitch, Expressiveness (from flat and calm to lively) and Volume, each with a reset. Type any line and press Play to hear it with the sliders as they stand. Every voice keeps its own settings, and the pace you had set carries over to all of them. The Mac voice, which stands in while the voices download, follows pace, pitch and volume. Replies start as fast as before. [Flow's voices](docs/voices.md).

### Changed

- Prompt Mode fits the prompt to the request and to the assistant. It tells a coding task from a question, a writing request, a research ask, or an analysis, and tells Claude, Claude Code, ChatGPT, Codex, Cursor's web agents, Gemini, Copilot, Perplexity, and others apart. Each prompt follows that maker's published prompting advice, such as XML tags for Claude and a goal with a done check for Codex, and keeps only your words. Prompt Mode now also runs in the Codex app and in a terminal running Claude Code. [Prompt Mode](docs/prompt-mode.md).
- What Flow knows keeps learning from your folders. Once you allow Folders, Flow learns the names in your file names as well as your folder names (never what is inside a file), looks again every 20 minutes at the lowest priority, and ranks every name by how often and how lately it shows up, so a project you start today is known today. A word that sounds like one of your names is spelled your way ("Crillion" becomes Krillion once a Krillion folder or file exists). A spelling you fix just after you dictate is learned with how it was heard and counts for more. Names Flow no longer finds in your folders are forgotten after 30 days. [Privacy](docs/privacy.md).
- FlowShip is in the Dock while it runs, as well as in the menu bar. A click on its Dock icon opens the FlowShip window, or setup if it is not finished.

### Fixed

- The dictation popup, Flow's box and ring, and the approval queue sometimes stopped appearing while the app kept working. macOS paused their hidden pages and could unload them after a few minutes; now they stay ready, and a page macOS ends is loaded again.
- The wake word listener turned the microphone on and off every two seconds, so the microphone indicator flickered and listening lagged. It now keeps one recording open while it listens. It still stops while the screen is locked, while you dictate, and while Flow speaks.

## [0.2.0] - 2026-12-04

The Flow upgrade: Ghost mode, the approval queue, a wake word without a key, Buddies, Premium, a setup for each device, a Chrome extension, a reliable update system, and a live transcript.

### Added

- Ghost mode works. Flow does its steps in the background while you keep working, and a small indicator below the notch names the app it is in. [Ghost mode](docs/ghost-mode.md).
- The approval queue: a small stack of cards at the right edge of the screen, with Allow, Deny, and Allow All. It never takes your typing focus.
- A plain warning when Ghost mode and Rogue mode are both on.
- Pixel icons for the ghost and for common apps, drawn in the repository. Each app icon has its own colors.
- Keys that start Flow: the talk key alone dictates, and on a new install the talk key with A asks Flow. Settings, Keyboard, Shortcuts changes them. [Starting Flow](docs/wake-word.md).
- The wake word without a key, off until you turn it on, with a wake word of your own and a microphone indicator.
- Setup questions for other agents: Claude or Codex can ask you the same setup questions as the FlowShip window.
- One Keychain item for all your keys, read once per launch, and a one-pass permission step for Microphone, Accessibility, and Screen Recording.
- Flow asks before it sends personal items (such as contact names) to a cloud model, and says which items. The data map in [docs/privacy.md](docs/privacy.md) lists every source.
- Flow follows the same rules on every provider and says plainly when a model declines a task.
- Flow picks the model when you add a key. Change is still there.
- Flow Buddies: helpers that do parts of a large task at the same time. Flow asks first and says that they use your usage faster.
- Premium, $12 a month with a Google account: Agent and Flow without your own key, paced after heavy use and never cut off. The Account and plan screen, the PREMIUM badge, and [docs/pricing.md](docs/pricing.md). Premium is not on sale until its service is switched on.
- A setup for each device: FlowShip reads your Mac, you pick Best quality, Balanced, or Longest battery, and everything downloads in one pass.
- The FlowShip Chrome extension, so Flow can work in a background tab. It is not in the Chrome Web Store yet. [Chrome](docs/chrome-extension.md).
- One-click Flow MCP setup for Claude Code, Claude Desktop, and Codex in Settings, Other agents, and plugin files for Claude Code and Codex. [Flow MCP](docs/mcp.md).
- Reload to update, signed update files for Stable and Dev, and draft releases that only the owner publishes. [Updates](docs/updates.md).
- A faster Flow Agent: quick steps use a fast model, and a strong one plans. Each task keeps a timing record.
- Names for the models FlowShip runs: Sounder, Sounder Europe, Sounder World, Helm, Tiller, Hailer, and for Premium Flagship and Clipper. Settings always shows the real model under each name.
- The live transcript: a box in the popup that shows your words as you speak, with removed words struck through. Settings, Speech, Live transcript turns it off. [Live transcript](docs/live-transcript.md).
- A Windows version, written but not yet built into an installer or tried on a PC.
- A branded install window for the disk image, and a pixel Google icon on the sign-in buttons.
- An account step in setup: Sign in with Google or Continue free. An account has an @username and shows your profile photo as pixel art. FlowShip keeps no email and no name.
- Premium runs on three providers, spread evenly: Claude through Anthropic or OpenRouter, and GPT through OpenAI. The app and the site name every model.
- A privacy page and a terms page on the website.
- macOS asks for your Keychain password once after an update, not at every launch, and setup comes back to the same step after macOS restarts FlowShip for a permission.
- The dictation popup appears and leaves with a stepped pixel reveal.

### Changed

- Ninja mode is now Ghost mode everywhere. Saved settings that say ninja load as Ghost.
- The button that offers an update now reads Reload to update.
- Flow and Code use the key marked In use first, and Flow and Agent use Premium when no key is in use. Code stays on your own key.
- The setup picks the speech model for you instead of asking you to choose.

### Fixed

- Ghost mode refused to work in the app you were using and kept retrying, and keys meant for web pages were usually ignored.
- The planner for a remote model was rejected twice with "compiled grammar is too large".
- Text pasted in Ghost mode could be typed twice, because Flow read the field back too early.
- Flow's look no longer raises the Screen Recording prompt in the middle of a task. It says where to turn it on.
- Release builds now carry the cloud service's address, so accounts and Premium work in an installed app.

### Security

- A request Flow only heard runs in Auto mode at most, never takes its mode from spoken words, waits 4 seconds with Stop on screen, and is one at a time.
- Updates are signed with two keys. FlowShip trusts the Stable key for releases and the Dev key only for Dev builds, and the signature must name the exact version.
- Every Mac build is signed with a stable identity, never ad hoc. Dev builds use their own certificate.
- Flow's browser tools open without a question only an address you gave or a link on a page it read. Every other address asks first.
- Flow asks before it changes a field that holds text it did not write, in every permission mode, in the app and in Chrome.
- The cloud service takes a live Stripe key only when every live setting is in place, and its Stripe calls are limited to a short list.
- Model files are checked against a signed record, and the Chrome extension talks to FlowShip only through Chrome's native messaging, with no open port.
- A change another agent makes to your setup goes through the approval queue, and only your own Allow counts.

### Behavior changes

- A request Flow heard (the wake word without a key) shows its words for 4 seconds, runs in Auto mode at most, and asks Allow or Deny in the approval queue where it needs your OK. With Ask before running what Flow heard on, it asks first. A heard coding request waits in Code as a draft.
- In Ghost mode a field that holds your text asks first, in every permission mode. Flow's keys and text go only into a field it focused itself or typed into by name.
- In Ghost mode a menu command that acts on a window, such as Save or Send, runs only in a window Flow typed into or opened.
- Changing the device choice never downloads by itself. A new choice that needs files shows Download and Not now.
- An unpaid Premium renewal keeps Premium for 3 days, and a new purchase is refused while an invoice is unpaid.
- The setup has seven steps: Hello, Permissions, the talk key, This Mac, Getting to know you, Try each mode, and Ready. Input Monitoring is no longer asked in setup.
- On a new install the talk key with A asks Flow. An install from before keeps its keys, with no second key added.
- The wake word without a key stops while Flow is speaking, while the screen is locked or asleep, and while you dictate.
- Questions from Flow and from other agents appear in the approval queue. Nothing is denied for you any more.
- A running task follows the stricter of the mode it started in and the mode set now. A looser mode never loosens a running task.
- After a payment error on your OpenRouter key, Flow stops and asks before it uses a free model, which may train on what it is sent.
- Flow opens an address it built itself only after asking. In Auto and Custom it asks before it types into a page on a site you did not name.
- Longest battery uses the Mac's own voice for Flow's replies.
- The live transcript is on by default, and people can see it if you share your screen.
- Your saved keys move into one Keychain item once. If you say no when macOS asks, they stay where they are.
- Dev builds stay drafts until the owner turns on Dev publishing. A Dev build is a different app to macOS, so switching channels asks the permission questions once.
- A Flow MCP entry you wrote by hand is left alone by Connect and Disconnect, unless you ask to replace it.

## [0.1.2] - 2026-12-03

Not released by itself. It ships as part of 0.2.0.

### Fixed

- The fn key and the other trigger keys work right after you turn on Accessibility during setup on a Mac that never had FlowShip, such as a MacBook Neo, without reopening FlowShip. If FlowShip loses the keyboard, it listens again by itself once Accessibility is back.

## [0.1.1] - 2026-12-03

### Added

- Any AI provider's API key works for Flow and Code: Google Gemini (including Google's new `AQ.` keys), Groq, OpenRouter, Cloudflare Workers AI, NVIDIA, Cerebras, Hugging Face, Together AI, and any OpenAI-compatible service, including Ollama or LM Studio on your Mac.
- Show models picks the model from the provider's own list, and picks one that can see the screen when the provider has one. Change model switches a saved key's model.
- Use this key chooses which saved key Flow and Code use.
- [Free keys](docs/free-keys.md): where to get a free key, the limits, and what each provider does with what you send.

### Changed

- Flow sees the screen with any model that takes pictures, not only Claude. A model that reads text only gets the screen as text.
- Flow and Code use the newest key you saved or picked, instead of always Anthropic first.

### Removed

- GitHub tokens are turned away with the reason: GitHub Models closed on July 30, 2026.

## [0.1.0] - 2026-12-03

The first preview, for Apple silicon Macs on macOS 26 or later.

### Added

- Scribe: hold fn, talk, and FlowShip types what you said into the app you are using. Speech recognition runs on your Mac.
- Smart mode: names and spellings from context (Ashlee, not Ashley), a style for each app, and Prompt Mode in AI chat apps.
- What Flow knows: with your permission, Flow learns the people, apps, places, and sites on your Mac and spells them right.
- Natural edits: corrections ("at three, actually four", "never mind"), spoken lists with a colon and one entry per line, and spoken punctuation.
- Agent (experimental): ask Flow to do things on your Mac, in Watch or Ninja mode. Say "Hey Flow" while dictating to hand off a task, or press Tell Flow to add a note while it works. It never types passwords.
- Code (experimental): a coding terminal with your own API key.
- Updates: FlowShip checks for updates in the background and shows an "Update FlowShip" button. Settings has a Stable and a Dev channel.
- Open source under MIT OR Apache-2.0. Inkstep fonts under OFL-1.1.

### Known issues

- Not notarized by Apple yet, so the first launch needs Open Anyway in System Settings, Privacy & Security.
- No Windows build yet.

[Unreleased]: https://github.com/nealrau/flowship/compare/v0.2.5...HEAD
[0.2.5]: https://github.com/nealrau/flowship/compare/v0.2.4...v0.2.5
[0.2.4]: https://github.com/nealrau/flowship/compare/v0.2.3...v0.2.4
[0.2.3]: https://github.com/nealrau/flowship/compare/v0.2.2...v0.2.3
[0.2.2]: https://github.com/nealrau/flowship/compare/v0.2.0...v0.2.2
[0.2.0]: https://github.com/nealrau/flowship/compare/v0.1.1...v0.2.0
[0.1.2]: https://github.com/nealrau/flowship/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/nealrau/flowship/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/nealrau/flowship/releases/tag/v0.1.0
