# Starting Flow: keys, the wake word, and heard requests

You can start Flow with a key or with your voice. This page says how each works and what Flow does when it only heard you.

## Keys

- Hold the talk key (fn on a Mac, Ctrl and Win on Windows) to dictate. Let go and your words are typed.
- On a new install, hold fn and press A to ask Flow (Agent) by voice. An install from before this existed keeps the keys it had, with no second key added.
- With Right Option or Right Command as the talk key, no second key exists until you add one yourself. Those keys already do other things, so FlowShip warns you before it takes a combination.

Change keys in Settings, Keyboard, Shortcuts. A key function can be set, reset to the default, and never given to two functions at once.

## The wake word while you dictate

While you dictate, say "Hey Flow" and the rest of your sentence goes to Flow. What you said before it is typed as usual. For example, dictate an email, then say "Hey Flow, send this email to all of my staff". The email is typed, then Flow sends it.

- It is on by default. Turn it off in Settings, Agent, Wake word.
- You can set your own wake word in the same place. Two short words work best, and it has to start a sentence.
- Say "in ghost mode" or "in watch mode" to choose how Flow works this time.
- Coding work, like "fix the failing test", goes to Code.
- A plain request, like "play some Christmas music" or "open Safari", runs at once from a fixed recipe, with no model planning it. In a longer request ("play some Christmas music, and then tidy my Downloads folder") the plain part runs first and the rest goes to Flow as usual. See [Obvious mode](obvious-mode.md).

## A request without the wake word

You can also just say the request while you dictate. Flow tells a request from words to type, and asks you when it cannot tell.

- "Flow, open Safari" always goes to Flow. Saying the name first is the sure way.
- A command about your computer, like "open Safari", "close all windows", or "do my DeltaMath homework", goes to Flow when no text field is selected. There is nowhere to type it, so it is for Flow.
- The same command said with the cursor in a text field could be either. A card at the edge of the screen asks, with two buttons: Ask Flow and Type it. The card never takes your typing focus. With no answer in 12 seconds, the words are typed.
- A sentence for a person, like "send me the report by Friday" or "close the window when you leave", is typed as always.
- In an AI chat, a code editor, or a terminal, commands are what you type. There, only "Flow" at the start hands one to Flow.
- A voice edit and a key bound to Flow work as before. This only reads plain dictation.

It is on by default. Turn it off in Settings, Agent, Wake word, with "Tell requests for Flow from dictation". The check runs on your Mac and sends nothing anywhere.

## The wake word without a key

Settings, Agent, Wake word has a second switch: Listen for the wake word without a key. It is off until you turn it on.

While it is on:

- The microphone stays open, and the microphone indicator shows it. The menu bar menu has Stop listening.
- What you say is checked on your Mac, by the speech model FlowShip already uses. Speech without the wake word is dropped at once. It is never kept, logged, or sent.
- It stops while the screen is locked or asleep, while you dictate, and while Flow itself is speaking, so Flow never takes its own voice for a request.
- On a small Mac the listener starts its recognizer only after the voice gate hears real speech. Every function still works.
- It works only where FlowShip can tell that the screen is locked. Where it cannot, the switch stays off and says why.

## What a heard request does

Anyone near your computer, a video or a call included, can say the wake word. So a request that Flow only heard is held to stricter rules than your own.

1. Flow shows the words it heard, with a Stop button. For 4 seconds nothing is planned and nothing leaves your Mac. Press Esc or Stop to cancel.
2. It runs in Auto mode at most, never in Rogue, whatever your setting is. Spoken words never change the mode.
3. Its questions offer Allow and Deny only. No Allow All, and no earlier answer covers it. The card says "Flow heard this nearby. It did not come from your keyboard."
4. Flow takes one heard request at a time and drops a second one that comes meanwhile.
5. It is dropped while you are away from the Mac. When you are back, Flow says once that it heard a request and did not run it.
6. A heard coding request does not start a Code session. After your Allow in the queue, it waits in Code as a draft for you to start.

You can turn on Ask before running what Flow heard. Then Flow asks in the approval queue first, and no window comes forward. It is off by default.

A heard request that [Obvious mode](obvious-mode.md) can do from a recipe follows every rule above: the same pause with Stop, Auto mode at most, and Allow and Deny only.

See [Ghost mode and the approval queue](ghost-mode.md) for the queue, and [privacy](privacy.md) for what the listener does with audio.
