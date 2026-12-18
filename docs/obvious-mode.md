# Obvious mode

Some requests do not need an agent. "Play some Christmas music" means one thing, and doing it is harmless and easy to undo. Obvious mode sees a request like that and does it from a fixed recipe on your Mac, in a second or two, with no model planning it. "Write a warm greeting to Ashlee" is another: the model on your Mac writes it and it goes in where your cursor is. Everything else goes to Flow's full agent, as before.

It is on by default. The switch is in Settings, Agent, Permissions.

## What it takes

| You say | What Flow does | How |
|---|---|---|
| "Play some Christmas music", "play some jazz" | Plays that kind of music in Apple Music | Starts a station from a song at the top of Apple's chart for that kind of music |
| "Play Taylor Swift", "play songs by Adele" | Plays that artist | Starts a station from one of the artist's best-known songs |
| "Play Hello by Adele", "play the song Yesterday" | Plays that song, then music like it | Starts the song's station, which begins with the song |
| "Play my Summer playlist" | Plays your own playlist with that name | Music's scripting (your library only) |
| "Pause the music", "stop the music" | Pauses Apple Music | Music's scripting |
| "Resume the music", "play some music" | Carries on with what was playing | Music's scripting |
| "Skip this song", "next song", "previous song" | Skips forward or back | Music's scripting |
| "Set the volume to 40 percent", "turn it up", "turn the volume down" | Sets the sound volume, or moves it one step of 10 | The system's volume |
| "Mute the sound", "unmute the sound" | Mutes or unmutes | The system's volume |
| "Open Safari", "launch Notes" | Opens an app that is installed | The same step Agent uses to open an app |
| "Open github.com", "go to Wikipedia", "open DeltaMath" | Opens a web address, a well-known site, or a site Flow knows by name | The same step Agent uses to open a page |

### Short writing

Flow's model on your Mac writes short texts that need nothing but the words of your request. The text goes in where your cursor is, as your own words.

| You say | What Flow does |
|---|---|
| "Write a warm greeting to Ashlee", "write a thank you note to my team", "write a birthday message for Mom" | Writes it at your cursor |
| "Draft a polite decline", "make a short apology for being late", "write an out of office reply" | The same |
| "Write a note to Sam saying I'll be ten minutes late" | Writes what you said, as a note |
| "Write three subject lines about the bake sale", "write a haiku about snow" | Writes them, one on each line |
| "Write a thank you note in Spanish", "translate hello to Spanish" | Writes in that language |
| "Rewrite this to be friendlier", "make this shorter", "fix the grammar in this", "translate this to French" | Changes the text you selected |
| "Give me a title for this", "summarize this" | Writes it from the text you selected, and copies it |
| "How do you say thank you in Italian" | Shows the answer |

- **It fits the place.** An empty email gets a greeting and a sign-off with your name. A chat gets a line or two. An email you have begun gets only the text.
- **It is never sent.** Flow puts the text in and presses nothing after it.
- **One Undo takes it out.** The text goes in as one insertion, so Command and Z removes it. Undo in the action log does too, while the field still has the text and FlowShip has not been restarted.
- **No cursor in a text field.** The text is copied, and the bubble shows it with "Copied". The same happens in a terminal, when text is selected that the new text would replace, and when you moved to another app or window while Flow was writing.
- **Nobody named.** "Write a warm greeting to" and nothing after it is fine. Flow uses the name in the email's To line or of the person a chat is with, when it is certain, and greets without a name otherwise. It does not ask.
- **An email or a text by name** ("write a thank you email to my teacher") is obvious only while your cursor is in an email or a chat. Elsewhere you may mean a new message, which is the full agent's work.
- **When the model cannot start.** If the model is not downloaded, does not load within about 1.5 seconds, or memory is tight, the request goes to the full agent as before.

### Answers

Worked out by FlowShip itself, with no model, so they are exact.

| You say | You get |
|---|---|
| "What's 15 times 24", "what's the square root of 81" | 15 × 24 = 360 |
| "What's 15 percent of 80", "a 20 percent tip on 64.50", "split 84 four ways" | The amount, and the total for a tip |
| "Convert 10 miles to kilometers", "72 degrees Fahrenheit in Celsius", "how many cups are in a gallon" | The measure (US measures where the name is shared) |
| "What time is it in Tokyo" | The time there now, for about 95 cities and a few countries |
| "How many days until March 3", "what day is July 4", "what's the date in 45 days" | The count, or the day with its date |
| "How do you spell necessary" | The letters, for a word in the Mac's dictionary |

### Small jobs on the Mac

| You say | What Flow does |
|---|---|
| "Turn on dark mode", "switch to light mode" | Changes the appearance |
| "Take a screenshot" | Saves the main screen where macOS keeps screenshots. Needs Screen Recording |
| "Lock the screen" | Locks it |
| "Open the Bluetooth settings" | Opens that page of System Settings |
| "New note saying milk and eggs" | Makes a note in Notes. Undo in the action log takes it away |
| "Remind me to call Dad at 5", "remind me tomorrow at 9 to water the plants" | Adds it to your default list in Reminders, and says when it is due. Undo in the action log takes it away |

"At 5" without AM or PM is the next 5 o'clock between 7 in the morning and 10 at night. On another day, 7 to 11 is the morning and 12 to 6 the afternoon. The line always says the time it used.

When it is done, the bubble shows one short line, such as "Playing Christmas music in Apple Music". The Agent screen shows the same request as a plan made by "FlowShip Obvious mode", and the action log has each step, as for any plan.

Music, pause, skip, the volume, writing, answers and the small jobs work on a Mac. Opening an app or a page works on Windows too, in Watch mode, as it does for any plan there.

## A longer request

Obvious mode also works inside a longer request. "Hey Flow, play some Christmas music, and then write a short poem about snow in my Notes document" is two things. The music starts at once from its recipe. The poem goes to the full agent, in your own words, and runs after the music. While the music starts, the agent already plans its part, so nothing waits that does not have to.

- **Order.** Parts run in the order you said them. "Summarize my email and then play some jazz" plays the jazz after the summary.
- **Nothing lost, nothing twice.** Every word of the request is in exactly one part. The agent is given only its own part, so it never plays the music a second time.
- **Stop.** Esc or Stop ends the whole request, the parts that have not started included.
- **A step that waits.** If a part waits for your OK, the parts after it wait too.

Flow splits a request only where it is sure. It looks for "then", "and then", "after that", "also", or a new sentence, followed by words that start a request. A plain "and" splits only when every piece is obvious ("play some jazz and turn it up"). The whole request goes to the full agent, as before, when:

- the part after an obvious one points back at it ("play some jazz and then send it to Mom"),
- a text is to be written after something the full agent does first, because the cursor may be somewhere else by then,
- a note or a reminder may end before the next request starts ("new note saying milk and eggs and play some jazz"),
- an obvious part opens an app or a page and more follows ("open Safari and then search for shoes", "open Spotify and play jazz"), because what follows is probably meant to happen there,
- a part starts with "but", "first", "if", "when", "unless", "before" or the like, so the order or the meaning hangs on another part.

## What is never obvious

Obvious mode takes a request only when all of it fits one of the patterns above. When unsure, it is not obvious.

- Anything that sends, shares, buys, deletes, posts, installs, or changes a setting other than light and dark mode. "Send Christmas music to Mom" is not "play Christmas music", and "write a greeting to Ashlee and send it" is not "write a greeting to Ashlee".
- Writing that is long (an essay, a report, a story, a letter, more than about 150 words) or that needs to know more ("write an email to Sam about the budget", "write a message").
- Writing from a page, a file, an email you have not selected, or the web, and anything with today's facts in it.
- Homework on a page ("answer question 3"), an equation to solve, and a request to be taught something, which opens a lesson.
- A question with more than one answer or one that changes: the weather, a price, a currency, a city name that several places share, "what's the tip on 50 dollars" without a percentage.
- A reminder that hangs on something other than a time ("when I get home", "every day") or on a vague one ("later", "tonight").
- A negation ("don't play music"), a condition ("play jazz when I get home"), or a time ("play jazz in 10 minutes", "every morning").
- Another player, device, or room ("on Spotify", "on the HomePod", "in the kitchen").
- Something that is played but is not music (a video, an episode, a podcast, a game), or that points at the screen ("play this").
- A bare "pause", "skip" or "mute", which could mean a video, a slide or a call.
- Pause and skip while the Music app is closed. Then you mean another player, and the full agent looks for it.
- An app that is not installed, and a file name that only looks like a web address.
- Other languages. The wake word's own command list is English, so Obvious mode is too. The full agent reads the rest.
- Coding requests. Those go to Code, as before.

A song title that reads like one of these, such as "Come and Get It", goes to the full agent too. That is slower, never wrong.

## Safety

An obvious part is an ordinary plan with ordinary steps. It runs through the same runtime as every Agent plan, so nothing about safety changes:

- **Permission modes.** Manual asks before each step, in the approval queue. Auto runs these steps, because each one only opens something you can close, plays or pauses music, or changes the volume, types a text that is not sent, or adds a note or a reminder you can take away again. Custom follows your rules, and you can put any of these steps on its always-ask list. Rogue runs them.
- **Watch and Ghost.** An app or a page opens in the background in Ghost mode and comes forward in Watch mode, as today. Music always starts in the background. Obvious mode never brings FlowShip forward and never takes the keyboard.
- **A heard request.** A request the always-on listener heard gets its 4 second pause with Stop first, as always. Nothing is read, planned or run before the pause ends. It runs in Auto mode at most, never takes its mode from the words, and its questions offer Allow and Deny only. With "Ask before running what Flow heard" on, the card counts the steps of every part. Every part of a heard request is planned before any part runs.
- **No model in the cloud.** An obvious part is never sent to a cloud model. Only writing uses a model, the one on your Mac. In a longer request only the rest is planned by a model, as it would have been.
- **Spoken replies.** Flow does not speak over music it just started, paused or skipped. The line is on screen.

## What leaves your Mac

To play from Apple Music's catalog, Flow asks Apple's public search (itunes.apple.com) for the best match. Only the search words go there ("Christmas", "Hello Adele"), with your Mac's region, and no account, key or name. Nothing else about the request leaves your Mac. For a heard request this happens after the pause. Pause, skip, the volume, a playlist of your own, opening an app, writing, answers and the small jobs send nothing. A note or a reminder goes into your own Notes or Reminders, which sync with iCloud if you have that on.

To write, the model on your Mac gets your request, your first name for a sign-off, the kind of app, and, when you named nobody, the name in the To line or of the chat. For the selected text it gets that text. A text Flow typed is kept in memory for Undo and is not in the action log. A text that was copied is in the log, as the result you read.

## When a recipe cannot do it

It says so in plain words, in the bubble and on the Agent screen, and never fails silently:

- "Apple Music has nothing for ..." when the search finds nothing.
- "Apple Music's search could not be reached" without a connection.
- "Apple Music opened ... but did not start playing" without a subscription.
- "Your Music library has no playlist named ..."
- "This sound output has no volume control on the Mac" for a display or speaker that sets its own volume.
- "FlowShip is not allowed to control Music" when Automation is off for Music. macOS asks once, the first time.

- "The on-device model took too long, so nothing was written" when the first word does not come within 4 seconds or the text within 15.
- "The on-device model could not write that well enough, so nothing was written" when the text still has a blank to fill in, or a day you did not say, after a second try.
- "FlowShip is not allowed to control Notes" (or Reminders, or System Events) when Automation is off for it.

In a longer request, the parts after a failed one still get their turn.

## Limits

- **Stations.** Music's scripting can only play your own library, and a catalog page does not start by itself. A station does, so that is what Flow starts. A song's station plays the song and then music like it, not the album.
- **The same song twice.** Apple Music does not start a station with a song it played a short while ago. Flow checks what really started. If it is not what you asked for, Flow tries another version of the song, or another song of the artist or the chart, up to three times. If that does not help either, the line says what is playing instead of claiming the song.
- **Subscription.** Playing from the catalog needs Apple Music. Your own playlists do not.
- **Albums and Apple's playlists** are not recipes yet. They go to the full agent.
- **Timers** are not recipes. macOS has no direct, dependable way to start one, and a timer inside FlowShip would be lost when it quits. "Remind me in 10 minutes to take the cake out" works.
- **The small model.** The texts are short and plain. It can sound generic, and it may add a friendly detail you did not say, so read a text before you send it.
- **Lists.** A reminder goes on your default list. "Add milk to my shopping list" goes to the full agent.

## For developers

- `crates/flowship-core/src/obvious.rs`: `recognize` (one request to a `Quick`), `split` (a request to ordered `Part`s), and `Quick::step` (the plan step). Pure, with the tests for recognition, negations, lookalikes, other languages and compound requests.
- `crates/flowship-core/src/obvious/`: `write.rs` (writing), `compute.rs` (answers), `system.rs` (small jobs, reminders and dates). `crates/flowship-core/tests/obvious_phrasings.rs` has over 270 phrasings, 134 of which must not match.
- `crates/flowship-llm/src/write.rs`: the writing prompt, and the checks on what comes back (`llm.write`).
- `apps/desktop/src-tauri/src/agent/write.rs` puts a text in or copies it, behind `Desk` for tests; `agent/quick.rs` has the answers and the small jobs, behind `Host`.
- `apps/desktop/src-tauri/src/agent/obvious.rs`: whether a recipe can run here (`parts_here`, and `read_parts` for the field and the model), the legs of a request and `relay`, which runs them in order.
- `apps/desktop/src-tauri/src/agent/music.rs`: the Apple Music and volume recipes, behind `Host` so tests script the Mac.
- The tools are `music.play`, `music.control`, `volume.set`, `text.write`, `answer.compute`, `system.quick`, `note.add` and `reminder.add` in the catalog (`flowship_core::agent::TOOLS`). No model is offered them (`planner_tools`).
- Routing: `agent::plan_request` (a request that is obvious as a whole, from the Ask box, a key or the wake word), `wake::run` (the person's request in parts), and `AppHeard::plan` and `run_legs` in `wake.rs` (a heard request).

To add a recipe, add a `Quick` with its words in `flowship-core`, a tool in the catalog with its risk, its Auto verdict in `permissions.rs`, and what it does in `agent/tools.rs`. Keep it to things that are plain, harmless and easy to undo.

The recipes can be run for real on a Mac. This plays a few seconds of music and pauses it, and sets the volume to the level it already has:

```sh
sh scripts/heavy.sh cargo test -p flowship --offline live_obvious -- --ignored --nocapture --test-threads=1
```
