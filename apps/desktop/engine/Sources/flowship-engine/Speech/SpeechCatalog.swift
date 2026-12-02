import Foundation
import Speech

/// Which Apple transcriber(s) a session runs.
///
/// - `speech`: SpeechTranscriber, the newer model. Best general accuracy and
///   punctuation, but it ignores AnalysisContext.contextualStrings (verified on
///   macOS 27.2.1: output is byte-identical with and without them).
/// - `dictation`: DictationTranscriber, the older dictation model. It honors
///   contextualStrings (names and terms come out spelled as given).
/// - `hybrid` (default): both run on the same audio in one SpeechAnalyzer.
///   The SpeechTranscriber text is the base and the contextual-string hits
///   from DictationTranscriber are spliced into it (see TranscriptMerge).
///   With no contextual strings, hybrid runs SpeechTranscriber alone.
enum TranscriberChoice: String, Sendable {
    case hybrid, speech, dictation

    init(param: String?) throws {
        guard let param else { self = .hybrid; return }
        guard let v = TranscriberChoice(rawValue: param) else {
            throw EngineError.invalidParams("transcriber must be \"hybrid\", \"speech\", or \"dictation\".")
        }
        self = v
    }
}

/// A resolved plan: which locale and which modules a recognition session uses.
struct RecognitionPlan: Sendable {
    let locale: Locale
    let localeID: String
    let useSpeech: Bool
    let useDictation: Bool

    var label: String {
        switch (useSpeech, useDictation) {
        case (true, true): return "hybrid"
        case (false, true): return "dictation"
        default: return "speech"
        }
    }
}

/// Caches the installed and supported locales of both transcribers. The lists
/// come from XPC calls, so they are fetched once and refreshed on demand.
actor SpeechCatalog {
    static let shared = SpeechCatalog()

    struct Snapshot: Sendable {
        var speechInstalled: [String]
        var speechSupported: [String]
        var dictationInstalled: [String]
        var dictationSupported: [String]

        var installed: [String] { Array(Set(speechInstalled + dictationInstalled)).sorted() }
        var supported: [String] { Array(Set(speechSupported + dictationSupported)).sorted() }

        var json: JSON {
            [
                "installedLocales": .strings(installed),
                "supportedLocales": .strings(supported),
                "defaultTranscriber": "hybrid",
                "speechTranscriber": [
                    "installedLocales": .strings(speechInstalled),
                    "supportedLocales": .strings(speechSupported),
                ],
                "dictationTranscriber": [
                    "installedLocales": .strings(dictationInstalled),
                    "supportedLocales": .strings(dictationSupported),
                ],
            ]
        }
    }

    private var cached: Snapshot?

    func snapshot(refresh: Bool = false) async -> Snapshot {
        if let cached, !refresh { return cached }
        async let si = SpeechTranscriber.installedLocales
        async let ss = SpeechTranscriber.supportedLocales
        async let di = DictationTranscriber.installedLocales
        async let ds = DictationTranscriber.supportedLocales
        let ids: ([Locale]) -> [String] = { Array(Set($0.map(SpeechCatalog.id))).sorted() }
        let snap = Snapshot(
            speechInstalled: ids(await si), speechSupported: ids(await ss),
            dictationInstalled: ids(await di), dictationSupported: ids(await ds))
        cached = snap
        return snap
    }

    /// BCP 47 identifier without extensions, for example "en-US".
    nonisolated static func id(_ locale: Locale) -> String {
        let language = locale.language.languageCode?.identifier ?? locale.identifier
        if let region = locale.region?.identifier { return "\(language)-\(region)" }
        return language
    }

    /// Resolves "auto" or a locale identifier plus a transcriber choice into a
    /// plan, falling back to whichever transcriber has the locale installed.
    func plan(locale requested: String, choice: TranscriberChoice, hasContext: Bool) async throws -> RecognitionPlan {
        var snap = await snapshot()
        var resolved = resolve(requested, in: snap)
        if resolved == nil {
            // A locale may have been installed since the cache was filled.
            snap = await snapshot(refresh: true)
            resolved = resolve(requested, in: snap)
        }
        guard let localeID = resolved else {
            let wanted = requested == "auto" ? SpeechCatalog.id(Locale.current) : requested
            let normalized = SpeechCatalog.id(Locale(identifier: wanted))
            if snap.supported.contains(normalized) {
                throw EngineError(
                    "locale_not_installed",
                    "Speech recognition for \(normalized) is supported but not installed. Call speech.install first.",
                    data: ["locale": .string(normalized)])
            }
            throw EngineError("locale_unsupported", "Apple speech recognition does not support \(normalized).",
                              data: ["locale": .string(normalized)])
        }
        let speechOK = snap.speechInstalled.contains(localeID)
        let dictationOK = snap.dictationInstalled.contains(localeID)
        var useSpeech: Bool
        var useDictation: Bool
        switch choice {
        case .speech:
            useSpeech = speechOK; useDictation = !speechOK
        case .dictation:
            useDictation = dictationOK; useSpeech = !dictationOK
        case .hybrid:
            useSpeech = speechOK
            useDictation = dictationOK && (hasContext || !speechOK)
        }
        if !useSpeech && !useDictation { useSpeech = speechOK; useDictation = dictationOK }
        return RecognitionPlan(locale: Locale(identifier: localeID), localeID: localeID,
                               useSpeech: useSpeech, useDictation: useDictation)
    }

    private func resolve(_ requested: String, in snap: Snapshot) -> String? {
        let installed = snap.installed
        func match(_ candidate: String) -> String? {
            let id = SpeechCatalog.id(Locale(identifier: candidate))
            if installed.contains(id) { return id }
            // A bare language ("en") picks the first installed region for it.
            if !id.contains("-") { return installed.first { $0.hasPrefix(id + "-") } }
            return nil
        }
        if requested != "auto" { return match(requested) }
        for candidate in [SpeechCatalog.id(Locale.current)] + Locale.preferredLanguages {
            if let id = match(candidate) { return id }
        }
        return installed.contains("en-US") ? "en-US" : installed.first
    }

    /// Downloads and installs the speech assets for a locale (both
    /// transcribers where supported). Needs network access the first time.
    func install(locale requested: String, progress: @escaping @Sendable (Double) -> Void) async throws -> JSON {
        let localeID = SpeechCatalog.id(Locale(identifier: requested))
        let locale = Locale(identifier: localeID)
        let snap = await snapshot(refresh: true)
        var modules: [any SpeechModule] = []
        if snap.speechSupported.contains(localeID) {
            modules.append(SpeechTranscriber(locale: locale, preset: .transcription))
        }
        if snap.dictationSupported.contains(localeID) {
            modules.append(DictationTranscriber(locale: locale, preset: .longDictation))
        }
        guard !modules.isEmpty else {
            throw EngineError("locale_unsupported", "Apple speech recognition does not support \(localeID).")
        }
        do {
            if let request = try await AssetInventory.assetInstallationRequest(supporting: modules) {
                let watcher = Task {
                    while !Task.isCancelled {
                        progress(request.progress.fractionCompleted)
                        try? await Task.sleep(for: .milliseconds(250))
                    }
                }
                defer { watcher.cancel() }
                try await request.downloadAndInstall()
                progress(1)
            }
        } catch {
            throw EngineError("install_failed", "Could not install speech assets for \(localeID): \(error.localizedDescription)")
        }
        let after = await snapshot(refresh: true)
        return [
            "locale": .string(localeID),
            "installed": .bool(after.installed.contains(localeID)),
        ]
    }
}
