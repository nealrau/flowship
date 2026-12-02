import AVFoundation
import CoreAudio
import Foundation

/// Runs on AVAudioEngine's tap thread. For each input buffer it converts to
/// 16 kHz mono, meters, applies automatic gain, appends to the WAV, and hands
/// the chunk to the recognizer. A lock guards everything so `finish()` can
/// safely run from another thread while a buffer is in flight.
final class CaptureProcessor: @unchecked Sendable {
    private let lock = NSLock()
    private var resampler: Resampler
    private var gain: AutoGain?
    private var meter = LevelMeter()
    private let wav: WAVWriter
    private let recognizerInput: AsyncStream<[Float]>.Continuation?
    private let onLive: @Sendable () -> Void
    private let onLevel: @Sendable (Double, Double) -> Void
    private var live = false
    private var silentInputFrames = 0.0
    private var closed = false

    init(
        resampler: Resampler, agc: Bool, wav: WAVWriter,
        recognizerInput: AsyncStream<[Float]>.Continuation?,
        onLive: @escaping @Sendable () -> Void,
        onLevel: @escaping @Sendable (Double, Double) -> Void
    ) {
        self.resampler = resampler
        self.gain = agc ? AutoGain() : nil
        self.wav = wav
        self.recognizerInput = recognizerInput
        self.onLive = onLive
        self.onLevel = onLevel
    }

    func process(_ buffer: AVAudioPCMBuffer) {
        lock.lock()
        defer { lock.unlock() }
        guard !closed, buffer.frameLength > 0 else { return }
        if !buffer.format.isEqual(resampler.inputFormat) {
            // The device or its format changed under us: follow the buffers.
            guard let next = Resampler(from: buffer.format) else { return }
            if live { handle(resampler.flush()) }
            resampler = next
        }
        if !live {
            // "Live" means real samples are flowing. Devices waking up (Bluetooth
            // in particular) first deliver exact digital silence; skip that, but
            // never wait more than one second of input.
            if Self.hasSignal(buffer) || silentInputFrames >= buffer.format.sampleRate {
                live = true
                onLive()
            } else {
                silentInputFrames += Double(buffer.frameLength)
                return
            }
        }
        handle(resampler.convert(buffer))
    }

    /// Called when the device format changes mid-session.
    func replaceResampler(_ newResampler: Resampler) {
        lock.lock()
        defer { lock.unlock() }
        handle(resampler.flush())
        resampler = newResampler
    }

    /// Stops processing, drains the resampler, closes the WAV, and ends the
    /// recognizer input. Returns the number of 16 kHz frames written.
    func finish() -> Int {
        lock.lock()
        defer { lock.unlock() }
        guard !closed else { return wav.frames }
        if live { handle(resampler.flush()) }
        closed = true
        wav.finish()
        recognizerInput?.finish()
        return wav.frames
    }

    private func handle(_ chunk: [Float]) {
        guard !chunk.isEmpty else { return }
        meter.feed(chunk) { rms, peak in onLevel(rms, peak) }
        var samples = chunk
        gain?.process(&samples)
        wav.append(samples)
        recognizerInput?.yield(samples)
    }

    private static func hasSignal(_ buffer: AVAudioPCMBuffer) -> Bool {
        guard let channels = buffer.floatChannelData else { return true }
        let frames = Int(buffer.frameLength)
        for c in 0..<Int(buffer.format.channelCount) {
            let p = channels[c]
            for i in 0..<frames where abs(p[i]) > 1e-7 { return true }
        }
        return false
    }
}

/// Options for `audio.start`.
struct CaptureOptions: Sendable {
    enum Engine: String, Sendable { case apple, recordOnly = "record-only" }

    var locale: String
    var contextualStrings: [String]
    var partials: Bool
    var sounds: Bool
    var volume: Double
    var engine: Engine
    var deviceID: String?
    var agc: Bool
    var transcriber: TranscriberChoice

    init(_ p: Params) throws {
        locale = try p.optionalString("locale") ?? "auto"
        contextualStrings = try p.stringArray("contextualStrings")
        partials = try p.bool("partials", default: true)
        sounds = try p.bool("sounds", default: true)
        volume = max(0, min(1, try p.double("volume", default: 1)))
        let engineName = try p.optionalString("engine") ?? "apple"
        guard let engine = Engine(rawValue: engineName) else {
            throw EngineError.invalidParams("engine must be \"apple\" or \"record-only\".")
        }
        self.engine = engine
        deviceID = try p.optionalString("deviceId")
        agc = try p.bool("agc", default: true)
        transcriber = try TranscriberChoice(param: try p.optionalString("transcriber"))
    }
}

/// One microphone recording, from `audio.start` to `audio.stop` or `audio.cancel`.
final class CaptureSession: @unchecked Sendable {
    let id: String
    let options: CaptureOptions
    let audioURL: URL
    let engine: AVAudioEngine
    let processor: CaptureProcessor
    let recognizer: RecognitionSession?
    var configObserver: NSObjectProtocol?

    init(id: String, options: CaptureOptions, audioURL: URL, engine: AVAudioEngine, processor: CaptureProcessor, recognizer: RecognitionSession?) {
        self.id = id
        self.options = options
        self.audioURL = audioURL
        self.engine = engine
        self.processor = processor
        self.recognizer = recognizer
    }

    /// Builds the tap block outside any actor so it carries no actor
    /// isolation: AVAudioEngine calls it on its own thread.
    nonisolated static func tapBlock(for processor: CaptureProcessor) -> AVAudioNodeTapBlock {
        { buffer, _ in processor.process(buffer) }
    }

    func stopAudio() {
        if let configObserver { NotificationCenter.default.removeObserver(configObserver) }
        configObserver = nil
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
    }
}

/// Owns the microphone. One recording at a time; recognition of a stopped
/// recording may still be finishing while the next one starts.
actor AudioController {
    private var active: CaptureSession?

    static func audioDirectory() -> URL {
        if let override = ProcessInfo.processInfo.environment["FLOWSHIP_AUDIO_DIR"], !override.isEmpty {
            return URL(fileURLWithPath: override, isDirectory: true)
        }
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Caches")
        return caches.appendingPathComponent("FlowShip/audio", isDirectory: true)
    }

    func start(_ params: Params) async throws -> JSON {
        let options = try CaptureOptions(params)

        switch Permissions.microphoneStatus() {
        case "granted": break
        case "notDetermined":
            throw EngineError("permission_not_determined", "Microphone access has not been requested yet. Call permissions.requestMicrophone first.")
        default:
            throw EngineError("permission_denied", "FlowShip does not have microphone access. Allow it in System Settings, Privacy and Security, Microphone.")
        }

        // Resolve the recognizer before touching the microphone, so a missing
        // locale fails fast instead of after the user has spoken.
        var plan: RecognitionPlan?
        if options.engine == .apple {
            plan = try await SpeechCatalog.shared.plan(
                locale: options.locale, choice: options.transcriber, hasContext: !options.contextualStrings.isEmpty)
        }
        var device: AudioDevices.Device?
        if let uid = options.deviceID {
            guard let found = AudioDevices.find(uid: uid) else {
                throw EngineError("device_not_found", "No input device with id \(uid). Call audio.devices for the current list.")
            }
            device = found
        }

        // From here on there are no suspension points, so nothing can interleave.
        if active != nil {
            throw EngineError("busy", "A recording is already in progress. Stop or cancel it first.")
        }
        let id = UUID().uuidString.lowercased()
        let url = AudioController.audioDirectory().appendingPathComponent("\(id).wav")
        let wav = try WAVWriter(url: url)

        let recognizer = plan.map { plan in
            RecognitionSession(
                plan: plan, contextualStrings: options.contextualStrings, partials: options.partials,
                onPartial: { text in Output.shared.event("partial", ["sessionId": .string(id), "text": .string(text)]) })
        }

        let engine = AVAudioEngine()
        let session: CaptureSession
        do {
            if let device { try AudioController.select(device.audioID, on: engine) }
            let format = engine.inputNode.outputFormat(forBus: 0)
            guard let resampler = Resampler(from: format) else {
                throw EngineError("no_input_device", "No usable microphone was found (input format \(format)).")
            }
            let sounds = options.sounds
            let volume = options.volume
            let processor = CaptureProcessor(
                resampler: resampler, agc: options.agc, wav: wav,
                recognizerInput: recognizer?.input,
                onLive: {
                    Output.shared.event("recording", ["sessionId": .string(id)])
                    if sounds { Task { try? await SoundPlayer.shared.play("start", volume: volume) } }
                },
                onLevel: { rms, peak in
                    Output.shared.event("level", ["sessionId": .string(id), "rms": .rounded(rms), "peak": .rounded(peak)])
                })
            session = CaptureSession(id: id, options: options, audioURL: url, engine: engine, processor: processor, recognizer: recognizer)
            // format nil: tap in the bus's live format. Passing a format that does
            // not match the hardware raises an Objective-C exception (a crash).
            engine.inputNode.installTap(onBus: 0, bufferSize: 1024, format: nil, block: CaptureSession.tapBlock(for: processor))
            engine.prepare()
            try engine.start()
        } catch {
            wav.finish()
            try? FileManager.default.removeItem(at: url)
            if let e = error as? EngineError { throw e }
            throw EngineError("audio_engine_error", "Could not start the microphone: \(error.localizedDescription)")
        }

        session.configObserver = NotificationCenter.default.addObserver(
            forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil,
            using: AudioController.configChangeHandler(controller: self, sessionID: id))
        recognizer?.start()
        if options.sounds { Task { await SoundPlayer.shared.prepare() } }
        active = session
        Log.debug("capture \(id) started, transcriber \(plan?.label ?? "none")")
        return ["sessionId": .string(id)]
    }

    func stop(_ params: Params) async throws -> JSON {
        let stopAt = ContinuousClock.now
        let session = try take(params)
        session.stopAudio()
        let frames = session.processor.finish()
        if session.options.sounds {
            let volume = session.options.volume
            Task { try? await SoundPlayer.shared.play("stop", volume: volume) }
        }
        let durationMs = frames * 1000 / Int(EngineAudio.sampleRate)
        var result: JSON = [
            "audioPath": .string(session.audioURL.path),
            "durationMs": .int(durationMs),
            "engine": .string(session.options.engine.rawValue),
        ]
        guard let recognizer = session.recognizer else {
            result = merging(result, ["text": "", "locale": .string(session.options.locale), "latencyMs": .int((ContinuousClock.now - stopAt).milliseconds)])
            return result
        }
        do {
            let text = try await withDeadline(milliseconds: 15_000, onTimeout: EngineError("speech_timeout", "Speech recognition did not finish in time.")) {
                try await recognizer.finish()
            }
            return merging(result, [
                "text": .string(text),
                "locale": .string(recognizer.plan.localeID),
                "transcriber": .string(recognizer.plan.label),
                "latencyMs": .int((ContinuousClock.now - stopAt).milliseconds),
            ])
        } catch {
            var e = (error as? EngineError) ?? EngineError("speech_error", error.localizedDescription)
            e.data = result  // the audio is kept so the app can retry or use another engine
            throw e
        }
    }

    func cancel(_ params: Params) async throws -> JSON {
        let session = try take(params)
        session.stopAudio()
        _ = session.processor.finish()
        if session.options.sounds {
            let volume = session.options.volume
            Task { try? await SoundPlayer.shared.play("cancel", volume: volume) }
        }
        if let recognizer = session.recognizer { Task { await recognizer.cancel() } }
        return ["audioPath": .string(session.audioURL.path)]
    }

    /// Stops any recording without a reply (shutdown, stdin closed, signals).
    /// The WAV is finalized so nothing on disk is left half-written.
    func shutdown() async {
        guard let session = active else { return }
        active = nil
        session.stopAudio()
        _ = session.processor.finish()
        await session.recognizer?.cancel()
    }

    private func take(_ params: Params) throws -> CaptureSession {
        let requested = try params.optionalString("sessionId")
        guard let session = active, requested == nil || requested == session.id else {
            throw EngineError("unknown_session", "No active recording" + (requested.map { " with id \($0)." } ?? "."))
        }
        active = nil
        return session
    }

    private func merging(_ a: JSON, _ b: JSON) -> JSON {
        var out = a.objectValue ?? [:]
        for (k, v) in b.objectValue ?? [:] { out[k] = v }
        return .object(out)
    }

    // MARK: Device and configuration changes

    nonisolated static func configChangeHandler(controller: AudioController, sessionID: String) -> @Sendable (Notification) -> Void {
        { _ in Task { await controller.handleConfigurationChange(sessionID) } }
    }

    /// The input device or its format changed (a headset was plugged in, the
    /// default device changed). AVAudioEngine stops itself; rebuild the tap
    /// with the new format and keep recording into the same file.
    private func handleConfigurationChange(_ sessionID: String) {
        guard let session = active, session.id == sessionID else { return }
        let engine = session.engine
        engine.inputNode.removeTap(onBus: 0)
        let format = engine.inputNode.outputFormat(forBus: 0)
        guard let resampler = Resampler(from: format) else {
            Output.shared.event("sessionError", [
                "sessionId": .string(sessionID), "code": "device_lost",
                "message": "The microphone went away. The recording so far is kept; stop or cancel the session.",
            ])
            return
        }
        session.processor.replaceResampler(resampler)
        engine.inputNode.installTap(onBus: 0, bufferSize: 1024, format: nil, block: CaptureSession.tapBlock(for: session.processor))
        do {
            engine.prepare()
            try engine.start()
            Log.info("capture \(sessionID) restarted after a device change (\(format.sampleRate) Hz, \(format.channelCount) ch)")
        } catch {
            Output.shared.event("sessionError", [
                "sessionId": .string(sessionID), "code": "device_lost",
                "message": .string("The microphone could not restart after a device change: \(error.localizedDescription)"),
            ])
        }
    }

    /// Points the engine's input node at a specific CoreAudio device.
    private static func select(_ deviceID: AudioDeviceID, on engine: AVAudioEngine) throws {
        guard let unit = engine.inputNode.audioUnit else {
            throw EngineError("audio_engine_error", "The input node has no audio unit.")
        }
        var id = deviceID
        let status = AudioUnitSetProperty(
            unit, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0,
            &id, UInt32(MemoryLayout<AudioDeviceID>.size))
        guard status == noErr else {
            throw EngineError("audio_engine_error", "Could not select the input device (CoreAudio error \(status)).")
        }
    }
}
