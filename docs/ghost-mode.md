# Ghost mode and the approval queue

Flow can work in two ways, and it can ask your OK in one place. This page says what each does and what Flow asks before it acts.

## Watch and Ghost

Choose how Flow works in Settings, Agent.

- **Watch.** Apps come forward, Flow's cursor shows each step, and a yellow ring marks the screen. Press Esc twice to stop; moving the mouse or typing pauses Flow until you stop.
- **Ghost.** Steps run in the background while you keep working. Your mouse and keyboard stay yours. The only sign on screen is the notch at the top of the screen. It says that Flow is working and in which app.

## The notch

On a Mac, Flow shows what it is doing at the top of the screen. On a Mac with a notch, a black shape grows out of the notch. On a display without one, a small box sits at the top centre.

- **Idle.** Nothing to see: the notch itself, or a thin line at the top.
- **Listening.** While you dictate or talk to Flow, a microphone and its level.
- **Speaking.** While Flow talks, its voice as a moving line.
- **Working.** While Flow works, a small card grows out of the notch by itself: what you asked, whether it is running or waiting, what Flow is doing now, and how far along it is. When the task ends, the card says how it went for a few seconds, then goes away.

Point at it and it opens. You see what Flow is doing, with Stop, and in Ghost mode Use it now when Flow waits for the app you are in. You can also type to Flow there: what you type goes to Flow as if you said it in Agent mode, and Flow's answers and its steps show under it. While Flow works, what you type is a note for the task, as Tell Flow. Move the pointer away and it closes after a moment. It also closes when you switch to another app or Space, or the screen sleeps or locks.

The notch only takes a click on its black shape. Everywhere else, the menu bar beside it included, your click goes to what is under it. Pointing on and off it quickly turns the shape back from where it is, smoothly. Each finished change of shape writes one line to FlowShip's log, for example `notch: open in 458 ms, 56 frames, longest 9 ms, 0 window moves`.

The notch, Flow's ring and cursor, Flow beside the pointer, the dictation popup and the approval queue stay on top of everything: on every Space, over an app in full screen (a video too), over the Dock and the menu bar, and over other apps' floating panels. They never bring FlowShip forward or take you out of your Space. The screen saver and the lock screen still cover them. To see the order on screen, run `flowship --layers` (inside FlowShip.app, Contents/MacOS): it lists the windows front to back, says which app is in front, and ends with PASS when every FlowShip surface on screen is above every other app. `flowship --layers 5` also watches for 5 seconds and counts any moment one dropped behind or left the screen. `scripts/fullscreen/check.sh` in the repository runs the whole check with a small test app in full screen, in about 13 seconds. While an app zooms into full screen, macOS draws that app's window over everything for about a second; the notch is back on top when the zoom ends.

Pointing at the notch never takes the keyboard from the app you are in. Only a click into its field does, and the keyboard goes back when you send, press Esc, or click somewhere else. Questions that need your OK still wait in the approval queue at the right edge.

## How Agent mode comes in

When Agent mode starts (fn and Control, "Hey Flow", a request typed in the notch, or a task starting), what Flow shows comes in one part after another: Flow's ring first (it shows while Flow works on a task), then what the notch shows, then Flow beside the pointer, 420 ms in all, each part in about a quarter of a second. A part that comes later, such as the ring when a task starts after you spoke, fades in by itself. When Agent mode ends they leave the other way round, in 220 ms. Starting or ending again mid-fade carries on from what is on screen, so quick presses never flash. With Reduce Motion on (System Settings, Accessibility, Display) it is one short plain cross-fade. The fade is only what you see: Flow listens and works from the first moment.

To time it on your Mac, run `flowship --fade-test` (inside FlowShip.app, Contents/MacOS) while FlowShip runs. It enters and leaves Agent mode once on the real ring, notch and companion, without starting a task or the microphone, and prints the fade's frames, the longest frame, and how many frames dropped, ending with PASS when none did. It runs once whatever number you give it, takes about four seconds, and takes down what it showed. The ring shows on the screen while it runs. In the browser preview, /fade-preview freezes the entrance at a time (`?t=210`) with 8 frames side by side.

## Flow beside the pointer

While Flow listens, works or speaks, its ghost mark sits just below and to the right of your pointer and moves with it. Flow's short answers and how a task ended show in a small bubble next to it, then fade. When Flow shows you a place on screen, the mark flies there, rests with a short label, and comes back. It never takes a click or the keyboard. Turn it off in Settings, Agent, Permissions: "Flow beside the pointer". For now it shows on the main display only.

On Windows, the banner and the indicator stay as they were for now, and there is no notch or companion yet.

You can also say "in ghost mode" or "in watch mode" when you ask Flow by voice, to choose for that one task.

If both Ghost and Rogue (the permission mode that does not ask) are on, Flow warns you in plain words, because you may not see what it did until it is done.

## Where Ghost mode types

In Ghost mode Flow never types into whatever happens to have the focus. Its keys and text go only into a field it focused itself, or typed into by name. If it has none, a key or typing step does nothing, and Flow is told to focus a field first. This keeps Flow's keys out of what you are writing.

- **A field that already holds your text.** If Flow is about to change a field that holds text it did not write, it asks you first, in the approval queue. The card offers Allow and Deny only, and a standing answer never covers it. If you do not answer, the answer is no. The card shows you the start of your text and says that, if you allow, Flow's model will read it. Flow's refusals never quote the text, and the model cannot approve itself by asking again. Reading the screen sends what the fields that are not secret hold, as [the privacy page](privacy.md) says.
- **Menu commands.** A command that edits the selection or the caret (cut, copy, paste, select all, undo) follows the same rule as typing. A command that works on a window, such as Save or Send, runs only when that window is one Flow typed into or opened itself, or when the command is for the whole app. So it cannot save or send your own draft. Anything refused says what to do instead, such as switching to Watch mode for that step.
- **Passwords.** Flow never types into a password field or any other secret field, in any mode.
- **Spending and installing.** Buying, paying, and installing software always wait for your OK, in every mode.

On Windows, Ghost mode does not open apps, pages, or Settings yet. Those steps stop and tell you to switch to Watch mode.

## Obvious mode

A plain request, such as "play some Christmas music" or "open Safari", runs from a fixed recipe instead of being planned by a model, and short writing ("write a warm greeting to Ashlee") is done by the model on your Mac and goes in where your own cursor is. Its steps are ordinary steps: they follow Watch or Ghost and your permission mode, and one that needs your OK waits in the approval queue like any other. See [Obvious mode](obvious-mode.md).

## The approval queue

When Flow, or another agent you allowed, needs your OK, a card appears in a small queue at the right edge of the screen. The queue never takes the focus, so it never steals what you are typing.

Each card says which app wants to do what, and why. You can:

- **Allow** this one request.
- **Deny** it.
- **Allow All**, which allows this request and later requests of the same kind for one hour. Esc ends every Allow All, and Stop ends the stopped task's.

Some requests offer only Allow and Deny: spending money, installing software, starting Buddies, allowing a new app to use Flow, a field that holds your text, and anything Flow only heard. A question left unanswered counts as a no. Most questions wait 2 minutes, and a step of a task or plan waits up to 5 minutes.

The same question may also show on the Agent screen. Whichever you answer first counts, and the other card goes away.

## Buddies

For a large task, Flow can call Buddies, helpers that do parts of it at the same time. Flow asks first. The card says in plain words that this task will use your usage about a number of times faster, and gives an estimate. Deny, and Flow does the task alone. Buddies take turns on the screen, follow your permission mode, and stop on their own at a limit. A small Mac runs fewer at once, up to 4 on any Mac.

## What Flow heard

If you turned on the wake word without a key, a request that Flow only heard (not typed or keyed by you) is handled more carefully. Its card says "Flow heard this nearby. It did not come from your keyboard." and offers Allow and Deny only. See [the wake word](wake-word.md).

## Other agents

Claude Code, Codex, and other agents you allow use the same queue and the same rules. See [Flow MCP](mcp.md).
