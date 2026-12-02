import Foundation

/// Word error rate on normalized text: lowercase, apostrophes removed
/// ("don't" -> "dont"), every other character that is not a letter or digit
/// treated as a space ("stand-up" -> "stand up", "3:30" -> "3 30").
enum WER {
    struct Counts {
        var substitutions = 0
        var deletions = 0
        var insertions = 0
        var referenceWords = 0

        var errors: Int { substitutions + deletions + insertions }
        var rate: Double { referenceWords == 0 ? 0 : Double(errors) / Double(referenceWords) }

        static func + (a: Counts, b: Counts) -> Counts {
            Counts(substitutions: a.substitutions + b.substitutions, deletions: a.deletions + b.deletions,
                   insertions: a.insertions + b.insertions, referenceWords: a.referenceWords + b.referenceWords)
        }
    }

    static func normalize(_ text: String) -> [String] {
        var cleaned = ""
        for ch in text.lowercased() {
            if ch == "'" || ch == "\u{2019}" { continue }
            cleaned.append(ch.isLetter || ch.isNumber ? ch : " ")
        }
        return cleaned.split(separator: " ").map(String.init)
    }

    static func compute(reference: String, hypothesis: String) -> Counts {
        let r = normalize(reference), h = normalize(hypothesis)
        // dp[i][j] = (cost, subs, dels, ins) for r[..<i] vs h[..<j]
        var dp = [[(Int, Int, Int, Int)]](repeating: [(Int, Int, Int, Int)](repeating: (0, 0, 0, 0), count: h.count + 1), count: r.count + 1)
        for i in 0...r.count { dp[i][0] = (i, 0, i, 0) }
        for j in 0...h.count { dp[0][j] = (j, 0, 0, j) }
        if !r.isEmpty && !h.isEmpty {
            for i in 1...r.count {
                for j in 1...h.count {
                    let same = r[i - 1] == h[j - 1]
                    let diag = dp[i - 1][j - 1]
                    var best = (diag.0 + (same ? 0 : 1), diag.1 + (same ? 0 : 1), diag.2, diag.3)
                    let up = dp[i - 1][j]
                    if up.0 + 1 < best.0 { best = (up.0 + 1, up.1, up.2 + 1, up.3) }
                    let left = dp[i][j - 1]
                    if left.0 + 1 < best.0 { best = (left.0 + 1, left.1, left.2, left.3 + 1) }
                    dp[i][j] = best
                }
            }
        }
        let end = dp[r.count][h.count]
        return Counts(substitutions: end.1, deletions: end.2, insertions: end.3, referenceWords: r.count)
    }
}
