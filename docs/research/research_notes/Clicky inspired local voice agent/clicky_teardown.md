# Clicky / HeyClicky: behavior-level teardown (for FlowShip's local-only Agent mode)

Researched 2026-12-02. Public sources only; nothing was installed or signed up for.
Tags: **[verified]** = HeyClicky's own pages (heyclicky.com, changelog, trust, privacy), the founder's official open-source repo and code (github.com/farzaa/clicky), the company's own YC pages, or the founder's own posts. **[reported]** = a third-party source (review, directory, competitor) that the product's own pages do not confirm. **[inferred]** = my deduction, with the reason given.
"Prototype" means the open-source Clicky v1 (April 2026, MIT license). The current commercial app is HeyClicky, which behaves quite differently. Each claim below says which one it describes.

## 1. What exactly does a session with Clicky look and sound like, step by step? (Also covers identity, disambiguation, platforms, summoning, on-screen presence, modes and onboarding.)

### Takeaway
HeyClicky (called Clicky until May 30, 2026) is Farza Majeed's YC Spring 2026 voice-first, screen-aware "buddy" for Mac and, since Oct 23, 2026, Windows. You hold Control+Option and talk. It takes a screenshot only at that moment, answers out loud in a realtime voice, and draws rings, arrows and highlights on your screen. Afterwards it offers tappable next steps and hands bigger jobs to agents that live in a notch "island" at the top of the screen. The April 2026 open-source prototype was much simpler. You held Ctrl+Option, spoke and released. A blue triangle cursor then flew along an arc to the element while ElevenLabs read out a short, casual, all-lowercase answer.

### Cited Findings

**Identity and who makes it**
- The site describes HeyClicky as "an ai buddy that lives on your computer." You press the hotkey and it sees your screen. You can ask questions out loud and get walked through a task, or say "heyclicky agent" and it tries to do the task for you. [verified] — [heyclicky.com](https://heyclicky.com/)
- The site footer reads "© Humansongs, Inc. 2026," and Farza is listed as "founder." The site claims "80,000+ happy users and counting," a self-reported, unaudited figure. [verified] — [heyclicky.com](https://heyclicky.com/)
- YC profile: HeyClicky, Spring 2026 batch, founded 2026, San Francisco, primary partner Aaron Epstein. Tagline: "The simplest interface in the world to talk AI models + spawn agents." [verified] — [YC company page](https://www.ycombinator.com/companies/heyclicky)
- The YC launch post by Farza Majeed calls it "an AI buddy that lives next to your computer cursor." It says the product was "4-weeks old" and had "gone super viral on Instagram." Named users include kids making games, founders researching competitors, doctors managing schedules, and creators learning After Effects and DaVinci Resolve. Demo video: youtu.be/ER8TCqFjaYI. [verified] — [YC launch post](https://www.ycombinator.com/launches/QNN-this-is-heyclicky-an-ai-buddy-that-lives-next-to-your-computer-cursor)
- Changelog v1.0 (Apr 6, 2026): press a shortcut and talk, and it sees your screen and answers out loud. It was an AI teacher "that lives as a buddy next to your cursor" and could point at things. [verified] — [changelog](https://heyclicky.com/changelog)
- Open source: the README describes Clicky as an AI buddy next to your cursor that can see your screen, talk and point. The existing code stays MIT-licensed, but new work is private. HeyClicky is the official app for Mac (14.2+) and Windows (10/11), and other Windows builds are community ports. [verified] — [README](https://raw.githubusercontent.com/farzaa/clicky/main/README.md)
- The founder's open-sourcing post: "Hey, I'm open-sourcing Clicky. Go forth into the wild and build the future of education and the future of AI interfaces…" I saw this only as a search-result title. [verified] — [X post](https://x.com/FarzaTV/status/2041691382008705321)
- Open-sourcing date, about Apr 7–8, 2026. [inferred: I decoded the X post ID's timestamp. It is consistent with XDA's report that the code was released "a day after" the demo and with changelog v1.0 on Apr 6.] — [XDA](https://www.xda-developers.com/someone-built-tiny-ai-that-lives-next-to-your-cursor-the-most-useful-thing-ive-tried-this-year/)
- The rename came in v1.0.21 (May 30, 2026): "Clicky is now HeyClicky," with "Same buddy, fuller name." Since v1.0.49 (Sep 12, 2026), named agents are called "Clickys." [verified] — [changelog](https://heyclicky.com/changelog)
- Product Hunt listing "clicky-2": tagline "AI buddy next to your cursor on Mac—sees, guides, helps you!" It says "Powered by Claude, AssemblyAI, and ElevenLabs." It showed 146 upvotes, 183 followers, a #6 Day Rank and 0 reviews when I checked on Dec 2, 2026. [verified, the maker's own listing] — [Product Hunt](https://www.producthunt.com/products/clicky-2/reviews). It launched Apr 11, 2026, with 135 upvotes and 9 comments, according to a search snippet. [reported] — [hunted.space](https://www.hunted.space/product/clicky-2)

**Disambiguation (how I identified the right "Clicky")**
- The "heyclicky" product is the one at heyclicky.com. Its founder is Farza, its footer names Humansongs, Inc., and the founder's GitHub repo README links to heyclicky.com as the official app. [verified] — [heyclicky.com](https://heyclicky.com/); [README](https://raw.githubusercontent.com/farzaa/clicky/main/README.md)
- "Clicky" is also an older, unrelated web-analytics product, and it dominates review sites such as G2 and Capterra. I ignored those results. [reported] — [G2](https://www.g2.com/products/clicky/reviews)
- The Chrome Web Store lists an extension titled "Clicky" (ID ioffmkcliecbgnfmmlkmlclhgnbbojdi). Its listing would not load. A search summary described it as hold-Alt voice Q&A that points at page elements, but I could not confirm the publisher. Do not assume it is HeyClicky's. HeyClicky's own Chrome extension, in the Web Store since Oct 30, 2026, is a browser driver for agents. [reported/unverified] — [Chrome Web Store](https://chromewebstore.google.com/detail/clicky/ioffmkcliecbgnfmmlkmlclhgnbbojdi); [changelog](https://heyclicky.com/changelog) [verified]
- Community forks are not official. kenaki/klicky is "open-source Clicky… built on the Claude Agent SDK" [reported] — [GitHub](https://github.com/kenaki/klicky). A fork called "clicky-windows" describes itself as offline, using local models via Ollama [reported] — [Koiscribe](https://koiscribe.com/blog/heyclicky-review)
- XDA reviewed the open-source Clicky in April 2026 under the domain clicky.so. [reported] — [XDA](https://www.xda-developers.com/someone-built-tiny-ai-that-lives-next-to-your-cursor-the-most-useful-thing-ive-tried-this-year/)

**Platforms**
- Mac needs macOS Sonoma 14.2 or later, on Apple silicon or Intel. Windows needs Windows 10 or 11. One account works on both. [verified] — [for-mac](https://heyclicky.com/for-mac); [heyclicky.com](https://heyclicky.com/)
- The first Windows release was Oct 23, 2026 (Mac and Windows 1.1.1). On Windows, the "notch" floats below the top of the screen as a rounded island (Nov 16, 2026). [verified] — [changelog](https://heyclicky.com/changelog)
- The Mac DMG is served from GitHub releases (farzaa/clicky-releases), not an app store. [verified] — [DMG link on heyclicky.com](https://github.com/farzaa/clicky-releases/releases/latest/download/HeyClicky.dmg); "App stores: None" [reported] — [Perk](https://perk.hk/en/reviews/heyclicky)
- Older listings say Windows is waitlist-only. That was superseded on Oct 23, 2026. [reported, outdated] — [The Rundown](https://www.therundown.ai/tools/clicky)

**Summoning (hotkeys, voice phrase, text, files)**
- Talk is push-to-talk: hold **Control + Option**. The prototype uses a listen-only `CGEvent` tap rather than an AppKit global monitor, because modifier-only shortcuts are detected more reliably in the background. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md); [README](https://raw.githubusercontent.com/farzaa/clicky/main/README.md)
- The commercial app keeps the same default. A July 2026 entry reads "Push-to-talk fixes for the hotkey (Control + Option)" (v1.0.41–43). The for-mac page says "hold the shortcut, ask out loud." [verified] — [changelog](https://heyclicky.com/changelog); [for-mac](https://heyclicky.com/for-mac)
- The screen is captured only on the hotkey: "we never look at your screen unless you press the hotkey." [verified] — [heyclicky.com](https://heyclicky.com/)
- Push-to-talk and text-mode shortcuts are customizable, including double-tap modifiers (v1.0.11, Apr 30). "Control Control" double-tap works (v1.0.48, Aug 25). Double-tapping opens a text box (v1.0.23), the "double-Control input box" (v1.0.25). You can ask "out loud or typed." [verified] — [changelog](https://heyclicky.com/changelog); [heyclicky.com](https://heyclicky.com/)
- Dictation is a separate gesture: "Press and hold Fn + Control, speak, and the text streams in at around 450ms" (v1.0.37–39, Jul 14–15). [verified] — [changelog](https://heyclicky.com/changelog)
- Hands-free mode: "Try always-on mode by pressing Control three times (requires headphones)" (v1.0.26, Jun 19). [verified] — [changelog](https://heyclicky.com/changelog)
- Agent phrase: saying "heyclicky agent" spawns an agent. [verified] — [heyclicky.com](https://heyclicky.com/); [YC](https://www.ycombinator.com/companies/heyclicky). v1.0.12 (May 4) dropped the requirement with "No more saying 'HeyClicky Agent'," and agents now spawn based on intent. A "fast intent classifier routes requests to agents using your last few turns" (v1.0.11). [verified] — [changelog](https://heyclicky.com/changelog)
- You can drag files into the notch to chat about them (v1.0.23). You can follow up by holding the voice keys on a finished agent's card (v1.0.53). [verified] — [changelog](https://heyclicky.com/changelog)

**Step by step: open-source prototype (April 2026), as built in code**
1. Holding Ctrl+Option sets the state to `.listening`. Any previous reply or TTS is cancelled. `AVAudioEngine` captures the mic and streams PCM16 to AssemblyAI `u3-rt-pro` over a websocket, using a 480-second token from the Worker's `/transcribe-token`. Live audio levels drive a waveform next to the cursor. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md); [CompanionManager.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/CompanionManager.swift)
2. Releasing the keys delivers the final transcript, and a spinner shows while it processes. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md)
3. The screenshot is taken after the transcript is submitted. ScreenCaptureKit grabs every display, and each image carries a label with its pixel dimensions. [verified] — [CompanionManager.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/CompanionManager.swift). Isaac Flath adds four details: Clicky's own windows are excluded, images are capped at 1280 px per side, they are encoded at 80% quality, and labels read like "screen 1 of 2 — cursor is on this screen (primary focus)". [reported] — [Isaac Flath](https://isaacflath.com/building/how-clicky-works)
4. Claude answers through the Worker's `/chat` with SSE streaming. Sonnet 4.6 is the default and Opus 4.6 can be selected. The request includes the last 10 exchanges as history. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md); [CompanionManager.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/CompanionManager.swift)
5. The whole reply is generated before any speech. The `onTextChunk` callback does nothing, and the reply goes to ElevenLabs `eleven_flash_v2_5` in a single `speakText` call. The state becomes `.responding` when playback starts. [verified] — [CompanionManager.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/CompanionManager.swift)
6. The `[POINT:…]` tag is stripped from the reply, and the blue cursor flies "along a bezier arc" to the target. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md). It lands nudged right and down so it sits beside the element. [reported] — [Isaac Flath](https://isaacflath.com/building/how-clicky-works)
7. If "Show Clicky" is off, the cursor fades in on key press and fades out 1 second after speech and pointing finish. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md)
- XDA's example: learning CapCut keyframes. The reviewer said it answered "almost immediately," pointed at the controls, and noticed an accidentally deleted keyframe. [reported] — [XDA](https://www.xda-developers.com/someone-built-tiny-ai-that-lives-next-to-your-cursor-the-most-useful-thing-ive-tried-this-year/)

**Step by step: current HeyClicky (Mac 1.1.7, Nov 21, 2026), pieced together from the changelog**
- You hold the hotkey and speak, or double-tap Control to type. The notch or island shows the state, such as "Thinking…" (a stuck-state fix in v1.0.22). The notch expands on hover (v1.0.19), and a smaller notch with "quick peek" arrived in v1.0.52. [verified] — [changelog](https://heyclicky.com/changelog)
- "HeyClicky now has one brain that hears you, sees your screen, answers, and hands bigger work to agents" (v1.1.1, Oct 23). A router sends "quick questions" to a fast model and "deep or complex ones" to a frontier model (v1.0.45). "Web lookups now happen silently instead of being narrated" (v1.0.46). [verified] — [changelog](https://heyclicky.com/changelog)
- It talks while it draws: "Ask about anything and HeyClicky circles, points and sketches right on your screen while it talks." Real objects can get draggable 3D models (v1.1.1). Annotations have a hand-drawn, Excalidraw-like look (v1.0.40). Rings, highlights, arrows and lines stay attached to their targets when you scroll (v1.1.7). [verified] — [changelog](https://heyclicky.com/changelog)
- Walkthroughs run up to 15 steps (v1.0.48), and it "detects when you click where it pointed" (v1.0.26). Walkthroughs are a Pro feature, "walkthroughs all the way to done." [verified] — [changelog](https://heyclicky.com/changelog); [heyclicky.com](https://heyclicky.com/)
- Optional captions appear at the bottom of the screen, via "Captions while HeyClicky talks" in Settings > Voice (v1.1.1). [verified] — [changelog](https://heyclicky.com/changelog)
- After every answer, tappable next-step suggestion pills appear at the top of the screen (v1.1.7). Links such as YouTube, Maps and searches open directly instead of being read aloud (v1.0.23). [verified] — [changelog](https://heyclicky.com/changelog)
- Bigger asks go to an agent. There is a 5-second cancel window before an agent starts, and agents speak follow-up questions aloud (v1.0.12). Each job gets a short name, such as "Inbox Hunter" (v1.1.2). Cards show "Your turn" with a link to the step that needs you (v1.1.5). An agent's chat has a stop button (v1.1.3). [verified] — [changelog](https://heyclicky.com/changelog). The agent shows its plan and result under the notch. [reported] — [Perk](https://perk.hk/en/reviews/heyclicky)
- Proactive suggestions appear under the notch each morning. You can answer "Do it," "Adjust," or "Nah," and turn them off in Settings > Agents > Suggest agent tasks (v1.1.7). [verified] — [changelog](https://heyclicky.com/changelog)

**On-screen presence, animation, personality**
- Prototype: a blue cursor buddy drawn in a full-screen, transparent, non-activating `NSPanel` that joins all Spaces and never steals focus. A response bubble and waveform sit next to the cursor (`CompanionResponseOverlay.swift`). It is a menu-bar app with no Dock icon. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md); [README](https://raw.githubusercontent.com/farzaa/clicky/main/README.md). XDA called it "the little blue guy that won't leave your side," and Isaac Flath calls it a "blue triangle." [reported] — [XDA](https://www.xda-developers.com/someone-built-tiny-ai-that-lives-next-to-your-cursor-the-most-useful-thing-ive-tried-this-year/); [Isaac Flath](https://isaacflath.com/building/how-clicky-works)
- How the commercial presence evolved [verified] — [changelog](https://heyclicky.com/changelog):
  - v1.0.15 (May 13): the app lives in the Mac notch, described as a "radical design" still being tested. A "Dock HeyClicky" option keeps "him" in the notch instead of following the cursor.
  - v1.0.16–18: "Cursor is undocked by default again."
  - v1.0.21: the notch became the only home, and the legacy menu-bar panel was removed.
  - v1.0.24: the agent HUD folds into the screen corner as an accordion with an inline follow-up composer.
  - v1.0.34–36: a cursor customization page.
  - v1.0.49: Clicky "faces and colors" carry into the notch and the top-right card.
  - v1.0.53: ask cards use a calm blue instead of the Clicky's color.
  - v1.1.2: a bigger, resizable window for chat, replies, documents and Settings, with agents in a sidebar.
  - v1.1.5: on the new MacBook Pro, it draws itself as a "Camera island": "Hold a finger on it to open it."
  - v1.1.7: the HeyClicky mark turns into your cursor when it "hatches."
- The for-mac page says HeyClicky "lives in your notch," with chat, agents and settings in one place, and "stays out of the way until you need it." [verified] — [for-mac](https://heyclicky.com/for-mac)
- Prototype personality, from the system prompt [verified] — [CompanionManager.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/CompanionManager.swift); also [Isaac Flath](https://isaacflath.com/building/how-clicky-works):
  - Direct quotes: "you're clicky, a friendly always-on companion that lives in the user's menu bar"; "your reply will be spoken aloud via text-to-speech, so write the way you'd actually talk"; "default to one or two sentences. be direct and dense"; "all lowercase, casual, warm. no emojis."
  - Paraphrased rules: no lists or markdown; spell numbers out; never say "simply" or "just"; avoid ending on a yes/no question and suggest a more ambitious next step instead.
- Commercial personality cues [verified] — [changelog](https://heyclicky.com/changelog):
  - "Calmer voice" after a week of internal use (v1.0.46).
  - A Spotify tool deliberately limited to AC/DC "as a joke" (v1.0.21), later opened up to any track (v1.0.22).
  - Kid-friendly voices (v1.0.15).
  - An honest answer when asked "what model are you?" (v1.0.24).

**Modes**
- The homepage splits the product into **Talk** (conversation, "out loud or typed") and **Agents** (doing tasks). Agents use more of your allowance than a quick question. [verified] — [heyclicky.com](https://heyclicky.com/)
- Other modes [verified] — [changelog](https://heyclicky.com/changelog):
  - Dictation: hold Fn+Control.
  - Always-on: press Control three times; needs headphones.
  - Walkthroughs: teaching.
  - "HeyClicky drive," visible takeover of the computer (see Q2).
  - Background Clickys, named agents with memory, files and routines (v1.0.49).
  - Routines: "do this every Monday at 9" (v1.1.3). They pause after three failed runs in a row (v1.0.50) and wait for the Mac to wake and for internet access (v1.0.51).

**Onboarding**
- v1.0.40 (Jul 17) added a hands-on tutorial: "New users now do things instead of reading about them." You speak a first hello, watch drawings appear and try dictation, in about two minutes. [verified] — [changelog](https://heyclicky.com/changelog)
- Mac permissions: Microphone, Accessibility and Screen Recording. [verified] — [for-mac](https://heyclicky.com/for-mac). If the screen permission is missing, the app routes you to the notch (v1.0.24). [verified] — [changelog](https://heyclicky.com/changelog)
- You need an account. The Free plan needs "no card." [verified] — [heyclicky.com](https://heyclicky.com/)

### Inferences
- The product has moved from a cursor buddy toward a notch-resident assistant and agent manager. [inferred from the changelog sequence: the menu-bar panel was removed (May 30), the notch became the only home, the cursor buddy became dockable, the floating agent cursor was removed (Sep 24), and a larger window with an agent sidebar arrived (Oct 30).]
- Gesture vocabulary worth mirroring in FlowShip: hold Ctrl+Opt to talk, hold Fn+Ctrl to dictate, double-tap Ctrl for a text box, triple-tap Ctrl for always-on, and Escape or a mouse move to interrupt. [inferred: this combines the verified shortcuts above]
- The prototype's chain is strictly sequential: transcript, then screenshot, then full LLM reply, then TTS, then animation. In May 2026 the commercial app switched to a realtime voice model. That is probably why later entries tout a "faster first response." [inferred from the code and the changelog]

### Gaps
- I did not transcribe the official demo video (youtu.be/ER8TCqFjaYI) or the @HeyClicky YouTube channel. The exact on-screen motion design (colors, easing, sounds or chimes beyond the "chime engine" mentioned in v1.0.20) is therefore not documented here.
- The Windows default hotkeys are not stated anywhere I found.
- The meaning of "compat mode" (v1.0.23 fix) is unclear.
- I could not tell whether always-on mode also watches the screen continuously or only listens.

## 2. How does it point at UI elements, and how does it know where they are? (Also covers drawing, clicking and typing vs. guiding, "Ninja" vs. "Watch," and the screen-edge ring.)

### Takeaway
Pointing is model-driven visual grounding. In the prototype the LLM looks at a downscaled screenshot and appends `[POINT:x,y:label:screenN]` in screenshot pixel space. The app then maps those coordinates through several macOS coordinate systems and flies a separate overlay cursor to the spot. It does not use the accessibility tree and never moves the real cursor. The commercial app adds four things on top: drawn annotations (rings, arrows, highlights, sketches, 3D models), walkthroughs that detect your clicks, background computer use that never moves your pointer, and visible "take the wheel" control. You can always reclaim control with Escape, a mouse move or by speaking. No "Ninja" or "Watch" mode names or screen-edge ring exist in any official source. The closest equivalents are background Clickys, "HeyClicky drive" and a green-glowing top bar on external monitors.

### Cited Findings

**How the prototype points**
- Claude embeds `[POINT:x,y:label:screenN]`. The overlay parses it, maps the point to the named monitor and animates there. [verified] — [README](https://raw.githubusercontent.com/farzaa/clicky/main/README.md); [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md)
- The prompt sets the coordinate contract: "format: [POINT:x,y:label] where x,y are integer pixel coordinates in the screenshot's coordinate space"; "if pointing wouldn't help, append [POINT:none]". It asks for a screen-number suffix for non-cursor displays and priority for the image labeled "primary focus." [verified] — [CompanionManager.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/CompanionManager.swift)
- Mapping chain: screenshot pixels to display size, flip the Y axis (macOS origin is bottom-left), add a per-monitor offset, route to the overlay window that owns that screen, convert AppKit points to SwiftUI, then nudge and clamp inside screen padding. The author says each macOS coordinate system "disagrees" with the others. [reported] — [Isaac Flath](https://isaacflath.com/building/how-clicky-works)
- A second grounding path exists in code. `ElementLocationDetector.swift` calls Claude's Computer Use tool with these settings [verified] — [ElementLocationDetector.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/ElementLocationDetector.swift):
  - `anthropic-beta: computer-use-2025-11-24`, `type: computer_20251124`, model `claude-sonnet-4-6`, `max_tokens` 256, 15 s timeout.
  - It resizes the screenshot to whichever of 1024×768, 1280×800 or 1366×768 best matches the display's aspect ratio, as JPEG 0.85.
  - It reads the `tool_use` `coordinate`, clamps it, scales it to display points and flips Y.
  - For conceptual questions, Claude is told to answer "no specific element."
- The overlay is a separate transparent window, so the user's real cursor works normally underneath. It needs no accessibility-level control. The prototype only indicates and does not click. [reported] — [Isaac Flath](https://isaacflath.com/building/how-clicky-works)
- Fragility in the official repo issues: #128, "Cursor pointing is skipped when Claude returns a slightly negative coordinate" (Jul 31, 2026), and #77, a request to "Capture contextual screenshots for references like 'here' or 'right here'." [verified, user-filed issues] — [GitHub issues](https://github.com/farzaa/clicky/issues)

**Commercial drawing and guidance**
- Homepage claims: "points to exactly where to click," "draws right on your screen to point the way," and "walkthroughs all the way to done" (Pro). Free gets "a few drawings… a day" and Pro gets "drawings whenever you ask." [verified] — [heyclicky.com](https://heyclicky.com/)
- How it developed [verified] — [changelog](https://heyclicky.com/changelog):
  - v1.0.21: target rings, annotations and narration, on by default.
  - v1.0.26: step-by-step teaching that detects your click on the pointed target.
  - v1.0.40: hand-drawn style.
  - v1.0.48: up to 15 walkthrough steps.
  - v1.1.1: 2D and 3D drawing; 3D models can be clicked to ask about.
  - v1.1.7: drawings stay attached when the page scrolls.
- You can also point at things for the AI. v1.0.25 added "Ctrl + Option lets you draw on screen," and v1.0.33 added "Point, circle, scribble" drawing to focus the AI, which the changelog calls spatial context. [verified] — [changelog](https://heyclicky.com/changelog)

**Commercial clicking and typing ("doing," not just guiding)** [verified] — [changelog](https://heyclicky.com/changelog), unless noted
- v1.0.11 (Apr 30): the agent can type into visible fields and has its own tinted overlay cursor. It is "forbidden from moving your real pointer."
- v1.0.12 (May 4), "HeyClicky can click": computer use via **Cua**, which can control your browser. The changelog calls it "early" and sometimes broken. It also "types for you anywhere, with your cursor as the target."
- v1.0.26 (Jun 19): realtime computer use by voice, for example opening a dashboard or checking your calendar.
- v1.0.48 (Aug 25): background clicks stay within the target window and never move your real cursor.
- v1.0.49 (Sep 12): "Before it clicks or types, a Clicky asks for permission in its chat and the floating panel at the top right." You can answer Allow once, Always allow or Not now, or answer by voice. Browser tasks can use their own Chromium window with your signed-in profile.
- v1.0.52 (Sep 24): Clickys work inside apps "without moving your real pointer." "The agent's floating cursor is gone for now," because it could draw over the app in use or appear in the wrong place.
- v1.1.1 (Oct 23), **"HeyClicky drive"**: "HeyClicky can take the wheel." It moves the mouse and types while you watch, and you are back in control if you move your mouse, talk or press Escape.
- The Max plan "drives your computer all day." [verified] — [heyclicky.com](https://heyclicky.com/)
- Guardrails:
  - Agents act on write actions immediately and confirm only for deletes, emails and money (v1.0.25). Email sending is off by default (v1.0.11). File uploads need a one-time approval or "Always approve file uploads" (v1.1.3). [verified] — [changelog](https://heyclicky.com/changelog)
  - The Chrome extension reads "the address, title, text, structure and screenshots" of agent pages. It "doesn't fill password, verification code or payment card fields" and does not work in incognito. The app asks before opening Desktop, Documents or Downloads. [verified] — [privacy policy](https://heyclicky.com/privacy-policy)
  - Agents pause at login or payment steps. [reported] — [Perk](https://perk.hk/en/reviews/heyclicky)
- A third-party skill listing dated Oct 13, 2026 apparently reproduces HeyClicky's internal computer-use skill. Its provenance is unverified. [reported] — [skillsdirectory](https://www.skillsdirectory.com/skills/prasanthsasikumar-cua-driver). It says:
  - "HeyClicky ships Cua Driver as a local computer-use MCP server," with a daemon "spawned inside Clicky.app" so macOS attributes permissions to HeyClicky.
  - Input tools must use background delivery: "The user's frontmost app MUST NOT change."
  - `get_window_state` "always returns the AX tree AND a window screenshot in one call."
  - Pixel clicks "do not move the user's real cursor," because events are posted to each process by its ID rather than to the screen.
  - Codex reaches the daemon through "a thin stdio proxy."

**"Ninja" vs. "Watch," and screen-edge indicators**
- No official HeyClicky source uses "Ninja" or "Watch" as mode names. I checked the homepage, for-mac, trust, privacy policy, the full changelog from v1.0 to 1.1.7, and the YC pages, and targeted searches found nothing. [inferred from absence]
- Closest analogs: background Clickys (window-scoped events, real pointer never moves, frontmost app never changes) are the "Ninja" equivalent. "HeyClicky drive" (visible mouse and keyboard takeover, interrupted by mouse, voice or Escape) is the "Watch" equivalent. [inferred from the v1.0.48, v1.0.52 and v1.1.1 entries]
- Activity indicators: on an external monitor, "the bar at the top glows green while your jobs are working" (v1.1.7, Mac). Earlier, a tinted agent overlay cursor (v1.0.11) was removed in v1.0.52. No full screen-edge ring is documented. [verified] — [changelog](https://heyclicky.com/changelog)
- For contrast, other agent tools use edge glows. Clawd Cursor, for example, shows an amber glow around the screen edges whenever its agent is driving. This is not HeyClicky. [reported] — [Clawd Cursor README](https://raw.githubusercontent.com/amrdab/clawdcursor/HEAD/README.md)

### Inferences
- Pointing quality depends on how well the vision model grounds what it sees. HeyClicky made "Claude Fable 5" its default because it was better at understanding screens (v1.0.31, Jul 1). A local VLM that cannot reliably emit pixel coordinates will make pointing feel wrong. Pairing an AX-tree lookup (element role, label and frame) with the screenshot, as the Cua Driver listing describes, could let a smaller local model point precisely by naming an element instead of guessing pixels. [inferred]
- Two features need the UI to be tracked after the first screenshot: drawings that "scroll with the page" and click detection during walkthroughs. That suggests ongoing capture or event monitoring. Click detection in particular implies a global mouse-event monitor, which on macOS needs Accessibility or Input Monitoring. [inferred; the mechanism is undocumented]
- The removed floating agent cursor is a lesson for FlowShip. A ghost cursor for a background agent can draw over the app in use or land in the wrong place. HeyClicky replaced it with cards, a notch status and a top-bar glow. [inferred from v1.0.52]

### Gaps
- How the commercial app locates elements for voice-mode pointing and drawing (pure vision or AX-assisted, and which model emits the coordinates) is not public.
- No published accuracy or precision metrics exist for pointing.
- HeyClicky has not officially confirmed the Cua Driver details beyond "computer use via Cua." I did not research Cua Driver's license.

## 3. What voice experience does it offer? (Voices, expressiveness, speed, interruption, captions, dictation.)

### Takeaway
The voice moved through three stages:
- **Prototype:** a sequential pipeline. AssemblyAI streaming speech-to-text fed Claude, and ElevenLabs Flash read the whole reply in a single voice set by the server.
- **May 30, 2026:** the default became a realtime voice model ("gpt-realtime-2.1" as of Jul 6), with a voice picker with spoken previews.
- **By December 2026:** 30+ voices including kid-friendly and native-language ones, speech in 130+ languages, speed from 0.5x to 1.5x, optional captions, and barge-in. Barge-in worked first with headphones in always-on mode, then over speakers once echo cancellation was added.

### Cited Findings
- Prototype TTS: ElevenLabs `eleven_flash_v2_5` via the Worker's `/tts` route, with the voice from the `ELEVENLABS_VOICE_ID` variable (value not public), played with `AVAudioPlayer`. Speech-to-text: AssemblyAI `u3-rt-pro` streaming, with OpenAI transcription and **Apple Speech** (`AppleSpeechTranscriptionProvider.swift`) as fallbacks, selected by `VoiceTranscriptionProvider` in Info.plist. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md)
- Prototype speech is not chunked. The full reply is synthesized in one call. [verified] — [CompanionManager.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/CompanionManager.swift)
- Commercial voice timeline [verified] — [changelog](https://heyclicky.com/changelog):
  - v1.0.15 (May 13): "New voices, including kid-friendly options."
  - v1.0.16–19 (May 14–16): voice replies no longer truncated; it "speaks the full reply instead of a shortened version."
  - v1.0.21 (May 30): realtime voice became the default for voice and typed input, with a voice picker with spoken previews. The built-in mic became the default, and a first-word crackle on cold launch was fixed.
  - v1.0.22 (Jun 1), "Interrupt me anytime": barge-in in always-on mode, so you can interrupt mid-sentence.
  - v1.0.23 (Jun 8): realtime voice follows Bluetooth device switches.
  - v1.0.24 (Jun 14): "Proper echo cancellation allows barge-in over speakers."
  - v1.0.26 (Jun 19): always-on mode, triggered by pressing Control three times; requires headphones.
  - v1.0.33 (Jul 6): "The realtime voice model upgraded to gpt-realtime-2.1."
  - v1.0.45 (Jul 31): voice rewrite with a fast-vs-frontier router, and voice speed from 0.5x to 1.5x in Settings > Voice.
  - v1.0.46 (Aug 1): "Calmer voice and faster first response"; web lookups are now silent rather than narrated.
  - v1.0.48 (Aug 25): Bluetooth fixes for the start of replies.
  - v1.1.1 (Oct 23): captions, "Captions while HeyClicky talks," shown at the bottom of the screen.
  - v1.1.2 (Oct 30): "pick one of the 30 new voices in Settings > Voice > Voices," with voices in 130+ languages. "Voice and dictation now hear you through Google's newest speech model," which supports mixed-language speech.
  - v1.1.3 (Nov 6): it stops guessing the speaking language, which means fewer "I didn't catch that" replies. Recording apps such as OBS or GarageBand no longer count as being on a call.
  - v1.1.7 (Nov 21): native voices for non-English speech.
- Speech in 133 languages. [reported] — [Perk](https://perk.hk/en/reviews/heyclicky)
- Dictation:
  - Hold Fn+Control; text streams in at about 450 ms. It uses two models, one for speech-to-text and one for cleanup. Languages grew from 83 to 117. [verified] — [changelog](https://heyclicky.com/changelog)
  - Pro includes "unlimited dictation" across "100+ apps." [verified] — [heyclicky.com](https://heyclicky.com/)
  - Dictation providers are "Cerebras, Groq and Deepgram." [verified] — [privacy policy](https://heyclicky.com/privacy-policy)
  - There is no offline dictation. [reported] — [Koiscribe](https://koiscribe.com/blog/heyclicky-review)

### Inferences
- Barge-in needs acoustic echo cancellation, otherwise the assistant hears itself. HeyClicky first required headphones for always-on mode and fixed it two weeks later with echo cancellation. A local FlowShip agent needs AEC from day one (for example, macOS's voice-processing audio unit) if users are to interrupt over speakers. [inferred from v1.0.22, v1.0.24 and v1.0.26]
- How it feels depends heavily on time-to-first-audio. The prototype waits for the full LLM reply before speaking. HeyClicky moved to a realtime speech model and later advertised a "faster first response." A local version should stream TTS sentence by sentence or use a streaming TTS engine. [inferred]
- "Calmer voice," silent web lookups and opening links instead of reading them aloud all show deliberate tuning toward speaking less. This matches the prototype prompt's "one or two sentences" rule. [inferred]
- The app detects when you are on a call, presumably to stay quiet. [inferred from the v1.1.3 note and the privacy policy's "lightweight checks, such as detecting calls"]

### Gaps
- Voice names, genders and styles are not public. I could not tell whether the 30 voices come from the realtime model's provider or elsewhere.
- I could not confirm which realtime or speech models power the voice loop as of December 2026. July 2026 named gpt-realtime-2.1, and October 2026 named Google's speech model for hearing.
- Time-to-first-audio has not been measured by HeyClicky or by any reviewer I found.
- It is not stated whether captions show the user's words too, or only HeyClicky's.

## 4. What runs locally versus in the cloud, and what permissions does it need? (Also covers models, privacy, memory, and what a local FlowShip version would need.)

### Takeaway
In HeyClicky, essentially all the intelligence runs in the cloud. Screenshots, audio and text go to OpenAI, Anthropic and Google, either via HeyClicky's backend (Cloudflare, Supabase, Vercel) or via short-lived direct tokens. Dictation goes to Cerebras, Groq and Deepgram, search to Exa and Brave, and app connections to Composio. Memory and text summaries are kept on HeyClicky's servers. What runs locally is the UI layer (overlay, drawing, notch), hotkeys, screen capture, call detection, the routine scheduler, a Chrome native-messaging helper and, according to a third-party source, an embedded Cua Driver for computer control. On Mac it needs Microphone, Accessibility and Screen Recording, plus per-action computer-use approvals and folder-access prompts.

### Cited Findings

**Cloud and providers**
- Trust page:
  - The app sees the screen only when you ask, and screenshots are not stored. Requests go to OpenAI, Anthropic and Google.
  - HeyClicky and its AI providers do not train on user data, and data is not sold.
  - Conversations are kept so it can remember preferences.
  - There is no SOC 2 or ISO 27001 certification yet. [verified] — [trust](https://heyclicky.com/trust)
- Privacy policy (last updated Nov 10, 2026) [verified] — [privacy policy](https://heyclicky.com/privacy-policy):
  - AI: "OpenAI, Anthropic and Google." Dictation: "Cerebras, Groq and Deepgram." Search: "Exa, Brave, Google and Wikipedia." App connections: Composio. Infrastructure: Supabase, Cloudflare and Vercel. Payments, email and analytics: Stripe, Loops, PostHog and Sentry.
  - Some requests go straight from the app to AI providers "using short-lived access that we issue."
  - Screenshots are not stored on HeyClicky's servers, but "our AI providers may keep them briefly."
  - Data is kept "while you have an account." After deletion it keeps your email, any reason you gave for leaving, current-month usage and legally required records.
  - Website ad pixels (Meta, Google, LinkedIn, X) receive a "hashed version of your email address."
- The homepage FAQ says "screenshots are never stored" and "we do keep basic text summaries so heyclicky has context." This is broader than the privacy policy's "may keep them briefly." [verified, internally inconsistent] — [heyclicky.com](https://heyclicky.com/)
- Koiscribe, a competitor, says the trust page states "Nothing is done locally" and that the app keeps the AI's analysis of each screenshot along with the prompt. I did not see that exact phrase when I fetched the trust page. [reported] — [Koiscribe](https://koiscribe.com/blog/heyclicky-review)
- Models named over time [verified] — [changelog](https://heyclicky.com/changelog), unless noted:
  - "Claude Fable 5 is now the default" (v1.0.31, Jul 1). It was better at understanding screens, with slightly slower replies.
  - Realtime voice "gpt-realtime-2.1" (v1.0.33, Jul 6).
  - A fast/frontier router (v1.0.45).
  - "Your Clickys now run on GPT-6 Luna, and deep answers use GPT-6 Sol" (v1.0.52, Sep 24).
  - Google's newest speech model for voice and dictation (v1.1.2, Oct 30).
  - A "self-built lightweight agent harness" (v1.0.15).
  - The homepage says "we all have access to the same ai models." [verified] — [heyclicky.com](https://heyclicky.com/)
- Prototype models: Claude Sonnet 4.6 by default with Opus 4.6 optional, AssemblyAI, and ElevenLabs. A Cloudflare Worker proxy holds the API keys behind `/chat`, `/tts` and `/transcribe-token`. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md); [README](https://raw.githubusercontent.com/farzaa/clicky/main/README.md)

**What runs locally**
- While the app is open it runs "lightweight checks," such as detecting calls, and runs scheduled routines. Nothing keeps running after you quit except the Chrome helper. [verified] — [privacy policy](https://heyclicky.com/privacy-policy)
- Agents can read and create files on your computer, with prompts before opening Desktop, Documents or Downloads. Connected-app sign-in details are "stored securely on your computer." [verified] — [privacy policy](https://heyclicky.com/privacy-policy)
- The Chrome extension talks to the desktop app over native messaging, sends nothing to its own servers, and stores only a cursor setting, a random profile ID and a list of working tabs. [verified] — [privacy policy](https://heyclicky.com/privacy-policy)
- Computer control runs through an embedded, local Cua Driver daemon. [reported] — [skillsdirectory](https://www.skillsdirectory.com/skills/prasanthsasikumar-cua-driver). This is consistent with "computer use via Cua" (v1.0.12). [verified] — [changelog](https://heyclicky.com/changelog)
- In the prototype, all of the following are local macOS code: ScreenCaptureKit capture, the CGEvent-tap hotkey, the NSPanel overlay with bezier animation, and an Apple Speech fallback provider. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md)

**Memory and context**
- Prototype: the last 10 exchanges. [verified] — [CompanionManager.swift](https://raw.githubusercontent.com/farzaa/clicky/main/leanring-buddy/CompanionManager.swift)
- Memory files (v1.0.33): "PROFILE.md for your habits and general preferences" and "VOLATILE.md for the project you're working on right now." Both feed the voice model and agents. [verified] — [changelog](https://heyclicky.com/changelog)
- "One brain" (v1.1.1) remembers the earlier conversation and past conversations from day to day. Clickys are named agents with their own memory, files and routines (v1.0.49). [verified] — [changelog](https://heyclicky.com/changelog)
- Whole-document understanding for PDFs and web pages (v1.0.47). [verified] — [changelog](https://heyclicky.com/changelog)
- The privacy policy says it keeps what it learns "from your conversations, so it can help you better over time," and you can ask it to forget. [verified] — [privacy policy](https://heyclicky.com/privacy-policy)
- Proactive features have been reversed and then restored [verified] — [changelog](https://heyclicky.com/changelog), unless noted:
  - HeyClicky Notes, a personal notes wiki, was added (May 4) and removed (May 30).
  - "Proactive agents removed and all related activity tracking deleted" (Aug 1).
  - Proactive suggestions returned (Nov 21).
  - Koiscribe says the returning suggestions come from a once-daily, read-only pass over connected apps. [reported] — [Koiscribe](https://koiscribe.com/blog/heyclicky-review)

**Permissions**
- Mac: Microphone, Accessibility and Screen Recording. [verified] — [for-mac](https://heyclicky.com/for-mac)
- The prototype asks for Microphone (voice capture), Accessibility (the global shortcut), Screen Recording (screenshots) and Screen Content (ScreenCaptureKit). [verified] — [README](https://raw.githubusercontent.com/farzaa/clicky/main/README.md)
- Developer note: do not run `xcodebuild` from the terminal, because it invalidates TCC permissions. [verified] — [AGENTS.md](https://raw.githubusercontent.com/farzaa/clicky/main/AGENTS.md)
- Computer-use approvals are given per action (Allow once, Always allow, Not now). v1.0.53 says "Permissions stick, and a stalled helper restarts." [verified] — [changelog](https://heyclicky.com/changelog)

### Inferences (what a fully on-device FlowShip Agent mode would need, mapped to HeyClicky's cloud dependencies)
1. **Local streaming speech-to-text**, replacing AssemblyAI, Google and Deepgram. The prototype already plugs Apple Speech into the same provider interface, so on-device recognition fits the architecture as-is. [inferred from the presence of `AppleSpeechTranscriptionProvider.swift`]
2. **A local vision-language model that can ground to pixel coordinates**, or an accessibility-first resolver. Pointing depends entirely on the model emitting correct coordinates for a screenshot, and HeyClicky switched models specifically for better screen understanding. A local version could have the model name an element and then resolve its frame through the AX tree, which is more precise and cheaper than pixel guessing. [inferred]
3. **Local TTS with streaming output plus acoustic echo cancellation**, so it starts speaking quickly and allows barge-in over speakers. [inferred from the Q3 voice history]
4. **A small/large local model router** to imitate "fast model for quick questions, frontier model for complex ones." [inferred from v1.0.45]
5. **Local memory files** like PROFILE.md and VOLATILE.md. These are plain files, so they are trivially on-device. [inferred]
6. **A local computer-use driver** that posts input events to a specific background app without moving the pointer ("Ninja"). Visible takeover ("Watch") would need an interrupt on mouse move, speech or Escape, plus per-action Allow once / Always allow / Not now prompts. [inferred from the v1.0.48, v1.0.49, v1.0.52 and v1.1.1 entries and the Cua Driver listing]
7. **Cloud-only features to drop or replace** in a strictly local build: web search (Exa, Brave, Google), app connectors via Composio (Gmail, Notion, Linear and others), proactive morning suggestions from connected apps, and cross-device accounts. Local substitutes would be AppleScript, Shortcuts, local files and the Chrome extension driving the user's own browser. [inferred from the privacy policy's provider list]
8. Reviewers' main criticisms are cloud-only processing, retained summaries, ad pixels and no certifications. A free, local-only FlowShip differentiates directly on those points. [inferred from Q5 sources]

### Gaps
- No public source states the exact model lineup for Talk as of December 2026, or which provider handles which step now.
- I could not tell whether screen context goes to models only as images or also as accessibility text.
- No retention period is given for summaries or memory.
- Windows permission requirements are not documented.

## 5. What do users praise and criticize? (Also covers pricing, limits and known complaints.)

### Takeaway
Public user feedback is thin:
- Product Hunt has no reviews, there is no Trustpilot page, and I found no Hacker News thread. Reddit was not reachable with my tools.
- Most published "reviews" are spec roundups or competitor posts.

The two sides:
- **Praise** centers on the point-and-talk, learn-by-doing interface, "as close to tapping a friend on the shoulder" as an AI tool has come.
- **Criticism** centers on cloud-only privacy, retained summaries, the shared allowance and price ($20 Pro, $100 Max), no security certifications, and reliability problems that the changelog itself admits to.

### Cited Findings

**Praise**
- XDA (Apr 19, 2026, open-source Clicky) calls it "the first tool I've used" built around learning by doing, and "as close to tapping a friend on the shoulder" as an AI tool has come. It is free and open source. The only stated drawback was that it was Mac-only at the time. [reported] — [XDA](https://www.xda-developers.com/someone-built-tiny-ai-that-lives-next-to-your-cursor-the-most-useful-thing-ive-tried-this-year/)
- Isaac Flath (May 3, 2026): "Point and talk is closer to how you'd ask a person sitting next to you for help than anything I do with a chat box." [reported] — [Isaac Flath](https://isaacflath.com/building/how-clicky-works)
- Koiscribe, a competitor, updated Oct 31, 2026, says three things: the core hotkey-ask-point loop does one thing well, the free plan is real, and the changelog is frequent and the trust page direct. [reported] — [Koiscribe](https://koiscribe.com/blog/heyclicky-review)
- Perk (Nov 17, 2026) praises four things: a free tier with a daily reset and no card, screen capture only on trigger, broad language coverage, and one-click cancellation. [reported] — [Perk](https://perk.hk/en/reviews/heyclicky)

**Criticism and concerns**
- Product Hunt commenters, as relayed by Koiscribe: the always-visible buddy is a "double-edged sword," and they worried about "an agent doing something odd on their Mac." This is secondhand, via a competitor. [reported] — [Koiscribe](https://koiscribe.com/blog/heyclicky-review)
- Perk says Product Hunt commenters asked for direct task execution, which now exists, and raised concerns about AI that views screens. [reported] — [Perk](https://perk.hk/en/reviews/heyclicky)
- Perk's limitations:
  - Talk and agents share one allowance, so heavy users need the $10 reset or Max.
  - Fees are non-refundable, and unused allowance does not roll over.
  - Processing is cloud-only, with no SOC 2 or ISO 27001.
  - Readers should avoid exposing confidential client, medical or financial screens. [reported] — [Perk](https://perk.hk/en/reviews/heyclicky)
- Koiscribe's privacy critique: cloud-only, no offline dictation, and screenshot analyses and prompts are retained. [reported] — [Koiscribe](https://koiscribe.com/blog/heyclicky-review). The lack of SOC 2 and ISO 27001 is confirmed by the company. [verified] — [trust](https://heyclicky.com/trust)
- A YC tier-list site rated it "D," based on an early, thin description. I saw this only in a search snippet. [reported] — [YC Tier List](https://yctierlist.com/s26/heyclicky/)
- AgentFinder (Sep 2, 2026) said it was macOS-only and had no public pricing. Both points are now outdated. [reported] — [AgentFinder](https://agent-finder.co/reviews/heyclicky)

**Problems the company itself documented**
- In the changelog [verified] — [changelog](https://heyclicky.com/changelog):
  - Computer use was "early" and sometimes broken (May 4).
  - A system-wide keyboard freeze was fixed (Jun 14), along with high CPU use from agent HUD chips (Jun 18).
  - The notch could get stuck on "Thinking…" (Jun 1).
  - Voice replies were truncated (May 14–16), and there was a first-word crackle (May 30) and Bluetooth clipping at the start of replies (Aug 25).
  - Language guessing caused "I didn't catch that" replies (Nov 6).
  - Long jobs paused at 20 minutes (fixed Oct 30).
  - Outage handling: "The AI model is having an outage right now" (Nov 16).
  - The floating agent cursor was removed for misplacement (Sep 24).
  - Proactive agents and activity tracking were removed (Aug 1).
  - Integration suggestion popups were capped at 3 a day (May 16).
  - Rejected agent handoffs were no longer billed (May 14).
- In the open-source repo (47 open issues) [verified, user-filed] — [GitHub issues](https://github.com/farzaa/clicky/issues):
  - Windows requests: #63 (9 comments), #104, #136, #147.
  - Errors reported as success: truncated streams (#138) and SSE error events (#132).
  - Dictation state bugs: #142, #145.
  - The cursor stays visible after an empty session (#130), and pointing is skipped on negative coordinates (#128).
  - Feature requests: persistent memory (#93), your own knowledge base (#83), local dictation history (#125).

**Pricing and limits (current as of Dec 2, 2026)**
- Free, Pro and Max [verified] — [heyclicky.com](https://heyclicky.com/); [for-mac](https://heyclicky.com/for-mac):
  - **Free, $0** ("no card needed"): limited daily usage that resets at midnight, "a few drawings and agents a day," and up to 2 connected apps.
  - **Pro, $20/month or $16/month billed yearly**: "50x more usage than free," walkthroughs, "agents that research, write and build," "unlimited dictation," and drawings whenever you ask.
  - **Max, $100/month or $80/month billed yearly**: "250x more usage than free," "lots of agent jobs at once," routines, and "drives your computer all day."
  - Students get 50% off the first month of Pro, and cancellation is "in one click."
- v1.1.5 (Nov 16) introduced new Pro and Max plans "with one monthly allowance for voice and agent messages," and Pro users can reset their usage for $10. [verified] — [changelog](https://heyclicky.com/changelog)
- Earlier, superseded structures [reported]:
  - Koiscribe (Oct 31): Free had 25 talk and 25 agent messages a month; Pro had unlimited talk and 150 agent messages; Max had 1,000 agent messages. The referral program paid 25% of referred friends' payments for up to 12 months. — [Koiscribe](https://koiscribe.com/blog/heyclicky-review)
  - Toolify, older: free "unlimited talk, unlimited dictation, and 1,000 agent messages per month," plus a Windows waitlist. This is likely outdated or garbled. — [Toolify](https://www.toolify.ai/tool/heyclicky)
- Perk lists yearly totals of $192 (Pro) and $960 (Max), and referral first months of $15 and $75. It says Pro and Max reach 100+ apps via Composio (Gmail, Calendar, Notion, Linear), and that Reddit and Monday were withdrawn. [reported] — [Perk](https://perk.hk/en/reviews/heyclicky)
- Other plan notes: UPI payments in India, yearly plans (v1.0.29), and early, invitation-only team plans (v1.0.44). [verified] — [changelog](https://heyclicky.com/changelog)

### Inferences
- The yearly prices are exactly 20% below monthly ($16 vs. $20, $80 vs. $100). That matches Koiscribe's "20% off" note, so the two homepage price sets are not a real conflict. [inferred]
- Pricing changed at least three times in about six months: early free agent messages, then per-message tiers in October, then a shared allowance in November. Per-use limits are friction for a buddy that is meant to always be available. FlowShip's free, local agent has no per-message cost, which is a sharp contrast. [inferred]
- Public sentiment data is sparse and mostly secondhand, so treat the praise and criticism above as directional, not representative. [inferred]

### Gaps
- Reddit threads (r/MacApps and others) could not be fetched. Replies on X, YouTube comments and any Hacker News discussion were not found or not reviewed.
- No independent hands-on testing of pointing accuracy, latency or agent reliability turned up. Every review I found was based on specs or on the prototype.
- The "80,000+ users" claim is not independently verified.
