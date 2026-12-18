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
    private var wav: WAVWriter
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

    /// Closes the WAV written so far and goes on in `next`, with the microphone
    /// still running: a buffer in flight lands whole in one file or the other,
    /// and the resampler keeps what it holds for the next file, so nothing is
    /// lost between them. Returns the closed file's 16 kHz frames, or nil when
    /// the recording has already ended (`next` is then not used).
    func split(into next: WAVWriter) -> Int? {
        lock.lock()
        defer { lock.unlock() }
        guard !closed else { return nil }
        let done = wav
        done.finish()
        wav = next
        return done.frames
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
    /// Tests only: a 16 kHz mono WAV read at 1x speed in place of the microphone,
    /// so the app's whole stop-to-text path can be timed without one. Accepted
    /// only when the engine runs with FLOWSHIP_ENGINE_TEST_INPUT=1.
    var testInput: URL?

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
        if let path = try p.optionalString("testInputPath") {
            guard ProcessInfo.processInfo.environment["FLOWSHIP_ENGINE_TEST_INPUT"] == "1" else {
                throw EngineError.invalidParams("testInputPath is for tests and needs FLOWSHIP_ENGINE_TEST_INPUT=1.")
            }
            testInput = URL(fileURLWithPath: path)
        }
    }
}

/// One microphone recording, from `audio.start` to `audio.stop` or `audio.cancel`.
/// It does not own the microphone: it is attached to the controller's one
/// running input engine (`InputTap`) for as long as it records.
final class CaptureSession: @unchecked Sendable {
    let id: String
    let options: CaptureOptions
    let audioURL: URL
    let feed: TestFeed?
    let processor: CaptureProcessor
    let recognizer: RecognitionSession?
    /// How many times `audio.split` has cut this recording.
    var splits = 0

    init(
        id: String, options: CaptureOptions, audioURL: URL, feed: TestFeed? = nil,
        processor: CaptureProcessor, recognizer: RecognitionSession?
    ) {
        self.id = id
        self.options = options
        self.audioURL = audioURL
        self.feed = feed
        self.processor = processor
        self.recognizer = recognizer
    }

    func stopFeed() {
        feed?.stop()
    }
}

/// Where the input engine's buffers go: the recording attached now, or
/// nowhere (between recordings, while the engine runs its tail). Called on
/// AVAudioEngine's tap thread; the lock makes attach and detach safe from
/// any other thread.
final class InputTap: @unchecked Sendable {
    private let lock = NSLock()
    private var processor: CaptureProcessor?

    func attach(_ p: CaptureProcessor?) {
        lock.lock()
        processor = p
        lock.unlock()
    }

    func feed(_ buffer: AVAudioPCMBuffer) {
        lock.lock()
        let p = processor
        lock.unlock()
        p?.process(buffer)
    }

    /// Builds the tap block outside any actor, so it carries no actor isolation.
    nonisolated static func block(for tap: InputTap) -> AVAudioNodeTapBlock {
        { buffer, _ in tap.feed(buffer) }
    }
}

/// Tests only: plays a WAV file into a capture processor in 100 ms buffers at
/// 1x speed, the way the microphone would deliver it, then nothing more.
final class TestFeed: @unchecked Sendable {
    private let lock = NSLock()
    private let timer: DispatchSourceTimer
    private let audio: AVAudioPCMBuffer
    private var offset: AVAudioFrameCount = 0

    init(url: URL, processor: CaptureProcessor) throws {
        let file = try AVAudioFile(forReading: url)
        guard let audio = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(file.length)) else {
            throw EngineError("audio_file_error", "The test input could not be read.")
        }
        try file.read(into: audio)
        self.audio = audio
        timer = DispatchSource.makeTimerSource(queue: DispatchQueue(label: "flowship.test-feed", qos: .userInteractive))
        let chunk = AVAudioFrameCount(file.processingFormat.sampleRate / 10)
        timer.schedule(deadline: .now(), repeating: .milliseconds(100), leeway: .milliseconds(2))
        timer.setEventHandler { [weak self] in
            guard let self, let buffer = self.next(chunk) else { return }
            processor.process(buffer)
        }
        timer.resume()
    }

    private func next(_ count: AVAudioFrameCount) -> AVAudioPCMBuffer? {
        lock.lock()
        defer { lock.unlock() }
        guard offset < audio.frameLength, let source = audio.floatChannelData else { return nil }
        let n = min(count, audio.frameLength - offset)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: audio.format, frameCapacity: n), let target = buffer.floatChannelData else { return nil }
        buffer.frameLength = n
        for channel in 0..<Int(audio.format.channelCount) {
            target[channel].update(from: source[channel].advanced(by: Int(offset)), count: Int(n))
        }
        offset += n
        return buffer
    }

    func stop() {
        timer.cancel()
    }
}

/// Owns the microphone. One recording at a time; recognition of a stopped
/// recording may still be finishing while the next one starts.
///
/// The microphone is one long-lived AVAudioEngine, not one per recording:
/// recordings attach to it and detach (`InputTap`), and it keeps running for
/// `TAIL` after the last one ends, so a task that listens in pieces, a
/// dictation in the middle of a task, or the next utterance never reopens
/// the device. It is always pinned to one named device (`AudioDevices.choose`),
/// never left on "the default": when the devices change (AirPods put in or
/// taken out) the choice is made again and the engine moves only if it
/// changed, with the recording going on into the same file and no error.
/// It never changes a device's sample rate or buffer size and never makes an
/// aggregate device: it takes whatever format the device runs at and the
/// recording follows it (`CaptureProcessor`).
actor AudioController {
    /// How long the microphone stays open after the last recording ends.
    static let tail: Duration = .milliseconds(1500)

    private var active: CaptureSession?
    private var engine: AVAudioEngine?
    private var engineDevice: AudioDevices.Device?
    /// The person's own microphone for the recording now, if they chose one.
    private var explicitUID: String?
    private let tap = InputTap()
    private var tailTask: Task<Void, Never>?
    private var configObserver: NSObjectProtocol?
    private var listening = false
    /// Times the engine started and moved, for `audio.route` and the audio check.
    private var starts = 0
    private var moves = 0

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
        if let input = options.testInput {
            return try startTestFeed(input, options: options)
        }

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
        let inputs = AudioDevices.inputDevices()
        if let uid = options.deviceID, !inputs.contains(where: { $0.uid == uid }) {
            throw EngineError("device_not_found", "No input device with id \(uid). Call audio.devices for the current list.")
        }
        // A Bluetooth headset keeps its music quality: with no microphone chosen, Flow listens through the Mac's own.
        guard let device = AudioDevices.choose(explicit: options.deviceID, from: inputs) else {
            throw EngineError("no_input_device", "No microphone was found.")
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

        let session: CaptureSession
        do {
            tailTask?.cancel()
            tailTask = nil
            explicitUID = options.deviceID
            let format = try running(on: device)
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
            session = CaptureSession(id: id, options: options, audioURL: url, processor: processor, recognizer: recognizer)
            tap.attach(processor)
        } catch {
            wav.finish()
            try? FileManager.default.removeItem(at: url)
            scheduleTail()
            if let e = error as? EngineError { throw e }
            throw EngineError("audio_engine_error", "Could not start the microphone: \(error.localizedDescription)")
        }

        recognizer?.start()
        if options.sounds { Task { await SoundPlayer.shared.prepare() } }
        active = session
        Log.debug("capture \(id) started on \(device.name) (\(device.transport)), transcriber \(plan?.label ?? "none")")
        return ["sessionId": .string(id), "device": .string(device.name), "transport": .string(device.transport)]
    }

    /// The input engine running on `device`, started or moved there if needed. Returns the format its buffers come in.
    private func running(on device: AudioDevices.Device) throws -> AVAudioFormat {
        listenForDeviceChanges()
        if let engine, engine.isRunning, engineDevice?.audioID == device.audioID {
            return engine.inputNode.outputFormat(forBus: 0)
        }
        stopEngine()
        let engine = AVAudioEngine()
        do {
            try AudioController.select(device.audioID, on: engine)
            let format = engine.inputNode.outputFormat(forBus: 0)
            guard format.sampleRate > 0, format.channelCount > 0 else {
                throw EngineError("no_input_device", "No usable microphone was found (input format \(format)).")
            }
            // format nil: tap in the bus's live format. Passing a format that does
            // not match the hardware raises an Objective-C exception (a crash).
            engine.inputNode.installTap(onBus: 0, bufferSize: 1024, format: nil, block: InputTap.block(for: tap))
            engine.prepare()
            try engine.start()
            self.engine = engine
            engineDevice = device
            starts += 1
            configObserver = NotificationCenter.default.addObserver(
                forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil,
                using: AudioController.configChangeHandler(controller: self))
            Log.info("microphone open on \(device.name) (\(device.transport), \(Int(format.sampleRate)) Hz)")
            return format
        } catch {
            engine.inputNode.removeTap(onBus: 0)
            engine.stop()
            throw error
        }
    }

    /// Closes the microphone now.
    private func stopEngine() {
        if let configObserver { NotificationCenter.default.removeObserver(configObserver) }
        configObserver = nil
        guard let engine else { return }
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        self.engine = nil
        if let device = engineDevice { Log.info("microphone closed on \(device.name)") }
        engineDevice = nil
    }

    /// The microphone closes `tail` after the last recording, unless another starts first.
    private func scheduleTail() {
        tailTask?.cancel()
        guard active == nil, engine != nil else { return }
        tailTask = Task { [weak self] in
            try? await Task.sleep(for: AudioController.tail)
            if Task.isCancelled { return }
            await self?.tailEnded()
        }
    }

    private func tailEnded() {
        tailTask = nil
        guard active == nil else { return }
        stopEngine()
    }

    /// What the microphone is doing now (`audio.route`): open or not, on which device, and what a recording
    /// would use now.
    func route() -> JSON {
        let next = AudioDevices.choose(explicit: nil, from: AudioDevices.inputDevices())
        var out: [String: JSON] = [
            "open": .bool(engine?.isRunning ?? false),
            "recording": .bool(active != nil),
            "starts": .int(starts),
            "moves": .int(moves),
        ]
        if let d = engineDevice { out["device"] = .string(d.name); out["transport"] = .string(d.transport) }
        if let n = next { out["next"] = .string(n.name); out["nextTransport"] = .string(n.transport) }
        return .object(out)
    }

    /// `audio.start` with a test feed: the same processor, file, and events as
    /// a real recording, with the WAV standing in for the microphone.
    private func startTestFeed(_ input: URL, options: CaptureOptions) throws -> JSON {
        if active != nil {
            throw EngineError("busy", "A recording is already in progress. Stop or cancel it first.")
        }
        let id = UUID().uuidString.lowercased()
        let url = AudioController.audioDirectory().appendingPathComponent("\(id).wav")
        let wav = try WAVWriter(url: url)
        guard let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: EngineAudio.sampleRate, channels: 1, interleaved: false),
              let resampler = Resampler(from: format)
        else {
            wav.finish()
            throw EngineError("audio_engine_error", "The test feed has no usable format.")
        }
        let processor = CaptureProcessor(
            resampler: resampler, agc: options.agc, wav: wav, recognizerInput: nil,
            onLive: { Output.shared.event("recording", ["sessionId": .string(id)]) },
            onLevel: { rms, peak in
                Output.shared.event("level", ["sessionId": .string(id), "rms": .rounded(rms), "peak": .rounded(peak)])
            })
        let feed: TestFeed
        do {
            feed = try TestFeed(url: input, processor: processor)
        } catch {
            wav.finish()
            try? FileManager.default.removeItem(at: url)
            throw (error as? EngineError) ?? EngineError("audio_file_error", "The test input could not be read: \(error.localizedDescription)")
        }
        active = CaptureSession(id: id, options: options, audioURL: url, feed: feed, processor: processor, recognizer: nil)
        Log.debug("capture \(id) started from a test feed")
        return ["sessionId": .string(id)]
    }

    func stop(_ params: Params) async throws -> JSON {
        let stopAt = ContinuousClock.now
        let session = try take(params)
        detach(session)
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
        detach(session)
        _ = session.processor.finish()
        if session.options.sounds {
            let volume = session.options.volume
            Task { try? await SoundPlayer.shared.play("cancel", volume: volume) }
        }
        if let recognizer = session.recognizer { Task { await recognizer.cancel() } }
        return ["audioPath": .string(session.audioURL.path)]
    }

    /// Cuts a record-only recording without stopping the microphone (the wake
    /// word listener): what was recorded since the last cut moves to
    /// `<id>-<n>.wav`, which is returned, and recording goes on into `<id>.wav`.
    /// The open file is renamed first, so audio arriving meanwhile still lands
    /// in the piece; the new file is then swapped in under the processor's lock.
    func split(_ params: Params) throws -> JSON {
        let requested = try params.optionalString("sessionId")
        guard let session = active, requested == nil || requested == session.id else {
            throw EngineError("unknown_session", "No active recording" + (requested.map { " with id \($0)." } ?? "."))
        }
        guard session.recognizer == nil else {
            throw EngineError("invalid_params", "Only a record-only recording can be split.")
        }
        session.splits += 1
        let piece = session.audioURL.deletingLastPathComponent().appendingPathComponent("\(session.id)-\(session.splits).wav")
        try? FileManager.default.removeItem(at: piece)
        do {
            try FileManager.default.moveItem(at: session.audioURL, to: piece)
        } catch {
            throw EngineError("audio_file_error", "Could not cut the recording: \(error.localizedDescription)")
        }
        let next: WAVWriter
        do {
            next = try WAVWriter(url: session.audioURL)
        } catch {
            // Put the file back so the recording goes on where it was.
            try? FileManager.default.moveItem(at: piece, to: session.audioURL)
            throw error
        }
        guard let frames = session.processor.split(into: next) else {
            next.finish()
            try? FileManager.default.removeItem(at: session.audioURL)
            throw EngineError("unknown_session", "The recording has already ended.")
        }
        return ["audioPath": .string(piece.path), "durationMs": .int(frames * 1000 / Int(EngineAudio.sampleRate))]
    }

    /// Stops any recording without a reply (shutdown, stdin closed, signals).
    /// The WAV is finalized so nothing on disk is left half-written.
    func shutdown() async {
        tailTask?.cancel()
        tailTask = nil
        if let session = active {
            active = nil
            tap.attach(nil)
            session.stopFeed()
            _ = session.processor.finish()
            await session.recognizer?.cancel()
        }
        stopEngine()
    }

    /// The recording lets go of the microphone; the engine runs on for its tail.
    private func detach(_ session: CaptureSession) {
        tap.attach(nil)
        session.stopFeed()
        scheduleTail()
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

    nonisolated static func configChangeHandler(controller: AudioController) -> @Sendable (Notification) -> Void {
        { _ in Task { await controller.devicesChanged(reason: "the engine's configuration changed", force: true) } }
    }

    /// Hears the default input changing and devices coming and going, once for the engine's life.
    private func listenForDeviceChanges() {
        guard !listening else { return }
        listening = true
        for selector in [kAudioHardwarePropertyDefaultInputDevice, kAudioHardwarePropertyDevices] {
            var address = AudioObjectPropertyAddress(
                mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
            let reason = selector == kAudioHardwarePropertyDevices ? "a device came or went" : "the default input changed"
            AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, nil, AudioController.devicesHandler(controller: self, reason: reason))
        }
    }

    nonisolated static func devicesHandler(controller: AudioController, reason: String) -> AudioObjectPropertyListenerBlock {
        { _, _ in Task { await controller.devicesChanged(reason: reason, force: false) } }
    }

    /// The devices changed (AirPods put in or taken out, a microphone plugged in) or the engine's configuration did.
    /// The choice is made again; the engine moves only when it changed or the engine stopped, and the recording
    /// goes on into the same file. No sound, no error, unless no microphone is left.
    func devicesChanged(reason: String, force: Bool, pretendDefault: AudioDevices.Device? = nil) -> JSON {
        guard let engine else { return ["moved": false, "open": false] }
        var inputs = AudioDevices.inputDevices()
        if let pretend = pretendDefault {
            // The audio check: the same decision with a pretend default device.
            inputs = inputs.map { AudioDevices.Device(audioID: $0.audioID, uid: $0.uid, name: $0.name, transport: $0.transport, isDefault: false) } + [pretend]
        }
        let move = AudioDevices.moveTo(current: engineDevice?.audioID, explicit: explicitUID, inputs: inputs)
        let stopped = !engine.isRunning
        guard move != nil || (force && stopped) else {
            Log.debug("microphone stays on \(engineDevice?.name ?? "?") (\(reason))")
            return ["moved": false, "open": .bool(engine.isRunning), "device": .string(engineDevice?.name ?? "")]
        }
        guard let target = move ?? engineDevice ?? AudioDevices.choose(explicit: explicitUID, from: inputs) else {
            lost(reason: reason)
            return ["moved": false, "open": false]
        }
        stopEngine()
        do {
            _ = try running(on: target)
            moves += 1
            Log.info("microphone moved to \(target.name) (\(reason)); the recording goes on")
            return ["moved": true, "open": true, "device": .string(target.name)]
        } catch {
            lost(reason: "\(reason): \(error.localizedDescription)")
            return ["moved": false, "open": false]
        }
    }

    private func lost(reason: String) {
        guard let session = active else {
            stopEngine()
            return
        }
        Output.shared.event("sessionError", [
            "sessionId": .string(session.id), "code": "device_lost",
            "message": .string("The microphone went away (\(reason)). The recording so far is kept; stop or cancel the session."),
        ])
    }

    /// The audio check (`audio.check` part "move"): the devices change to a Bluetooth default input while the
    /// microphone is open. The decision runs on the real devices with that pretend default.
    func pretendBluetoothDefault() -> JSON {
        let pretend = AudioDevices.Device(audioID: AudioDeviceID(0x7FFF_FFF0), uid: "flowship-check-headset", name: "Pretend headset", transport: "bluetooth", isDefault: true)
        return devicesChanged(reason: "the audio check's pretend headset", force: false, pretendDefault: pretend)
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
