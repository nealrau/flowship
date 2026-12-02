import AVFoundation

/// The engine's internal audio format: 16 kHz, mono, Float32. Everything is
/// converted to this once (capture, files), then gain, metering, the WAV
/// writer, and the recognizer all work on plain `[Float]` chunks.
enum EngineAudio {
    static let sampleRate: Double = 16_000
    static let format = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: sampleRate, channels: 1, interleaved: false)!
}

/// Converts any PCM input (any rate, any channel count) to 16 kHz mono Float32.
/// Multichannel input is downmixed. Not thread-safe: one owner at a time.
final class Resampler {
    let inputFormat: AVAudioFormat
    private let converter: AVAudioConverter?
    private let ratio: Double

    init?(from inputFormat: AVAudioFormat) {
        guard inputFormat.sampleRate > 0, inputFormat.channelCount > 0 else { return nil }
        self.inputFormat = inputFormat
        ratio = EngineAudio.sampleRate / inputFormat.sampleRate
        let passthrough = inputFormat.commonFormat == .pcmFormatFloat32
            && inputFormat.sampleRate == EngineAudio.sampleRate
            && inputFormat.channelCount == 1
        if passthrough {
            converter = nil
        } else {
            guard let c = AVAudioConverter(from: inputFormat, to: EngineAudio.format) else { return nil }
            c.downmix = true
            c.sampleRateConverterQuality = AVAudioQuality.high.rawValue
            converter = c
        }
    }

    func convert(_ buffer: AVAudioPCMBuffer) -> [Float] {
        guard buffer.frameLength > 0 else { return [] }
        guard let converter else {
            guard let ch = buffer.floatChannelData else { return [] }
            return Array(UnsafeBufferPointer(start: ch[0], count: Int(buffer.frameLength)))
        }
        return pull(converter, input: buffer, endOfStream: false)
    }

    /// Drains samples still held inside the converter's filter. Call once at the end.
    func flush() -> [Float] {
        guard let converter else { return [] }
        return pull(converter, input: nil, endOfStream: true)
    }

    private func pull(_ converter: AVAudioConverter, input: AVAudioPCMBuffer?, endOfStream: Bool) -> [Float] {
        let inFrames = Double(input?.frameLength ?? 0)
        let capacity = AVAudioFrameCount(max(256, (inFrames * ratio).rounded(.up) + 64))
        var out: [Float] = []
        var supplied = false
        while true {
            guard let buffer = AVAudioPCMBuffer(pcmFormat: EngineAudio.format, frameCapacity: capacity) else { break }
            var error: NSError?
            let status = converter.convert(to: buffer, error: &error) { _, outStatus in
                if let input, !supplied {
                    supplied = true
                    outStatus.pointee = .haveData
                    return input
                }
                outStatus.pointee = endOfStream ? .endOfStream : .noDataNow
                return nil
            }
            if let ch = buffer.floatChannelData, buffer.frameLength > 0 {
                out.append(contentsOf: UnsafeBufferPointer(start: ch[0], count: Int(buffer.frameLength)))
            }
            // .haveData means the output buffer filled up and more may be waiting.
            if status != .haveData || error != nil { break }
        }
        return out
    }
}

/// Reads an audio file (WAV, AIFF, CAF, M4A: anything AVAudioFile opens) as
/// 16 kHz mono Float32 samples.
enum AudioFileReader {
    static func read(_ url: URL) throws -> [Float] {
        let file: AVAudioFile
        do {
            file = try AVAudioFile(forReading: url)
        } catch {
            throw EngineError("audio_file_error", "Could not open audio file: \(error.localizedDescription)")
        }
        guard let resampler = Resampler(from: file.processingFormat) else {
            throw EngineError("audio_file_error", "Unsupported audio format: \(file.processingFormat).")
        }
        let chunk: AVAudioFrameCount = 32_768
        guard let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: chunk) else {
            throw EngineError("audio_file_error", "Could not allocate an audio buffer.")
        }
        var samples: [Float] = []
        samples.reserveCapacity(Int(Double(file.length) * EngineAudio.sampleRate / file.processingFormat.sampleRate) + 1024)
        while file.framePosition < file.length {
            do {
                try file.read(into: buffer, frameCount: chunk)
            } catch {
                throw EngineError("audio_file_error", "Could not read audio file: \(error.localizedDescription)")
            }
            if buffer.frameLength == 0 { break }
            samples.append(contentsOf: resampler.convert(buffer))
        }
        samples.append(contentsOf: resampler.flush())
        return samples
    }
}
