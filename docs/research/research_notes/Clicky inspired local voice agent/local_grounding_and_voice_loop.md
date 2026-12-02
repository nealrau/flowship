# Local UI grounding, safe acting, and a spoken conversation loop for FlowShip Agent mode on macOS (as of 2026-12-02)

Tag legend. **[verified]**: primary source read in full (Apple SDK headers or docs, WWDC session pages, vendor READMEs and model cards, Hugging Face API metadata, W3C, Chromium source). **[verified, local SDK]** or **[verified, local probe]**: checked directly on this research Mac (macOS 27.2.1, Apple M6, Command Line Tools only, SDK `/Library/Developer/CommandLineTools/SDKs/MacOSX27.2.sdk`). The Apple documentation URL is given as the public reference. **[verified\*]**: primary source, but read only through a search-engine extract, not opened in full. **[secondary]**: third-party blog, forum post, or community PR. **[inferred]**: my deduction, with the reason stated. The research machine is far faster than an M1, so all timings below are optimistic for the M1 floor.

## 1. What is the lightest local way to find the screen position of a named UI element reliably across native, Chromium, and Electron apps?

### Takeaway
Query the macOS Accessibility (AX) tree first. It needs only the Accessibility permission, no model, and no screen capture. It returns element frames in top-left screen coordinates and gives the actions (AXPress, AXShowMenu) for the same element. Chromium and Electron build their web-content tree only after an assistive-technology signal: AXEnhancedUserInterface, or an AX role query on recent Chrome, and AXManualAccessibility for Electron. When AX has nothing, the second step is Apple Vision OCR on a ScreenCaptureKit capture of the target window. A local probe measured about 56–111 ms warm for a 2880×1800 frame on an M6. Use a model only for icon-only or canvas UIs. On macOS 27 the on-device Foundation Model now accepts images, which makes it good at picking among numbered AX/OCR candidates, but nothing documents it returning coordinates. Beyond that, an optional Qwen3-VL-2B-Instruct GGUF (Apache-2.0, about 1.55 GB with its vision projector) runs through llama.cpp, whose Metal shaders compile at runtime, so it needs no MLX and no full Xcode.

### Cited Findings

#### Reference product: Clicky / heyclicky
- Open-source Clicky (MIT) is a menu-bar app. When the push-to-talk hotkey (Control+Option) is used, it takes a ScreenCaptureKit screenshot and sends it to Claude with the transcript. Claude embeds `[POINT:x,y:label:screenN]` tags, and a blue overlay cursor then flies "to specific UI elements across multiple monitors". The overlay is a full-screen transparent `NSPanel` (`OverlayWindow.swift`). The rest of the stack is cloud: AssemblyAI for speech-to-text, Claude for the language model, and ElevenLabs for text-to-speech, with keys proxied through a Cloudflare Worker. [verified] — https://raw.githubusercontent.com/farzaa/clicky/main/README.md
- Clicky's pointing is therefore coordinate regression by a cloud frontier VLM reading a screenshot. Nothing in it is local, and its README does not define the coordinate system. [inferred: the README lists Claude as the only model and gives the POINT tag format only] — https://raw.githubusercontent.com/farzaa/clicky/main/README.md
- HeyClicky is the commercial successor, a YC company described as "an ai buddy that lives next to your computer cursor". It adds background "agents". [secondary] — https://www.ycombinator.com/launches/QNN-this-is-heyclicky-an-ai-buddy-that-lives-next-to-your-computer-cursor

#### Accessibility tree: locating elements
- `AXUIElementCopyElementAtPosition` "Returns the accessibility object at the specified position in top-left relative screen coordinates" and hit-tests by window z-order. Passing the system-wide element means "the position test is not restricted to a particular application." [verified, local SDK: AXUIElement.h] — https://developer.apple.com/documentation/applicationservices/axuielement_h
- `AXUIElementCopyMultipleAttributeValues` "Returns the values of multiple attributes in the accessibility object". Any unsupported attribute comes back as an error or CFNull in its slot. [verified, local SDK] — https://developer.apple.com/documentation/applicationservices/axuielement_h
- Timeouts: calling `AXUIElementSetMessagingTimeout` on the system-wide element sets the global timeout for the process. On any other element it sets the timeout for that element only. A value of 0 resets to the default (system-wide element) or to the current global value (other elements). Timeout values must be positive. [verified, local SDK] — https://developer.apple.com/documentation/applicationservices/axuielement_h
- `kAXErrorCannotComplete` means "messaging has failed in some way or the application has not yet responded". Apps doing "modal processing inside their action callbacks ... may not return within the timeout," which "does not necessarily mean that the function has failed". [verified, local SDK] — https://developer.apple.com/documentation/applicationservices/axuielement_h
- `AXObserverCreate` and `AXObserverAddNotification` provide change notifications. [verified, local SDK] Using them to invalidate a cached tree instead of re-walking it is my suggestion. [inferred: standard observer pattern] — https://developer.apple.com/documentation/applicationservices/axuielement_h
- `AXEnhancedUserInterface` and `AXManualAccessibility` are not in the public HIServices headers. They are conventions that Chromium and Electron read. [verified, local SDK: grep of the macOS 27.2 HIServices headers found neither]
- Chromium documentation: "Chromium turns on or off accessibility support based on whether it sees a client, such as VoiceOver, has set the AXEnhancedUserInterface attribute on the main application window". It waits for assistive technology for performance reasons. [verified\*] — https://chromium.googlesource.com/chromium/src/+/51a55cfe125608eca01032aa22b5594de9bc9ea4/docs/accessibility/overview.md
- Chromium commit (January 2024, "Refine a11y detection and enablement on macOS Sonoma"): "The behavior of signals we rely on for enabling accessibility has changed in macOS Sonoma". The change:
  - Chrome now watches VoiceOver state through KVO.
  - It wraps AXEnhancedUserInterface updates in a timer to filter spurious updates.
  - When an `accessibilityRole` request arrives and VoiceOver is not running, it enables `kAXModeBasic` (kNativeAPIs + kWebContents).

  [verified] — https://chromium.googlesource.com/chromium/src/+/34d5b59a67da7b0ea1a3eb90835467eb63e7262e
- Chrome's engineering blog says accessibility code can slow page loading and drain battery, so it stays off unless needed. About 5–10% of users have it on, often because of password managers or antivirus software. [verified\*] — https://developer.chrome.com/blog/chromium-accessibility-performance
- An older version of Chromium's accessibility-state code auto-disabled accessibility after about 30 s of user input with no accessibility API use. Newer code uses different heuristics, so current behavior varies by version. [secondary: search extract of Chromium source] — https://chromium.googlesource.com/chromium/src/+/lkgr/content/browser/accessibility/browser_accessibility_state_impl.cc
- Electron docs: "third-party assistive technology can toggle accessibility features inside Electron applications by setting the AXManualAccessibility attribute programmatically". Apps can also call `app.setAccessibilitySupportEnabled(true)`. [verified\*] — https://www.electronjs.org/docs/latest/tutorial/accessibility
- An Electron PR fixed a case where setting AXManualAccessibility returned a failure even though it took effect. [secondary] — https://github.com/electron/electron/pull/38102
- Setting AXEnhancedUserInterface is reported to break window managers such as Magnet. An Apple forum post adds that Electron listens for AXManualAccessibility while Chromium apps still use AXEnhancedUserInterface. [secondary] — https://lists.apple.com/archives/accessibility-dev/2020/Sep/msg00007.html ; https://developer.apple.com/forums/thread/659755
- A 2026 developer report: "The Accessibility API cannot see inside web content rendered in Chrome". The whole page appeared as one "web area" element, and the author called AX "a dead end" for browser UIs. [secondary] — https://dev.to/nivdvir/building-a-real-time-screen-reader-on-macos-that-actually-works-471. This conflicts with the Chromium sources above. [inferred: the author probably never sent an AT signal, so Chrome never built its web tree]
- Peekaboo (MIT, macOS 15+), an open-source macOS CLI and MCP server: `peekaboo see --app Finder --json` returns "a structured UI map with opaque element IDs" through accessibility. Targeted input "uses background delivery when Peekaboo can resolve the process, so the app does not have to become frontmost." [verified] — https://raw.githubusercontent.com/openclaw/Peekaboo/main/README.md

#### Apple Vision OCR on a ScreenCaptureKit capture
- Available text APIs:
  - Swift `RecognizeTextRequest` (macOS 15+)
  - `DetectTextRectanglesRequest` (macOS 15+)
  - `RecognizeDocumentsRequest` (macOS 26+)
  - Objective-C `VNRecognizeTextRequest`, with `.fast` and `.accurate` levels

  [verified, local SDK: Vision swiftinterface] — https://developer.apple.com/documentation/vision/recognizetextrequest ; https://developer.apple.com/documentation/vision/vnrecognizetextrequest ; https://developer.apple.com/documentation/vision/recognizedocumentsrequest
- `VNRecognizedText -boundingBoxForRange:` (Swift `boundingBox(for:)`) gives a box for any substring. The header warns the boxes "are not guaranteed to be an exact fit around the characters and are purely meant for UI purposes". [verified, local SDK: VNObservation.h] — https://developer.apple.com/documentation/vision/vnrecognizedtext
- Local probe on a synthetic 2880×1800 image of 320 short labels in 22-pt system font, run with CLT `swift`:

  | Level | Cold first call | Warm calls | Observations returned |
  |---|---|---|---|
  | `.fast` | 222 ms | 56–67 ms | 320 of 320, one per label |
  | `.accurate` | 34,020 ms (one-time load) | 102–111 ms | 77: labels on the same row merged into lines, so `boundingBox(for:)` is needed to split them |

  Boxes come back normalized with a bottom-left origin: a label drawn near the top had y ≈ 0.97. [verified, local probe] — https://developer.apple.com/documentation/vision/vnrecognizetextrequest
- The same 2026 developer report adds three things [secondary] — https://dev.to/nivdvir/building-a-real-time-screen-reader-on-macos-that-actually-works-471
  - OCR took about 300 ms per frame on unstated hardware.
  - The enum raw values are a trap: "Level 0 is accurate ... Level 1 is fast".
  - `RecognizeDocumentsRequest` "silently drops lines that look like code" (15 of 20 lines in one editor panel), while `VNRecognizeTextRequest` captured every line.
- The same author excludes their own overlay window from captures so the OCR does not read its annotations. [secondary] The supporting API is `SCContentFilter -initWithDisplay:excludingWindows:` (macOS 12.3+). [verified, local SDK: SCStream.h] — https://developer.apple.com/documentation/screencapturekit/sccontentfilter
- `SCScreenshotManager` options [verified, local SDK: SCScreenshotManager.h] — https://developer.apple.com/documentation/screencapturekit/scscreenshotmanager
  - `captureImageWithFilter:configuration:` (macOS 14)
  - `captureImageInRect:` (macOS 15.2)
  - `captureScreenshotWithFilter:configuration:` and `captureScreenshotWithRect:configuration:` (macOS 26), which use the new `SCScreenshotConfiguration` and `SCScreenshotOutput`

#### Apple Foundation Models (on-device): image input on macOS 26 vs 27
- macOS 26 has no image API. In the macOS 27.2 SDK [verified, local SDK: FoundationModels.swiftinterface] — https://developer.apple.com/documentation/foundationmodels
  - `Transcript.ImageAttachment`, `ImageAttachmentContent`, and the image initializers on `Attachment` (from `CGImage`, `CIImage`, `CVPixelBuffer`, or `imageURL`) are all marked `@available(macOS 27.0)`.
  - `SystemLanguageModel` gains `capabilities` in macOS 27.0, through a `LanguageModelCapabilities.Capability` set containing `.vision`, `.guidedGeneration`, `.reasoning`, and `.toolCalling`.
  - macOS 27.2 adds `Transcript.Attachment.data(DataAttachment)`.
- Local probe on macOS 27.2.1 / M6: `SystemLanguageModel.default.isAvailable == true`. `capabilities.contains(.vision)`, `.toolCalling`, and `.guidedGeneration` are all true. `.reasoning` is false. The probe compiled and ran with Command Line Tools only. [verified, local probe] — https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel
- WWDC26 session 241, "What's new in the Foundation Models framework" [verified] — https://developer.apple.com/videos/play/wwdc2026/241/
  - "the on-device model is also gaining Vision capabilities".
  - "Simply insert an image attachment into your prompt, together with text", as in `session.respond { "What animal is this?"; Attachment(...) }`.
  - "The model supports images in any size and aspect ratio", but "larger images will consume more tokens and incur more latency".
  - The sample shows `model.contextSize` with the comment `// 8192`.
  - The framework adds two Vision-backed tools, `OCRTool` and `BarcodeReaderTool`.
  - The session never mentions bounding-box or coordinate output.
- The Private Cloud Compute (PCC) model has "a 32,000 token context window" and is free to developers under 2 million first-time downloads. It is a cloud model and so outside FlowShip's constraints. [verified] — https://developer.apple.com/videos/play/wwdc2026/241/
- The `fm` command-line tool "comes pre-installed with macOS 27". All of its image examples (`--image Screenshot.png`) use `--model pcc`. The Python SDK requires full Xcode. [verified] — https://developer.apple.com/videos/play/wwdc2026/334/
- One write-up reports that captioning a single photo used about 323 input tokens. [secondary] — https://ivanmagda.dev/posts/wwdc26-foundation-models-year-two/

#### Small local VLM and UI-grounding models
Parameter counts and licenses are from the Hugging Face API (`https://huggingface.co/api/models/<id>`, queried 2026-12-02) [verified]. Grounding scores carry their own tags in the right-hand column.

| Model | Params | License (upstream) | Local packaging | Grounding evidence |
|---|---|---|---|---|
| Qwen/Qwen3-VL-2B-Instruct | 2.13B | Apache-2.0 [verified] | Official GGUF: Q4_K_M 1,107 MB + mmproj Q8_0 445 MB (F16 mmproj 819 MB) [verified] — https://huggingface.co/Qwen/Qwen3-VL-2B-Instruct-GGUF | Outputs normalized 0–1000 coordinates [verified] — https://arxiv.org/html/2511.21631v2. Base model 43.26 on ScreenSpot-Pro in a fine-tuner's own harness [secondary] — https://huggingface.co/Datawall/brend-2b-260602 |
| Qwen/Qwen3-VL-4B-Instruct | 4.44B | Apache-2.0 [verified] | Q4_K_M 2,497 MB + mmproj Q8_0 454 MB [verified] — https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct-GGUF | Official per-size ScreenSpot numbers not found (see Gaps) |
| Qwen/Qwen2.5-VL-3B-Instruct | 3.75B | **Qwen RESEARCH LICENSE AGREEMENT** (non-commercial) [verified] — https://huggingface.co/Qwen/Qwen2.5-VL-3B-Instruct/blob/main/LICENSE. The ggml-org GGUF repo metadata says apache-2.0, which conflicts | Q4_K_M 1,930 MB + mmproj Q8_0 845 MB [verified] — https://huggingface.co/ggml-org/Qwen2.5-VL-3B-Instruct-GGUF | ScreenSpot-v2 80.0, ScreenSpot-Pro 29.3, OSWorld-G 34.31 [verified] — https://huggingface.co/Hcompany/Holo1.5-3B |
| Hcompany/Holo1.5-3B | 3.75B | "3B: inherits its license from Qwen" (Qwen Research License) [verified] | Qwen2.5-VL architecture | ScreenSpot-v2 91.66, ScreenSpot-Pro 51.49, OSWorld-G 61.57 [verified] — https://huggingface.co/Hcompany/Holo1.5-3B |
| microsoft/GUI-Actor-3B-Qwen2.5-VL | 3.79B | Metadata says MIT; base is Qwen2.5-VL-3B-Instruct [verified] | Described as "coordinate-free visual grounding" — https://www.microsoft.com/en-us/research/project/gui-actor-coordinate-free-visual-grounding-for-gui-agents/ | ScreenSpot-Pro 42.2 [verified\*] — https://export.arxiv.org/pdf/2506.03143 |
| microsoft/GUI-Actor-2B-Qwen2-VL | 2.23B | MIT; base Qwen2-VL-2B-Instruct [verified] | Same action-head design | ScreenSpot-Pro 36.7 [verified\*] — same paper |
| xlangai/Jedi-3B-1080p | 3.75B | Metadata says apache-2.0; base Qwen2.5-VL-3B-Instruct [verified] | — | ScreenSpot-Pro 36.1 [verified\*] — https://export.arxiv.org/pdf/2506.03143 |
| ByteDance-Seed/UI-TARS-2B-SFT | 2.44B | Apache-2.0 [verified] | — | ScreenSpot-Pro 27.7 [verified\*] — https://export.arxiv.org/pdf/2506.03143 |
| ByteDance-Seed/UI-TARS-1.5-7B | 8.29B | Apache-2.0 [verified] | Too large for the disk budget | ScreenSpot-v2 94.0, ScreenSpot-Pro 39.0, OSWorld-G 61.4 [verified] — https://huggingface.co/Hcompany/Holo1.5-3B |
| showlab/ShowUI-2B | n/a (base Qwen2-VL-2B-Instruct) | MIT [verified] | — | Not in the ScreenSpot-Pro tables found |
| osunlp/UGround-V1-2B | 2.21B | Apache-2.0; base Qwen2-VL-2B [verified] | — | Not collected |
| microsoft/Florence-2-base / -large | 0.23B / 0.78B | MIT [verified] | Used as OmniParser's captioner | Not collected |
| vikhyatk/moondream2 | 1.93B | Apache-2.0 [verified] | ggml-org GGUF: text f16 2,840 MB + mmproj f16 910 MB [verified] — https://huggingface.co/ggml-org/moondream2-20250414-GGUF | `point` skill returns normalized (x, y) and is documented for UI automation [verified\*] — https://docs.moondream.ai/skills/point |
| moondream/moondream3-preview | 9.27B | Business Source License 1.1 with an Additional Use Grant (No Third-Party Service) [verified] — https://huggingface.co/moondream/moondream3-preview | Too large | — |
| HuggingFaceTB/SmolVLM2-2.2B-Instruct | 2.25B | Apache-2.0 [verified] | Q4_K_M 1,113 MB + mmproj Q8_0 593 MB [verified] | No grounding claims collected |
| OpenGVLab/InternVL3_5-2B | 2.35B | Apache-2.0 [verified] | — | Not collected |
| microsoft/Fara-7B | 8.29B | MIT [verified] | Computer-use agent model; too large | — |
| microsoft/OmniParser-v2.0 | YOLO detector + Florence-2 captioner | `icon_detect` (YOLOv8-based) AGPL-3.0; `icon_detect_v3` MIT but fetched from a PR revision; captioner MIT; Hugging Face metadata inconsistent [verified\*] — https://huggingface.co/microsoft/OmniParser-v2.0 ; https://github.com/microsoft/OmniParser | 0.6 s/frame on A100, 0.8 s on RTX 4090 [verified\*] — https://www.microsoft.com/en-us/research/articles/omniparser-v2-turning-any-llm-into-a-computer-use-agent. Apple-silicon (MPS) PRs still open [secondary] | — |

For scale on the hardest benchmark (ScreenSpot-Pro): the Holo1.5 card lists Claude Sonnet 4 at 19.10 and UI-Venus-7B at 50.80. [verified] — https://huggingface.co/Hcompany/Holo1.5-3B. A third-party paper lists Qwen3-VL-8B-Instruct at 49.7. [secondary] — https://arxiv.org/pdf/2602.16855

#### Running a VLM without MLX or full Xcode
- llama.cpp's Metal backend, embedded path (`#if GGML_METAL_EMBED_LIBRARY`): it turns the embedded bytes into an `NSString` and calls `[device newLibraryWithSource:src options:options error:&error]`, so Metal.framework compiles the shaders at runtime. Only the `default.metallib` path loads a precompiled library. [verified] — https://raw.githubusercontent.com/ggml-org/llama.cpp/master/ggml/src/ggml-metal/ggml-metal-device.m
- This Command-Line-Tools-only Mac has no offline Metal compiler: `xcrun --find metal` returns "unable to find utility". [verified, local probe] Nixpkgs embeds llama.cpp's Metal shaders instead of precompiling them, because compiling through Xcode needs the sandbox disabled. [secondary] — https://git.uninsane.org/colin/nixpkgs/commit/e1ef3aaaccb554da9c581d684e96071b2f8cea95
- llama.cpp's multimodal (mtmd) docs list `ggml-org/Qwen2.5-VL-3B-Instruct-GGUF` as supported. [verified\*] — https://sources.debian.org/src/llama.cpp/7593%2Bdfsg-3/docs/multimodal.md. Qwen publishes official Qwen3-VL GGUFs, split into the language model and the mmproj vision encoder. [verified] — https://huggingface.co/Qwen/Qwen3-VL-2B-Instruct-GGUF
- Moondream Station is deprecated in favor of Photon, and Station's Mac inference was "fully MLX native". [verified\*] — https://moondream.ai/station ; https://moondream.ai/blog/moondream-station-m3-preview
- I found no published M1 latency for screenshot grounding with any 2–4B VLM through llama.cpp. Two loose data points:
  - One developer measured about 18 s per inference for Qwen2.5-VL-7B panel detection on unstated hardware. [secondary] — https://dev.to/nivdvir/building-a-real-time-screen-reader-on-macos-that-actually-works-471
  - A llama.cpp issue reportedly says Qwen2.5-VL-3B OCR is worse under llama.cpp than under Transformers. [secondary: search snippet only, issue not opened] — https://github.com/ggml-org/llama.cpp/issues/16334

### Inferences
- **Recommended locator ladder.** [inferred: ordered by cost, permissions, and reliability from the findings above]
  1. **AX.** Find candidates by role plus title, description, value, or identifier. Read position and size, either with `AXUIElementCopyMultipleAttributeValues` or by hit-testing with `AXUIElementCopyElementAtPosition`. Set a short per-app messaging timeout (on the order of 0.25–1 s) so a hung app cannot freeze Flow. Cache the tree and invalidate it through AXObserver.
  2. **Vision OCR.** Capture only the target window with `SCScreenshotManager`, using a filter that excludes Flow's own overlay. Run `.fast` first and `.accurate` only when `.fast` finds no match. Use `boundingBox(for:)` to get substring boxes.
  3. **On-device Foundation Model as a re-ranker (macOS 27 with `.vision`).** Send a crop and a numbered list of AX/OCR candidates, and use guided generation to return a candidate ID. Do not ask it for raw coordinates, since no source documents grounding output.
  4. **Optional downloaded VLM.** Only for icon-only or canvas UIs.
- **Coordinate conversion.** AX gives top-left global points. Vision gives normalized boxes with a bottom-left origin, relative to the captured image. Qwen3-VL gives normalized 0–1000 values. So convert Vision boxes as screenY = windowY + (1 − y − h) × windowHeight, and Qwen3-VL output as screenX = windowX + (qx/1000) × windowWidth. Keep pixel and point sizes separate by dividing by the display backing scale. [inferred: from the coordinate conventions verified above]
- **Chrome and Electron enablement.**
  - Detect Electron (bundle contains `Electron Framework.framework`) and set `AXManualAccessibility = true` on the app element. Ignore the returned error code and confirm it worked by re-reading the children.
  - For Chrome and other Chromium apps, first just query `AXRole`, which per the 2024 commit enables basic mode. Wait for the web area to fill in. Only if it stays empty, set `AXEnhancedUserInterface` on the app element briefly and clear it afterwards. That flag has side effects on window managers.

  [inferred: from the Electron docs, the Chromium commit, and the Magnet report]
- **Default model if one is shipped.** Qwen3-VL-2B-Instruct Q4_K_M plus mmproj Q8_0 is 1,107 + 445 ≈ 1.55 GB, which fits the ~4 GB budget, and it is Apache-2.0. The 4B version (≈ 2.95 GB) leaves too little room for wake-word, VAD, and TTS assets. [inferred: arithmetic from the verified file sizes]
- **Licenses to avoid for a distributable product.**
  - Avoid Qwen2.5-VL-3B and its derivatives: Holo1.5-3B, GUI-Actor-3B, and Jedi-3B. Their upstream Qwen Research License is non-commercial even where the Hugging Face metadata says MIT or Apache. [inferred: derivative weights inherit the base license, which Holo states explicitly]
  - Avoid moondream3-preview (BUSL-1.1) and OmniParser's v2 detector (AGPL-3.0).
- **Runtime fit.** GUI-Actor predicts through an attention "action head" rather than coordinate text, so stock llama.cpp is unlikely to run it. Prefer models that emit coordinates as text (the Qwen3-VL family). [inferred: from the "coordinate-free" project title]

### Gaps
- No M1 measurements were found or made for AX tree walks in large apps, Vision OCR at screen size, or VLM image-encode and decode time in llama.cpp. All local timings above come from an M6. This needs a benchmark on an M1 or M2 base model.
- No source says whether the macOS 27 on-device model can output reliable coordinates or bounding boxes, and the local probe only checked the capability flag. How many tokens an image costs on-device is known only from a secondary write-up. Whether image input works on every Apple Intelligence-eligible Mac, including M1, was not verified.
- Official ScreenSpot and ScreenSpot-Pro scores for Qwen3-VL-2B and 4B were not found. The technical report's per-size grounding table was not reached in the extract.
- Chromium's current auto-disable behavior is unclear, and so is whether Chrome itself honors `AXManualAccessibility`. Whether Florence-2 runs in llama.cpp or converts cleanly to Core ML was not verified.

## 2. Which permissions does each approach need, and what prompts does the user see on macOS 26 and 27?

### Takeaway
AX reading and AX actions need only the Accessibility permission. Anything that reads pixels (OCR, a VLM, or the Foundation Model given a screenshot) also needs Screen Recording, now in the "Screen & System Audio Recording" pane. Since macOS 15, capture that does not go through the system picker can also trigger a recurring "requesting to bypass the system private window picker" alert. That alert became monthly in 15.1; its cadence on 26 and 27 is not documented by Apple. Synthetic events need "event synthesizing" access, a global key monitor needs "event listening" access, and voice needs Microphone. The on-device Foundation Model has no TCC permission of its own; it only reports availability.

### Cited Findings
- `AXIsProcessTrustedWithOptions` with `kAXTrustedCheckOptionPrompt` informs the user when the process is untrusted. "Prompting occurs asynchronously and does not affect the return value." [verified, local SDK: AXUIElement.h] — https://developer.apple.com/documentation/applicationservices/axuielement_h
- `CGPreflightScreenCaptureAccess` checks screen capture access without prompting, and `CGRequestScreenCaptureAccess` prompts. "A previously denied process is not re-prompted; the user must enable access in System Settings > Privacy & Security > Screen Recording." [verified, local SDK: CGWindow.h] — https://developer.apple.com/documentation/coregraphics/cgrequestscreencaptureaccess()
- `CGPreflightPostEventAccess` and `CGRequestPostEventAccess` cover "event synthesizing access". `CGPreflightListenEventAccess` and `CGRequestListenEventAccess` cover "event listening access". All are macOS 10.15+. [verified, local SDK: CGEvent.h] — https://developer.apple.com/documentation/coregraphics/cgevent
- Apple's current Mac User Guide (its version selector lists macOS 27) puts the setting at Privacy & Security > "Screen & System Audio Recording". Apps are added with the Add button and can be allowed screen and audio, or audio only. The page does not mention any periodic reminder. [verified] — https://support.apple.com/guide/mac-help/mchld6aa7d23/mac
- macOS 15 alert text, as quoted by a developer on Apple's forums: "'SomeApp' is requesting to bypass the system private window picker and directly access your screen and audio. This will allow SomeApp to record your screen and system audio, including personal or sensitive information that may be visible or audible." The buttons are **Allow for one month** and **Open System Settings**. [secondary: developer quote] — https://developer.apple.com/forums/thread/765103
- The standard first prompt, as quoted by Apple DTS: "'Test765103' would like to record this computer's screen and audio. Grant access to this application in Privacy & Security settings, located in System Settings." with **Open System Settings** and **Deny**. [verified: Apple DTS reply] — https://developer.apple.com/forums/thread/765103
- In the same thread, Apple DTS reproduced the bypass alert on macOS 15.0 with test code. The developer's own repro used `SCShareableContent` plus `SCScreenshotManager.captureImage`. DTS named two ways to avoid the alert [verified: Apple DTS reply] — https://developer.apple.com/forums/thread/765103 ; entitlement: https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.persistent-content-capture
  - The Persistent Content Capture entitlement (`com.apple.developer.persistent-content-capture`), meant for screen-sharing products.
  - `SCContentSharingPicker`, where the user chooses the content case by case.
- The picker's `active` property must be set for the system picker UI to appear. `maximumStreamCount` limits when Control Center offers the picker. [verified, local SDK: SCContentSharingPicker.h] — https://developer.apple.com/documentation/screencapturekit/sccontentsharingpicker
- The alert was weekly in early Sequoia betas and became monthly in macOS 15.1. [secondary] — https://talk.tidbits.com/t/apple-reduces-excessive-sequoia-permission-requests-shifts-to-monthly/28621 ; https://forums.macrumors.com/threads/apple-tweaks-screen-recording-app-permissions-to-decrease-popup-frequency-in-macos-sequoia-15-1.2439469/page-2
- An MDM-only key, `forceBypassScreenCaptureAlert` (com.apple.applicationaccess restrictions, macOS 15.1+), suppresses the alert on managed Macs. It does not grant the permission. [secondary] — https://community.jamf.com/t5/jamf-pro/monthly-tccc-prompts-macos-v15/m-p/326764
- On macOS 26 and 27, third-party reports conflict: some say the monthly cadence continues, one says weekly, and one says the "allow for one month" button is gone. One of them notes there is no 2026 Apple statement. [secondary] — https://www.lazur.app/blog/screen-recording-permission-mac-ai ; https://www.lazur.app/blog/screen-recording-keeps-resetting-mac ; https://tryskilly.app/learn/enable-screen-recording-permission-macos/
- On macOS 26.1, plain executables may not appear under Screen & System Audio Recording; an app bundle is needed. [secondary: Apple forum] — https://developer.apple.com/forums/thread/807898
- The macOS Tahoe 26.3 enterprise notes say "Screen Recording permissions for apps are shown correctly in System Settings", which applies when device management lets standard users enable them. [verified] — https://support.apple.com/en-us/124963
- Claude Code computer use needs Accessibility, which "lets Claude click, type, and scroll", and Screen Recording, which "lets Claude see what's on your screen". The docs warn "macOS may require you to restart Claude Code after granting Screen Recording." [verified] — https://code.claude.com/docs/en/computer-use
- OpenAI's computer use needs Screen Recording and Accessibility, granted to an entry named "Codex Computer Use" in Privacy & Security. It cannot approve security or privacy prompts or authenticate as an administrator. [verified] — https://learn.chatgpt.com/docs/computer-use
- Cursor grants both permissions to a separate "Cursor Computer Use" helper app, not to the user's terminal. [secondary] — https://enjoy.dev/blog/cursor-computer-use/
- Clicky needs Microphone (push-to-talk), Accessibility (its global Control+Option shortcut), Screen Recording, and "Screen Content" (ScreenCaptureKit). [verified] — https://raw.githubusercontent.com/farzaa/clicky/main/README.md
- The Foundation Models framework exposes `availability` and `isAvailable` on `SystemLanguageModel`, and the macOS 27.2 interface contains no permission-request API. [verified, local SDK] — https://developer.apple.com/documentation/foundationmodels/systemlanguagemodel

### Inferences
- **Permission map for FlowShip.** [inferred: compiled from the API facts above]

  | Capability | Permission needed |
  |---|---|
  | Point via AX | Accessibility |
  | Act via AX | Accessibility |
  | Act via `CGEventPostToPid` | Accessibility (event synthesizing) |
  | Global Esc or hotkey via a listen-only event tap | Input Monitoring (event listening) |
  | OCR or VLM on pixels | Screen Recording, plus exposure to the recurring bypass alert |
  | Voice | Microphone |
  | On-device Foundation Model | None; Apple Intelligence must be on |

  The mapping of the CoreGraphics "post" and "listen" access functions to the Accessibility and Input Monitoring panes is my reading; the header comments do not name the panes.
- **Make Screen Recording an upgrade, not a prerequisite.** An AX-only mode can point at and press most native and enabled-Chromium/Electron controls with no screen capture at all. Request Screen Recording only when the user first needs "look at my screen". Capture only while push-to-talk is held, as Clicky does, which keeps capture visible and bounded. [inferred: lowers permission friction and how often the recurring alert appears]
- **Own the grants in a dedicated helper.** Put the TCC grants in a dedicated, stably signed helper `.app` bundle, as Codex and Cursor do, rather than a bare executable or the main app process. Relaunch it after Screen Recording is granted. [inferred: from the macOS 26.1 bare-executable report, the Claude restart note, and vendor practice]
- **Offer the picker path where it fits.** For a "help me with this window" flow, `SCContentSharingPicker` could avoid the bypass alert at the cost of one pick per session. [inferred: from Apple DTS's suggestion; not tested on 26 or 27]

### Gaps
- Apple has published nothing on the exact wording or cadence of the recurring capture alert on macOS 26 and 27. This must be tested on a clean 26.x and 27.x machine.
- The exact wording of the Accessibility prompt on 26 and 27 was not verified.
- Whether capture through `SCContentSharingPicker` avoids the recurring alert on 26 and 27 is implied by DTS but not stated.
- Whether `SpeechAnalyzer` or `SpeechDetector` require the Speech Recognition permission was not checked.

## 3. Can FlowShip click or select through accessibility actions without touching the user's own cursor, and where does that fail?

### Takeaway
Yes, for most standard controls. AXPress, AXShowMenu, AXPick, and AXRaise, together with setting AXValue, AXFocused, or AXSelected, go to the target app as accessibility messages. The user's pointer never moves, and the app usually does not need to come to the front. This fails for elements with no AX action (canvas and custom-drawn UIs, many web `div`s), when a Chromium or Electron tree is off, for hover-, drag-, and gesture-only UI, for secure system prompts, and when the target app blocks (`kAXErrorCannotComplete`). `CGEventPostToPid` is a fallback that also leaves the cursor alone, with patchier app support. Shipping computer-use products pair this with a clear "agent in control" state and a global Esc stop.

### Cited Findings
- Action constants in AXActionConstants.h [verified, local SDK] — https://developer.apple.com/documentation/applicationservices/axuielement_h
  - `kAXPressAction` ("AXPress"): "Simulate clicking the UIElement, such as a button."
  - `kAXPickAction` ("AXPick"): "Select the UIElement, such as a menu item", listed under obsolete actions.
  - `kAXShowMenuAction` ("AXShowMenu") and `kAXRaiseAction` ("AXRaise"): no discussion text.
  - `kAXShowDefaultUIAction`: "often used to trigger the same change that would occur when a mouse hover ends."
  - There is no `AXScrollToVisible` constant in the public header.
- `AXUIElementPerformAction` can fail with [verified, local SDK: AXUIElement.h] — https://developer.apple.com/documentation/applicationservices/axuielement_h
  - `kAXErrorActionUnsupported`
  - `kAXErrorCannotComplete`, which may be a timeout during the app's own modal processing rather than a real failure
  - `kAXErrorNotImplemented`: "The process does not fully support the accessibility API."
- `AXUIElementPostKeyboardEvent` sends keys to a specified application "as opposed to always sending the events to the active application". [verified, local SDK] — https://developer.apple.com/documentation/applicationservices/axuielement_h
- `CGEventPostToPid` (macOS 10.11+) posts an event to one process "immediately before any event taps instantiated for the specified process". [verified, local SDK: CGEvent.h] — https://developer.apple.com/documentation/coregraphics/cgevent
- The open-source mac-cua (Apache-2.0) uses `CGEventPostToPid`; its README says the cursor does not move and focus is not stolen. [secondary: search extract] — https://github.com/hyprcat/mac-cua
- axterminator's docs make background clicks the default and note that some apps need a focused text field before typing works. [secondary] — https://docs.rs/crate/axterminator/latest/source/docs/guide/actions.md
- Peekaboo uses background delivery when it can resolve the process. App- or PID-only and targetless key chords need "explicit foreground consent". It recommends semantic actions such as `menu click` when they exist. [verified] — https://raw.githubusercontent.com/openclaw/Peekaboo/main/README.md
- Claude computer use (CLI) [verified] — https://code.claude.com/docs/en/computer-use
  - It hides other apps while it works and restores them afterwards. The user's terminal stays visible and is excluded from screenshots.
  - On first use each turn, a macOS notification reads "Claude is using your computer · press Esc to stop".
  - "Press `Esc` anywhere to abort." The key press "is consumed so prompt injection can't use it to dismiss dialogs." A second notification appears when Claude is done.
  - Only one session holds the screen lock at a time.
  - Apps are approved per session, at three tiers: view-only for browsers and trading platforms, click-only for terminals and IDEs, full control for others.
- Codex on Mac can run "a scoped task in the background while you keep working elsewhere". The user can "stop the task or take over your computer at any time". In locked use it "covers every display while the desktop is temporarily unlocked", and any local input relocks the Mac. [verified] — https://learn.chatgpt.com/docs/computer-use
- Cursor stops a whole-screen takeover with Esc and has a Stop button on its indicator. Since version 3.31 it shows "a live preview of the app windows it is controlling". [secondary] — https://enjoy.dev/blog/cursor-computer-use/
- Community indicator designs [secondary]:
  - A glowing blue border on every screen with a "Claude using Mac" label and a stop button. The border hides while the user types. — https://github.com/ryota-murakami/dotfiles/pull/57
  - A click-through glow around the target window and an agent cursor at the action point, both hidden whenever a capture runs. — https://github.com/goat-si/goat/pull/1373
  - A pulsing border that ignores input and "fail[s] open" if the indicator cannot be shown. — https://github.com/injaneity/pi-computer-use/issues/72
  - An agent cursor, edge glow, and a pill reading "停止 esc", with overlays excluded from screenshots. Its Esc handler ignores events the agent itself synthesized, which it tags through event user data. — https://github.com/buddypia/my-computer-agent/pull/82
  - Stop accepted only from the user, never the agent. — https://github.com/mims1234/QuorX/pull/168
- W3C's natural-language interface accessibility draft asks interfaces to summarize and confirm before irreversible actions (REQ 19b) and to provide ways to reverse reversible actions (REQ 25). [verified] — https://www.w3.org/TR/naur/

### Inferences
- **No real-cursor movement.** AX actions are IPC messages that the target app handles as if a control were activated. No HID event is generated, so the real pointer does not move. [inferred: from the AX API design; consistent with Peekaboo's and Codex's background-operation claims]
- **Action ladder for FlowShip.** [inferred]
  1. Try in this order:
     - `AXPress`
     - `AXShowMenu`, then `AXPick` or `AXPress` on the menu item
     - Set `AXValue` (text) or `AXSelected` / `AXSelectedRows` (lists and tabs)
     - Set `AXFocused`, then `AXUIElementPostKeyboardEvent`
     - `CGEventPostToPid`
  2. Only with explicit per-action consent: a real foreground click. Show the takeover state, then restore the cursor position.
  3. Treat `kAXErrorCannotComplete` as "unknown" and re-read the element's state before retrying, so an action is never fired twice.
- **Where AXPress is expected to fail.** [inferred: elements without semantic actions or trees cannot be driven by AX]
  - Canvas or GPU-drawn apps and games: Figma-style canvases, games, some Qt or Java UIs.
  - Web elements that are clickable `div`s with no ARIA role.
  - Chromium or Electron before the tree is enabled.
  - Hover-revealed toolbars (try `AXShowDefaultUI` or a real hover).
  - Drag-and-drop, sliders that need a gesture, and multi-touch.
  - Password fields under Secure Event Input.
  - Security and privacy prompts, which Codex also refuses to approve.
- **Two modes.** Keep pointing ("teach") separate from acting ("do"). Pointing only moves Flow's own overlay cursor and needs no extra permission beyond what was used to find the element. Acting should switch on an edge glow and an "Esc to stop" pill, and confirm before irreversible steps such as send, delete, or purchase, per NAUR REQ 19b. [inferred: from the product patterns above]
- **Overlay construction.** Build the overlay as a non-activating, click-through (`ignoresMouseEvents`), all-Spaces `NSPanel` above normal windows, excluded from Flow's own ScreenCaptureKit filters so the model never sees it. [inferred: from Clicky's NSPanel overlay and the community designs]
- **Esc ownership.**
  - An active event tap that swallows Esc needs event-synthesizing and listening access, as Claude's behavior implies. A hotkey registered only while an agent run is active is a lighter alternative.
  - Ignore Esc events that Flow itself generated by tagging them with a user-data field, as one community PR does.

  [inferred: mechanism not documented by Anthropic or OpenAI]

### Gaps
- No source measures AXPress success rates across popular apps.
- It is unverified how Chromium maps `AXPress` on web elements, for example whether it grants the user activation that browsers require for file pickers, clipboard access, or fullscreen.
- Whether `AXScrollToVisible` is honored by Chrome, Electron, or AppKit is unknown; it is not in the public header.
- The exact on-screen indicators that Codex and GitHub Copilot use on Mac are not documented in what I read.

## 4. What local wake word and VAD options exist, with licenses and resource use?

### Takeaway
Push-to-talk needs no wake word and should be the default. For hands-free use:

- **Apple Vocal Shortcuts** (on-device, user-defined phrase, Apple silicon) can trigger a FlowShip Shortcut or App Intent, so FlowShip ships no wake-word model at all.
- **LiveKit wakeword** (Apache-2.0, ~7 MB ONNX, Swift support, about 1 ms per 80 ms step) has the best published accuracy, but training uses LiveKit Cloud text-to-speech.
- **openWakeWord** has Apache-2.0 code but CC BY-NC-SA 4.0 pre-trained models. A custom "Hey Flow" can be trained from synthetic speech.
- **sherpa-onnx** offers open-vocabulary keyword spotting with no training.
- **Picovoice Porcupine** is effectively out: free-tier keys were disabled on June 30, 2026, and keys are validated online.

For voice activity detection, use Silero VAD (MIT, ~2 MB, under 1 ms per 30 ms chunk) or Apple's `SpeechDetector` (macOS 26+). For end of turn, add Smart Turn v3 (BSD-2, ~8 MB int8). For barge-in, turn on AVAudioEngine voice processing so the mic stream is echo-cancelled.

### Cited Findings
- **openWakeWord** [verified] — https://raw.githubusercontent.com/dscripka/openWakeWord/main/README.md
  - License: "All of the code in this repository is licensed under the Apache 2.0 license". The pre-trained models are "licensed under the Creative Commons Attribution-NonCommercial-ShareAlike 4.0 International" license because the training data includes "datasets with unknown or restrictive licensing". [model license also verified\*] — https://huggingface.co/davidscripka/openwakeword
  - Cost: "a single core of a Raspberry Pi 3 can run 15-20 openWakeWord models simultaneously in real-time". It processes "80 ms frames" of 16 kHz 16-bit audio.
  - Accuracy target: "<5% false-reject rates and <0.5/hour false-accept rates with appropriate threshold tuning". These are targets, not measurements.
  - Custom models: a Colab notebook trains "a basic wake word model in <1 hour" from 100% synthetic speech. The README recommends several thousand positive clips; the bundled models used about 30,000 hours of negative data.
  - Options: Silero VAD gating through `vad_threshold`; Speex noise suppression works only on x86 and Arm64 Linux.
- **LiveKit wakeword** [verified] — https://raw.githubusercontent.com/livekit/livekit-wakeword/main/README.md
  - License: Apache-2.0. Model weights are not addressed separately.
  - Runtime: standard models run on ONNX Runtime in Python, Swift (iOS and macOS), browser, and Node. Standard model is about 7 MB; the micro model (TFLite Micro) is 451 KB.
  - Cost: about 1 ms per 80 ms step on one CPU thread. Per second of audio, 16.5 ms of CPU versus 29.5 ms for openWakeWord 0.6.
  - Accuracy on LiveKit's own party-scene benchmark:

    | False alarms per hour | LiveKit detection | openWakeWord 0.6 detection |
    |---|---|---|
    | 0.1 | 87% | 32% |
    | 0.5 | 89% | 46% |
    | 1 | 90% | 52% |

    The README itself notes that the competing models were trained with Piper TTS, "which may favor our models".
  - Training: needs a CUDA GPU or an Apple-silicon Mac, `uv`, and a LiveKit Cloud project for text-to-speech. On an M4 Pro it took about 22 minutes for speech generation and 37 minutes for training.
- **Picovoice Porcupine**
  - Picovoice's pricing page says the AccessKey needs internet connectivity so the engine can check plan limits. [verified\*] — https://picovoice.ai/pricing
  - Picovoice's confirmation, as relayed on the Home Assistant forum (posted 2026-06-04) [secondary] — https://community.home-assistant.io/t/fyi-picovoice-confirmed-free-tier-accesskeys-will-stop-working-after-june-30-2026/1012744
    - The free tier was discontinued on June 30, 2026, and existing free-tier keys were disabled.
    - "The SDK does not run without a valid key".
    - "There is no non-commercial tier planned".
- **sherpa-onnx keyword spotting** lets you "specify any keywords without re-training the model". Keywords go in a text file with per-keyword boost and threshold, converted with `sherpa-onnx-cli text2token`. [verified\*] — https://k2-fsa.github.io/sherpa/onnx/kws/index.html
- **Apple Vocal Shortcuts** [verified\*] — https://support.apple.com/guide/mac-help/mchlf4548bb6
  - Available only on Apple-silicon Macs, and audio is processed on device.
  - Set up in System Settings > Accessibility > Speech > Vocal Shortcuts: pick an action, type a phrase, and say it aloud. It can run Shortcuts.
  - An orange dot appears near Control Center while it listens.
  - AbilityNet publishes a macOS 26 setup guide. [secondary] — https://mcmw.abilitynet.org.uk/how-to-perform-actions-on-your-computer-using-vocal-shortcuts-in-macos-26-tahoe
  - One reviewer found Siri-request triggers unreliable on Sequoia, while Shortcuts triggers worked. [secondary] — https://macmost.com/using-vocal-shortcuts-on-mac-and-iphone.html
- **Apple Speech framework.** The macOS 27.2 interface has `SpeechDetector` (available from OS 26), a `SpeechModule` with `DetectionOptions(sensitivityLevel:)` and an async `results` sequence, alongside `SpeechTranscriber` and `DictationTranscriber`. It has no keyword-spotting or wake-word API. [verified, local SDK: Speech swiftinterface] — https://developer.apple.com/documentation/speech/speechdetector
- **Silero VAD** [verified] — https://raw.githubusercontent.com/snakers4/silero-vad/master/README.md
  - License: "Published under permissive license (MIT)". The README's badge alt text says "CC BY-NC 4.0", which conflicts.
  - Size and speed: "JIT model is around two megabytes in size". "One audio chunk (30+ ms) takes less than 1ms to be processed on a single CPU thread".
  - Input: 8 kHz and 16 kHz audio. Trained on corpora covering over 6,000 languages.
  - Runtimes: ONNX "may even run up to 4-5x faster". C++ examples exist for ONNX Runtime and ExecuTorch.
- **Echo cancellation for barge-in** (AVAudioIONode.h) [verified, local SDK] — https://developer.apple.com/documentation/avfaudio/avaudioionode
  - `-setVoiceProcessingEnabled:error:` (macOS 10.15+) turns on voice processing.
  - `voiceProcessingInputMuted` (macOS 10.15+) mutes the processed input.
  - `-setMutedSpeechActivityEventListener:` (macOS 14+) notifies "when speech activity event occurs while the input is muted".
  - `voiceProcessingOtherAudioDuckingConfiguration` (macOS 14+) configures ducking of non-voice audio. The default disables advanced ducking.
- **Smart Turn v3 (end-of-turn detection)** [verified\*] — https://github.com/pipecat-ai/smart-turn ; https://huggingface.co/pipecat-ai/smart-turn-v3
  - License: BSD 2-clause.
  - Model: Whisper Tiny base plus a linear classifier, about 8M parameters. The int8 CPU build is about 8 MB.
  - Speed: "CPU inference in just 12ms", versus about 65 ms on a Pipecat Cloud 1x instance.
  - Input: 16 kHz mono, up to 8 s of audio. It is designed to run alongside Silero VAD and only during silences.

### Inferences
- **"Hey Flow" options, in order of fit.** [inferred: from the licensing and resource facts above]
  1. **Vocal Shortcuts calling a FlowShip App Intent "Talk to Flow".** No model to ship, fully on-device, and the user picks the phrase. The cost is a setup step and Apple-silicon only, which matches the M1+ target.
  2. **A custom "hey_flow" LiveKit model.** The FlowShip team trains it once (cloud TTS at development time only) and ships about 7 MB. Runtime is ONNX Runtime through Swift.
  3. **openWakeWord custom training with Piper TTS.** Fully offline training, but weaker accuracy on LiveKit's benchmark.
  4. **sherpa-onnx keyword spotting.** No training at all; model size and accuracy for this phrase were not checked.

  Avoid openWakeWord's pre-trained models (non-commercial) and Porcupine (online key, free tier ended).
- **Phrase length.** Two-syllable phrases like "Hey Flow" tend to false-trigger more than longer, phonetically distinct phrases such as "Hey FlowShip". Measure false accepts per hour on real desk audio (keyboard, calls, video) before shipping. [inferred: general keyword-spotting experience, not verified in this research]
- **Always-on cost.** Silero (under 1 ms per 30 ms, about 3% of one thread) plus LiveKit (16.5 ms per second, about 1.7%) keeps hands-free listening around or under 5% of one core. Run Smart Turn only on silences. [inferred: arithmetic from vendor figures]
- **Echo-cancelled mic stream.** Run Silero or `SpeechDetector` on the echo-cancelled stream so Flow's own text-to-speech does not trigger barge-in. Use the muted-speech-activity listener if the mic is muted while Flow speaks. [inferred: from the voice-processing APIs]

### Gaps
- sherpa-onnx's license, keyword-spotting model sizes, and macOS packaging were not verified in this research.
- The license of LiveKit's pre-trained model weights is not stated separately from the code license.
- For openWakeWord models a user trains, the licenses of the negative-feature datasets the training notebook uses were not checked.
- No measured false-accept rate exists for a "Hey Flow" phrase on any engine.
- Vocal Shortcuts' false-accept rate, and whether it can call a third-party App Intent directly on macOS 27, were not verified.
- The Porcupine shutdown is known only through a community relay of Picovoice's email.

## 5. What UX patterns make a spoken assistant comfortable rather than intrusive?

### Takeaway
- Default to push-to-talk, and capture the screen only while the key is held.
- Speak one-breath answers. Put the full answer, the steps, and a synchronized transcript on screen.
- Let the user barge in by talking or pressing Esc, using an echo-cancelled mic and VAD.
- Never put a time limit on the user's turn.
- Mirror every sound with a visible state for deaf and hard-of-hearing users, and treat typed input as an equal alternative to speech.

### Cited Findings
- Amazon's Alexa design guide: read a response aloud, and if it cannot be said at a conversational pace in one breath, trim it. Breaths are allowed between ideas, not within one. Storytelling is an exception. It also says "Don't prompt with a menu of options". [verified\*] — https://developer.amazon.com/en-US/alexa/alexa-haus/design-principles/be-brief ; https://developer.amazon.com/blogs/alexa/post/531ffdd7-acf3-43ca-9831-9c375b08afe0/things-every-alexa-skill-should-do-pass-the-one-breath-test
- W3C Natural Language Interface Accessibility User Requirements (Group Draft Note, 2022-09-03) [verified] — https://www.w3.org/TR/naur/

  | Requirement | What it asks for |
  |---|---|
  | REQ 3 | Multiple input methods, usable in combination |
  | REQ 6 | Speech in, with output shown visually or through assistive technology |
  | REQ 7 | "spoken output of the system is accompanied by a synchronized text transcript" |
  | REQ 8 | Keyboard or other text input alongside speech output |
  | REQ 13c | Switch input method at any time, even mid-dialogue |
  | REQ 14 | Configurable "speaking rate, pitch and volume" |
  | REQ 16 | Help commands and an overview of what the system can do |
  | REQ 17a | Show the available choices at each step |
  | REQ 19a | Honor requests to repeat the last spoken output |
  | REQ 19b | Confirm before irreversible actions |
  | REQ 19c | Let users review the full conversation history as text |
  | REQ 20a–d | Don't limit response time; if a limit is unavoidable, make it adjustable, warn before it starts, and optionally remind the user the system is waiting |
  | REQ 21a | Use language no more complex than necessary |

  The note also says speech input "is cognitively taxing".
- Stivers et al. (2009, PNAS) found that across 10 languages people avoid overlapping talk and minimize silence between turns. Each language's average gap falls within 250 ms of the cross-language mean. [verified\*: PubMed abstract] — https://pubmed.ncbi.nlm.nih.gov/19553212/ (full text: https://pmc.ncbi.nlm.nih.gov/articles/PMC2705608)
- Smart Turn is meant to run alongside a lightweight VAD such as Silero, only during silence, so the assistant does not cut people off mid-thought. [verified\*] — https://github.com/pipecat-ai/smart-turn
- Clicky uses push-to-talk (Control+Option) and takes a screenshot only when the hotkey is used. [verified] — https://raw.githubusercontent.com/farzaa/clicky/main/README.md. A Product Hunt reviewer still preferred "a timed context window, not always-on capture". [secondary] — https://www.producthunt.com/products/clicky-2/reviews
- Claude's computer use announces when it starts and when it finishes, accepts Esc anywhere, and keeps the user's terminal visible. [verified] — https://code.claude.com/docs/en/computer-use
- macOS shows an orange indicator near Control Center while a Vocal Shortcuts phrase listens. [verified\*] — https://support.apple.com/guide/mac-help/mchlf4548bb6
- `setMutedSpeechActivityEventListener` (macOS 14+) can tell when the user starts talking while the mic is muted, for example during Flow's own speech. [verified, local SDK] — https://developer.apple.com/documentation/avfaudio/avaudioinputnode

### Inferences
- **Turn-taking defaults to tune.** [inferred: starting points, not measured]
  - **Push-to-talk.** Key release ends the turn immediately, with no endpointing guesswork. Show a "thinking" state within about 100 ms and start speech as soon as the first sentence is ready (streamed).
  - **Hands-free.** Treat about 300–500 ms of VAD silence as a candidate end of turn, confirm it with Smart Turn, and wait longer (around 1.5–2 s) when the turn looks incomplete. Human gaps are short and overlap is avoided, so lag past about 1 s feels sluggish, while cutting the user off feels rude.
- **Barge-in.** When the user presses Esc, or voice activity lasts more than about 200–300 ms while Flow is speaking (to ignore coughs), fade the speech out within about 100 ms. Keep the caption and the rest of the answer on screen, and go straight back to listening. [inferred: from the echo-cancellation APIs, Claude's Esc pattern, and NAUR REQ 13c]
- **Speak short, show long.** Speak about 1–2 short sentences (one breath, roughly 15–25 words). Put steps, lists, and detail in an on-screen panel anchored near Flow's cursor, with a scrollable history (REQ 19c). Never read a menu of options aloud. [inferred: from the Alexa guidance and REQ 7/17a/19c]
- **Pointing feel.** The overlay cursor glides to the target with ease-out over about 300–600 ms. A highlight ring traces the element's AX frame, and a short label bubble names it, like the label in Clicky's POINT tag. With Reduce Motion on, fade in place instead of gliding. The overlay never takes focus or mouse events, and the real cursor never moves unless the user opts into acting mode. [inferred: from Clicky's overlay design and macOS accessibility practice]
- **Deaf and hard-of-hearing users.** [inferred: from NAUR REQ 6/7/8/14/19a]
  - Every spoken word also appears as a caption synchronized to the speech, with highlighting as words are spoken.
  - States such as listening, thinking, speaking, and acting are shown visually as well as with earcons.
  - Offer "silent mode" (text-to-speech off, captions only), typed input everywhere, adjustable caption size and speech rate, and a "repeat" command and button.
  - Post VoiceOver announcements for replies so screen-reader users get them without moving focus.
- **Not intrusive by default.** Push-to-talk on, wake word off. Capture the screen only during a turn, with a visible "Flow is looking" state while it does. Never time out the user. Don't speak unprompted; any proactive tip should be a silent visual nudge. Confirm before any irreversible action. [inferred: from NAUR REQ 19b/20a and Clicky user feedback]

### Gaps
- No peer-reviewed numbers were found for the best endpointing silence for desktop voice assistants. The often-quoted ~200 ms typical human gap was not verified; the abstract only gives the 250 ms range around the mean.
- No user research was found on how fast an assistant's pointer should move, or on how comfortable users are with an on-screen agent cursor.
- No studies were found specifically on deaf or hard-of-hearing use of desktop voice-and-pointer assistants.
- Apple's Human Interface Guidelines pages on voice and captions were not consulted in this research.
