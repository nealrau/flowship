# FlowShip privacy policy

Last updated: 2026-12-03

FlowShip is a free, open-source app that runs on your Mac. It has no accounts, no analytics, and no telemetry. The people who make FlowShip receive nothing from it: not your voice, not your text, not your screen, not usage statistics.

## What stays on your Mac

- **Your voice and transcripts.** Speech is turned into text on your Mac, by an open speech model FlowShip downloads once (Parakeet or Whisper, run on your Mac with Metal), or by Apple's on-device speech engine if you choose it in Settings. Recordings that FlowShip keeps so you can undo a cancel or retry a failed transcription stay in `~/Library/Caches/FlowShip/audio` and are deleted automatically after 14 days at most. Taps and accidental key presses are never kept.
- **History, dictionary, snippets, and settings.** Stored in a local database in `~/Library/Application Support/FlowShip`. History is kept for the number of days you choose, or forever if you choose that.
- **Flow's replies and voices.** Flow plans and speaks on your Mac. Voice models are downloaded once and run locally.
- **Grammar, punctuation, and voice edits.** Flow's own language model (Qwen3, an open model downloaded once) runs on your Mac's GPU. Your dictation and the text you edit by voice never leave it.
- **API keys for Code mode.** Stored in the macOS Keychain, never in files or logs.
- **What Flow knows.** Only if you allow it on the What Flow knows page: the names of people in your contacts (macOS asks first; never their numbers, emails, or notes), the apps you have installed, your folder names, the names of sites you visit often (from browser history; only the site's name and address are kept), and, over time, the apps, sites, and names that come up while you dictate and ask Flow to do things. They are stored in FlowShip's database on your Mac and used to spell names right and to understand requests. You choose the sources, can remove any name, and can make Flow forget everything at once.

## When FlowShip uses the network

FlowShip connects to the internet only for these, and never sends your content to the FlowShip project:

- **Model downloads** (speech, voice, and optional models), from Hugging Face, when you choose to download them.
- **Update checks**, to the project's release page on GitHub, which you can turn off in Settings.
- **Code mode**, which sends your coding task and the files you let it read to the model provider whose API key you added (for example Anthropic or OpenAI), under that provider's terms.
- **Agent tasks that need a stronger model.** Flow decides what each request needs (Smart Detection). Opening apps, folders, pages, and settings, and tidying files, stay on your Mac. Work inside apps and pages, like an assignment in Safari or a reply to an email, runs on the model of the API key marked In use in Code (any provider; the newest key you saved or picked), under that provider's terms: your request, and what Flow reads or sees on screen while it works on it (text, and pictures of the window for a model that takes them), including any notes you send it, go to that provider. Some free tiers, Google's among them, may use what you send to improve their models; see docs/free-keys.md. Without a saved key, Flow tells you instead of sending anything. If you allowed What Flow knows, the task also carries one line for each name its request mentions (for example, that DeltaMath is a site you use in Safari), and nothing else Flow learned. When you start a task with the wake word ("Hey Flow, send this email") while dictating, the text you dictated just before it, and the name of the app and window it went into, go with the task so Flow knows what "this" means.
- **Remote model for Agent**, off by default and labeled in Settings as leaving your device. When you turn it on and have a Code mode key saved, Flow plans Agent requests with the provider of the key marked In use, with the model you chose for it, under that provider's terms. Each plan sends only your request, the list of Flow's tools, and the context Flow plans with: the names of the front app and your default browser, and the folders Agent may use. It never sends what is on your screen or in your files. If the provider does not answer, Flow plans on your Mac as usual.

## When other agents use Flow (Flow MCP)

If you turn on "Let other agents use Flow" and allow an agent app such as Claude Code or Codex, that app can ask Flow to read what is on your screen (the accessibility outline of the front window, and screenshots with text recognition if you grant Screen Recording) and to act in your apps. What Flow reads is returned to that agent app, which may send it to its own model provider under its own terms. FlowShip itself does not send it anywhere else. The feature is off by default, each app needs your OK, password fields are never read or typed, every action is listed in FlowShip's activity log, and you can stop an agent with Esc or remove its access in Settings at any time.

## Permissions FlowShip asks for

Microphone (to hear you), Accessibility (to type into other apps and to read and operate them for Agent and Flow MCP), and optionally Input Monitoring and Screen Recording. If you allow What Flow knows, macOS also asks for Contacts and for your Desktop, Documents, and Downloads folders, and Safari's history needs Full Disk Access, which is up to you. You can change each one in System Settings, Privacy and Security.

## Children

FlowShip is a general-purpose tool and does not knowingly collect information from anyone, including children.

## Changes and contact

Changes to this policy are made in the open in this repository, with the date above updated. Questions: open an issue at https://github.com/nealrau/flowship/issues.
