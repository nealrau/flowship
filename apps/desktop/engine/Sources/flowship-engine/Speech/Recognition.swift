import AVFoundation
import Foundation
import Speech

/// One recognition pass over a stream of 16 kHz mono Float32 chunks, using
/// Apple's SpeechAnalyzer. Live capture and file transcription share it:
/// audio is pushed into `input` from any thread, and `finish()` returns the
/// final text once the input has ended.
///
/// Setup (model selection, context, prepare) runs concurrently with capture,
/// so capture can start immediately; chunks queue in `input` until the
/// analyzer is ready.
final class RecognitionSession: @unchecked Sendable {
    let plan: RecognitionPlan
    let contextualStrings: [String]
    let input: AsyncStream<[Float]>.Continuation
    private let inputStream: AsyncStream<[Float]>
    private let partials: Bool
    private let onPartial: (@Sendable (String) -> Void)?

    private let lock = NSLock()
    private var setupTask: Task<Running, Error>?

    private struct Running: @unchecked Sendable {
        let analyzer: SpeechAnalyzer
        let speechText: Task<String, Error>?
        let dictationText: Task<String, Error>?
        let pump: Task<Void, Never>
    }

    /// Apple documents no limit; keep the context list to a sane size.
    static let maxContextualStrings = 200

    init(plan: RecognitionPlan, contextualStrings: [String], partials: Bool, onPartial: (@Sendable (String) -> Void)?) {
        self.plan = plan
        self.contextualStrings = Array(
            contextualStrings
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
                .prefix(RecognitionSession.maxContextualStrings))
        self.partials = partials
        self.onPartial = onPartial
        (inputStream, input) = AsyncStream<[Float]>.makeStream(bufferingPolicy: .unbounded)
    }

    func start() {
        let task = Task { try await self.setup() }
        lock.withLock { setupTask = task }
    }

    private func setup() async throws -> Running {
        var modules: [any SpeechModule] = []
        var speech: SpeechTranscriber?
        var dictation: DictationTranscriber?
        if plan.useSpeech {
            let module = SpeechTranscriber(
                locale: plan.locale, transcriptionOptions: [],
                reportingOptions: partials ? [.volatileResults, .fastResults] : [],
                attributeOptions: [])
            speech = module
            modules.append(module)
        }
        if plan.useDictation {
            // Note: the .shortForm content hint suppresses final results when
            // streaming (verified on macOS 27.2.1), so no content hints here.
            let module = DictationTranscriber(
                locale: plan.locale, contentHints: [], transcriptionOptions: [.punctuation],
                reportingOptions: partials && !plan.useSpeech ? [.volatileResults] : [],
                attributeOptions: [])
            dictation = module
            modules.append(module)
        }

        let analyzer = SpeechAnalyzer(modules: modules, options: .init(priority: .userInitiated, modelRetention: .processLifetime))
        if !contextualStrings.isEmpty {
            let context = AnalysisContext()
            context.contextualStrings = [.general: contextualStrings]
            try await analyzer.setContext(context)
        }
        let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: modules)
            ?? AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true)!
        try await analyzer.prepareToAnalyze(in: format)

        // Partials come from the primary module only (SpeechTranscriber when it runs).
        let sink = partials ? onPartial : nil
        let dictationSink = speech == nil ? sink : nil
        let speechText = speech.map { module in
            Task { try await RecognitionSession.collect(module.results, partial: sink) { (String($0.text.characters), $0.isFinal) } }
        }
        let dictationText = dictation.map { module in
            Task { try await RecognitionSession.collect(module.results, partial: dictationSink) { (String($0.text.characters), $0.isFinal) } }
        }

        let (analyzerStream, analyzerInput) = AsyncStream<AnalyzerInput>.makeStream(bufferingPolicy: .unbounded)
        try await analyzer.start(inputSequence: analyzerStream)
        let source = inputStream
        let pump = Task {
            let feeder = AnalyzerFeeder(format: format)
            for await chunk in source {
                for item in feeder.inputs(for: chunk) { analyzerInput.yield(item) }
            }
            analyzerInput.finish()
        }
        return Running(analyzer: analyzer, speechText: speechText, dictationText: dictationText, pump: pump)
    }

    /// Ends the input (if not already ended), waits for the analyzer to
    /// finalize, and returns the transcript.
    func finish() async throws -> String {
        input.finish()
        guard let task = lock.withLock({ setupTask }) else { return "" }
        do {
            let running = try await task.value
            await running.pump.value
            try await running.analyzer.finalizeAndFinishThroughEndOfInput()
            let speech = try await running.speechText?.value
            let dictation = try await running.dictationText?.value
            switch (speech, dictation) {
            case let (s?, d?):
                return TranscriptMerge.merge(speech: s, dictation: d, vocabulary: contextualStrings)
            case let (s?, nil):
                return TranscriptMerge.snap(s, vocabulary: contextualStrings)
            case let (nil, d?):
                return TranscriptMerge.snap(d, vocabulary: contextualStrings)
            default:
                return ""
            }
        } catch let error as EngineError {
            throw error
        } catch {
            throw EngineError("speech_error", "Speech recognition failed: \(error.localizedDescription)")
        }
    }

    /// Stops recognition immediately and discards the result.
    func cancel() async {
        input.finish()
        guard let task = lock.withLock({ setupTask }) else { return }
        guard let running = try? await task.value else { return }
        await running.analyzer.cancelAndFinishNow()
        running.pump.cancel()
        running.speechText?.cancel()
        running.dictationText?.cancel()
    }

    /// Collects finalized segments and reports "final so far + volatile" as
    /// partial text whenever it changes.
    private static func collect<S: AsyncSequence & Sendable>(
        _ results: S,
        partial: (@Sendable (String) -> Void)?,
        extract: (S.Element) -> (String, Bool)
    ) async throws -> String {
        var finals: [String] = []
        var volatile = ""
        var lastPartial = ""
        for try await result in results {
            let (text, isFinal) = extract(result)
            if isFinal {
                finals.append(text)
                volatile = ""
            } else {
                volatile = text
            }
            if let partial {
                let current = join(finals + [volatile])
                if current != lastPartial, !current.isEmpty {
                    lastPartial = current
                    partial(current)
                }
            }
        }
        return join(finals)
    }

    static func join(_ parts: [String]) -> String {
        parts.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")
    }
}

/// Wraps 16 kHz mono Float32 chunks as AnalyzerInput in the analyzer's
/// preferred format (16 kHz mono Int16 on macOS 26 and 27).
final class AnalyzerFeeder {
    let format: AVAudioFormat
    private let converter: AVAudioConverter?

    init(format: AVAudioFormat) {
        self.format = format
        let direct = format.sampleRate == EngineAudio.sampleRate && format.channelCount == 1
            && (format.commonFormat == .pcmFormatInt16 || format.commonFormat == .pcmFormatFloat32)
        converter = direct ? nil : AVAudioConverter(from: EngineAudio.format, to: format)
    }

    func inputs(for samples: [Float]) -> [AnalyzerInput] {
        guard !samples.isEmpty else { return [] }
        if let converter {
            return convert(samples, with: converter)
        }
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(samples.count)) else { return [] }
        buffer.frameLength = AVAudioFrameCount(samples.count)
        if format.commonFormat == .pcmFormatInt16, let dst = buffer.int16ChannelData?[0] {
            for i in samples.indices {
                dst[i] = Int16(clamping: Int((max(-1, min(1, samples[i])) * 32767).rounded()))
            }
        } else if let dst = buffer.floatChannelData?[0] {
            samples.withUnsafeBufferPointer { dst.update(from: $0.baseAddress!, count: samples.count) }
        }
        return [AnalyzerInput(buffer: buffer)]
    }

    private func convert(_ samples: [Float], with converter: AVAudioConverter) -> [AnalyzerInput] {
        guard let source = AVAudioPCMBuffer(pcmFormat: EngineAudio.format, frameCapacity: AVAudioFrameCount(samples.count)) else { return [] }
        source.frameLength = AVAudioFrameCount(samples.count)
        samples.withUnsafeBufferPointer { source.floatChannelData![0].update(from: $0.baseAddress!, count: samples.count) }
        let ratio = format.sampleRate / EngineAudio.sampleRate
        let capacity = AVAudioFrameCount(Double(samples.count) * ratio + 64)
        var out: [AnalyzerInput] = []
        var supplied = false
        while let target = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: capacity) {
            var error: NSError?
            let status = converter.convert(to: target, error: &error) { _, outStatus in
                if supplied {
                    outStatus.pointee = .noDataNow
                    return nil
                }
                supplied = true
                outStatus.pointee = .haveData
                return source
            }
            if target.frameLength > 0 { out.append(AnalyzerInput(buffer: target)) }
            if status != .haveData || error != nil { break }
        }
        return out
    }
}

/// Transcribes a whole audio file through the same streaming path as live
/// capture. With `realtime`, audio is fed at 1x speed in 100 ms chunks and the
/// latency is measured from the end of input (like releasing the dictation
/// key); otherwise audio is fed as fast as possible and the latency covers the
/// whole request.
enum FileTranscription {
    struct Outcome: Sendable {
        let text: String
        let latencyMs: Int
        let audioSeconds: Double
        let plan: RecognitionPlan
    }

    static func run(url: URL, plan: RecognitionPlan, contextualStrings: [String], agc: Bool, realtime: Bool) async throws -> Outcome {
        let clock = ContinuousClock()
        let started = clock.now
        var samples = try AudioFileReader.read(url)
        if agc {
            var gain = AutoGain()
            gain.process(&samples)
        }
        let session = RecognitionSession(plan: plan, contextualStrings: contextualStrings, partials: false, onPartial: nil)
        session.start()
        let chunk = 1_600  // 100 ms
        var endOfInput = started
        if realtime {
            let feedStart = clock.now
            var k = 0
            for i in stride(from: 0, to: samples.count, by: chunk) {
                session.input.yield(Array(samples[i..<min(i + chunk, samples.count)]))
                k += 1
                try await Task.sleep(until: feedStart + .milliseconds(100 * k), clock: clock)
            }
            endOfInput = clock.now
        } else {
            for i in stride(from: 0, to: samples.count, by: chunk) {
                session.input.yield(Array(samples[i..<min(i + chunk, samples.count)]))
            }
        }
        let text = try await session.finish()
        let elapsed = clock.now - (realtime ? endOfInput : started)
        return Outcome(
            text: text,
            latencyMs: Int(elapsed.components.seconds * 1000 + elapsed.components.attoseconds / 1_000_000_000_000_000),
            audioSeconds: Double(samples.count) / EngineAudio.sampleRate,
            plan: plan)
    }
}

extension Duration {
    var milliseconds: Int {
        Int(components.seconds * 1000 + components.attoseconds / 1_000_000_000_000_000)
    }
}
