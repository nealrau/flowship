import Foundation
import Synchronization

enum EngineInfo {
    static let version = "0.2.2"
    static let protocolVersion = 1
}

/// The stdio protocol server. Requests arrive one JSON object per line on
/// stdin and each runs in its own task, so slow requests (polish, recognition)
/// never block quick ones (levels, sounds); responses may come back out of
/// order and carry the request id.
final class Server: Sendable {
    private let audio = AudioController()
    private let inflight = Mutex(0)
    private let stopping = Mutex(false)
    private let signalSources = SignalSources()

    func run() -> Never {
        signal(SIGPIPE, SIG_IGN)  // a closed pipe becomes a write error, handled in Output
        installSignalHandlers()
        // Render the interface sounds now so the first one plays without delay.
        Task { _ = await SoundPlayer.shared.ready() }
        let reader = Thread { [self] in
            while let line = readLine(strippingNewline: true) {
                self.handle(line)
            }
            Task { await self.shutdown(reason: "stdin closed", drain: true) }
        }
        reader.name = "flowship-engine.stdin"
        reader.start()
        Log.debug("ready (version \(EngineInfo.version), protocol \(EngineInfo.protocolVersion))")
        dispatchMain()
    }

    private func handle(_ line: String) {
        let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let request: [String: JSON]
        do {
            guard case .object(let o) = try JSON.parse(Data(trimmed.utf8)) else {
                Output.shared.respond(id: .null, error: EngineError("invalid_request", "A request must be a JSON object."))
                return
            }
            request = o
        } catch {
            Output.shared.respond(id: .null, error: EngineError("parse_error", "Could not parse the line as JSON."))
            return
        }
        let id = request["id"] ?? .null
        guard let method = request["method"]?.stringValue else {
            Output.shared.respond(id: id, error: EngineError("invalid_request", "The request has no method."))
            return
        }
        let params: Params
        switch request["params"] {
        case nil, .null?:
            params = Params()
        case .object(let o)?:
            params = Params(o)
        default:
            Output.shared.respond(id: id, error: .invalidParams("params must be an object."))
            return
        }
        if stopping.withLock({ $0 }) {
            Output.shared.respond(id: id, error: EngineError("shutting_down", "The engine is shutting down."))
            return
        }
        inflight.withLock { $0 += 1 }
        Task {
            do {
                let result = try await self.dispatch(method, params)
                Output.shared.respond(id: id, result: result)
            } catch let error as EngineError {
                Output.shared.respond(id: id, error: error)
            } catch {
                Output.shared.respond(id: id, error: .internalError(error.localizedDescription))
            }
            self.inflight.withLock { $0 -= 1 }
            if method == "shutdown" { await self.shutdown(reason: "shutdown requested", drain: false) }
        }
    }

    private func dispatch(_ method: String, _ p: Params) async throws -> JSON {
        switch method {
        case "hello":
            return await hello()
        case "audio.devices":
            return ["devices": .array(AudioDevices.inputDevices().map(\.json))]
        case "audio.start":
            return try await audio.start(p)
        case "audio.stop":
            return try await audio.stop(p)
        case "audio.cancel":
            return try await audio.cancel(p)
        case "audio.split":
            return try await audio.split(p)
        case "audio.route":
            return await audio.route()
        case "audio.monitor":
            return try p.string("action") == "start" ? AudioMonitor.shared.start() : AudioMonitor.shared.stop()
        case "audio.pretendHeadset":
            return await audio.pretendBluetoothDefault()
        case "engine.status":
            // What is open now, for `flowship --transition-test`: the microphone, the live view, captures of the Mac's sound, the output.
            var out = (await audio.route()).objectValue ?? [:]
            out["liveView"] = .bool(LiveView.shared.running())
            out["hearCaptures"] = .int(SystemAudio.running())
            out["output"] = .bool(SharedOutput.shared.running())
            return .object(out)
        case "sound.status":
            return ["running": .bool(SharedOutput.shared.running()), "starts": .int(SharedOutput.shared.starts)]
        case "transcribe.file":
            return try await transcribeFile(p)
        case "sound.play":
            try await SoundPlayer.shared.play(try p.string("name"), volume: try p.double("volume", default: 1))
            return [:]
        case "llm.status":
            return LanguageService.shared.status()
        case "llm.polish":
            return try await LanguageService.shared.polish(p)
        case "llm.edit":
            return try await LanguageService.shared.edit(p)
        case "llm.plan":
            return try await LanguageService.shared.plan(p)
        case "llm.shapeTask":
            return try await LanguageService.shared.shapeTask(p)
        case "permissions.microphone":
            return ["status": .string(Permissions.microphoneStatus())]
        case "permissions.requestMicrophone":
            return ["status": .string(await Permissions.requestMicrophone())]
        case "screen.permission":
            return ScreenLook.permission()
        case "screen.requestPermission":
            return ScreenLook.requestPermission()
        case "screen.look":
            return try await ScreenLook.look(p)
        case "screen.liveStart":
            return try await LiveView.shared.start(p)
        case "screen.liveFrame":
            return try await LiveView.shared.frame(p)
        case "screen.liveStop":
            return await LiveView.shared.stop()
        case "hear.start":
            return try await SystemAudio.start(p)
        case "hear.finish":
            return try await SystemAudio.finish(p)
        case "hear.cancel":
            return try await SystemAudio.cancel(p)
        case "voice.list":
            return VoiceOutput.shared.voices()
        case "voice.speak":
            return try VoiceOutput.shared.speak(p)
        case "voice.begin":
            return try VoiceOutput.shared.begin(p)
        case "voice.chunk":
            return try VoiceOutput.shared.chunk(p)
        case "voice.stop":
            return VoiceOutput.shared.stop()
        case "speech.install":
            let locale = try p.string("locale")
            return try await SpeechCatalog.shared.install(locale: locale) { fraction in
                Output.shared.event("installProgress", ["locale": .string(locale), "fraction": .rounded(fraction)])
            }
        case "prewarm":
            return try await prewarm(p)
        case "shutdown":
            return [:]
        default:
            throw EngineError("unknown_method", "Unknown method \"\(method)\".")
        }
    }

    private func hello() async -> JSON {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        let (state, reason) = LanguageService.availability()
        let speech = await SpeechCatalog.shared.snapshot(refresh: true)
        var out: [String: JSON] = [
            "version": .string(EngineInfo.version),
            "protocolVersion": .int(EngineInfo.protocolVersion),
            "macOS": .string("\(v.majorVersion).\(v.minorVersion).\(v.patchVersion)"),
            "appleIntelligence": .string(state),
            "speech": speech.json,
            "contextSize": .int(LanguageService.contextSize),
            "sounds": .strings(SoundRecipes.names),
        ]
        if let reason { out["appleIntelligenceReason"] = .string(reason) }
        return .object(out)
    }

    private func transcribeFile(_ p: Params) async throws -> JSON {
        let path = (try p.string("path") as NSString).expandingTildeInPath
        guard FileManager.default.fileExists(atPath: path) else {
            throw EngineError("file_not_found", "No file at \(path).")
        }
        let context = try p.stringArray("contextualStrings")
        let plan = try await SpeechCatalog.shared.plan(
            locale: try p.optionalString("locale") ?? "auto",
            choice: try TranscriberChoice(param: try p.optionalString("transcriber")),
            hasContext: !context.isEmpty)
        let outcome = try await FileTranscription.run(
            url: URL(fileURLWithPath: path), plan: plan, contextualStrings: context,
            agc: try p.bool("agc", default: false), realtime: false)
        return [
            "text": .string(outcome.text),
            "latencyMs": .int(outcome.latencyMs),
            "locale": .string(plan.localeID),
            "transcriber": .string(plan.label),
            "durationMs": .int(Int(outcome.audioSeconds * 1000)),
        ]
    }

    /// Loads models ahead of time: the speech model(s) for a locale, the
    /// on-device language model with a ready polish session, and the sound
    /// output engine. Each part is optional and failures are ignored.
    private func prewarm(_ p: Params) async throws -> JSON {
        let speech = try p.bool("speech", default: true)
        let llm = try p.bool("llm", default: true)
        let sounds = try p.bool("sounds", default: true)
        let locale = try p.optionalString("locale") ?? "auto"
        let choice = try TranscriberChoice(param: try p.optionalString("transcriber"))
        let clock = ContinuousClock()
        let started = clock.now
        async let speechDone: Bool = {
            guard speech, let plan = try? await SpeechCatalog.shared.plan(locale: locale, choice: choice, hasContext: true) else { return false }
            let session = RecognitionSession(plan: plan, contextualStrings: ["FlowShip"], partials: false, onPartial: nil)
            session.start()
            return (try? await session.finish()) != nil
        }()
        async let llmDone: Void = { if llm { await LanguageService.shared.prewarm() } }()
        async let soundsDone: Void = { if sounds { await SoundPlayer.shared.prepare() } }()
        let speechOK = await speechDone
        _ = await (llmDone, soundsDone)
        return ["speech": .bool(speechOK), "latencyMs": .int((clock.now - started).milliseconds)]
    }

    private func shutdown(reason: String, drain: Bool) async {
        let first = stopping.withLock { (s: inout Bool) -> Bool in
            if s { return false }
            s = true
            return true
        }
        guard first else { return }
        Log.debug("shutting down: \(reason)")
        if drain {
            // stdin closed: let requests already running finish (bounded).
            let clock = ContinuousClock()
            let deadline = clock.now + .seconds(10)
            while inflight.withLock({ $0 }) > 0, clock.now < deadline {
                try? await Task.sleep(for: .milliseconds(20))
            }
        }
        await audio.shutdown()
        exit(0)
    }

    private func installSignalHandlers() {
        for sig in [SIGTERM, SIGINT, SIGHUP] {
            signal(sig, SIG_IGN)
            let source = DispatchSource.makeSignalSource(signal: sig, queue: .main)
            source.setEventHandler { [self] in
                Task { await self.shutdown(reason: "signal \(sig)", drain: false) }
            }
            source.resume()
            signalSources.keep(source)
        }
    }
}

/// Keeps signal sources alive for the life of the process.
private final class SignalSources: @unchecked Sendable {
    private let lock = NSLock()
    private var sources: [any DispatchSourceSignal] = []

    func keep(_ source: any DispatchSourceSignal) {
        lock.lock()
        sources.append(source)
        lock.unlock()
    }
}
