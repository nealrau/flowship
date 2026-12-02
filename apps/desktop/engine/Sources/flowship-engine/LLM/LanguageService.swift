import Foundation
import FoundationModels

/// Apple Foundation Models (the on-device system model) for polish, voice
/// edits, Agent plans, and coding-task shaping. Every call uses a fresh
/// session so requests never share context, low-randomness (greedy) decoding,
/// and a hard deadline. The Rust side always has a deterministic fallback, so
/// every failure is reported with a specific code rather than retried here.
final class LanguageService: Sendable {
    static let shared = LanguageService()

    /// Rewriting dictated text must not trip on sensitive words the user
    /// actually said, so text transformations use the permissive guardrails.
    private let transformModel = SystemLanguageModel(useCase: .general, guardrails: .permissiveContentTransformations)
    private let polishPool = SessionPool(instructions: Prompts.polish)

    // MARK: Availability

    static func availability() -> (state: String, reason: String?) {
        switch SystemLanguageModel.default.availability {
        case .available:
            return ("available", nil)
        case .unavailable(let reason):
            switch reason {
            case .appleIntelligenceNotEnabled:
                return ("notEnabled", "Apple Intelligence is turned off. Turn it on in System Settings, Apple Intelligence and Siri.")
            case .modelNotReady:
                return ("notReady", "The on-device model is still downloading or getting ready.")
            case .deviceNotEligible:
                return ("unsupported", "This Mac does not support Apple Intelligence.")
            @unknown default:
                return ("unsupported", "The on-device model is unavailable (\(reason)).")
            }
        }
    }

    static var contextSize: Int { SystemLanguageModel.default.contextSize }

    func status() -> JSON {
        let (state, reason) = LanguageService.availability()
        var out: [String: JSON] = ["availability": .string(state), "contextSize": .int(LanguageService.contextSize)]
        if let reason { out["reason"] = .string(reason) }
        return .object(out)
    }

    private func requireAvailable() throws {
        let (state, reason) = LanguageService.availability()
        guard state == "available" else {
            throw EngineError("llm_unavailable", reason ?? "The on-device model is unavailable.", data: ["availability": .string(state)])
        }
    }

    /// Loads the model and prepares a polish session ahead of the next request.
    func prewarm() async {
        guard LanguageService.availability().state == "available" else { return }
        await polishPool.fill(model: transformModel)
    }

    // MARK: Polish

    func polish(_ p: Params) async throws -> JSON {
        let text = try p.string("text")
        let instructions = try p.optionalString("instructions")
        let appName = try p.optionalString("appName")
        let names = try p.stringArray("names")
        let tone = try p.optionalString("tone")
        if let tone, Prompts.toneLine(tone) == nil {
            throw EngineError.invalidParams("tone must be formal, casual, very-casual, excited, or null.")
        }
        let timeoutMs = try p.int("timeoutMs", default: 2500)
        try requireAvailable()
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return ["text": "", "latencyMs": 0] }

        let clock = ContinuousClock()
        let started = clock.now
        let session = await polishPool.take(model: transformModel)
        Task { await self.polishPool.fill(model: self.transformModel) }
        let prompt = Prompts.polishPrompt(text: trimmed, instructions: instructions, appName: appName, names: names, tone: tone)
        let options = GenerationOptions(samplingMode: .greedy, maximumResponseTokens: trimmed.count / 2 + 96)
        let raw = try await withDeadline(milliseconds: timeoutMs, onTimeout: .timeout("Polish took longer than \(timeoutMs) ms.")) {
            do {
                return try await session.respond(to: prompt, options: options).content
            } catch {
                throw LanguageService.map(error)
            }
        }
        let cleaned = try LanguageService.cleanPolish(raw, input: trimmed)
        return ["text": .string(cleaned), "latencyMs": .int((clock.now - started).milliseconds)]
    }

    static func cleanPolish(_ raw: String, input: String) throws -> String {
        var s = stripWrappers(raw)
        for label in ["Example output:", "Output:", "Cleaned text:", "Cleaned:"] where s.lowercased().hasPrefix(label.lowercased()) {
            s = String(s.dropFirst(label.count)).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        if s.count >= 2, let first = s.first, let last = s.last, (first == "\"" && last == "\"") || (first == "\u{201C}" && last == "\u{201D}"),
           input.first != "\"", input.first != "\u{201C}" {
            s = String(s.dropFirst().dropLast()).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        guard !s.isEmpty else { throw EngineError("invalid_output", "The model returned no text.") }
        // A cleanup is never much longer than what was said, and it reuses the
        // speaker's words. If not, the model answered or added content, and the
        // deterministic cleanup on the Rust side should be used instead.
        if s.count > input.count * 2 + 80 || !reusesSpeakersWords(output: s, input: input) {
            throw EngineError("invalid_output", "The model rewrote or answered the text instead of cleaning it.")
        }
        return s
    }

    /// True when most output words come from the input (exactly, as a near
    /// spelling such as a corrected name, or as digits for spoken numbers) and
    /// the output did not throw away most of a longer input.
    static func reusesSpeakersWords(output: String, input: String) -> Bool {
        let inputWords = WER.normalize(input)
        let outputWords = WER.normalize(output)
        guard !outputWords.isEmpty else { return false }
        let known = Set(inputWords)
        var novel = 0
        for word in outputWords where !known.contains(word) {
            if word.allSatisfy(\.isNumber) { continue }
            if known.contains(where: { TranscriptMerge.similarity($0, word) >= 0.6 }) { continue }
            if word.contains(where: \.isNumber), known.contains(where: { word.hasPrefix($0) }) { continue }  // "q" + "four" -> "q4"
            novel += 1
        }
        let novelShare = Double(novel) / Double(outputWords.count)
        if novel > 1 && novelShare > 0.4 { return false }
        if outputWords.count == 1 && novel == 1 { return false }
        if inputWords.count >= 10 && Double(outputWords.count) < Double(inputWords.count) * 0.3 { return false }
        // A dictated question must stay a question. New words plus a lost
        // question mark means the model answered it ("... is Paris.").
        let firstWord = inputWords.first { !leadingFillers.contains($0) }
        if let firstWord, questionStarters.contains(firstWord), novel > 0, !output.contains("?") { return false }
        return true
    }

    private static let questionStarters: Set<String> = [
        "what", "who", "whom", "whose", "where", "when", "why", "how", "which",
        "is", "are", "am", "was", "were", "can", "could", "would", "will", "shall", "should",
        "do", "does", "did", "have", "has", "may", "might",
    ]
    private static let leadingFillers: Set<String> = ["um", "uh", "er", "ah", "so", "okay", "ok", "hey", "like", "well", "oh", "and"]

    private static func stripWrappers(_ raw: String) -> String {
        var s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        for tag in ["<transcript>", "</transcript>", "<selection>", "</selection>"] {
            s = s.replacingOccurrences(of: tag, with: "")
        }
        if s.hasPrefix("```") {
            var lines = s.components(separatedBy: "\n")
            lines.removeFirst()
            if lines.last?.trimmingCharacters(in: .whitespaces).hasPrefix("```") == true { lines.removeLast() }
            s = lines.joined(separator: "\n")
        }
        return s.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    // MARK: Edit

    func edit(_ p: Params) async throws -> JSON {
        let instruction = try p.string("instruction")
        let selection = try p.string("selection")
        let appName = try p.optionalString("appName")
        let timeoutMs = try p.int("timeoutMs", default: 8000)
        try requireAvailable()
        let clock = ContinuousClock()
        let started = clock.now
        let session = LanguageModelSession(model: transformModel, instructions: Prompts.edit)
        let prompt = Prompts.editPrompt(instruction: instruction, selection: selection, appName: appName)
        let options = GenerationOptions(samplingMode: .greedy, maximumResponseTokens: max(256, selection.count + 128))
        let raw = try await withDeadline(milliseconds: timeoutMs, onTimeout: .timeout("The edit took longer than \(timeoutMs) ms.")) {
            do {
                return try await session.respond(to: prompt, options: options).content
            } catch {
                throw LanguageService.map(error)
            }
        }
        let text = LanguageService.stripWrappers(raw)
        guard !text.isEmpty else { throw EngineError("invalid_output", "The model returned no text.") }
        return ["text": .string(text), "latencyMs": .int((clock.now - started).milliseconds)]
    }

    // MARK: Plan

    func plan(_ p: Params) async throws -> JSON {
        let request = try p.string("request")
        guard let rawTools = try p.array("tools"), !rawTools.isEmpty else {
            throw EngineError.invalidParams("tools must be a non-empty array.")
        }
        var tools: [PlanTool] = []
        for item in rawTools {
            guard let o = item.objectValue, let name = o["name"]?.stringValue, !name.isEmpty else {
                throw EngineError.invalidParams("Each tool needs a non-empty name.")
            }
            if tools.contains(where: { $0.name == name }) {
                throw EngineError.invalidParams("Tool \(name) is listed twice.")
            }
            tools.append(PlanTool(
                name: name,
                description: o["description"]?.stringValue ?? "",
                parameters: o["parameters"]?.objectValue ?? ["type": "object", "properties": [:]]))
        }
        let context = try p.object("context") ?? [:]
        let timeoutMs = try p.int("timeoutMs", default: 10_000)
        let maxSteps = try p.int("maxSteps", default: 8)
        try requireAvailable()

        let clock = ContinuousClock()
        let started = clock.now
        let schema: GenerationSchema
        do {
            schema = try SchemaBuilder.planSchema(tools: tools, maxSteps: maxSteps)
        } catch {
            throw EngineError.invalidParams("Could not build a schema from the tool parameters: \(error.localizedDescription)")
        }
        let session = LanguageModelSession(model: SystemLanguageModel.default, instructions: Prompts.plan)
        let prompt = Prompts.planPrompt(request: request, tools: tools, context: context)
        let options = GenerationOptions(samplingMode: .greedy, maximumResponseTokens: 1500)
        let content = try await withDeadline(milliseconds: timeoutMs, onTimeout: .timeout("Planning took longer than \(timeoutMs) ms.")) {
            do {
                return try await session.respond(to: prompt, schema: schema, options: options).content
            } catch {
                throw LanguageService.map(error)
            }
        }
        let generated = SchemaBuilder.json(content)
        let names = Set(tools.map(\.name))
        var steps: [JSON] = []
        for step in generated["steps"]?.arrayValue ?? [] {
            guard let tool = step["tool"]?.stringValue, names.contains(tool) else {
                throw EngineError("invalid_plan", "The plan used a tool that was not offered: \(step["tool"]?.stringValue ?? "none").")
            }
            var out: [String: JSON] = [
                "title": .string(step["title"]?.stringValue ?? tool),
                "tool": .string(tool),
                "args": step["args"]?.objectValue.map { .object($0) } ?? [:],
            ]
            if let detail = step["detail"]?.stringValue, !detail.isEmpty { out["detail"] = .string(detail) }
            steps.append(.object(out))
        }
        return [
            "summary": .string(generated["summary"]?.stringValue ?? ""),
            "reasoning": .string(generated["reasoning"]?.stringValue ?? ""),
            "steps": .array(steps),
            "latencyMs": .int((clock.now - started).milliseconds),
        ]
    }

    // MARK: Shape task

    func shapeTask(_ p: Params) async throws -> JSON {
        let spoken = try p.string("spoken")
        let timeoutMs = try p.int("timeoutMs", default: 8000)
        try requireAvailable()
        let clock = ContinuousClock()
        let started = clock.now
        let schema = try SchemaBuilder.shapeTaskSchema()
        let session = LanguageModelSession(model: transformModel, instructions: Prompts.shapeTask)
        let options = GenerationOptions(samplingMode: .greedy, maximumResponseTokens: 1200)
        let prompt = "<speech>\(spoken)</speech>"
        let content = try await withDeadline(milliseconds: timeoutMs, onTimeout: .timeout("Shaping the task took longer than \(timeoutMs) ms.")) {
            do {
                return try await session.respond(to: prompt, schema: schema, options: options).content
            } catch {
                throw LanguageService.map(error)
            }
        }
        let g = SchemaBuilder.json(content)
        func list(_ key: String) -> JSON {
            .strings((g[key]?.arrayValue ?? []).compactMap { $0.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty })
        }
        return [
            "goal": .string(g["goal"]?.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""),
            "context": .string(g["context"]?.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""),
            "constraints": list("constraints"),
            "doneWhen": list("doneWhen"),
            "latencyMs": .int((clock.now - started).milliseconds),
        ]
    }

    // MARK: Errors

    /// Maps framework errors to protocol codes. macOS 27 reports
    /// LanguageModelError; macOS 26 reports LanguageModelSession.GenerationError.
    static func map(_ error: Error) -> EngineError {
        if let e = error as? EngineError { return e }
        if error is CancellationError { return .timeout() }
        if #available(macOS 27, *) {
            if let e = error as? LanguageModelError {
                switch e {
                case .guardrailViolation, .refusal:
                    return EngineError("refused", "The on-device model declined this text (safety guardrails).")
                case .contextSizeExceeded(let info):
                    return EngineError("context_exceeded", "The request is too long for the on-device model (\(info.tokenCount) of \(info.contextSize) tokens).")
                case .rateLimited:
                    return EngineError("rate_limited", "The on-device model is busy; try again shortly.")
                case .unsupportedLanguageOrLocale:
                    return EngineError("unsupported_language", "The on-device model does not support this language.")
                case .timeout:
                    return .timeout()
                default:
                    return EngineError("llm_error", e.localizedDescription)
                }
            }
            if let e = error as? LanguageModelSession.Error, e == .concurrentRequests {
                return EngineError("busy", "The on-device model is already answering a request in this session.")
            }
            if let e = error as? SystemLanguageModel.Error {
                return EngineError("llm_unavailable", e.localizedDescription)
            }
        }
        if let e = error as? LanguageModelSession.GenerationError {
            switch e {
            case .guardrailViolation, .refusal:
                return EngineError("refused", "The on-device model declined this text (safety guardrails).")
            case .exceededContextWindowSize:
                return EngineError("context_exceeded", "The request is too long for the on-device model.")
            case .rateLimited:
                return EngineError("rate_limited", "The on-device model is busy; try again shortly.")
            case .concurrentRequests:
                return EngineError("busy", "The on-device model is already answering a request in this session.")
            case .unsupportedLanguageOrLocale:
                return EngineError("unsupported_language", "The on-device model does not support this language.")
            case .assetsUnavailable:
                return EngineError("llm_unavailable", "The on-device model assets are not available.")
            default:
                return EngineError("llm_error", e.localizedDescription)
            }
        }
        return EngineError("llm_error", error.localizedDescription)
    }
}

/// Keeps one prewarmed session with fixed instructions ready, so a request
/// does not pay for processing the instructions.
actor SessionPool {
    private let instructions: String
    private var spare: LanguageModelSession?

    init(instructions: String) { self.instructions = instructions }

    func take(model: SystemLanguageModel) -> LanguageModelSession {
        if let spare {
            self.spare = nil
            return spare
        }
        return LanguageModelSession(model: model, instructions: instructions)
    }

    func fill(model: SystemLanguageModel) {
        guard spare == nil else { return }
        let session = LanguageModelSession(model: model, instructions: instructions)
        session.prewarm()
        spare = session
    }
}
