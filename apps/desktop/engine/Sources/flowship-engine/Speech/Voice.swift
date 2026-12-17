import AVFoundation
import Foundation

/// Flow's spoken replies (decisions D68 and D70). Two sources, one reply at a
/// time, and a new reply interrupts the last:
///
/// - The Mac's own voices through AVSpeechSynthesizer (`voice.speak`): the
///   system spoken content voice unless an identifier is given, preferring an
///   installed Enhanced or Premium voice for the language.
/// - 16-bit PCM streamed from the Phonon runtime in Rust (`voice.begin`, then
///   `voice.chunk` until `final`), played through this helper's own
///   AVAudioEngine with a time-pitch unit, so pace changes keep the pitch.
///
/// Events carry the reply id: `voiceStart`, `voiceWord` (`location` and
/// `length` in UTF-16 code units, the same as JavaScript string indices),
/// `voiceDone`, and `voiceStopped`.
final class VoiceOutput: NSObject, AVSpeechSynthesizerDelegate, @unchecked Sendable {
    static let shared = VoiceOutput()

    private let lock = NSLock()
    private let synth = AVSpeechSynthesizer()
    /// Utterance to reply id, for the delegate callbacks (guarded by `lock`).
    private var utterances: [ObjectIdentifier: String] = [:]

    /// Streamed replies change only on this queue, one request at a time, so a
    /// stop can never land between a chunk's check and its scheduling. The
    /// properties below belong to it.
    private let queue = DispatchQueue(label: "app.flowship.engine.voice")
    /// On the shared output (`SharedOutput`), with the interface sounds: one output engine for everything.
    private let player = AVAudioPlayerNode()
    private let pitch = AVAudioUnitTimePitch()
    private var format: AVAudioFormat?
    /// The shared output is held while a reply plays.
    private var holding = false
    private var streamID: String?
    /// Bumped by every begin and stop, so buffers from a stopped stream that
    /// report back late are ignored even when the next reply reuses its id.
    private var streamToken = 0
    private var pending = 0
    private var finalQueued = false
    private var started = false

    override init() {
        super.init()
        synth.delegate = self
    }

    // MARK: Mac voices

    /// The voices worth offering: no novelty or Personal Voice entries.
    func voices() -> JSON {
        let list = AVSpeechSynthesisVoice.speechVoices()
            .filter { !$0.voiceTraits.contains(.isNoveltyVoice) && !$0.voiceTraits.contains(.isPersonalVoice) }
            .map { voice -> JSON in
                [
                    "identifier": .string(voice.identifier),
                    "name": .string(voice.name),
                    "language": .string(voice.language),
                    "quality": .string(Self.quality(voice.quality)),
                ]
            }
        return [
            "voices": .array(list),
            "defaultLanguage": .string(AVSpeechSynthesisVoice.currentLanguageCode()),
            // False when only compact voices are installed: Flow then shows replies as text only.
            "naturalVoice": .bool(Self.hasNaturalVoice(language: nil)),
        ]
    }

    static func quality(_ q: AVSpeechSynthesisVoiceQuality) -> String {
        switch q {
        case .premium: return "premium"
        case .enhanced: return "enhanced"
        default: return "default"
        }
    }

    /// Only natural voices: the system voice for the language when it is
    /// Enhanced or Premium, otherwise the best installed one of those. Returns
    /// nil rather than a compact voice, because Flow never speaks robotically;
    /// the app then shows the reply as captions only (decision D75).
    static func pick(identifier: String?, language: String?) -> AVSpeechSynthesisVoice? {
        if let identifier, let voice = AVSpeechSynthesisVoice(identifier: identifier), voice.quality != .default {
            return voice
        }
        let lang = language ?? AVSpeechSynthesisVoice.currentLanguageCode()
        if let system = AVSpeechSynthesisVoice(language: lang), system.quality != .default {
            return system
        }
        let installed = AVSpeechSynthesisVoice.speechVoices().filter {
            $0.language == lang && !$0.voiceTraits.contains(.isNoveltyVoice) && !$0.voiceTraits.contains(.isPersonalVoice)
        }
        return installed.first(where: { $0.quality == .premium }) ?? installed.first(where: { $0.quality == .enhanced })
    }

    /// True when a natural Mac voice is installed for the language (for the app's voice list).
    static func hasNaturalVoice(language: String?) -> Bool {
        pick(identifier: nil, language: language) != nil
    }

    /// What the Mac voice is asked to say, with the voice's tuning (docs/voices.md):
    /// the pace as a multiple of the default rate, a multiple of the voice's own
    /// pitch, and a share of full volume.
    static func utterance(_ text: String, voice: AVSpeechSynthesisVoice, pace: Double, pitch: Double, volume: Double) -> AVSpeechUtterance {
        let utterance = AVSpeechUtterance(string: text)
        utterance.voice = voice
        let rate = AVSpeechUtteranceDefaultSpeechRate * Float(max(0.5, min(2, pace)))
        utterance.rate = max(AVSpeechUtteranceMinimumSpeechRate, min(AVSpeechUtteranceMaximumSpeechRate, rate))
        utterance.pitchMultiplier = Float(max(0.5, min(2, pitch)))
        utterance.volume = Float(max(0, min(1, volume)))
        return utterance
    }

    /// Renders the Mac voice to mono samples without playing it, for the
    /// `voice` command line mode: the same utterance `speak` makes. With
    /// `anyVoice`, a compact voice may stand in when no natural one is
    /// installed (Flow itself never speaks with one).
    static func render(_ text: String, pace: Double, pitch: Double, volume: Double, anyVoice: Bool) async throws -> (samples: [Float], sampleRate: Double, voice: String) {
        let natural = pick(identifier: nil, language: nil)
        guard let voice = natural ?? (anyVoice ? AVSpeechSynthesisVoice(language: AVSpeechSynthesisVoice.currentLanguageCode()) : nil) else {
            throw EngineError("no_natural_voice", "No natural Mac voice is installed.")
        }
        let utterance = utterance(text, voice: voice, pace: pace, pitch: pitch, volume: volume)
        let synth = AVSpeechSynthesizer()
        let collected = Rendered()
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            synth.write(utterance) { buffer in
                guard let pcm = buffer as? AVAudioPCMBuffer, pcm.frameLength > 0 else {
                    // An empty buffer marks the end.
                    if collected.finish() { done.resume() }
                    return
                }
                collected.append(pcm)
            }
        }
        return (collected.samples, collected.sampleRate, voice.identifier)
    }

    func speak(_ p: Params) throws -> JSON {
        let id = try p.string("id")
        let text = try p.string("text")
        let pace = try p.double("rate", default: 1)
        let pitch = try p.double("pitch", default: 1)
        let volume = try p.double("volume", default: 1)
        guard let voice = Self.pick(identifier: try p.optionalString("voice"), language: try p.optionalString("language")) else {
            throw EngineError("no_natural_voice", "No natural Mac voice is installed, so Flow shows this reply as text only.")
        }
        let utterance = Self.utterance(text, voice: voice, pace: pace, pitch: pitch, volume: volume)
        let chosen = utterance.voice?.identifier ?? ""
        let key = ObjectIdentifier(utterance)
        queue.sync { stopStream(emit: true) }
        lock.withLock { utterances[key] = id }
        DispatchQueue.main.async { [synth] in
            // Stopping reports the previous reply as stopped through the delegate.
            if synth.isSpeaking { synth.stopSpeaking(at: .immediate) }
            synth.speak(utterance)
        }
        return ["voice": .string(chosen)]
    }

    private func replyID(_ utterance: AVSpeechUtterance, remove: Bool) -> String? {
        lock.withLock {
            let key = ObjectIdentifier(utterance)
            return remove ? utterances.removeValue(forKey: key) : utterances[key]
        }
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didStart utterance: AVSpeechUtterance) {
        if let id = replyID(utterance, remove: false) { Output.shared.event("voiceStart", ["id": .string(id)]) }
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, willSpeakRangeOfSpeechString characterRange: NSRange, utterance: AVSpeechUtterance) {
        guard let id = replyID(utterance, remove: false) else { return }
        Output.shared.event("voiceWord", ["id": .string(id), "location": .int(characterRange.location), "length": .int(characterRange.length)])
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didFinish utterance: AVSpeechUtterance) {
        if let id = replyID(utterance, remove: true) { Output.shared.event("voiceDone", ["id": .string(id)]) }
    }

    func speechSynthesizer(_ synthesizer: AVSpeechSynthesizer, didCancel utterance: AVSpeechUtterance) {
        if let id = replyID(utterance, remove: true) { Output.shared.event("voiceStopped", ["id": .string(id)]) }
    }

    // MARK: Streamed PCM (Phonon)

    /// Starts a streamed reply: stops anything playing and readies the player.
    func begin(_ p: Params) throws -> JSON {
        let id = try p.string("id")
        let sampleRate = try p.double("sampleRate", default: 24_000)
        let pace = try p.double("rate", default: 1)
        guard sampleRate >= 8_000, sampleRate <= 96_000 else {
            throw EngineError.invalidParams("sampleRate must be between 8000 and 96000.")
        }
        DispatchQueue.main.async { [synth] in
            if synth.isSpeaking { synth.stopSpeaking(at: .immediate) }
        }
        try queue.sync {
            stopStream(emit: true)
            do {
                try ready(sampleRate: sampleRate)
            } catch {
                throw EngineError("voice_error", "Could not start audio output: \(error.localizedDescription)")
            }
            pitch.rate = Float(max(0.5, min(2, pace)))
            streamID = id
            streamToken += 1
            pending = 0
            finalQueued = false
            started = false
        }
        return [:]
    }

    /// Queues one piece of a streamed reply. `pcm` is base64 16-bit little-endian mono.
    func chunk(_ p: Params) throws -> JSON {
        let id = try p.string("id")
        let isFinal = try p.bool("final", default: false)
        let data = Data(base64Encoded: try p.optionalString("pcm") ?? "") ?? Data()
        let samples: [Float] = data.withUnsafeBytes { raw in
            (0..<(data.count / 2)).map { i in
                Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32768
            }
        }
        let done = try queue.sync { () throws -> Bool in
            guard streamID == id, let format else {
                throw EngineError("voice_stopped", "That reply was stopped.")
            }
            if !samples.isEmpty, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)) {
                buffer.frameLength = AVAudioFrameCount(samples.count)
                if let out = buffer.floatChannelData?[0] {
                    samples.withUnsafeBufferPointer { out.update(from: $0.baseAddress!, count: samples.count) }
                }
                pending += 1
                let token = streamToken
                player.scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack) { [self] _ in
                    queue.async { self.played(id, token: token) }
                }
                if !started {
                    started = true
                    player.play()
                    Output.shared.event("voiceStart", ["id": .string(id)])
                }
            }
            if isFinal {
                finalQueued = true
                if pending == 0 {
                    streamID = nil
                    letGo()
                    return true
                }
            }
            return false
        }
        if done { Output.shared.event("voiceDone", ["id": .string(id)]) }
        return [:]
    }

    /// A buffer finished playing (on `queue`). Late reports from a stopped stream are ignored.
    private func played(_ id: String, token: Int) {
        guard streamID == id, streamToken == token else { return }
        pending -= 1
        if finalQueued && pending == 0 {
            streamID = nil
            letGo()
            Output.shared.event("voiceDone", ["id": .string(id)])
        }
    }

    /// The player for `sampleRate` on the shared output, started if needed (on `queue`).
    private func ready(sampleRate: Double) throws {
        if format?.sampleRate != sampleRate {
            guard let next = AVAudioFormat(standardFormatWithSampleRate: sampleRate, channels: 1) else {
                throw EngineError("voice_error", "Unsupported sample rate \(sampleRate).")
            }
            player.stop()
            SharedOutput.shared.chain([player, pitch], format: next)
            format = next
        }
        try SharedOutput.shared.ready()
        if !holding {
            holding = true
            SharedOutput.shared.hold()
        }
    }

    /// The reply ended or stopped: the shared output may go idle (on `queue`).
    private func letGo() {
        if holding {
            holding = false
            SharedOutput.shared.release()
        }
    }

    /// Stops a streamed reply at once and reports it as stopped (on `queue`).
    private func stopStream(emit: Bool) {
        let stopped = streamID
        streamID = nil
        streamToken += 1
        pending = 0
        finalQueued = false
        started = false
        player.stop()
        letGo()
        if emit, let stopped { Output.shared.event("voiceStopped", ["id": .string(stopped)]) }
    }

    /// Stops everything at once: the Mac voice and any streamed reply.
    func stop() -> JSON {
        DispatchQueue.main.async { [synth] in
            if synth.isSpeaking { synth.stopSpeaking(at: .immediate) }
        }
        queue.sync { stopStream(emit: true) }
        return [:]
    }
}

/// The audio `VoiceOutput.render` collects from the synthesizer's callbacks.
private final class Rendered: @unchecked Sendable {
    private let lock = NSLock()
    private(set) var samples: [Float] = []
    private(set) var sampleRate: Double = 22_050
    private var finished = false

    func append(_ buffer: AVAudioPCMBuffer) {
        lock.withLock {
            sampleRate = buffer.format.sampleRate
            let count = Int(buffer.frameLength)
            if let floats = buffer.floatChannelData?[0] {
                samples.append(contentsOf: UnsafeBufferPointer(start: floats, count: count))
            } else if let ints = buffer.int16ChannelData?[0] {
                samples.append(contentsOf: UnsafeBufferPointer(start: ints, count: count).map { Float($0) / 32768 })
            } else if let ints = buffer.int32ChannelData?[0] {
                samples.append(contentsOf: UnsafeBufferPointer(start: ints, count: count).map { Float($0) / 2_147_483_648 })
            }
        }
    }

    /// True the first time only, so the end is reported once.
    func finish() -> Bool {
        lock.withLock {
            let first = !finished
            finished = true
            return first
        }
    }
}
