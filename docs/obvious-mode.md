# Obvious mode

Some requests do not need an agent. "Play some Christmas music" means one thing, and doing it is harmless and easy to undo. Obvious mode sees a request like that and does it from a fixed recipe on your Mac, in a second or two, with no model planning it. Everything else goes to Flow's full agent, as before.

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

When it is done, the bubble shows one short line, such as "Playing Christmas music in Apple Music". The Agent screen shows the same request as a plan made by "FlowShip Obvious mode", and the action log has each step, as for any plan.

Music, pause, skip and the volume work on a Mac. Opening an app or a page works on Windows too, in Watch mode, as it does for any plan there.

## A longer request

Obvious mode also works inside a longer request. "Hey Flow, play some Christmas music, and then write a short poem about snow in my Notes document" is two things. The music starts at once from its recipe. The poem goes to the full agent, in your own words, and runs after the music. While the music starts, the agent already plans its part, so nothing waits that does not have to.

- **Order.** Parts run in the order you said them. "Summarize my email and then play some jazz" plays the jazz after the summary.
- **Nothing lost, nothing twice.** Every word of the request is in exactly one part. The agent is given only its own part, so it never plays the music a second time.
- **Stop.** Esc or Stop ends the whole request, the parts that have not started included.
- **A step that waits.** If a part waits for your OK, the parts after it wait too.

Flow splits a request only where it is sure. It looks for "then", "and then", "after that", "also", or a new sentence, followed by words that start a request. A plain "and" splits only when every piece is obvious ("play some jazz and turn it up"). The whole request goes to the full agent, as before, when:

- the part after an obvious one points back at it ("play some jazz and then send it to Mom"),
- an obvious part opens an app or a page and more follows ("open Safari and then search for shoes", "open Spotify and play jazz"), because what follows is probably meant to happen there,
- a part starts with "but", "first", "if", "when", "unless", "before" or the like, so the order or the meaning hangs on another part.

## What is never obvious

Obvious mode takes a request only when all of it fits one of the patterns above. When unsure, it is not obvious.

- Anything that sends, shares, buys, deletes, posts, installs, or changes a setting. "Send Christmas music to Mom" is not "play Christmas music".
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

- **Permission modes.** Manual asks before each step, in the approval queue. Auto runs these steps, because each one only opens something you can close, plays or pauses music, or changes the volume. Custom follows your rules, and you can put the music and volume steps on its always-ask list. Rogue runs them.
- **Watch and Ghost.** An app or a page opens in the background in Ghost mode and comes forward in Watch mode, as today. Music always starts in the background. Obvious mode never brings FlowShip forward and never takes the keyboard.
- **A heard request.** A request the always-on listener heard gets its 4 second pause with Stop first, as always. Nothing is read, planned or run before the pause ends. It runs in Auto mode at most, never takes its mode from the words, and its questions offer Allow and Deny only. With "Ask before running what Flow heard" on, the card counts the steps of every part. Every part of a heard request is planned before any part runs.
- **No model.** An obvious part is never sent to a model, on your Mac or in the cloud. In a longer request only the rest is planned by a model, as it would have been.
- **Spoken replies.** Flow does not speak over music it just started, paused or skipped. The line is on screen.

## What leaves your Mac

To play from Apple Music's catalog, Flow asks Apple's public search (itunes.apple.com) for the best match. Only the search words go there ("Christmas", "Hello Adele"), with your Mac's region, and no account, key or name. Nothing else about the request leaves your Mac. For a heard request this happens after the pause. Pause, skip, the volume, a playlist of your own, and opening an app send nothing.

## When a recipe cannot do it

It says so in plain words, in the bubble and on the Agent screen, and never fails silently:

- "Apple Music has nothing for ..." when the search finds nothing.
- "Apple Music's search could not be reached" without a connection.
- "Apple Music opened ... but did not start playing" without a subscription.
- "Your Music library has no playlist named ..."
- "This sound output has no volume control on the Mac" for a display or speaker that sets its own volume.
- "FlowShip is not allowed to control Music" when Automation is off for Music. macOS asks once, the first time.

In a longer request, the parts after a failed one still get their turn.

## Limits

- **Stations.** Music's scripting can only play your own library, and a catalog page does not start by itself. A station does, so that is what Flow starts. A song's station plays the song and then music like it, not the album.
- **The same song twice.** Apple Music does not start a station with a song it played a short while ago. Flow checks what really started. If it is not what you asked for, Flow tries another version of the song, or another song of the artist or the chart, up to three times. If that does not help either, the line says what is playing instead of claiming the song.
- **Subscription.** Playing from the catalog needs Apple Music. Your own playlists do not.
- **Albums and Apple's playlists** are not recipes yet. They go to the full agent.
- **Timers and reminders** are not recipes. macOS has no direct, dependable way to start a timer, and a reminder needs a date read from words, which is the agent's work.

## For developers

- `crates/flowship-core/src/obvious.rs`: `recognize` (one request to a `Quick`), `split` (a request to ordered `Part`s), and `Quick::step` (the plan step). Pure, with the tests for recognition, negations, lookalikes, other languages and compound requests.
- `apps/desktop/src-tauri/src/agent/obvious.rs`: whether a recipe can run here (`parts_here`), the legs of a request and `relay`, which runs them in order.
- `apps/desktop/src-tauri/src/agent/music.rs`: the Apple Music and volume recipes, behind `Host` so tests script the Mac.
- The tools are `music.play`, `music.control` and `volume.set` in the catalog (`flowship_core::agent::TOOLS`). No model is offered them (`planner_tools`).
- Routing: `agent::plan_request` (a request that is obvious as a whole, from the Ask box, a key or the wake word), `wake::run` (the person's request in parts), and `AppHeard::plan` and `run_legs` in `wake.rs` (a heard request).

To add a recipe, add a `Quick` with its words in `flowship-core`, a tool in the catalog with its risk, its Auto verdict in `permissions.rs`, and what it does in `agent/tools.rs`. Keep it to things that are plain, harmless and easy to undo.

The recipes can be run for real on a Mac. This plays a few seconds of music and pauses it, and sets the volume to the level it already has:

```sh
sh scripts/heavy.sh cargo test -p flowship --offline live_obvious -- --ignored --nocapture --test-threads=1
```
