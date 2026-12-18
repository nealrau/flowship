# Scheduled sessions

"Every weekday at 9, summarize the tech news." "Upload this video tonight at 11." Flow saves the request and does it then. Agent, Scheduled lists them all: switch one off, run it now, read its last result, remove it.

Flow takes a request as scheduled only when its words plainly say when, at the start or the end, and only from you: never from what the always-on listener heard. "Remind me to call Dad at 5" is a reminder, not a session.

## Where it runs

| | On this Mac | In the cloud |
|---|---|---|
| What it can use | Your apps, files and accounts, in Ghost mode, under your permission mode | Web search and reading pages. Nothing of yours |
| When | FlowShip is open, and the Mac is awake or can wake (below) | Always, with the Mac off too |
| Runs on | The key or plan Flow uses | Claude Managed Agents on your own Anthropic key |
| Limit | Six hours late at most, then it waits for its next time | 50 cents a run |

When you say it out loud, Flow picks the cloud only if nothing in the request needs this Mac and an Anthropic key is saved. On the page you pick.

A cloud session's request is kept by Anthropic until you remove the schedule. Its result is fetched while the Mac is on, shown on the page and kept on this Mac, and then the session is deleted there. FlowShip's own service never sees either.

## When this Mac is ready

A due session starts when all of these hold, and waits otherwise (the page says for what):

- on power, or the battery is at 30 percent or more
- the Mac is not hot (macOS reports its thermal state as serious or critical)
- the internet answers
- Flow is not busy, you are not dictating, and no lesson is open

While one runs, the Mac does not fall asleep by itself (`caffeinate -i`). It stops at 20 percent battery, or when the Mac gets hot with its lid closed. Its next time is saved before it starts, so a crash never runs it twice.

## With the lid closed

A Mac sleeps when its lid closes, whatever an app asks, unless an administrator turns sleep off. "Keep working with the lid closed" is off until you turn it on. macOS then asks for an administrator's password, once, in its own window; FlowShip never sees it.

That installs one small job that runs as root every minute (`apps/desktop/src-tauri/src/schedule/awake.rs` has all of it). It reads two numbers FlowShip writes, and runs nothing but `pmset`: it holds sleep off while a session is due or running, and sets the Mac to wake for the next one. It lets the Mac sleep when the numbers are older than three minutes, when the battery is at 20 percent, or when FlowShip is gone. Turning the switch off removes it.

`pmset disablesleep`, which it uses, is not in Apple's manual page, and a future macOS could change it. A closed Mac also gets rid of heat less well: do not let it work in a bag. Anything that needs the screen unlocked cannot run while the Mac is locked.
