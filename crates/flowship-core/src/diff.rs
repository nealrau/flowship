//! Line diffs for Code mode's approval prompts: Myers' shortest edit script
//! over lines, rendered as a unified diff with context lines (the format
//! `git diff` and `diff -u` print), so the user sees exactly what an edit
//! changes before allowing it.
//!
//! Lines keep their line ending while they are compared, so a last line with
//! and without a final newline differ, as in GNU diff, and the output marks it
//! with `\ No newline at end of file`.

/// One step of the edit script. Indexes are zero-based line numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// `old[.0]` and `new[.1]` are the same line.
    Equal(usize, usize),
    /// `old[.0]` is removed.
    Delete(usize),
    /// `new[.0]` is added.
    Insert(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
}

/// Above this many differences the middle of the files is shown as one
/// replaced block instead of a minimal script. Keeps time and memory small
/// for whole-file rewrites (the search stores about `MAX_D * MAX_D` numbers).
const MAX_D: usize = 1500;

/// Splits text into lines that keep their `\n`. The last line may lack one.
pub fn split_lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The shortest edit script that turns `old` into `new`.
pub fn edit_script(old: &[&str], new: &[&str]) -> Vec<Edit> {
    edit_script_with_limit(old, new, MAX_D)
}

fn edit_script_with_limit(old: &[&str], new: &[&str], limit: usize) -> Vec<Edit> {
    // Common prefix and suffix need no search; most edits touch a few lines.
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    let a = &old[prefix..old.len() - suffix];
    let b = &new[prefix..new.len() - suffix];

    let mut edits: Vec<Edit> = (0..prefix).map(|i| Edit::Equal(i, i)).collect();
    let middle = myers(a, b, limit).unwrap_or_else(|| replace_all(a.len(), b.len()));
    edits.extend(middle.into_iter().map(|e| match e {
        Edit::Equal(x, y) => Edit::Equal(x + prefix, y + prefix),
        Edit::Delete(x) => Edit::Delete(x + prefix),
        Edit::Insert(y) => Edit::Insert(y + prefix),
    }));
    let old_tail = old.len() - suffix;
    let new_tail = new.len() - suffix;
    edits.extend((0..suffix).map(|i| Edit::Equal(old_tail + i, new_tail + i)));
    edits
}

/// Every old line removed, then every new line added.
fn replace_all(n: usize, m: usize) -> Vec<Edit> {
    (0..n)
        .map(Edit::Delete)
        .chain((0..m).map(Edit::Insert))
        .collect()
}

/// Myers' greedy forward search (1986). `None` when more than `limit`
/// differences are needed.
fn myers(a: &[&str], b: &[&str], limit: usize) -> Option<Vec<Edit>> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let max = (a.len() + b.len()).min(limit);
    let offset = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    // trace[d] holds v[k] for k in -d..=d after round d (index k + d).
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=max as isize {
        for k in (-d..=d).step_by(2) {
            let at = |k: isize| (k + offset) as usize;
            let mut x = if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) {
                v[at(k + 1)]
            } else {
                v[at(k - 1)] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[at(k)] = x;
            if x >= n && y >= m {
                trace.push(v[at(-d)..=at(d)].to_vec());
                return Some(backtrack(&trace, n, m));
            }
        }
        trace.push(v[(offset - d) as usize..=(offset + d) as usize].to_vec());
    }
    None
}

fn backtrack(trace: &[Vec<isize>], n: isize, m: isize) -> Vec<Edit> {
    let mut x = n;
    let mut y = m;
    let mut edits = Vec::new();
    for d in (1..trace.len() as isize).rev() {
        let prev = &trace[(d - 1) as usize];
        let get = |k: isize| prev[(k + d - 1) as usize];
        let k = x - y;
        let prev_k = if k == -d || (k != d && get(k - 1) < get(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = get(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            x -= 1;
            y -= 1;
            edits.push(Edit::Equal(x as usize, y as usize));
        }
        if prev_k == k + 1 {
            y -= 1;
            edits.push(Edit::Insert(y as usize));
        } else {
            x -= 1;
            edits.push(Edit::Delete(x as usize));
        }
    }
    // Round 0 is a diagonal from the start, so x == y here.
    while x > 0 && y > 0 {
        x -= 1;
        y -= 1;
        edits.push(Edit::Equal(x as usize, y as usize));
    }
    edits.reverse();
    edits
}

/// How many lines an edit adds and removes.
pub fn stats(old: &str, new: &str) -> DiffStats {
    let (a, b) = (split_lines(old), split_lines(new));
    let mut s = DiffStats::default();
    for e in edit_script(&a, &b) {
        match e {
            Edit::Insert(_) => s.added += 1,
            Edit::Delete(_) => s.removed += 1,
            Edit::Equal(..) => {}
        }
    }
    s
}

/// A unified diff from `old` to `new` with `context` unchanged lines around
/// each change. Empty when the texts are equal. `old_name` and `new_name` go on
/// the `---` and `+++` lines (for example `a/src/main.rs` and `b/src/main.rs`,
/// or `/dev/null` for a file that does not exist yet).
pub fn unified_diff(
    old: &str,
    new: &str,
    old_name: &str,
    new_name: &str,
    context: usize,
) -> String {
    if old == new {
        return String::new();
    }
    let a = split_lines(old);
    let b = split_lines(new);
    let edits = edit_script(&a, &b);
    let mut out = format!("--- {old_name}\n+++ {new_name}\n");
    for (start, end) in hunks(&edits, context) {
        write_hunk(&mut out, &edits, start, end, &a, &b);
    }
    out
}

/// Ranges of the edit script to print: each change plus `context` equal lines
/// on both sides, merging ranges that touch or overlap.
fn hunks(edits: &[Edit], context: usize) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (i, e) in edits.iter().enumerate() {
        if matches!(e, Edit::Equal(..)) {
            continue;
        }
        let start = i.saturating_sub(context);
        let end = (i + context + 1).min(edits.len());
        match ranges.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => ranges.push((start, end)),
        }
    }
    ranges
}

fn write_hunk(out: &mut String, edits: &[Edit], start: usize, end: usize, a: &[&str], b: &[&str]) {
    let old_before = edits[..start]
        .iter()
        .filter(|e| !matches!(e, Edit::Insert(_)))
        .count();
    let new_before = edits[..start]
        .iter()
        .filter(|e| !matches!(e, Edit::Delete(_)))
        .count();
    let part = &edits[start..end];
    let old_count = part
        .iter()
        .filter(|e| !matches!(e, Edit::Insert(_)))
        .count();
    let new_count = part
        .iter()
        .filter(|e| !matches!(e, Edit::Delete(_)))
        .count();
    out.push_str(&format!(
        "@@ -{} +{} @@\n",
        range(old_before, old_count),
        range(new_before, new_count)
    ));
    for e in part {
        let (mark, line) = match *e {
            Edit::Equal(x, _) => (' ', a[x]),
            Edit::Delete(x) => ('-', a[x]),
            Edit::Insert(y) => ('+', b[y]),
        };
        out.push(mark);
        match line.strip_suffix('\n') {
            Some(text) => {
                out.push_str(text);
                out.push('\n');
            }
            None => {
                out.push_str(line);
                out.push_str("\n\\ No newline at end of file\n");
            }
        }
    }
}

/// GNU style: `start,count`, just `start` for one line, and for an empty
/// range the line before it (`0,0` at the top of a file).
fn range(before: usize, count: usize) -> String {
    match count {
        0 => format!("{before},0"),
        1 => format!("{}", before + 1),
        _ => format!("{},{count}", before + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies a unified diff produced above to `old`; panics on a mismatch.
    fn apply(old: &str, diff: &str) -> String {
        if diff.is_empty() {
            return old.to_string();
        }
        let a = split_lines(old);
        let mut out: Vec<String> = Vec::new();
        let mut next_old = 0usize; // next old line not yet copied
        // Split on \n only: str::lines would also drop a \r the file keeps.
        let mut lines = diff.split_terminator('\n').skip(2).peekable();
        while let Some(header) = lines.next() {
            assert!(
                header.starts_with("@@ -"),
                "expected a hunk header, got {header:?}"
            );
            let old_part = header[4..].split(' ').next().unwrap();
            let mut nums = old_part.split(',');
            let start: usize = nums.next().unwrap().parse().unwrap();
            let count: usize = nums.next().map(|c| c.parse().unwrap()).unwrap_or(1);
            let first = if count == 0 { start } else { start - 1 };
            while next_old < first {
                out.push(a[next_old].to_string());
                next_old += 1;
            }
            while let Some(line) = lines.peek() {
                if line.starts_with("@@") {
                    break;
                }
                let line = lines.next().unwrap();
                let no_newline = lines.peek().is_some_and(|l| l.starts_with('\\'));
                if no_newline {
                    lines.next();
                }
                let text = format!("{}{}", &line[1..], if no_newline { "" } else { "\n" });
                match &line[..1] {
                    " " => {
                        assert_eq!(a[next_old], text, "context line mismatch");
                        out.push(text);
                        next_old += 1;
                    }
                    "-" => {
                        assert_eq!(a[next_old], text, "removed line mismatch");
                        next_old += 1;
                    }
                    "+" => out.push(text),
                    other => panic!("unexpected line kind {other:?}"),
                }
            }
        }
        while next_old < a.len() {
            out.push(a[next_old].to_string());
            next_old += 1;
        }
        out.concat()
    }

    fn lcs_len(a: &[&str], b: &[&str]) -> usize {
        let mut dp = vec![vec![0usize; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                dp[i][j] = if a[i] == b[j] {
                    dp[i + 1][j + 1] + 1
                } else {
                    dp[i + 1][j].max(dp[i][j + 1])
                };
            }
        }
        dp[0][0]
    }

    /// Small deterministic generator so the property tests need no crates.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
        fn text(&mut self, max_lines: u64, alphabet: u64) -> String {
            let n = self.next() % (max_lines + 1);
            let mut s = String::new();
            for i in 0..n {
                s.push_str(&format!("line {}", self.next() % alphabet));
                // Occasionally leave the last line without a newline.
                if i + 1 < n || !self.next().is_multiple_of(4) {
                    s.push('\n');
                }
            }
            s
        }
    }

    #[test]
    fn equal_texts_have_no_diff() {
        assert_eq!(unified_diff("a\nb\n", "a\nb\n", "a/x", "b/x", 3), "");
        assert_eq!(unified_diff("", "", "a/x", "b/x", 3), "");
        assert_eq!(stats("a\n", "a\n"), DiffStats::default());
    }

    #[test]
    fn one_changed_line_with_three_lines_of_context() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
        let new = "1\n2\n3\n4\nfive\n6\n7\n8\n9\n10\n";
        let expected =
            "--- a/n.txt\n+++ b/n.txt\n@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n";
        assert_eq!(unified_diff(old, new, "a/n.txt", "b/n.txt", 3), expected);
        assert_eq!(
            stats(old, new),
            DiffStats {
                added: 1,
                removed: 1
            }
        );
    }

    #[test]
    fn new_file_and_deleted_file() {
        let created = unified_diff("", "a\nb\n", "/dev/null", "b/new.rs", 3);
        assert_eq!(
            created,
            "--- /dev/null\n+++ b/new.rs\n@@ -0,0 +1,2 @@\n+a\n+b\n"
        );
        let emptied = unified_diff("a\nb\n", "", "a/old.rs", "b/old.rs", 3);
        assert_eq!(
            emptied,
            "--- a/old.rs\n+++ b/old.rs\n@@ -1,2 +0,0 @@\n-a\n-b\n"
        );
        let one = unified_diff("", "only\n", "/dev/null", "b/one", 3);
        assert_eq!(one, "--- /dev/null\n+++ b/one\n@@ -0,0 +1 @@\n+only\n");
    }

    #[test]
    fn marks_a_missing_final_newline() {
        let d = unified_diff("a\nb", "a\nc", "a/f", "b/f", 3);
        assert_eq!(
            d,
            "--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+c\n\\ No newline at end of file\n"
        );
        let added_newline = unified_diff("a", "a\n", "a/f", "b/f", 3);
        assert_eq!(
            added_newline,
            "--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+a\n"
        );
        assert_eq!(apply("a\nb", &d), "a\nc");
    }

    #[test]
    fn distant_changes_make_two_hunks_and_near_ones_merge() {
        let old: String = (1..=20).map(|i| format!("{i}\n")).collect();
        let two = old
            .replace("\n2\n", "\ntwo\n")
            .replace("\n19\n", "\nnineteen\n");
        let d = unified_diff(&old, &two, "a/f", "b/f", 3);
        assert_eq!(d.matches("@@ -").count(), 2, "{d}");
        assert!(d.contains("@@ -1,5 +1,5 @@"), "{d}");
        assert!(d.contains("@@ -16,5 +16,5 @@"), "{d}");
        let near = old
            .replace("\n5\n", "\nfive\n")
            .replace("\n9\n", "\nnine\n");
        let d = unified_diff(&old, &near, "a/f", "b/f", 3);
        assert_eq!(d.matches("@@ -").count(), 1, "{d}");
        assert!(d.contains("@@ -2,11 +2,11 @@"), "{d}");
        assert_eq!(apply(&old, &d), near);
    }

    #[test]
    fn insertion_at_the_top_and_deletion_at_the_end() {
        let old = "b\nc\nd\n";
        let top = unified_diff(old, "a\nb\nc\nd\n", "a/f", "b/f", 1);
        assert_eq!(top, "--- a/f\n+++ b/f\n@@ -1 +1,2 @@\n+a\n b\n");
        let end = unified_diff(old, "b\nc\n", "a/f", "b/f", 1);
        assert_eq!(end, "--- a/f\n+++ b/f\n@@ -2,2 +2 @@\n c\n-d\n");
    }

    #[test]
    fn scripts_are_minimal_and_apply_cleanly() {
        let mut rng = Lcg(42);
        for _ in 0..400 {
            let old = rng.text(14, 5);
            let new = rng.text(14, 5);
            let (a, b) = (split_lines(&old), split_lines(&new));
            let script = edit_script(&a, &b);
            let changes = script
                .iter()
                .filter(|e| !matches!(e, Edit::Equal(..)))
                .count();
            assert_eq!(
                changes,
                a.len() + b.len() - 2 * lcs_len(&a, &b),
                "not minimal for {old:?} -> {new:?}"
            );
            for context in [0, 1, 3] {
                let d = unified_diff(&old, &new, "a/f", "b/f", context);
                assert_eq!(
                    apply(&old, &d),
                    new,
                    "diff did not apply for {old:?} -> {new:?}:\n{d}"
                );
            }
        }
    }

    #[test]
    fn large_rewrites_fall_back_to_a_replaced_block() {
        let old: String = (0..50).map(|i| format!("old {i}\n")).collect();
        let new: String = (0..40).map(|i| format!("new {i}\n")).collect();
        let (a, b) = (split_lines(&old), split_lines(&new));
        let script = edit_script_with_limit(&a, &b, 10);
        assert_eq!(script.len(), 90);
        assert!(script[..50].iter().all(|e| matches!(e, Edit::Delete(_))));
        let mut mixed = old.clone();
        mixed.push_str("shared tail\n");
        let mut mixed_new = new.clone();
        mixed_new.push_str("shared tail\n");
        let d = unified_diff(&mixed, &mixed_new, "a/f", "b/f", 3);
        assert_eq!(apply(&mixed, &d), mixed_new);
        assert_eq!(
            stats(&mixed, &mixed_new),
            DiffStats {
                added: 40,
                removed: 50
            }
        );
    }

    #[test]
    fn keeps_carriage_returns_inside_lines() {
        let d = unified_diff("a\r\nb\r\n", "a\r\nc\r\n", "a/f", "b/f", 3);
        assert!(d.contains("-b\r\n+c\r\n"), "{d:?}");
        assert_eq!(apply("a\r\nb\r\n", &d), "a\r\nc\r\n");
    }
}
