import Foundation

/// Combines the two Apple transcribers in hybrid mode, and snaps split-up
/// vocabulary back together.
///
/// SpeechTranscriber gives the better base transcript (accuracy, punctuation)
/// but ignores contextual strings. DictationTranscriber, run on the same audio
/// with the same contextual strings, spells those terms as given. `merge`
/// keeps the SpeechTranscriber text and replaces only the words that line up
/// with a contextual-string hit in the dictation text:
///
/// 1. Find vocabulary hits in the dictation text (1 to 4 words whose letters
///    and digits equal a term's, ignoring case and punctuation).
/// 2. Align both transcripts word by word (edit distance with a
///    character-similarity substitution cost).
/// 3. Replace the aligned base words with the term, keeping the base text's
///    surrounding punctuation. Extra unmatched base words next to the span are
///    absorbed when that brings the span's spelling closer to the term
///    ("Zatelkas to" becomes "Zettelkasten").
/// 4. Only replace when the span is anchored by matching words on both sides
///    or is spelled similarly, and never change only the capitalization of an
///    ordinary word ("will" stays "will" even if "Will" is a contact name).
enum TranscriptMerge {
    struct Token {
        var text: String
        var norm: String
    }

    static func normalize(_ s: String) -> String {
        String(s.lowercased().filter { $0.isLetter || $0.isNumber })
    }

    static func tokenize(_ s: String) -> [Token] {
        var tokens: [Token] = []
        for piece in s.split(whereSeparator: { $0.isWhitespace }) {
            let text = String(piece)
            let norm = normalize(text)
            if norm.isEmpty, !tokens.isEmpty {
                tokens[tokens.count - 1].text += " " + text  // keep stray punctuation with its word
            } else {
                tokens.append(Token(text: text, norm: norm))
            }
        }
        return tokens
    }

    /// A term whose exact spelling carries meaning beyond capitalizing the
    /// first letter: inner capitals, digits, or symbols ("FlowShip", "iOS",
    /// "fetchProfile", "Q4", "node.js").
    static func isDistinctive(_ term: String) -> Bool {
        let chars = Array(term)
        for (i, c) in chars.enumerated() {
            if c.isNumber { return true }
            if i > 0, c.isUppercase { return true }
            if !c.isLetter, !c.isWhitespace { return true }
        }
        return false
    }

    private static func vocabularyMap(_ vocabulary: [String]) -> [String: String] {
        var map: [String: String] = [:]
        for term in vocabulary {
            let trimmed = term.trimmingCharacters(in: .whitespacesAndNewlines)
            let norm = normalize(trimmed)
            if norm.count >= 2, map[norm] == nil { map[norm] = trimmed }
        }
        return map
    }

    /// Text of a token with the term swapped in, keeping leading and trailing
    /// punctuation of the original span ("(fetch profile)." -> "(fetchProfile).").
    private static func replacement(_ term: String, first: Token, last: Token) -> String {
        let lead = first.text.prefix { !($0.isLetter || $0.isNumber) }
        var trailReversed = ""
        for c in last.text.reversed() {
            if c.isLetter || c.isNumber { break }
            trailReversed.append(c)
        }
        return lead + term + String(trailReversed.reversed())
    }

    private static func bare(_ text: String) -> String {
        text.trimmingCharacters(in: CharacterSet.alphanumerics.inverted)
    }

    // MARK: Snapping

    /// Joins vocabulary terms that a transcriber split or lowercased:
    /// "flow ship" -> "FlowShip", "fetch profile" -> "fetchProfile".
    static func snap(_ text: String, vocabulary: [String]) -> String {
        let map = vocabularyMap(vocabulary)
        guard !map.isEmpty else { return text }
        let tokens = tokenize(text)
        var out: [String] = []
        var i = 0
        while i < tokens.count {
            var advanced = false
            for len in stride(from: min(4, tokens.count - i), through: 1, by: -1) {
                let span = tokens[i..<(i + len)]
                let concat = span.map(\.norm).joined()
                guard let term = map[concat] else { continue }
                let current = bare(span.map(\.text).joined(separator: " "))
                if current != term, len > 1 || isDistinctive(term) {
                    out.append(replacement(term, first: span.first!, last: span.last!))
                    i += len
                    advanced = true
                }
                break
            }
            if !advanced {
                out.append(tokens[i].text)
                i += 1
            }
        }
        return out.joined(separator: " ")
    }

    // MARK: Merging

    private enum Op {
        case match(Int, Int)
        case sub(Int, Int)
        case del(Int)  // only in the base (speech) transcript
        case ins(Int)  // only in the dictation transcript

        var base: Int? {
            switch self {
            case .match(let i, _), .sub(let i, _), .del(let i): return i
            case .ins: return nil
            }
        }

        var other: Int? {
            switch self {
            case .match(_, let j), .sub(_, let j), .ins(let j): return j
            case .del: return nil
            }
        }

        var isMatch: Bool {
            if case .match = self { return true }
            return false
        }
    }

    static func merge(speech: String, dictation: String, vocabulary: [String]) -> String {
        let map = vocabularyMap(vocabulary)
        let base = tokenize(speech)
        let other = tokenize(dictation)
        guard !map.isEmpty, !other.isEmpty else { return snap(speech, vocabulary: vocabulary) }
        guard !base.isEmpty else { return snap(dictation, vocabulary: vocabulary) }

        // 1. Vocabulary hits in the dictation transcript.
        var hits: [(start: Int, length: Int, term: String)] = []
        var j = 0
        while j < other.count {
            var found = false
            for len in stride(from: min(4, other.count - j), through: 1, by: -1) {
                let concat = other[j..<(j + len)].map(\.norm).joined()
                if let term = map[concat] {
                    hits.append((j, len, term))
                    j += len
                    found = true
                    break
                }
            }
            if !found { j += 1 }
        }
        guard !hits.isEmpty else { return snap(speech, vocabulary: vocabulary) }

        // 2. Word alignment.
        let ops = align(base.map(\.norm), other.map(\.norm))

        // 3. Turn hits into replacements on the base transcript.
        var replacements: [(first: Int, last: Int, term: String)] = []
        var insertions: [(before: Int, term: String)] = []
        for hit in hits {
            let lastOther = hit.start + hit.length - 1
            guard var firstOp = ops.firstIndex(where: { $0.other == hit.start }),
                  var lastOp = ops.lastIndex(where: { $0.other == lastOther }) else { continue }
            let termNorm = normalize(hit.term)
            func spanNorm(_ a: Int, _ b: Int) -> String {
                ops[a...b].compactMap { $0.base }.map { base[$0].norm }.joined()
            }
            // Absorb neighbouring base-only words (at most two per side) when the
            // dictation heard no word there and the spelling match does not get
            // worse: "Zatelkist and" lines up with "Zettelkasten".
            var absorbed = 0
            while absorbed < 2, firstOp > 0, case .del = ops[firstOp - 1],
                  editDistance(spanNorm(firstOp - 1, lastOp), termNorm) <= editDistance(spanNorm(firstOp, lastOp), termNorm) {
                firstOp -= 1
                absorbed += 1
            }
            absorbed = 0
            while absorbed < 2, lastOp < ops.count - 1, case .del = ops[lastOp + 1],
                  editDistance(spanNorm(firstOp, lastOp + 1), termNorm) <= editDistance(spanNorm(firstOp, lastOp), termNorm) {
                lastOp += 1
                absorbed += 1
            }
            let anchoredLeft = firstOp == 0 || ops[firstOp - 1].isMatch
            let anchoredRight = lastOp == ops.count - 1 || ops[lastOp + 1].isMatch
            let baseIndices = ops[firstOp...lastOp].compactMap { $0.base }

            guard let firstBase = baseIndices.first, let lastBase = baseIndices.last else {
                // The base transcript heard nothing here; insert only when well anchored.
                if anchoredLeft && anchoredRight {
                    let next = ops[(lastOp + 1)...].first { $0.base != nil }?.base ?? base.count
                    insertions.append((next, hit.term))
                }
                continue
            }
            if replacements.contains(where: { !($0.last < firstBase || $0.first > lastBase) }) { continue }

            let current = base[firstBase...lastBase]
            let currentNorm = current.map(\.norm).joined()
            if currentNorm == termNorm {
                // Same letters: only fix spelling or joining, never just case of a plain word.
                let currentText = bare(current.map(\.text).joined(separator: " "))
                if currentText == hit.term { continue }
                if current.count == 1 && !isDistinctive(hit.term) { continue }
            } else if !(anchoredLeft && anchoredRight) && similarity(currentNorm, termNorm) < 0.5 {
                continue
            }
            replacements.append((firstBase, lastBase, hit.term))
        }

        // 4. Apply from the end so indices stay valid.
        var words = base.map(\.text)
        enum Edit { case replace(Int, Int, String), insert(Int, String) }
        var edits: [Edit] = replacements.map { .replace($0.first, $0.last, $0.term) }
        edits += insertions.map { .insert($0.before, $0.term) }
        func position(_ e: Edit) -> Int {
            switch e {
            case .replace(let f, _, _): return f
            case .insert(let b, _): return b
            }
        }
        for edit in edits.sorted(by: { position($0) > position($1) }) {
            switch edit {
            case .replace(let first, let last, let term):
                words.replaceSubrange(first...last, with: [replacement(term, first: base[first], last: base[last])])
            case .insert(let before, let term):
                words.insert(term, at: min(before, words.count))
            }
        }
        return snap(words.joined(separator: " "), vocabulary: vocabulary)
    }

    /// Word alignment by edit distance. Substituting two words costs their
    /// normalized character distance (0 to 1), so similar-sounding spellings
    /// pair up; inserting or deleting a word costs 1.
    private static func align(_ a: [String], _ b: [String]) -> [Op] {
        let n = a.count, m = b.count
        var cost = [[Double]](repeating: [Double](repeating: 0, count: m + 1), count: n + 1)
        for i in 0...n { cost[i][0] = Double(i) }
        for j in 0...m { cost[0][j] = Double(j) }
        var subCost = [[Double]](repeating: [Double](repeating: 0, count: m), count: n)
        for i in 0..<n {
            for j in 0..<m {
                subCost[i][j] = a[i] == b[j] ? 0 : 1 - similarity(a[i], b[j]) * 0.6
            }
        }
        if n > 0 && m > 0 {
            for i in 1...n {
                for j in 1...m {
                    cost[i][j] = min(cost[i - 1][j - 1] + subCost[i - 1][j - 1], cost[i - 1][j] + 1, cost[i][j - 1] + 1)
                }
            }
        }
        var ops: [Op] = []
        var i = n, j = m
        while i > 0 || j > 0 {
            if i > 0, j > 0, abs(cost[i][j] - (cost[i - 1][j - 1] + subCost[i - 1][j - 1])) < 1e-9 {
                ops.append(a[i - 1] == b[j - 1] ? .match(i - 1, j - 1) : .sub(i - 1, j - 1))
                i -= 1; j -= 1
            } else if i > 0, abs(cost[i][j] - (cost[i - 1][j] + 1)) < 1e-9 {
                ops.append(.del(i - 1))
                i -= 1
            } else {
                ops.append(.ins(j - 1))
                j -= 1
            }
        }
        return ops.reversed()
    }

    static func similarity(_ a: String, _ b: String) -> Double {
        let longest = max(a.count, b.count)
        guard longest > 0 else { return 1 }
        return 1 - Double(editDistance(a, b)) / Double(longest)
    }

    static func editDistance(_ a: String, _ b: String) -> Int {
        let x = Array(a), y = Array(b)
        if x.isEmpty { return y.count }
        if y.isEmpty { return x.count }
        var previous = Array(0...y.count)
        var current = [Int](repeating: 0, count: y.count + 1)
        for i in 1...x.count {
            current[0] = i
            for j in 1...y.count {
                current[j] = min(previous[j] + 1, current[j - 1] + 1, previous[j - 1] + (x[i - 1] == y[j - 1] ? 0 : 1))
            }
            swap(&previous, &current)
        }
        return previous[y.count]
    }
}
