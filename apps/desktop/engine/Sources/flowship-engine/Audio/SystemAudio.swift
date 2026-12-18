import AVFoundation
import CoreGraphics
import CoreMedia
import Foundation
import ScreenCaptureKit
import Synchronization

/// Flow's hear (the `hear` tool): the Mac's sound output, captured with
/// ScreenCaptureKit for a few seconds and handed back as 16 kHz mono samples.
///
/// Only audio is wanted: the stream's video is the smallest ScreenCaptureKit
/// allows (2 by 2 pixels, one frame a second) and every frame is dropped.
/// The engine's own sound (Flow's voice, interface sounds) is left out
/// (`excludesCurrentProcessAudio`), and so are the processes Rust names
/// (FlowShip itself). Samples live in memory only, are never written to disk,
/// and are let go as soon as they are handed back or the capture is cancelled.
/// Needs Screen Recording, the same permission Flow's look uses.
///
/// Audio is placed on the capture's own timeline by each buffer's
/// presentation time, so a stretch with no buffers (ScreenCaptureKit may send
/// none while nothing plays) is silence in the right place, not a gap that
/// moves later sounds earlier.
final class SystemAudioCapture: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    let id: String
    /// The most seconds held, from the start.
    let hold: Double
    private let lock = NSLock()
    private var samples: [Float] = []
    private var resampler: Resampler?
    private var meter = LevelMeter()
    private var startHost: CMTime = .invalid
    private var failure: String?
    private var done = false
    private let limit: Int
    fileprivate var stream: SCStream?
    fileprivate let queue = DispatchQueue(label: "flowship-engine.hear")
    fileprivate let frames = DispatchQueue(label: "flowship-engine.hear.frames")

    init(id: String, hold: Double) {
        self.id = id
        self.hold = hold
        limit = Int((hold + 1) * EngineAudio.sampleRate)
        super.init()
    }

    fileprivate func began(at host: CMTime) {
        lock.withLock { startHost = host }
    }

    /// Seconds since the capture started.
    fileprivate func elapsed() -> Double {
        let start = lock.withLock { startHost }
        guard start.isValid else { return 0 }
        return CMTimeGetSeconds(CMTimeSubtract(CMClockGetTime(CMClockGetHostTimeClock()), start))
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio, sampleBuffer.isValid, let buffer = Self.pcm(sampleBuffer) else { return }
        let pts = sampleBuffer.presentationTimeStamp
        var level: Double?
        lock.withLock {
            guard !done else { return }
            if resampler == nil || !(resampler?.inputFormat.isEqual(buffer.format) ?? false) {
                resampler = Resampler(from: buffer.format)
            }
            guard let resampler else { return }
            let chunk = resampler.convert(buffer)
            guard !chunk.isEmpty else { return }
            // Where this buffer belongs on the capture's timeline. A buffer from
            // before the start is cut to what follows it; a jump past what is held
            // (nothing played for a while) is filled with silence.
            var offset = samples.count
            if startHost.isValid, pts.isValid {
                let at = Int((CMTimeGetSeconds(CMTimeSubtract(pts, startHost)) * EngineAudio.sampleRate).rounded())
                if abs(at) < limit * 2 { offset = at }
            }
            var piece = chunk[...]
            if offset < 0 {
                piece = piece.dropFirst(min(piece.count, -offset))
                offset = 0
            }
            if offset > samples.count + Int(EngineAudio.sampleRate / 10) {
                samples.append(contentsOf: repeatElement(0, count: min(offset, limit) - samples.count))
            }
            let room = max(0, limit - samples.count)
            samples.append(contentsOf: piece.prefix(room))
            meter.feed(Array(piece)) { rms, _ in level = rms }
        }
        if let level {
            Output.shared.event("hearLevel", ["id": .string(id), "level": .rounded(level)])
        }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        lock.withLock { failure = error.localizedDescription }
    }

    /// Stops taking audio and gives back exactly the `seconds` from `from`
    /// (silence where nothing came), letting go of the rest.
    fileprivate func take(from: Double, seconds: Double) -> (samples: [Float], failure: String?) {
        lock.withLock {
            done = true
            if let resampler { samples.append(contentsOf: resampler.flush()) }
            let first = min(samples.count, Int(from * EngineAudio.sampleRate))
            let want = Int(seconds * EngineAudio.sampleRate)
            var out = Array(samples[first..<min(samples.count, first + want)])
            samples = []
            if out.count < want { out.append(contentsOf: repeatElement(0, count: want - out.count)) }
            return (out, failure)
        }
    }

    /// Lets go of everything held.
    fileprivate func drop() {
        lock.withLock {
            done = true
            samples = []
        }
    }

    /// A sample buffer's audio as a PCM buffer in its own format.
    static func pcm(_ sampleBuffer: CMSampleBuffer) -> AVAudioPCMBuffer? {
        guard let description = sampleBuffer.formatDescription,
              let basic = CMAudioFormatDescriptionGetStreamBasicDescription(description)
        else { return nil }
        var asbd = basic.pointee
        guard let format = AVAudioFormat(streamDescription: &asbd) else { return nil }
        let count = CMSampleBufferGetNumSamples(sampleBuffer)
        guard count > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(count)) else { return nil }
        buffer.frameLength = AVAudioFrameCount(count)
        let status = CMSampleBufferCopyPCMDataIntoAudioBufferList(sampleBuffer, at: 0, frameCount: Int32(count), into: buffer.mutableAudioBufferList)
        return status == noErr ? buffer : nil
    }
}

enum SystemAudio {
    /// Captures in progress, by id. One at a time is the usual case; more are allowed.
    private static let captures = Mutex<[String: SystemAudioCapture]>([:])
    /// The longest a capture holds, whatever is asked.
    static let maxHold = 60.0

    /// How many captures of the Mac's sound are running now (`engine.status`).
    static func running() -> Int { captures.withLock { $0.count } }

    /// `hear.start`: starts capturing the Mac's sound and answers once audio
    /// can flow, so an action after it (pressing Play) is heard from its start.
    /// Holds up to `hold` seconds; `hear.finish` takes the part it wants.
    static func start(_ p: Params) async throws -> JSON {
        guard CGPreflightScreenCaptureAccess() else {
            throw EngineError("screen_permission", "FlowShip needs the Screen Recording permission to hear the Mac's sound.")
        }
        let hold = min(maxHold, max(0.5, try p.double("hold", default: 5)))
        let excluded = Set(try (p.array("excludePids") ?? []).compactMap { $0.doubleValue.map { pid_t($0) } })
        let content: SCShareableContent
        do {
            content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        } catch {
            throw EngineError("screen_permission", "FlowShip could not reach the Mac's sound: \(error.localizedDescription)")
        }
        guard let display = content.displays.first else {
            throw EngineError("hear_failed", "No display to capture the Mac's sound with.")
        }
        let leaveOut = content.applications.filter { excluded.contains($0.processID) }
        let filter = SCContentFilter(display: display, excludingApplications: leaveOut, exceptingWindows: [])
        let config = SCStreamConfiguration()
        config.capturesAudio = true
        config.excludesCurrentProcessAudio = true
        config.sampleRate = 48_000
        config.channelCount = 2
        // The least video ScreenCaptureKit allows; the frames are dropped.
        config.width = 2
        config.height = 2
        config.minimumFrameInterval = CMTime(value: 1, timescale: 1)
        config.showsCursor = false
        config.queueDepth = 3

        let id = UUID().uuidString
        let capture = SystemAudioCapture(id: id, hold: hold)
        let stream = SCStream(filter: filter, configuration: config, delegate: capture)
        do {
            try stream.addStreamOutput(capture, type: .audio, sampleHandlerQueue: capture.queue)
            try stream.addStreamOutput(capture, type: .screen, sampleHandlerQueue: capture.frames)
            try await stream.startCapture()
        } catch {
            throw EngineError("hear_failed", "Listening to the Mac's sound did not start: \(error.localizedDescription)")
        }
        capture.stream = stream
        capture.began(at: CMClockGetTime(CMClockGetHostTimeClock()))
        captures.withLock { $0[id] = capture }
        // A capture nobody finishes ends by itself and lets go of its audio.
        Task {
            try? await Task.sleep(for: .seconds(hold + 20))
            if let left = captures.withLock({ $0.removeValue(forKey: id) }) {
                left.drop()
                try? await left.stream?.stopCapture()
            }
        }
        return ["id": .string(id), "hold": .rounded(hold, places: 2)]
    }

    /// `hear.finish`: waits until the capture has run to `from` + `seconds`
    /// (seconds since it started), stops it, and hands back that part as
    /// base64 16-bit little-endian PCM at 16 kHz.
    static func finish(_ p: Params) async throws -> JSON {
        let id = try p.string("id")
        guard let capture = captures.withLock({ $0[id] }) else {
            throw EngineError("hear_not_found", "That listening already ended.")
        }
        let seconds = min(capture.hold, max(0.1, try p.double("seconds", default: 4)))
        let from = min(capture.hold - seconds, max(0, try p.double("from", default: 0)))
        let started = Date()
        while Date().timeIntervalSince(started) < capture.hold + 15 {
            if captures.withLock({ $0[id] == nil }) {
                throw EngineError("hear_cancelled", "Listening was stopped.")
            }
            if capture.elapsed() >= from + seconds { break }
            try? await Task.sleep(for: .milliseconds(20))
        }
        captures.withLock { _ = $0.removeValue(forKey: id) }
        try? await capture.stream?.stopCapture()
        let (samples, failure) = capture.take(from: from, seconds: seconds)
        if let failure, samples.allSatisfy({ $0 == 0 }) {
            throw EngineError("hear_failed", "Listening to the Mac's sound stopped: \(failure)")
        }
        return [
            "sampleRate": .int(Int(EngineAudio.sampleRate)),
            "pcm16": .string(pcm16(samples).base64EncodedString()),
        ]
    }

    /// `hear.cancel`: stops a capture and lets go of its audio.
    static func cancel(_ p: Params) async throws -> JSON {
        let id = try p.string("id")
        if let capture = captures.withLock({ $0.removeValue(forKey: id) }) {
            capture.drop()
            try? await capture.stream?.stopCapture()
        }
        return [:]
    }

    static func pcm16(_ samples: [Float]) -> Data {
        var data = Data(capacity: samples.count * 2)
        for s in samples {
            let v = Int16(max(-32768, min(32767, (s * 32768).rounded())))
            withUnsafeBytes(of: v.littleEndian) { data.append(contentsOf: $0) }
        }
        return data
    }
}

/// Two known tones through the Mac's speakers, for `flowship --hear-test`:
/// a sine at each frequency for `seconds`, `gap` apart, quietly, with soft
/// ends so nothing clicks. Played by AVAudioEngine in a process of its own
/// (`flowship-engine tones`), so the engine that listens does not leave them
/// out as its own sound.
enum TestTones {
    static func play(hz: [Double], seconds: Double, gap: Double, volume: Double) async throws {
        let engine = AVAudioEngine()
        let player = AVAudioPlayerNode()
        let rate = engine.outputNode.outputFormat(forBus: 0).sampleRate > 0 ? engine.outputNode.outputFormat(forBus: 0).sampleRate : 48_000
        guard let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1) else {
            throw EngineError("tones_failed", "No audio format for the test tones.")
        }
        engine.attach(player)
        engine.connect(player, to: engine.mainMixerNode, format: format)
        let total = Double(hz.count) * seconds + Double(max(0, hz.count - 1)) * gap
        let frames = AVAudioFrameCount(total * rate)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames), let out = buffer.floatChannelData?[0] else {
            throw EngineError("tones_failed", "No buffer for the test tones.")
        }
        buffer.frameLength = frames
        for i in 0..<Int(frames) { out[i] = 0 }
        let ramp = 0.01 * rate
        for (n, f) in hz.enumerated() {
            let first = Int(Double(n) * (seconds + gap) * rate)
            let count = Int(seconds * rate)
            for i in 0..<count where first + i < Int(frames) {
                let edge = min(1, Double(min(i, count - 1 - i)) / ramp)
                out[first + i] = Float(volume * edge * sin(2 * .pi * f * Double(i) / rate))
            }
        }
        try engine.start()
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            player.scheduleBuffer(buffer, at: nil, options: [], completionCallbackType: .dataPlayedBack) { _ in done.resume() }
            player.play()
        }
        engine.stop()
    }
}
