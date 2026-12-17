import AVFoundation
import Foundation

/// FlowShip's interface sounds, synthesized in code. The recipes mirror
/// packages/ui/src/sound/recipes.ts (the source of truth shared with the web
/// gallery and site) and are rendered the same way sfx.ts renders them with
/// Web Audio: band-limited oscillators, a stepped envelope per note, notes in
/// sequence, and one lowpass biquad for square waves.
enum SoundRecipes {
    enum Wave: Sendable { case square, triangle }

    struct Note: Sendable {
        let hz: Double
        let ms: Double
        var gapMs: Double = 0
    }

    struct Recipe: Sendable {
        let wave: Wave
        let gain: Double
        let lowpassHz: Double?
        let notes: [Note]
    }

    // Note frequencies (A4 = 440 Hz), as in recipes.ts.
    static let F3 = 174.61, A3 = 220.0, E5 = 659.25, G5 = 783.99
    static let C6 = 1046.5, E6 = 1318.51, G6 = 1567.98

    /// The engine plays these six. (recipes.ts also defines `tick` and `open`,
    /// which only the site and gallery use.)
    static let all: [String: Recipe] = [
        "start": Recipe(wave: .square, gain: 0.07, lowpassHz: 2600, notes: [Note(hz: G5, ms: 45), Note(hz: C6, ms: 75)]),
        "stop": Recipe(wave: .square, gain: 0.07, lowpassHz: 2600, notes: [Note(hz: C6, ms: 45), Note(hz: G5, ms: 70)]),
        "lock": Recipe(wave: .triangle, gain: 0.08, lowpassHz: nil, notes: [Note(hz: C6, ms: 35), Note(hz: E6, ms: 35), Note(hz: G6, ms: 60)]),
        "cancel": Recipe(wave: .triangle, gain: 0.10, lowpassHz: nil, notes: [Note(hz: E5, ms: 25, gapMs: 45), Note(hz: E5, ms: 25)]),
        "error": Recipe(wave: .triangle, gain: 0.16, lowpassHz: nil, notes: [Note(hz: A3, ms: 90), Note(hz: F3, ms: 120)]),
        "done": Recipe(wave: .square, gain: 0.035, lowpassHz: 3200, notes: [Note(hz: E6, ms: 30)]),
    ]

    static let names = ["start", "stop", "lock", "cancel", "error", "done"]

    /// Stepped envelope (recipes.ts ENVELOPE): 60% at 0 ms, 100% at 2 ms; then
    /// 60%, 30%, 10%, 0% at 24, 16, 8, and 0 ms before the note ends. Release
    /// steps never land earlier than 4 ms into the note, exactly like sfx.ts,
    /// and simultaneous steps resolve in insertion order like Web Audio.
    static func envelope(durationSeconds dur: Double) -> [(time: Double, level: Double)] {
        var events: [(time: Double, level: Double)] = [(0, 0), (0, 0.6), (0.002, 1.0)]
        for (before, level) in [(0.024, 0.6), (0.016, 0.3), (0.008, 0.1), (0.0, 0.0)] {
            events.append((max(0.004, dur - before), level))
        }
        return events.enumerated()
            .sorted { $0.element.time != $1.element.time ? $0.element.time < $1.element.time : $0.offset < $1.offset }
            .map(\.element)
    }

    /// Fourier coefficients of Web Audio's built-in oscillators, limited to
    /// harmonics below Nyquist. Square is scaled by about 1/1.179 (its Gibbs
    /// peak), which is how browsers normalize the built-in square wave.
    static func harmonics(_ wave: Wave, hz: Double, sampleRate: Double) -> [(n: Double, b: Double)] {
        var out: [(Double, Double)] = []
        var n = 1
        while Double(n) * hz < sampleRate / 2 {
            switch wave {
            case .square:
                out.append((Double(n), 4 / (Double.pi * Double(n)) / 1.17898))
            case .triangle:
                let sign: Double = (n / 2) % 2 == 0 ? 1 : -1
                out.append((Double(n), sign * 8 / (Double.pi * Double.pi * Double(n * n))))
            }
            n += 2
        }
        return out
    }

    static func render(_ recipe: Recipe, sampleRate fs: Double = 48_000) -> [Float] {
        let totalMs = recipe.notes.reduce(0) { $0 + $1.ms + $1.gapMs } + 12  // short tail for the filter
        var out = [Double](repeating: 0, count: Int((totalMs / 1000 * fs).rounded(.up)))
        var noteStart = 0.0
        for note in recipe.notes {
            let dur = note.ms / 1000
            let first = Int((noteStart * fs).rounded())
            let count = Int((dur * fs).rounded())
            let env = envelope(durationSeconds: dur)
            let partials = harmonics(recipe.wave, hz: note.hz, sampleRate: fs)
            for i in 0..<count where first + i < out.count {
                let t = Double(i) / fs
                var level = 0.0
                for e in env where e.time <= t { level = e.level }
                if level == 0 { continue }
                let phase = 2 * Double.pi * note.hz * t
                var v = 0.0
                for p in partials { v += p.b * sin(p.n * phase) }
                out[first + i] += v * level * recipe.gain
            }
            noteStart += dur + note.gapMs / 1000
        }
        if let cutoff = recipe.lowpassHz {
            lowpass(&out, cutoff: cutoff, qDecibels: 0.5, sampleRate: fs)
        }
        return out.map { Float($0) }
    }

    /// Web Audio's BiquadFilterNode lowpass (Audio EQ Cookbook, Q in dB).
    static func lowpass(_ x: inout [Double], cutoff: Double, qDecibels: Double, sampleRate: Double) {
        let w0 = 2 * Double.pi * cutoff / sampleRate
        let alpha = sin(w0) / (2 * pow(10, qDecibels / 20))
        let cosw = cos(w0)
        let a0 = 1 + alpha
        let b0 = (1 - cosw) / 2 / a0, b1 = (1 - cosw) / a0, b2 = (1 - cosw) / 2 / a0
        let a1 = -2 * cosw / a0, a2 = (1 - alpha) / a0
        var x1 = 0.0, x2 = 0.0, y1 = 0.0, y2 = 0.0
        for i in x.indices {
            let x0 = x[i]
            let y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2
            x2 = x1; x1 = x0; y2 = y1; y1 = y0
            x[i] = y0
        }
    }
}

/// One output engine for everything this helper plays: the interface sounds
/// and Flow's streamed voice (`VoiceOutput`). One engine means the output
/// device is opened once while FlowShip plays, not once per sound or reply,
/// and never reconfigured: the main mixer converts every source to the
/// device's own format, so no sample rate or buffer size is ever asked of it.
/// Nothing is ducked. It stops `idle` after the last use (so it does not keep
/// a Bluetooth headset or the audio hardware awake) unless a reply is
/// playing; when the output device changes (AirPods taken out) it restarts on
/// the new default at the next use, or at once while it is in use.
final class SharedOutput: @unchecked Sendable {
    static let shared = SharedOutput()
    static let idle: Duration = .seconds(20)

    private let lock = NSLock()
    let engine = AVAudioEngine()
    private var holds = 0
    private var lastUse = ContinuousClock.now
    private var idleTimer: DispatchSourceTimer?
    private var observer: NSObjectProtocol?
    private(set) var starts = 0

    private init() {
        observer = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: nil) { [weak self] _ in
            self?.deviceChanged()
        }
    }

    /// Attaches `nodes` (once) and chains them into the main mixer in `format`: nodes[0] -> nodes[1] -> ... -> mixer.
    func chain(_ nodes: [AVAudioNode], format: AVAudioFormat) {
        lock.lock()
        defer { lock.unlock() }
        for node in nodes where node.engine == nil { engine.attach(node) }
        for (i, node) in nodes.enumerated() {
            engine.disconnectNodeOutput(node)
            let next: AVAudioNode = i + 1 < nodes.count ? nodes[i + 1] : engine.mainMixerNode
            engine.connect(node, to: next, format: format)
        }
    }

    /// The output is running (started if it was not); counts as a use.
    func ready() throws {
        lock.lock()
        defer { lock.unlock() }
        lastUse = .now
        if !engine.isRunning {
            engine.prepare()
            try engine.start()
            starts += 1
            Log.debug("sound output started (\(starts))")
        }
        armIdle()
    }

    /// A reply is playing: the output stays up until `release`.
    func hold() {
        lock.lock()
        holds += 1
        lastUse = .now
        lock.unlock()
    }

    func release() {
        lock.lock()
        holds = max(0, holds - 1)
        lastUse = .now
        armIdle()
        lock.unlock()
    }

    func running() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return engine.isRunning
    }

    /// Lock held.
    private func armIdle() {
        idleTimer?.cancel()
        let timer = DispatchSource.makeTimerSource(queue: .global(qos: .utility))
        let seconds = Double(SharedOutput.idle.components.seconds)
        timer.schedule(deadline: .now() + seconds)
        timer.setEventHandler { [weak self] in self?.idleCheck() }
        idleTimer = timer
        timer.resume()
    }

    private func idleCheck() {
        lock.lock()
        defer { lock.unlock() }
        idleTimer = nil
        guard holds == 0, ContinuousClock.now - lastUse >= SharedOutput.idle else {
            if holds == 0 { armIdle() }
            return
        }
        if engine.isRunning {
            engine.pause()
            Log.debug("sound output paused (idle)")
        }
    }

    /// The output device changed: the engine stopped itself. In use (a reply playing, or used moments ago): start on
    /// the new device at once; else at the next use.
    private func deviceChanged() {
        lock.lock()
        defer { lock.unlock() }
        let inUse = holds > 0 || ContinuousClock.now - lastUse < .seconds(2)
        Log.info("sound output device changed\(inUse ? "; going on" : "")")
        guard inUse, !engine.isRunning else { return }
        engine.prepare()
        if (try? engine.start()) != nil { starts += 1 }
    }
}

/// Plays the pre-rendered sounds on the shared output (`SharedOutput`),
/// separate from the microphone so a playing sound never disturbs recording.
actor SoundPlayer {
    static let shared = SoundPlayer()

    private let format: AVAudioFormat
    private let buffers: [String: AVAudioPCMBuffer]
    private let player = AVAudioPlayerNode()
    private var connected = false

    init() {
        let format = AVAudioFormat(standardFormatWithSampleRate: 48_000, channels: 1)!
        var rendered: [String: AVAudioPCMBuffer] = [:]
        for (name, recipe) in SoundRecipes.all {
            let samples = SoundRecipes.render(recipe, sampleRate: 48_000)
            guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)) else { continue }
            buffer.frameLength = AVAudioFrameCount(samples.count)
            samples.withUnsafeBufferPointer { src in
                buffer.floatChannelData![0].update(from: src.baseAddress!, count: samples.count)
            }
            rendered[name] = buffer
        }
        self.format = format
        self.buffers = rendered
    }

    /// True once every sound is rendered (rendering happens in `init`, so the
    /// first access to `shared` at launch does the work).
    func ready() -> Bool { buffers.count == SoundRecipes.names.count }

    /// Starts the output ahead of time so the next sound plays with
    /// minimal latency (called when a session with sounds starts).
    func prepare() {
        do {
            try running()
        } catch {
            Log.info("sound output could not start: \(error.localizedDescription)")
        }
    }

    func play(_ name: String, volume: Double) throws {
        guard let buffer = buffers[name] else {
            throw EngineError.invalidParams("Unknown sound \"\(name)\". Use one of: \(SoundRecipes.names.joined(separator: ", ")).")
        }
        do {
            try running()
        } catch {
            throw EngineError("sound_error", "Could not start audio output: \(error.localizedDescription)")
        }
        player.volume = Float(max(0, min(1, volume)))
        player.scheduleBuffer(buffer, at: nil, options: .interrupts, completionHandler: nil)
        player.play()
    }

    private func running() throws {
        if !connected {
            SharedOutput.shared.chain([player], format: format)
            connected = true
        }
        try SharedOutput.shared.ready()
    }

    /// Renders every sound to `<dir>/<name>.wav` (48 kHz mono 16-bit) so the
    /// sounds can be auditioned and compared with the web versions.
    static func renderFiles(to dir: URL) throws -> [URL] {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return try SoundRecipes.names.map { name in
            let url = dir.appendingPathComponent("\(name).wav")
            try WAVWriter.write(SoundRecipes.render(SoundRecipes.all[name]!, sampleRate: 48_000), sampleRate: 48_000, to: url)
            return url
        }
    }
}
