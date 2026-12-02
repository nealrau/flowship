# Wispr Flow: what runs on the Mac vs. in the cloud, and the on-device equivalent of each cloud step on Apple Silicon (as of 2026-12-02)

Tag legend:
- **[verified]**: stated in a primary or official source. That means Wispr's docs, blog, policy or case study, or a vendor's own documentation of its own product.
- **[third-party]**: stated by a named non-Wispr source (a reviewer, a competitor or an independent analyst) and not confirmed by Wispr. Competitor sources are flagged as such.
- **[inferred]**: my own deduction. The reason is given each time.

Most Wispr help-center pages show only relative "last updated N days ago" stamps, all of which were seen on 2026-12-02. Where a page has an absolute date, it is given.

---

## Key Question 1: Which pipeline steps run in Wispr Flow's cloud and which on device, per official sources?

### Takeaway
Wispr runs all recognition and AI work in its US cloud on AWS. That covers speech recognition (ASR), AI formatting and cleanup, Command Mode, cloud history, sync, Notetaker and model-improvement uploads. Wispr says "Transcription always occurs on the cloud" and that it does not offer offline deployment. On the device it keeps the hotkey, microphone capture, local audio buffering for retry, Accessibility-based context capture, text insertion, edit monitoring and a local SQLite history. In short, the "edges" of the pipeline are already local, and every model step is remote.

### Cited Findings

#### Pipeline map (step → where it runs → evidence)

| # | Step | Where | Evidence |
|---|---|---|---|
| 1 | Hotkey / push-to-talk detection | **Local** | The macOS helper installs a system-wide `CGEventTap` that "runs even when dictation is not active". Source: independent analysis of Mac v1.4.752, April 2026. [third-party] [Wensen Wu](https://www.wensenwu.com/thoughts/wispr-flow-investigation) |
| 2 | Microphone capture and audio buffering | **Local**. Audio is saved on the device so a failed dictation can be retried. | "Retry re-transcribes the audio saved on the device you recorded on." Desktop keeps a "14-day retry window". [verified] [Retry doc](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions) |
| 3 | Audio transport | **Device to cloud, streamed live during recording** | iOS doc: "If live transcription ends early, Flow re-transcribes from the audio saved on your device". [verified] [iOS chunks doc](https://docs.wisprflow.ai/articles/9620169737-ios-missing-audio-chunks-during-unstable-internet). An independent analysis says Accessibility context "is sent over the gRPC stream alongside audio" to a Baseten gRPC endpoint. [third-party] [Wensen Wu](https://www.wensenwu.com/thoughts/wispr-flow-investigation) |
| 4 | Voice activity detection / endpointing | **Not documented** | No official source found (see Gaps). |
| 5 | Speech recognition (ASR) | **Cloud** | "Transcription always occurs on the cloud." [verified] [Data controls, updated Aug 18 2026](https://wisprflow.ai/data-controls). "Wispr Flow processes dictated audio in the cloud to turn speech into text." [verified] [Security & privacy overview](https://docs.wisprflow.ai/articles/3467817258-security-and-compliance-faq). "Transcription happens in the cloud rather than on your device." [verified] [Enterprise overview](https://wisprflow.ai/post/enterprise-privacy-and-security-overview). Since Sept 2026 the ASR is Wispr's own model, Canto 1 (see Q2). [verified] [Canto-1 post](https://wisprflow.ai/canto-1-results) |
| 6 | Context capture (app, URL, on-screen text) | **Captured locally**, then **sent to the cloud** with the dictation | Mac capture needs Accessibility permission; Windows needs none. Desktop context, highlight surroundings and screenshots (when enabled) are sent with the dictation. [verified] [Context Awareness doc](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness) |
| 7 | LLM formatting / cleanup ("AI formatting", Auto Cleanup) | **Cloud** | Fine-tuned Llama on dedicated Baseten deployments on AWS. [verified] [Baseten case study](https://www.baseten.co/resources/customers/wispr-flow/). Subprocessors OpenAI, Anthropic, Cerebras, Baseten and Fireworks AI are listed for "transcription formatting and command mode". [verified, from a search-index excerpt of an official page that now returns 404] [Subprocessors doc](https://docs.wisprflow.ai/articles/5375461355-subprocessors-third-party-security) |
| 8 | Dictionary (vocabulary and corrections) | **Stored in the account and synced through the cloud**, with a local copy on each device. Used as ASR context in the cloud. Where the literal replacement runs is **not stated**. | Words and corrections "sync across devices signed in to the same account while you are online". [verified] [Dictionary doc](https://docs.wisprflow.ai/articles/4052411709-teach-flow-your-words-with-the-dictionary). Canto 1 is "post-trained to use personal context" including "personal dictionary entries". [verified] [Canto-1 post](https://wisprflow.ai/canto-1-results) |
| 9 | Snippets (trigger → expansion) | **Stored in the account and synced through the cloud.** Where expansion runs is **not stated**. | Rule-based trigger matching, and "Snippets sync across devices signed into the same account." [verified] [Snippets doc](https://docs.wisprflow.ai/articles/5784437944-create-and-use-snippets) |
| 10 | Command Mode (voice edit of selected text, drafting, web search) | **Cloud LLM.** Web search is handed to Perplexity in the browser. | The subprocessor list covers "command mode" (row 7). Searches "open Perplexity in your default browser" and selected text is sent with the question. [verified] [Command Mode doc](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode) |
| 11 | Text insertion into the focused app | **Local** | "Flow replaces your selection, or inserts the result at your cursor if nothing is selected." If no editable box has focus, the result goes to a notification and the clipboard. [verified] [Command Mode doc](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode) |
| 12 | Edit learning / Auto-add to Dictionary | **Local monitoring**, with the results synced | "Auto-add to Dictionary (optional): monitors the text box to detect spelling edits". [verified] [Data controls](https://wisprflow.ai/data-controls). CTO post: corrections are captured on-device and "most personalization data must live on a user's device". [verified] [Technical challenges](https://wisprflow.ai/research/technical-challenges) |
| 13 | History | **Local by default**, plus an optional server copy through "Dictation cloud storage" (**on by default**) | Desktop options are "Store data locally" (the default), "Auto-delete local data every 24hrs" and "Never store data locally". [verified] [Delete history doc](https://docs.wisprflow.ai/articles/4465314211-delete-transcripts-and-history-in-wispr-flow). "Dictation cloud storage: Stores dictation transcripts, audio and history on Wispr's servers for cross-device access." [verified] [Manage data sharing doc](https://docs.wisprflow.ai/articles/3842996553-privacy-mode-private-cloud-sync). Local store is `~/Library/Application Support/Wispr Flow/flow.sqlite`. [third-party] [Wensen Wu](https://www.wensenwu.com/thoughts/wispr-flow-investigation) |
| 14 | Sync | **Cloud, tied to the account** | Dictionary, snippets, languages and writing styles sync. Shortcuts, microphone and sounds are "Set per device". "History lists the dictations recorded on that device." [verified] [Sync doc](https://docs.wisprflow.ai/articles/5284722493-sync-flow-across-your-devices) |
| 15 | Telemetry and model-improvement data | **Cloud** | With model improvement off, "Flow still uploads metadata such as word count, duration, app, URL, timestamp, app version, microphone, language and edit statistics." [verified] [Manage data sharing doc](https://docs.wisprflow.ai/articles/3842996553-privacy-mode-private-cloud-sync) |
| 16 | Notetaker (meetings) | **Cloud transcription and storage.** It can record locally while offline. | "Notetaker transcripts and summaries are stored in Wispr's cloud, with no setting to opt out." [verified] [Manage data sharing doc](https://docs.wisprflow.ai/articles/3842996553-privacy-mode-private-cloud-sync) |

#### Supporting statements
- Infrastructure: "In the United States, on AWS." Northern Virginia is the primary region, with failover in Northern California. [verified] [Enterprise overview](https://wisprflow.ai/post/enterprise-privacy-and-security-overview)
- No offline or self-hosted option: "We don't offer on-prem, private tenant, or offline deployment today." [verified] [Enterprise overview](https://wisprflow.ai/post/enterprise-privacy-and-security-overview)
- The CTO says on a podcast that dictation audio goes to Wispr's own hosted models: "we send it to a server for transcription where we host all of the models ourselves" (SE Radio 703, Jan 14 2026). [verified] [SE Radio](https://se-radio.net/?p=9309)
- The CTO argues for running large models in the cloud: "we actually have to run reasonably large models on the cloud" and "we haven't saturated the gains from deploying larger models at lower and lower latency" (Sep 10 2025). [verified] [What about Apple?](https://wisprflow.ai/post/what-about-apple)
- When Context Awareness is off, text right around the cursor is still used **on-device only**, apparently for capitalization and spacing. [verified] [Context Awareness doc](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- Endpoints seen by an independent analyst in the Mac app (April 2026): `api.wisprflow.ai`, `api-east.wisprflow.ai`, `cloud.wisprflow.ai`, `cloud.flowvoice.ai`, a Baseten gRPC model endpoint (`model-…grpc.api.baseten.co`, "gRPC transcription, port 443"), a Baseten "chain" HTTP fallback, Supabase for auth and storage, Segment and Datadog. [third-party] [Wensen Wu](https://www.wensenwu.com/thoughts/wispr-flow-investigation). Wispr's own network doc names only web, admin, download and docs hosts, needs TLS on port 443, and says "This is not the complete outbound host list." [verified] [Network config doc](https://docs.wisprflow.ai/articles/2021284475-configure-your-network-for-wispr-flow)

### Inferences
- [inferred] Only four cloud stages would need local replacements for FlowShip parity: ASR, AI formatting, Command Mode and (optionally) sync. Hotkey, capture, Accessibility context, insertion and history are already local in Wispr's design (rows 1–3, 6, 11–13). The capture-side architecture therefore copies over almost one-to-one.
- [inferred] Wispr streams audio while the user speaks (row 3, "live transcription"). That suggests streaming or chunked ASR, so most recognition is finished when the key is released. FlowShip should copy this with a local streaming ASR, so that the work left after key release is small.
- [inferred] The dictionary is almost certainly sent to the cloud with each dictation. Canto 1 is post-trained on personal dictionary entries as context, so the ASR server must receive them. Whether the literal "corrections" are applied on the client or the server is not documented. One hint points to a separate post-processing step: retry output can differ because "dictionary replacements and casing adjustments aren't reapplied" ([Retry doc](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions)).
- [inferred] The SE Radio claim that Wispr hosts "all of the models ourselves" (Jan 2026) and the subprocessor list naming OpenAI and Anthropic for "transcription formatting and command mode" (Mar 2026) can both be true. Self-hosting may apply to ASR and the main formatter, with third-party frontier models used for Command Mode or as fallbacks. Neither source says this, so treat the provider split as unresolved.

### Gaps
- I found no official statement on **voice activity detection / endpointing**: whether VAD runs locally to trim audio, or whether hands-free mode auto-stops on silence. Wispr's research notes mention whispered ("sub-audible") speech as a hard ASR problem, but not VAD ([Technical challenges](https://wisprflow.ai/research/technical-challenges)).
- No doc says whether dictionary corrections and snippet expansion run on the client or the server.
- The official subprocessor page (`5375461355-…`) returned 404 when fetched. The provider list comes from a search-index excerpt (page last updated Mar 6 2026). The current list is said to be in the Trust Center (trust.wisprflow.ai), which I did not retrieve.

---

## Key Question 2: What models, vendors, and latency figures has Wispr published (engineering blog posts, case studies, interviews)?

### Takeaway
Wispr's published target is **under 700 ms** from end of speech to text on screen. In the CTO's breakdown that is about 200 ms each for ASR, LLM formatting and network. Baseten's case study gives the formatter as **fine-tuned Llama** on dedicated Baseten (TensorRT-LLM) GPUs on AWS, generating **100+ tokens in under 250 ms**, with the 700 ms measured at **p99**. In September 2026 Wispr replaced its multi-recognizer ASR ensemble with its own context-conditioned model, **Canto 1**. Named AI subprocessors are OpenAI, Anthropic, Cerebras, Baseten and Fireworks AI.

### Cited Findings
**Latency budget**
- CTO Sahaj Garg's post "Technical challenges behind building Wispr Flow" (page shows 26.09.2025) sets out the budget:
  - transcription and formatting "within 700ms" of when the user stops speaking;
  - "run E2E ASR inference in <200ms, E2E LLM inference in <200ms";
  - a "maximum networking budget of 200ms from anywhere around the world with spotty internet connections".
  [verified] [Technical challenges](https://wisprflow.ai/research/technical-challenges)
- The same post reports scale and quality points:
  - scale: "Users today dictate 1 billion words a month with Flow", with a 99.99% uptime target;
  - the formatting problem: "LLMs are phenomenal at recall, but very low precision";
  - ASR direction: "We're building context-conditioned ASR models";
  - deployment: the team is "continuously deploying larger models within this same budget".
  [verified] [Technical challenges](https://wisprflow.ai/research/technical-challenges)

**Baseten case study**
- The case study gives:
  - the full pipeline, "from speech recognition models to Llama-based transcript enhancement", runs end-to-end in under 700 ms at p99;
  - Llama must "process and generate 100+ tokens in under 250 milliseconds";
  - Wispr uses Baseten's TensorRT-LLM engine builder for fine-tuned Llama and the Chains framework for multi-step inference;
  - dedicated deployments run on AWS in multiple regions near users, with autoscaling that scales to zero.

  CTO quotes: "We measure latency on a p90 or p99 basis for each user; we don't care at all about p50." "Llama is controllable and customizable." [verified] [Baseten case study](https://www.baseten.co/resources/customers/wispr-flow/)
  - Date caveat: Baseten's page shows no date (© 2026 footer). A search index dates Wispr's mirror post Sep 5 2025, which I did not verify ([Wispr mirror](https://wisprflow.ai/post/wispr-flow-creates-effortless-voice-dictation-with-llama-on-baseten)). The case study **predates Canto 1**, so its description of the ASR part may be out of date.

**SE Radio 703 interview (Jan 14 2026)**
- The CTO says the LLM "for 50 words or a hundred words can only take 250 milliseconds to process". [verified] [SE Radio](https://se-radio.net/?p=9309)
- The LLM output must stay close to the input size, which the CTO calls "a very strict requirement". [verified] [SE Radio](https://se-radio.net/?p=9309)
- Speculative decoding, which assumes unchanged words carry over, cut LLM latency "by over half in a lot of our cases". [verified] [SE Radio](https://se-radio.net/?p=9309)
- Splitting processing across regions (California audio, Midwest LLM) added 300–400 ms, and was fixed by putting the components in one region. [verified] [SE Radio](https://se-radio.net/?p=9309)
- A CUDA kernel flag change gave a 25% speedup. [verified] [SE Radio](https://se-radio.net/?p=9309)

**Canto 1 (Wispr's own ASR)**
- Announced in "Canto 1 results" by Chief Science Officer Ariya Rastrow on 09.11.2026 (9 Nov 2026), with launch on Sept 3. It is "our first real-time model trained on how people actually dictate" and is post-trained to use personal context (names, vocabulary, corrections, personal dictionary entries). [verified] [Canto-1 post](https://wisprflow.ai/canto-1-results)
- It replaced a setup that "ran several recognizers and picked the best result". [verified] [Canto-1 post](https://wisprflow.ai/canto-1-results)
- Wispr claims the lowest WER on real dictations against models from Google, OpenAI, AssemblyAI and Deepgram, but publishes **no WER numbers**. [verified] [Canto-1 post](https://wisprflow.ai/canto-1-results)
- Results after two months:
  - desktop users fix 13% fewer dictations;
  - dictations taking over 1 s fell 54% on desktop and 37% on mobile;
  - daily dictated words per user rose 7%.
  [verified] [Canto-1 post](https://wisprflow.ai/canto-1-results)
- The budget is restated as "under 700 milliseconds", including recognition, formatting, OS latency and network. A successor model is training at more than 10× Canto 1's scale. [verified] [Canto-1 post](https://wisprflow.ai/canto-1-results)

**Vendors**
- The official subprocessor page lists OpenAI, Anthropic, Cerebras, Baseten and Fireworks AI as AI/LLM providers "used for transcription formatting and command mode". Customers cannot approve specific LLM providers or model families. (Last updated Mar 6 2026; seen through a search-index excerpt; the page now returns 404.) [verified] [Subprocessors doc](https://docs.wisprflow.ai/articles/5375461355-subprocessors-third-party-security)
- A GDPR-review site lists AWS, OpenAI, Anthropic, Google, Cerebras, Supabase, Stripe and Cloudflare, all US-located. [third-party] [WAIMAKERS](https://www.waimakers.com/en/resources/ai-data-security/wispr-flow)
- Command Mode web search goes to Perplexity. [verified] [Command Mode doc](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode)

**Formatting control**
- Auto Cleanup has three levels:
  - **None**: "Pastes the raw transcript, including filler words, false starts, and spoken errors"; "Choosing None turns AI formatting off";
  - **Light** (default): "Removes filler words and fixes grammar";
  - **Medium**: "may reword phrases for clarity and conciseness while preserving meaning".

  "High and Full are no longer selectable." Command Mode dictations and dictations into apps that Flow recognizes as AI apps "skip formatting by design". [verified] [Auto Cleanup doc](https://docs.wisprflow.ai/articles/4283510616-auto-cleanup-control-how-much-flow-edits-your-dictation-beta)

### Inferences
- [inferred] Wispr's formatter must produce at least about 400 output tokens per second (100+ tokens in under 250 ms). That only works on datacenter GPUs with TensorRT-LLM, plus speculative decoding that copies unchanged input. This is the hardest number for a local M1 setup to match (see Q5).
- [inferred] Before Canto 1, the "several recognizers" ensemble probably included third-party ASR vendors, because Wispr benchmarks against Google, OpenAI, AssemblyAI and Deepgram. Wispr has not said which recognizers it ran.
- [inferred] The ASR budget varies by source: <200 ms in the CTO post, while the LLM budget is 250 ms in Baseten and on SE Radio. Treat ~200–250 ms per stage as a soft target, not a hard number.

### Gaps
- Not published: Llama version and size, Canto 1 size and architecture, GPU types, and any WER figures.
- No official write-up on when OpenAI, Anthropic, Cerebras or Fireworks are used rather than self-hosted models.

---

## Key Question 3: Does Wispr Flow function offline, and what fails without network?

### Takeaway
No. Wispr's docs say plainly that "transcription requires an internet connection", and it offers no offline deployment. Offline, it can at most capture and keep audio locally for a later retry: desktop keeps it for 14 days, and Notetaker can record a meeting offline and transcribe it later. Dictation into apps, formatting, Command Mode, retry and sync all fail until the connection returns.

### Cited Findings
- "transcription requires an internet connection". The help center describes no offline transcription mode. [verified] [What is Wispr Flow?](https://docs.wisprflow.ai/articles/2772472373-what-is-flow)
- "We don't offer on-prem, private tenant, or offline deployment today." [verified] [Enterprise overview](https://wisprflow.ai/post/enterprise-privacy-and-security-overview)
- Retry needs a connection. Behavior when the network drops differs by platform:
  - **Desktop:** failed dictations keep their audio, and "Retry needs a connection". Retry also does not reapply dictionary replacements or casing.
  - **Android:** starting while offline "records nothing and produces no retry card".
  - **iPhone:** keyboard network errors offer no Retry in the error menu.

  [verified] [Retry doc](https://docs.wisprflow.ai/articles/2503460374-retry-failed-transcriptions)
- On iOS, if the connection drops mid-dictation, "recording continues". However, "Recovery ends after 30 seconds without new audio" and "Automatic recovery has a limit and can omit the end of a dictation without warning". [verified] [iOS chunks doc](https://docs.wisprflow.ai/articles/9620169737-ios-missing-audio-chunks-during-unstable-internet)
- Notetaker offline: it "keeps recording to your device and transcribes the audio after the meeting". Live transcription does not run offline. Local audio is kept 14 days for processed meetings and up to 30 days for unprocessed ones. If cloud sync is prohibited, "the audio stays local and no transcript is produced". [verified] [Notetaker offline doc](https://docs.wisprflow.ai/articles/5810080970-offline-meeting-recording-in-notetaker)
- Command Mode fails without a server. The docs list "Servers experiencing high demand" as an error with no retry button, and failed commands are not retried automatically. [verified] [Command Mode doc](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode)
- Dictionary sync works only "while you are online". Device sync pauses while a computer is "asleep, locked, idle, offline, or dictating". [verified] [Dictionary doc](https://docs.wisprflow.ai/articles/4052411709-teach-flow-your-words-with-the-dictionary); [Sync doc](https://docs.wisprflow.ai/articles/5284722493-sync-flow-across-your-devices)
- Wispr's latency budget assumes the network: a "maximum networking budget of 200ms … with spotty internet connections". [verified] [Technical challenges](https://wisprflow.ai/research/technical-challenges)
- Help articles exist for "Service status alerts: incident banners and slow-dictation notifications" and for VPNs or security tools blocking Flow. Outages and network middleboxes are therefore known failure modes. [verified] [docs index](https://docs.wisprflow.ai/llms.txt)
- A competitor reports multi-day dictation failures across platforms in late May to June 2026. [third-party, competitor] [Voibe](https://www.getvoibe.com/resources/is-wispr-flow-safe.md)

### Inferences
- [inferred] A FlowShip Scribe that works with networking off is a genuine difference from Wispr, not just a matching feature. Wispr cannot paste a dictation into an app without a server round trip.
- [inferred] Wispr's local-audio-plus-retry design (desktop 14-day window) is worth copying as a fallback: if local ASR fails or the app crashes, the saved audio can be re-transcribed locally.

### Gaps
- No official statement on what the desktop app shows when launched fully offline, for example whether history, the dictionary editor or snippets are browsable.
- I could not verify the outage dates against a primary status page.

---

## Key Question 4: What data leaves the device (audio, screenshots, surrounding text, app names), how long is it retained, and what does Privacy Mode change?

### Takeaway
Every dictation sends audio to Wispr's US cloud. With the default on-by-default Context Awareness it also sends app identity, website domain and on-screen or textbox text. Metadata (word count, duration, app, URL, timestamp, microphone, language, edit statistics) is uploaded even when data sharing is off.

The old "Privacy Mode" (zero data retention) has been replaced by two settings, both **on by default** for individuals: "Improve the model for everyone" (training use of audio, transcripts and edits) and "Dictation cloud storage" (server copies of transcripts, audio and history). Turning both off restricts server records to metadata. Screenshots are now a separate, off-by-default option. Third-party reports say Wispr earlier sent active-window screenshots without clear disclosure. Wispr's compliance claims were reset after its first SOC 2 vendor (Delve) was discredited in March 2026.

### Cited Findings
**What leaves the device**
- **Audio.** Every dictation is processed in the cloud: "Transcription always occurs on the cloud." [verified] [Data controls](https://wisprflow.ai/data-controls)
- **App and textbox context (always used, even with Context Awareness off).** "app name" is used for formatting, and "surrounding text box content" for capitalization, punctuation and Command Mode. [verified] [Data controls](https://wisprflow.ai/data-controls)
- **Context Awareness.** It is on by default on Mac and Windows, and the iPhone keyboard has no switch. It captures:
  - app identity and category;
  - website domain only, except meet.google.com, discord.com, zoom.us and zoomgov.com, which keep paths;
  - on-screen text, conversation text and participants;
  - coding variable and file names;
  - on Mac, the focused area's content and formatting;
  - text before and after a highlight.

  All of this is sent with the dictation. Excluded: password fields, sensitive and numeric-only fields, browser URL bars, and banking and financial apps. [verified] [Context Awareness doc](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **Screenshots.** "Screenshots require both Context Awareness and a separate screen-capture option, which is off by default." [verified] [Context Awareness doc](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness). A competitor quotes an earlier Wispr FAQ that described the option as one that "Captures a full-display screenshot to extract proper nouns", while accessibility-text context "Reads text from the active application's accessibility tree". [third-party, competitor, quoting a Wispr FAQ] [Voibe](https://www.getvoibe.com/resources/is-wispr-flow-safe.md)
- **Command Mode.** Selected text and textbox contents are used, and web searches send selected text to Perplexity. [verified] [Command Mode doc](https://docs.wisprflow.ai/articles/4816967992-how-to-use-command-mode)
- **Metadata (always uploaded).** "Turning off model improvement 'does not stop cloud processing.' Flow still uploads metadata such as word count, duration, app, URL, timestamp, app version, microphone, language and edit statistics." [verified] [Manage data sharing doc](https://docs.wisprflow.ai/articles/3842996553-privacy-mode-private-cloud-sync). Usage statistics are "collected regardless of data controls". [verified] [Data controls](https://wisprflow.ai/data-controls)
- **Telemetry vendors.**
  - The privacy policy (updated Aug 19 2026) names Stripe, Google Analytics, LinkedIn (advertising) and Google APIs, and otherwise refers only to generic "third-party LLM and AI providers". [verified] [Privacy policy](https://wisprflow.ai/privacy-policy)
  - An independent analysis of the Mac app found PostHog (EU region), Sentry, Segment and Datadog. It also found an hourly `/history/upload` loop that logs "Usage data sharing is off, only uploading metadata". [third-party] [Wensen Wu](https://www.wensenwu.com/thoughts/wispr-flow-investigation)

**Defaults and settings (current)**
- There are two separate controls in Settings → Data and Privacy, both "default to on unless restricted":
  - "Improve the model for everyone": "Allows or blocks use of your Notetaker and dictation content to improve Wispr's models";
  - "Dictation cloud storage": "Stores dictation transcripts, audio and history on Wispr's servers for cross-device access".

  [verified] [Manage data sharing doc](https://docs.wisprflow.ai/articles/3842996553-privacy-mode-private-cloud-sync)
- With training on, "your data (i.e. audio, transcript, edits) may be used to evaluate, train, or improve AI models, by Wispr". The setting "was previously called 'Privacy Mode.'" "Enterprise accounts have data sharing turned off, and there is no option to enable it." [verified] [Data controls, updated Aug 18 2026](https://wisprflow.ai/data-controls)
- Signing out resets the cloud-storage preference to on. "If Flow cannot confirm a sharing preference, agreement or organization policy, it does not share dictation audio." [verified] [Manage data sharing doc](https://docs.wisprflow.ai/articles/3842996553-privacy-mode-private-cloud-sync)
- Turning off "Improve the model", an organization policy, or a HIPAA BAA "restricts these records to metadata, without text or audio". "Local History does not mean nothing is shared with Wispr." [verified] [Sync doc](https://docs.wisprflow.ai/articles/5284722493-sync-flow-across-your-devices)

**Superseded "Privacy Mode" (flag: older policy)**
- An earlier help article, now 404, was last updated around March 2026 and seen only through a search-index excerpt. It described Privacy Mode as follows:
  - zero data retention: audio "processed for transcription and immediately discarded";
  - no dictation data "stored on Wispr servers";
  - subprocessors "contractually required to adhere to zero data retention";
  - **off by default**, and mutually exclusive with "Help improve Flow".

  [verified, superseded] [Privacy Mode doc](https://docs.wisprflow.ai/articles/6274675613-privacy-mode-data-retention)

**Retention**
- **Third-party AI providers.** Data controls: Wispr has "zero data retention agreements with all third-party AI providers used in Flow Dictation". Not covered: "Certain features, such as briefs for Notetaker". [verified] [Data controls](https://wisprflow.ai/data-controls). This **conflicts with** the privacy policy and enterprise overview, which say content processed by third-party LLM providers is "generally deleted within 30 days". [verified] [Privacy policy](https://wisprflow.ai/privacy-policy); [Enterprise overview](https://wisprflow.ai/post/enterprise-privacy-and-security-overview)
- **Context.** "Captured text, extracted names and counts for a dictation are cleared when that dictation ends." However, screenshots and extracted words "can remain in local dictation history". Slack context and coding-app file names can be reused in later dictations. [verified] [Context Awareness doc](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **Meetings, exports, reported dictations.**
  - "Meeting audio uploaded to Wispr is kept for 7 days from upload."
  - Data exports are available for 30 days.
  - Reported dictations are retained and can be used for training and evaluation.
  - Dictionaries and snippets are kept after content deletion.

  [verified] [Security & privacy overview](https://docs.wisprflow.ai/articles/3467817258-security-and-compliance-faq)
- **Local history.** Desktop options are store locally (default), auto-delete every 24 hrs, or never store. "Deleting local history does not remove cloud copies already uploaded." [verified] [Delete history doc](https://docs.wisprflow.ai/articles/4465314211-delete-transcripts-and-history-in-wispr-flow). The desktop app backs up its SQLite database daily and keeps only the latest backup. [verified, from a search-index excerpt; page not fetched] [Business continuity doc](https://docs.wisprflow.ai/articles/9246655959-business-continuity-disaster-recovery)
- **What the local database holds (third-party).** One analyst found `flow.sqlite` at 694 MB with 3,404 rows in a `History` table. Stored per dictation:
  - raw audio and OPUS chunks;
  - ASR, formatted and edited text;
  - full textbox contents;
  - Accessibility-tree text and HTML;
  - app name and URL;
  - a `screenshot` column.

  [third-party] [Wensen Wu](https://www.wensenwu.com/thoughts/wispr-flow-investigation)

**Location and security**
- Data is "processed and stored in the United States", on AWS (N. Virginia primary, N. California failover), with "TLS 1.2+ and at rest with AES-256". [verified] [Enterprise overview](https://wisprflow.ai/post/enterprise-privacy-and-security-overview); [Privacy policy](https://wisprflow.ai/privacy-policy)

**Compliance history (flag: changed during 2026)**
- **Original SOC 2.** The first SOC 2 Type II, prepared by ACCORP Partners for Feb 15 – May 15 2025, came through the Delve compliance platform. [verified, from a search-index excerpt] [SOC 2 access doc](https://docs.wisprflow.ai/articles/4933451308-How-to-Request-Access-to-Wisprs-SOC-2-Type-II-Report); [Delve case study](https://delve.co/case-study/wisprflow)
- **Delve allegations, March 2026.** Delve was publicly accused of "fake compliance" in March 2026 ([TechCrunch, Mar 22 2026](https://techcrunch.com/2026/03/22/delve-accused-of-misleading-customers-with-fake-compliance/), cited by a competitor; not fetched). [third-party]
- **Wispr's response.** On Mar 27 2026 Wispr said it moved to Drata (platform) and A-LIGN (auditor): "The entire reason we're here is because a vendor cut corners on verification." [verified] [New independent audit](https://wisprflow.ai/post/new-independent-audit)
- **Current claims (undated pages).** "SOC 2 Type I is complete, audited by A-LIGN in April 2026 with a clean unqualified opinion." The SOC 2 Type II audit is described as complete. ISO 27001: "recommended … certificate is pending issue". [verified] [Compliance note](https://wisprflow.ai/post/a-note-on-our-compliance-program)
- **Conflicts.**
  - Wispr's Security overview lists an "ISO/IEC 27001:2022 certificate" in the Trust Center and says Notetaker "was not assessed". [verified] [Security & privacy overview](https://docs.wisprflow.ai/articles/3467817258-security-and-compliance-faq)
  - A competitor says the Type II observation period "was still open as of August 2026". [third-party, competitor] [Voibe](https://www.getvoibe.com/resources/is-wispr-flow-safe.md)
- **HIPAA.** "HIPAA-ready dictation requires a signed Business Associate Agreement (BAA)", available on the Growth and Enterprise plans. [verified] [Security & privacy overview](https://docs.wisprflow.ai/articles/3467817258-security-and-compliance-faq); [Enterprise overview](https://wisprflow.ai/post/enterprise-privacy-and-security-overview)
  - A BAA locks sharing and dictation cloud storage off, and disables Scratchpad and MCP connectors. Context Awareness "must be disabled separately". [verified] [Manage data sharing doc](https://docs.wisprflow.ai/articles/3842996553-privacy-mode-private-cloud-sync); [Compliance note](https://wisprflow.ai/post/a-note-on-our-compliance-program); [Context Awareness doc](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
  - Older claims now appear superseded: "HIPAA is here — Flow is now fully compliant on all plans and devices" ([post](https://wisprflow.ai/post/hipaa-is-here)), and a search excerpt saying a BAA is "irreversible". A current "How to Revoke a HIPAA/BAA Agreement" article exists ([doc](https://docs.wisprflow.ai/articles/9642648659-how-to-revoke-a-hipaa-baa-agreement)). [verified; older claims flagged as superseded]

**Screenshot incident (flag: secondary sources only)**
- Reviewers and competitors report that in 2025 a user monitoring network traffic found Wispr Flow uploading active-window screenshots on a timer for context awareness. Two further details are reported but unverified: the user's account was banned, and the CTO later apologized. One source dates the thread to Feb 2026, others to 2025. [third-party, competitor] [Voibe](https://www.getvoibe.com/resources/is-wispr-flow-safe.md); [iconpolls](https://iconpolls.com/blogs/wispr-flow-review-2026-ai-voice-dictation-app-login-pricing-and-user-experience-and-faqs); [WhisperTyping (competitor)](https://whispertyping.com/wispr-flow-vs-whispertyping/). I found no primary Reddit or HN post or Wispr statement.

**Policy wording tension**
- The privacy policy says training applies "If you opt to share your content with us for model training". The help center says "Improve the model for everyone" defaults to on. [verified] [Privacy policy](https://wisprflow.ai/privacy-policy); [Manage data sharing doc](https://docs.wisprflow.ai/articles/3842996553-privacy-mode-private-cloud-sync)

### Inferences
- [inferred] Under defaults, an individual Wispr user sends audio and on-screen text context for every dictation. Their audio, transcripts and edits are eligible for training, and transcripts, audio and history are stored on Wispr's servers. Opting out of both still sends audio and context for processing, plus per-dictation metadata including the app and URL. This defines the privacy bar FlowShip clears simply by running locally.
- [inferred] The ZDR-versus-30-days conflict probably reflects ZDR covering only Flow Dictation providers, with the 30-day language covering other features such as Notetaker briefs. Wispr does not reconcile the two.
- [inferred] Wispr's own local database persists sensitive context (full textbox contents, Accessibility-tree HTML) next to audio, if the third-party analysis is right. FlowShip should not persist captured context by default.

### Gaps
- I could not access the Trust Center (trust.wisprflow.ai), so the current subprocessor list and audit reports remain unchecked.
- There is no primary source for the 2025 screenshot incident or the CTO's apology.
- No official retention period exists for dictation content held under "Dictation cloud storage".
- Whether the iOS and Android keyboards send equivalent context is only partly documented: iOS sends the focused field only.

---

## Key Question 5: For each cloud step, what local substitute is realistic on an M1-class Mac, and what quality gap should be expected?

### Takeaway
Every Wispr cloud step has a workable local replacement on Apple Silicon:
- **ASR:** Parakeet TDT 0.6B on the Neural Engine (via FluidAudio), WhisperKit, or Apple's macOS 26 SpeechAnalyzer.
- **VAD:** Silero VAD.
- **Cleanup:** deterministic rules first, with Apple's ~3B on-device Foundation Model or a small MLX or llama.cpp model as an optional polish pass.
- **Context capture:** the Accessibility API.
- **History:** local SQLite.

ASR speed is not the problem: vendors report about 110–190× real time on an M4 Pro. Expected gaps are in three places:
1. **Personalized recognition** of names and jargon (Canto 1 is post-trained on user context).
2. **LLM cleanup latency and precision**: Wispr's formatter emits at least about 400 tokens/s on datacenter GPUs, while small local models on base M1 run at roughly tens of tokens/s.
3. **Command Mode generative quality**: frontier cloud models against 3–4B local models.

### Cited Findings

**Local ASR options**
- **FluidAudio (Swift, Apache-2.0, Core ML on the Neural Engine).** [verified] [FluidAudio](https://github.com/FluidInference/FluidAudio)
  - Models: Parakeet TDT v3 0.6B (25 European languages plus Japanese), Parakeet EOU 120M (streaming with end-of-utterance detection, English) and Silero VAD (probabilities every 256 ms).
  - Batch speed: "~190x on M4 Pro (processes 1 hour of audio in ~19 seconds)".
  - It runs on the Neural Engine, "avoiding GPU/MPS entirely".
  - Used by VoiceInk, Spokenly, Hex and others.
- **Parakeet TDT 0.6B v2 Core ML model card.** "~110x" real time on M4 Pro and "~800MB peak" memory. [verified] [HF model card v2](https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v2-coreml); [v3](https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v3-coreml)
- **WhisperKit (Argmax, ICML 2025 workshop paper).** [verified] [arXiv 2507.10860](https://arxiv.org/abs/2507.10860)
  - It reports 0.46 s streaming latency and 2.2% WER, the best among the cloud and open-source systems it benchmarked.
  - A compressed encoder variant cut encoder latency from 602 ms to 218 ms on M3 Max ANE, with WER within 1%, and model size fell from 1.6 GB to 0.6 GB.
- **Apple SpeechAnalyzer / SpeechTranscriber (macOS 26).**
  - A June 2025 beta test found it 55% faster than Whisper Large-v3 on the same file. Forum readers flagged a math error in that article. [third-party] [MacRumors](https://www.macrumors.com/2025/06/18/apple-transcription-api-faster-than-whisper/)
  - Heise found the speed comes "at the expense of accuracy" and called the results mixed. [third-party] [Heise](https://heise.de/-10475273)
  - A dictation-app vendor measured 12 word edits for Apple against 26 for whisper.cpp small.en over 607 words, on M5 Max with macOS 26.5. [third-party, vendor] [IraVoice](https://dev.to/iravoice/apple-speechanalyzer-vs-whispercpp-a-40-speaker-mac-benchmark-40i4)
- **Wispr's ASR quality bar.** Canto 1 claims the lowest WER on real dictations against Google, OpenAI, AssemblyAI and Deepgram, and is post-trained on personal names, vocabulary, corrections and dictionary. No numbers are given. [verified] [Canto-1 post](https://wisprflow.ai/canto-1-results)
- **Languages.** Wispr supports "more than 100 dictation languages". [verified] [What is Wispr Flow?](https://docs.wisprflow.ai/articles/2772472373-what-is-flow)

**Local LLM options**
- **Apple Foundation Models framework (iOS, iPadOS and macOS 26).**
  - Runs "entirely on device", works offline, and has no inference cost. [verified] [Apple Newsroom, Sep 2025](https://www.apple.com/newsroom/2025/09/apples-foundation-models-framework-unlocks-new-intelligent-app-experiences/)
  - About a 3B-parameter model, with guided generation (structured output) and tool calling, on Apple Intelligence-compatible devices. [third-party] [MacObserver](https://www.macobserver.com/?p=405468); [Cult of Mac](https://www.cultofmac.com/news/apple-foundation-models-framework)
- **Small open models: reference speeds.** None of these is base M1 with Qwen3, so treat them as bounds.
  - Qwen3 1.7B generates about 276 tok/s on an M3 Ultra (runtime not stated). [third-party] [MacRumors forum](https://forums.macrumors.com/threads/mac-studio-m3-ultra-96gb-28-60-llm-performance.2456559)
  - mlx-lm runs a 4-bit 9B Qwen3.5 at about 21 tok/s on a base M4 Mac mini. [third-party] [InsiderLLM](https://insiderllm.com/guides/qwen35-mac-mlx-vs-ollama/)
  - An M1 Max with raw MLX reached about 42 tok/s generation and 579 tok/s prefill on a 35B-A3B 4-bit MoE. [third-party] [dev.to](https://dev.to/oreocato/-how-to-run-qwen36-35b-on-your-mac-at-77-toks-49e8)
- **Wispr's formatter bar.** 100+ tokens in under 250 ms ([Baseten](https://www.baseten.co/resources/customers/wispr-flow/)), with speculative decoding halving latency ([SE Radio](https://se-radio.net/?p=9309)). The formatter needs high precision, because "LLMs are phenomenal at recall, but very low precision" ([Technical challenges](https://wisprflow.ai/research/technical-challenges)). [verified]
- **Raw mode exists in Wispr too.** Auto Cleanup "None" turns AI formatting off and pastes the raw transcript, so a rules-only mode is a legitimate parity point. [verified] [Auto Cleanup doc](https://docs.wisprflow.ai/articles/4283510616-auto-cleanup-control-how-much-flow-edits-your-dictation-beta)
- **Inverse text normalization.** FluidAudio ships an ITN engine at "~8 MB per slice", useful for spoken numbers, dates and similar. [verified] [FluidAudio](https://github.com/FluidInference/FluidAudio)

**Rules for dictionary and snippets (from Wispr's documented behavior, so they can be copied locally)**
- **Corrections:**
  - whole-word and case-insensitive;
  - output keeps the saved capitalization;
  - "Flow prefers the longer phrase when rules overlap, and replacements are literal and not language-aware";
  - contractions are excluded and possessives are corrected;
  - 60-character entries, and imports of up to 1,000 items or 3 MB.

  [verified] [Dictionary doc](https://docs.wisprflow.ai/articles/4052411709-teach-flow-your-words-with-the-dictionary)
- **Snippets:**
  - capitalization and punctuation are ignored for standalone triggers;
  - "the longest match by character count wins";
  - 60-character triggers, and desktop expansions capped at 4,000 characters;
  - static only, with no date variables.

  [verified] [Snippets doc](https://docs.wisprflow.ai/articles/5784437944-create-and-use-snippets)

**Context capture**
- Wispr's Mac context capture requires Accessibility permission and excludes password, sensitive and numeric fields, URL bars and banking apps. [verified] [Context Awareness doc](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- An analyst observed Wispr walking up to 214 Accessibility elements and 9 levels deep, and reading up to 36,191 characters of textbox content. [third-party] [Wensen Wu](https://www.wensenwu.com/thoughts/wispr-flow-investigation)

#### Step-by-step local substitutes for FlowShip (design proposals = [inferred] unless noted)

| Wispr cloud step | Local substitute on an M1-class Mac | Footprint | Expected latency | Expected quality gap vs. Wispr |
|---|---|---|---|---|
| **ASR** (Canto 1, cloud) | **Default:** Parakeet TDT 0.6B v2 (English) or v3 (multilingual) via FluidAudio on the ANE. **Alternatives:** WhisperKit large-v3-turbo for 99-language coverage, or Apple SpeechTranscriber on macOS 26 (no model download to bundle). | About 0.6 GB model and about 800 MB peak RAM for Parakeet ([model card](https://huggingface.co/FluidInference/parakeet-tdt-0.6b-v2-coreml), [verified]). | Vendor figures are 110–190× real time on M4 Pro. [inferred] Even several-fold slower on M1, a 30 s utterance should finish in well under 1 s. Streaming (Parakeet EOU / WhisperKit) can bring post-release latency near WhisperKit's 0.46 s. | [inferred] Generic English accuracy is competitive (WhisperKit 2.2% WER in its paper). The main gaps are **proper nouns, jargon, code-switching and whispered speech**, where Wispr uses personalized context-conditioned ASR. Mitigate with vocabulary biasing where the engine supports it, plus dictionary corrections applied after ASR. Parakeet v3 covers 25 European languages plus Japanese, against Wispr's 100+. |
| **VAD / endpointing** (undocumented at Wispr) | Silero VAD via FluidAudio (256 ms windows) to trim silence and gate ASR. Parakeet EOU 120M for hands-free auto-stop (English). | A few MB. | Negligible. | [inferred] None for push-to-talk. VAD mainly prevents Whisper-style hallucinations on silence. |
| **Context capture** (local at Wispr, but uploaded) | Same method: the macOS Accessibility API. Read the focused element's value, selection and selection range, plus the frontmost app's bundle ID; skip secure text fields. Reference: [AXUIElement docs](https://developer.apple.com/documentation/applicationservices/axuielement_h) (not fetched). Keep context **in memory only**, cap it at a few thousand characters near the cursor, and copy Wispr's exclusion list. | None. | Milliseconds to tens of milliseconds. | [inferred] No capability gap, since Wispr also uses Accessibility. The difference is that nothing leaves the device and nothing is persisted. Optional screenshot OCR (Wispr's off-by-default option) could use Apple Vision locally, but should be skipped for privacy. |
| **LLM formatting / cleanup** (fine-tuned Llama and frontier APIs, cloud) | **Tier 0 (default, deterministic):** filler-word removal, spoken punctuation and newline commands, backtrack phrases ("scratch that", "I mean"), capitalization from AX context, ITN (FluidAudio ITN). **Tier 1 (optional):** Apple Foundation Models (~3B, offline, guided generation) on macOS 26 with Apple Intelligence. **Tier 2 (optional):** Qwen3-1.7B or 4B at 4-bit via MLX or llama.cpp. | Tier 0: KB to about 8 MB. Tier 1: OS-provided. Tier 2: about 1–2.5 GB RAM. | Tier 0: under 10 ms. [inferred] Tiers 1–2 on base M1 likely run tens of tokens/s, so a 100-token rewrite takes about 1–4 s, against Wispr's under 250 ms. Prompt-lookup or speculative decoding (Wispr's own trick) and output caps of about the input length help. | [inferred] The **largest everyday gap.** Small models over-edit or hallucinate (Wispr's own warning about low precision). Recommend Tier 0 by default (parity with Wispr "None"/"Light"), an LLM pass only on demand or for long dictations, and an edit-distance guardrail that falls back to Tier 0 output. |
| **Dictionary corrections** (synced, used by cloud ASR) | A local deterministic replacer copying Wispr's documented semantics (whole-word, case-insensitive, longest match, literal). Also feed terms into ASR biasing and the LLM prompt. | KB (SQLite table). | Under 1 ms. | [inferred] No gap for literal corrections. There is a gap in **recognizing** unseen names, which Canto 1 handles with personal context. |
| **Snippets** | A local trigger matcher (longest match wins, punctuation-insensitive) with static expansions. | KB. | Under 1 ms. | [inferred] None, since Wispr's snippets are also rule-based and static. |
| **Command Mode** (cloud LLMs; Perplexity for search) | Local LLM over the AX selection: Apple Foundation Models, or Qwen3-4B or 8B if RAM allows. Insert by paste. Web search needs the network, so leave it out of offline Scribe or make it an explicit opt-in. | Same as Tier 1 or 2 above. | [inferred] 2–10 s for multi-sentence rewrites or drafts on M1. | [inferred] **Large gap** for drafting, translation and tone rewrites against frontier models (OpenAI and Anthropic are in Wispr's provider list). Acceptable for "shorten", "bulletize" and "fix grammar". |
| **History** (local SQLite plus default-on cloud copy) | Local SQLite (e.g. GRDB) with Wispr-like retention choices: keep, auto-delete after 24 h, or never store. Optional local audio kept N days for re-transcription (Wispr uses 14 days). Do not store captured context. | MB to GB, depending on audio retention. | n/a | None. FlowShip is stricter, with no cloud copy. |
| **Sync** (account cloud) | Off by default. Optional user-controlled export and import of dictionary and snippets (Wispr's import format allows 1,000 items or 3 MB), or a user-chosen sync folder. | n/a | n/a | [inferred] Loses seamless cross-device sync. That is an acceptable trade for a no-network product. |
| **Telemetry / training uploads** (metadata always uploaded at Wispr) | None. | n/a | n/a | [inferred] No product-quality effect. Wispr uses edit statistics to improve its models (e.g. the 13% edit-rate reduction), and FlowShip gives up that fleet-wide learning loop. |

### Inferences
- [inferred] **ASR latency is solved locally.** On published Neural Engine throughput, local ASR fits inside Wispr's ~200 ms ASR budget for typical push-to-talk utterances, especially with streaming. The open question is personalization quality, not speed.
- [inferred] **LLM latency is not solved locally on M1.** Matching Wispr's under-250 ms formatter on an 8–16 GB base M1 is unrealistic with an LLM. Deterministic cleanup should be the default path, and any LLM polish should be optional, asynchronous or on demand.
- [inferred] **The quality gap is concentrated in three areas:**
  1. names and jargon;
  2. grammar-level rewriting (Wispr's "Light/Medium" levels);
  3. generative Command Mode.

  Raw-transcript dictation (Wispr "None") and literal dictionary and snippet behavior can be matched exactly.
- [inferred] **Apple's SpeechTranscriber and Foundation Models need no bundled models** and are free offline. However, they tie FlowShip to macOS 26, Apple Intelligence availability and Apple's locale list. Parakeet or WhisperKit plus MLX keeps FlowShip working on macOS 14–15 and gives reproducible behavior.

### Gaps
- I found no published Parakeet, WhisperKit or SpeechTranscriber throughput on a **base M1** (all figures are M3 Max, M4 Pro, M5 Max or M3 Ultra). FlowShip should benchmark locally.
- I found no published tokens/s for Apple's on-device Foundation Model on M1-class Macs, and no source for Qwen3-1.7B or 4B tok/s on base M1.
- Not verified: the SpeechTranscriber locale count (search summaries suggest about 30) and whether FluidAudio or Parakeet support custom-vocabulary biasing.
- No independent head-to-head of Wispr Flow output against a local Parakeet + small-LLM pipeline. A Level Up Coding article titled "Can Parakeet, Whisper, and Qwen Replace Wispr Flow?" returned 403 and could not be read ([link](https://levelup.gitconnected.com/can-parakeet-whisper-and-qwen-replace-wispr-flow-a2fdc7305e24)).
