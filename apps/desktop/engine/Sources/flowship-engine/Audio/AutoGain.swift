import Foundation

/// Gentle automatic gain for quiet or whispered speech, applied to the 16 kHz
/// mono signal before recognition and before the WAV is written.
///
/// Approach (documented in docs/engine-protocol.md, "Automatic gain"):
/// - Work in 10 ms blocks. Track a noise floor (falls fast, rises 2 dB/s) and
///   call a block "speech" when it is at least 9 dB above the floor and above
///   -62 dBFS.
/// - Follow the speech level with a fast-attack, slow-release envelope, and
///   aim it at -20 dBFS RMS. Gain only ever lifts (0 to +20 dB); loud speech
///   is left alone. The lift is also capped so the noise floor never rises
///   above -50 dBFS, which keeps silence from turning into hiss.
/// - Gain moves slowly (6 dB/s up, 30 dB/s down) except for the first 300 ms
///   of speech, where it may rise at 40 dB/s so short whispered utterances get
///   help from the first word. It holds during pauses (no pumping).
/// - Gain is ramped sample by sample inside each block, and a soft limiter
///   above 0.8 full scale guarantees the output never clips.
struct AutoGain {
    var targetDb: Float = -20
    var maxGainDb: Float = 20
    var noiseCeilingDb: Float = -50
    var speechGateDb: Float = -62
    var speechAboveNoiseDb: Float = 9

    private(set) var gainDb: Float = 0
    private var noiseFloorDb: Float = -70
    private var speechLevelDb: Float?
    private var speechMs: Float = 0

    private static let block = 160  // 10 ms at 16 kHz

    /// Processes samples in place. Samples that do not fill a whole 10 ms block
    /// are processed with the current gain and the block statistics are
    /// carried over, so output length always equals input length.
    mutating func process(_ samples: inout [Float]) {
        guard !samples.isEmpty else { return }
        var start = 0
        while start < samples.count {
            let end = min(start + AutoGain.block, samples.count)
            processBlock(&samples, start, end, full: end - start == AutoGain.block)
            start = end
        }
    }

    private mutating func processBlock(_ x: inout [Float], _ start: Int, _ end: Int, full: Bool) {
        let n = end - start
        var sumSquares: Float = 0
        var peak: Float = 0
        for i in start..<end {
            let v = x[i]
            sumSquares += v * v
            peak = max(peak, abs(v))
        }
        let rms = (sumSquares / Float(n)).squareRoot()
        let levelDb = 20 * log10(max(rms, 1e-9))
        let previousGainDb = gainDb

        if full {
            // Noise floor: falls quickly to quiet blocks, creeps up slowly.
            if levelDb < noiseFloorDb {
                noiseFloorDb += (levelDb - noiseFloorDb) * 0.3
            } else {
                noiseFloorDb += 0.02
            }
            noiseFloorDb = max(-96, min(-25, noiseFloorDb))

            let isSpeech = levelDb > max(speechGateDb, noiseFloorDb + speechAboveNoiseDb)
            if isSpeech {
                speechMs += 10
                if let current = speechLevelDb {
                    let k: Float = levelDb > current ? 0.25 : 0.02
                    speechLevelDb = current + (levelDb - current) * k
                } else {
                    speechLevelDb = levelDb
                }
                var desired = targetDb - (speechLevelDb ?? targetDb)
                desired = min(desired, noiseCeilingDb - noiseFloorDb)
                desired = max(0, min(maxGainDb, desired))
                let rise: Float = speechMs <= 300 ? 0.40 : 0.06   // dB per 10 ms
                let fall: Float = 0.30
                if desired > gainDb {
                    gainDb = min(desired, gainDb + rise)
                } else {
                    gainDb = max(desired, gainDb - fall)
                }
            }
            // Peak protection: never let a block's peak exceed 0.9 after gain.
            let peakAfter = peak * pow(10, gainDb / 20)
            if peakAfter > 0.9, peak > 0 {
                gainDb = max(0, 20 * log10(0.9 / peak))
            }
        }

        // Ramp from the previous gain to the new one across the block.
        let g0 = pow(10, previousGainDb / 20)
        let g1 = pow(10, gainDb / 20)
        if g0 == 1, g1 == 1 {
            for i in start..<end { x[i] = AutoGain.softLimit(x[i]) }
            return
        }
        let step = (g1 - g0) / Float(n)
        var g = g0
        for i in start..<end {
            g += step
            x[i] = AutoGain.softLimit(x[i] * g)
        }
    }

    /// Identity below 0.8; above it, a tanh knee that approaches but never
    /// reaches 1.0.
    @inline(__always)
    static func softLimit(_ v: Float) -> Float {
        let a = abs(v)
        if a <= 0.8 { return v }
        let limited = 0.8 + 0.2 * tanh((a - 0.8) / 0.2)
        return v < 0 ? -limited : limited
    }
}

/// Produces the `level` events: about 30 per second, from the signal before
/// automatic gain so the meter reflects how loud the speaker really is.
///
/// - `rms`: RMS in dBFS mapped from -60..0 dB to 0..1, smoothed with a fast
///   attack and a slower release (a meter that looks alive, never jumpy).
/// - `peak`: the window's absolute sample peak, linear 0..1, not smoothed.
struct LevelMeter {
    private static let window = 533  // 16000 / 30
    private var sumSquares: Double = 0
    private var peak: Float = 0
    private var count = 0
    private var smoothed: Double = 0

    /// Feeds samples; calls `emit(rms, peak)` once per completed window.
    mutating func feed(_ samples: [Float], emit: (Double, Double) -> Void) {
        for s in samples {
            sumSquares += Double(s * s)
            peak = max(peak, abs(s))
            count += 1
            if count == LevelMeter.window {
                let rms = (sumSquares / Double(count)).squareRoot()
                let db = 20 * log10(max(rms, 1e-9))
                let level = max(0, min(1, (db + 60) / 60))
                let k = level > smoothed ? 0.6 : 0.25
                smoothed += (level - smoothed) * k
                emit(smoothed, Double(peak))
                sumSquares = 0
                peak = 0
                count = 0
            }
        }
    }
}
