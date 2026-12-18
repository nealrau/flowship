import Foundation

/// Command-line modes for tests and benchmarks (outside the JSON protocol).
/// Human-readable output goes to stdout here.
enum CLI {
    static let usage = """
        flowship-engine \(EngineInfo.version): FlowShip's speech, sound, and on-device model helper.

        Usage:
          flowship-engine                    Serve the JSON-lines protocol on stdio (see docs/engine-protocol.md).
          flowship-engine selftest <audio> [--locale en-US] [--context "Ashlee,FlowShip"]
                                   [--transcriber hybrid|speech|dictation] [--agc] [--realtime]
          flowship-engine bench <dir> [--transcriber hybrid|speech|dictation|all] [--no-context]
                                   [--context "a,b"] [--agc] [--realtime] [--locale en-US]
          flowship-engine polish "<text>" [--tone formal|casual|very-casual|excited] [--names "A,B"]
                                   [--app Slack] [--instructions "..."] [--timeout 2500]
          flowship-engine sounds <dir>      Render the interface sounds to WAV files.
          flowship-engine voice <file.wav> "<text>" [--rate 1.2] [--pitch 1] [--volume 1] [--any-voice]
                                            Render the Mac voice to a WAV file without playing it, as
                                            voice.speak would say it. --any-voice lets a compact voice
                                            stand in when no Enhanced or Premium voice is installed.
          flowship-engine tones <hz> [<hz> ...] [--seconds 0.5] [--gap 0.4] [--volume 0.12]
                                            Play sine tones through the speakers with AVAudioEngine, one
                                            after another, for `flowship --hear-test`.
          flowship-engine --version

        Feeding: by default audio is fed as fast as possible and latency covers the whole
        request. --realtime feeds audio at 1x speed and measures from end of input to final
        text, like releasing the dictation key. --agc applies the capture path's automatic gain.
        """

    static func run(_ args: [String]) -> Never {
        signal(SIGPIPE, SIG_IGN)
        Task {
            let code = await main(args)
            exit(code)
        }
        dispatchMain()
    }

    private static func main(_ args: [String]) async -> Int32 {
        guard let command = args.first else { print(usage); return 0 }
        let rest = Array(args.dropFirst())
        switch command {
        case "--version", "-v", "version":
            print(EngineInfo.version)
            return 0
        case "--help", "-h", "help":
            print(usage)
            return 0
        case "selfcheck":
            return selfcheck()
        case "selftest":
            return await selftest(Arguments(rest))
        case "bench":
            return await bench(Arguments(rest))
        case "polish":
            return await polish(Arguments(rest))
        case "sounds":
            return sounds(Arguments(rest))
        case "voice":
            return await voice(Arguments(rest))
        case "tones":
            return await tones(Arguments(rest))
        default:
            printError("unknown command \"\(command)\"\n\n\(usage)")
            return 2
        }
    }

    // MARK: tones

    private static func tones(_ a: Arguments) async -> Int32 {
        let hz = a.positional.compactMap(Double.init).filter { $0 >= 20 && $0 <= 8000 }
        guard !hz.isEmpty else {
            printError("tones needs one or more frequencies in Hz")
            return 2
        }
        let seconds = min(5, max(0.1, Double(a.value("seconds") ?? "") ?? 0.5))
        let gap = min(5, max(0, Double(a.value("gap") ?? "") ?? 0.4))
        let volume = min(0.5, max(0.01, Double(a.value("volume") ?? "") ?? 0.12))
        do {
            try await TestTones.play(hz: hz, seconds: seconds, gap: gap, volume: volume)
            return 0
        } catch {
            printError("\(error)")
            return 1
        }
    }

    // MARK: selfcheck

    /// The pure audio rules, checked without a microphone: which device a recording uses and when a running
    /// microphone moves (`AudioDevices.choose`, `moveTo`). Exit 0 when every check holds.
    private static func selfcheck() -> Int32 {
        typealias D = AudioDevices.Device
        let builtIn = D(audioID: 77, uid: "BuiltInMic", name: "MacBook Pro Microphone", transport: "builtIn", isDefault: false)
        let pods = D(audioID: 88, uid: "pods", name: "Eggpods", transport: "bluetooth", isDefault: true)
        let usb = D(audioID: 90, uid: "usb", name: "USB Mic", transport: "usb", isDefault: false)
        func def(_ d: D) -> D { D(audioID: d.audioID, uid: d.uid, name: d.name, transport: d.transport, isDefault: true) }
        func off(_ d: D) -> D { D(audioID: d.audioID, uid: d.uid, name: d.name, transport: d.transport, isDefault: false) }
        var results: [Bool] = []
        func check(_ ok: Bool, _ what: String) {
            print("\(ok ? "ok  " : "FAIL") \(what)")
            results.append(ok)
        }
        check(AudioDevices.choose(explicit: nil, from: [builtIn, pods])?.audioID == 77, "AirPods are the default input: the built-in microphone is used, so music keeps its quality")
        check(AudioDevices.choose(explicit: nil, from: [def(builtIn), off(pods)])?.audioID == 77, "the built-in microphone is the default: it is used")
        check(AudioDevices.choose(explicit: nil, from: [builtIn, off(pods), def(usb)])?.audioID == 90, "a USB microphone is the default: it is used")
        check(AudioDevices.choose(explicit: "pods", from: [builtIn, pods])?.audioID == 88, "the person chose the AirPods: their choice is kept")
        check(AudioDevices.choose(explicit: nil, from: [pods])?.audioID == 88, "only a headset: it is used")
        check(AudioDevices.choose(explicit: "gone", from: [def(builtIn)])?.audioID == 77, "a chosen microphone that is gone: the default")
        check(AudioDevices.choose(explicit: nil, from: []) == nil, "no microphone: none")
        check(AudioDevices.moveTo(current: 77, explicit: nil, inputs: [off(builtIn), pods]) == nil, "AirPods put in mid-task: the microphone stays on the built-in one, no reopen")
        check(AudioDevices.moveTo(current: 77, explicit: nil, inputs: [def(builtIn)]) == nil, "AirPods taken out mid-task: it stays, no reopen")
        check(AudioDevices.moveTo(current: 77, explicit: nil, inputs: [builtIn, def(usb)])?.audioID == 90, "a USB microphone becomes the default: it moves there")
        check(AudioDevices.moveTo(current: 90, explicit: nil, inputs: [def(builtIn)])?.audioID == 77, "the USB microphone unplugged: it moves to the built-in one")
        let failed = results.filter { !$0 }.count
        print(failed == 0 ? "RESULT PASS" : "RESULT FAIL (\(failed))")
        return failed == 0 ? 0 : 1
    }

    // MARK: selftest

    private static func selftest(_ a: Arguments) async -> Int32 {
        guard let path = a.positional.first else {
            printError("selftest needs an audio file")
            return 2
        }
        do {
            let context = a.list("context")
            let plan = try await SpeechCatalog.shared.plan(
                locale: a.value("locale") ?? "en-US",
                choice: try TranscriberChoice(param: a.value("transcriber")),
                hasContext: !context.isEmpty)
            let outcome = try await FileTranscription.run(
                url: URL(fileURLWithPath: path), plan: plan, contextualStrings: context,
                agc: a.flag("agc"), realtime: a.flag("realtime"))
            print("transcript: \(outcome.text)")
            let mode = a.flag("realtime") ? "end of input to final text, realtime feed" : "whole request, fast feed"
            print("latency: \(outcome.latencyMs) ms (\(mode)); transcriber \(plan.label); locale \(plan.localeID); audio \(String(format: "%.2f", outcome.audioSeconds)) s")
            return 0
        } catch {
            printError("\(error)")
            return 1
        }
    }

    // MARK: bench

    private struct Fixture {
        let name: String
        let audio: URL
        let reference: String
        let locale: String
        let context: [String]
    }

    private struct Row {
        let fixture: Fixture
        let counts: WER.Counts?
        let latencyMs: Int?
        let hypothesis: String
        let note: String?
    }

    private static func bench(_ a: Arguments) async -> Int32 {
        guard let dirPath = a.positional.first else {
            printError("bench needs a fixtures directory")
            return 2
        }
        let dir = URL(fileURLWithPath: dirPath, isDirectory: true)
        let fixtures: [Fixture]
        do {
            fixtures = try loadFixtures(dir, defaultLocale: a.value("locale") ?? "en-US",
                                        extraContext: a.list("context"), useContext: !a.flag("no-context"))
        } catch {
            printError("\(error)")
            return 1
        }
        guard !fixtures.isEmpty else {
            printError("no <name>.wav with a matching <name>.txt in \(dir.path)")
            return 1
        }
        let choices: [TranscriberChoice]
        switch a.value("transcriber") ?? "hybrid" {
        case "all": choices = [.speech, .dictation, .hybrid]
        case let other:
            guard let c = TranscriberChoice(rawValue: other) else {
                printError("--transcriber must be hybrid, speech, dictation, or all")
                return 2
            }
            choices = [c]
        }
        let agc = a.flag("agc"), realtime = a.flag("realtime"), useContext = !a.flag("no-context")
        var summaries: [String] = []
        for choice in choices {
            let config = "transcriber \(choice.rawValue), context \(useContext ? "on" : "off"), \(realtime ? "realtime feed (latency = end of input to final text)" : "fast feed (latency = whole request)"), agc \(agc ? "on" : "off")"
            print("== \(config)")
            var rows: [Row] = []
            for f in fixtures {
                let row = await runFixture(f, choice: choice, agc: agc, realtime: realtime)
                rows.append(row)
                printRow(row)
            }
            let summary = summarize(rows, label: choice.rawValue)
            print(summary)
            print("")
            summaries.append(summary)
        }
        if summaries.count > 1 {
            print("== comparison")
            summaries.forEach { print($0) }
        }
        return 0
    }

    private static func loadFixtures(_ dir: URL, defaultLocale: String, extraContext: [String], useContext: Bool) throws -> [Fixture] {
        let files = try FileManager.default.contentsOfDirectory(atPath: dir.path).sorted()
        var out: [Fixture] = []
        for file in files where file.hasSuffix(".wav") {
            let name = String(file.dropLast(4))
            let refURL = dir.appendingPathComponent("\(name).txt")
            guard let reference = try? String(contentsOf: refURL, encoding: .utf8) else { continue }
            // "08-spanish.es-ES" -> locale es-ES
            var locale = defaultLocale
            if let dot = name.lastIndex(of: "."), name[name.index(after: dot)...].contains("-") {
                locale = String(name[name.index(after: dot)...])
            }
            var context = extraContext
            if useContext, let ctx = try? String(contentsOf: dir.appendingPathComponent("\(name).context"), encoding: .utf8) {
                context += ctx.split(whereSeparator: { $0 == "," || $0.isNewline })
                    .map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
            }
            out.append(Fixture(name: name, audio: dir.appendingPathComponent(file),
                               reference: reference.trimmingCharacters(in: .whitespacesAndNewlines),
                               locale: locale, context: useContext ? context : []))
        }
        return out
    }

    private static func runFixture(_ f: Fixture, choice: TranscriberChoice, agc: Bool, realtime: Bool) async -> Row {
        do {
            let plan = try await SpeechCatalog.shared.plan(locale: f.locale, choice: choice, hasContext: !f.context.isEmpty)
            let outcome = try await FileTranscription.run(url: f.audio, plan: plan, contextualStrings: f.context, agc: agc, realtime: realtime)
            let counts = WER.compute(reference: f.reference, hypothesis: outcome.text)
            let note = plan.label != choice.rawValue && !(choice == .hybrid && plan.label == "speech" && f.context.isEmpty)
                ? "ran \(plan.label)" : nil
            return Row(fixture: f, counts: counts, latencyMs: outcome.latencyMs, hypothesis: outcome.text, note: note)
        } catch let e as EngineError where e.code == "locale_not_installed" || e.code == "locale_unsupported" {
            return Row(fixture: f, counts: nil, latencyMs: nil, hypothesis: "", note: "SKIPPED: \(e.message)")
        } catch {
            return Row(fixture: f, counts: nil, latencyMs: nil, hypothesis: "", note: "FAILED: \(error)")
        }
    }

    private static func printRow(_ row: Row) {
        let name = row.fixture.name.padding(toLength: 28, withPad: " ", startingAt: 0)
        guard let c = row.counts, let ms = row.latencyMs else {
            print("\(name) \(row.fixture.locale)  \(row.note ?? "")")
            return
        }
        let wer = String(format: "%5.1f%%", c.rate * 100)
        let detail = "(\(c.errors)/\(c.referenceWords): S\(c.substitutions) D\(c.deletions) I\(c.insertions))"
        print("\(name) \(row.fixture.locale)  WER \(wer) \(detail.padding(toLength: 22, withPad: " ", startingAt: 0)) \(String(format: "%5d", ms)) ms\(row.note.map { "  [\($0)]" } ?? "")")
        print("    ref: \(row.fixture.reference)")
        print("    hyp: \(row.hypothesis)")
    }

    private static func summarize(_ rows: [Row], label: String) -> String {
        let done = rows.filter { $0.counts != nil }
        let skipped = rows.count - done.count
        let total = done.compactMap(\.counts).reduce(WER.Counts(), +)
        let latencies = done.compactMap(\.latencyMs).sorted()
        let mean = latencies.isEmpty ? 0 : latencies.reduce(0, +) / latencies.count
        let median = latencies.isEmpty ? 0 : latencies[latencies.count / 2]
        return "summary [\(label)]: \(done.count) files" + (skipped > 0 ? ", \(skipped) skipped" : "")
            + "; \(total.referenceWords) words, \(total.errors) errors (S\(total.substitutions) D\(total.deletions) I\(total.insertions))"
            + "; WER \(String(format: "%.1f", total.rate * 100))%"
            + "; latency mean \(mean) ms, median \(median) ms, max \(latencies.last ?? 0) ms"
    }

    // MARK: polish

    private static func polish(_ a: Arguments) async -> Int32 {
        guard let text = a.positional.first else {
            printError("polish needs the text to clean, in quotes")
            return 2
        }
        var params: [String: JSON] = ["text": .string(text)]
        if let tone = a.value("tone") { params["tone"] = .string(tone) }
        if let app = a.value("app") { params["appName"] = .string(app) }
        if let instructions = a.value("instructions") { params["instructions"] = .string(instructions) }
        if let timeout = a.value("timeout"), let ms = Int(timeout) { params["timeoutMs"] = .int(ms) }
        let names = a.list("names")
        if !names.isEmpty { params["names"] = .strings(names) }
        let clock = ContinuousClock()
        let started = clock.now
        do {
            let result = try await LanguageService.shared.polish(Params(params))
            print("input:   \(text)")
            print("output:  \(result["text"]?.stringValue ?? "")")
            print("latency: \(result["latencyMs"].flatMap(\.doubleValue).map { Int($0) } ?? 0) ms (model), \((clock.now - started).milliseconds) ms (total)")
            return 0
        } catch {
            print("input:   \(text)")
            printError("\(error)")
            return 1
        }
    }

    // MARK: sounds

    private static func sounds(_ a: Arguments) -> Int32 {
        guard let dir = a.positional.first else {
            printError("sounds needs an output directory")
            return 2
        }
        do {
            for url in try SoundPlayer.renderFiles(to: URL(fileURLWithPath: dir, isDirectory: true)) {
                let name = url.deletingPathExtension().lastPathComponent
                let samples = SoundRecipes.render(SoundRecipes.all[name]!, sampleRate: 48_000)
                let peak = samples.map { abs($0) }.max() ?? 0
                print("\(url.path)  \(samples.count * 1000 / 48_000) ms  peak \(String(format: "%.3f", peak))")
            }
            return 0
        } catch {
            printError("\(error)")
            return 1
        }
    }

    // MARK: voice

    private static func voice(_ a: Arguments) async -> Int32 {
        guard a.positional.count >= 2 else {
            printError("voice needs an output file and the text to say")
            return 2
        }
        let number = { (key: String) in a.value(key).flatMap(Double.init) ?? 1 }
        do {
            let made = try await VoiceOutput.render(a.positional[1], pace: number("rate"), pitch: number("pitch"), volume: number("volume"), anyVoice: a.flag("any-voice"))
            try WAVWriter.write(made.samples, sampleRate: UInt32(made.sampleRate), to: URL(fileURLWithPath: a.positional[0]))
            let peak = made.samples.map { abs($0) }.max() ?? 0
            print("\(a.positional[0])  \(made.voice)  \(String(format: "%.2f", Double(made.samples.count) / made.sampleRate)) s  peak \(String(format: "%.3f", peak))")
            return 0
        } catch {
            printError("\(error)")
            return 1
        }
    }

    private static func printError(_ message: String) {
        _ = FD.writeAll(2, "error: \(message)\n")
    }
}

/// Minimal argument parsing: positionals, `--flag`, `--key value`, `--key=value`.
struct Arguments {
    private(set) var positional: [String] = []
    private var values: [String: String] = [:]
    private var flags: Set<String> = []
    private static let valued: Set<String> = ["locale", "context", "transcriber", "tone", "names", "app", "instructions", "timeout", "rate", "pitch", "volume", "seconds", "gap"]

    init(_ args: [String]) {
        var i = 0
        while i < args.count {
            let a = args[i]
            if a.hasPrefix("--") {
                let key = String(a.dropFirst(2))
                if let eq = key.firstIndex(of: "=") {
                    values[String(key[..<eq])] = String(key[key.index(after: eq)...])
                } else if Arguments.valued.contains(key), i + 1 < args.count {
                    values[key] = args[i + 1]
                    i += 1
                } else {
                    flags.insert(key)
                }
            } else {
                positional.append(a)
            }
            i += 1
        }
    }

    func value(_ key: String) -> String? { values[key] }
    func flag(_ key: String) -> Bool { flags.contains(key) }
    func list(_ key: String) -> [String] {
        (values[key] ?? "").split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }
}
