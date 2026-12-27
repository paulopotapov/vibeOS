//! Gerador de unified diff e patches compativeis com `git apply`.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt::Write;

const CONTEXT_LINES: usize = 3;
const MAX_LCS_CELLS: usize = 200_000;
const NO_NEWLINE: &str = "\\ No newline at end of file\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Line<'a> {
    text: &'a str,
    has_newline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op<'a> {
    Equal(Line<'a>),
    Delete(Line<'a>),
    Insert(Line<'a>),
}

impl<'a> Op<'a> {
    fn is_change(self) -> bool {
        !matches!(self, Op::Equal(_))
    }
}

/// Generate a standard `git apply`-compatible unified diff for a single file.
/// - `old`: None if file was added; `new`: None if file was deleted.
/// - Returns empty string if `old == new`.
/// - Includes `diff --git a/<path> b/<path>\n`
/// - Includes `new file mode 100644\n` for added files, `deleted file mode 100644\n` for deleted files.
/// - Uses `--- /dev/null` for added files, `+++ /dev/null` for deleted files, otherwise `--- a/<path>` and `+++ b/<path>`.
/// - Uses proper `@@ -old_start,old_count +new_start,new_count @@\n` hunk headers with 3 lines of context.
/// - Properly handles files without a trailing newline by emitting `\ No newline at end of file\n`.
/// - Properly handles empty files (0 lines -> `@@ -0,0 +1,N @@` or `@@ -1,N +0,0 @@`).
/// - Detects binary files (contains NUL byte `0` or invalid UTF-8) and emits `Binary files ... differ\n`.
pub fn unified_diff(path: &str, old: Option<&[u8]>, new: Option<&[u8]>) -> String {
    if old == new {
        return String::new();
    }

    let mut out = String::new();
    let _ = writeln!(out, "diff --git a/{path} b/{path}");
    match (old, new) {
        (None, Some(_)) => out.push_str("new file mode 100644\n"),
        (Some(_), None) => out.push_str("deleted file mode 100644\n"),
        (Some(_), Some(_)) => {}
        (None, None) => unreachable!(),
    }

    if old.is_some_and(is_binary) || new.is_some_and(is_binary) {
        let old_label = if old.is_some() { "a/" } else { "/dev/null" };
        let old_suffix = if old.is_some() { path } else { "" };
        let new_label = if new.is_some() { "b/" } else { "/dev/null" };
        let new_suffix = if new.is_some() { path } else { "" };
        let _ = writeln!(
            out,
            "Binary files {old_label}{old_suffix} and {new_label}{new_suffix} differ"
        );
        return out;
    }

    match (old, new) {
        (None, Some(_)) => {
            out.push_str("--- /dev/null\n");
            let _ = writeln!(out, "+++ b/{path}");
        }
        (Some(_), None) => {
            let _ = writeln!(out, "--- a/{path}");
            out.push_str("+++ /dev/null\n");
        }
        (Some(_), Some(_)) => {
            let _ = writeln!(out, "--- a/{path}");
            let _ = writeln!(out, "+++ b/{path}");
        }
        (None, None) => unreachable!(),
    }

    let old_text = old.and_then(|bytes| core::str::from_utf8(bytes).ok()).unwrap_or("");
    let new_text = new.and_then(|bytes| core::str::from_utf8(bytes).ok()).unwrap_or("");
    let old_lines = split_lines(old_text);
    let new_lines = split_lines(new_text);

    let mut ops = diff_lines(&old_lines, &new_lines);
    order_deletes_before_inserts(&mut ops);
    write_hunks(&mut out, &ops);
    out
}

/// Compare two file trees (`path -> bytes`) and return `(changes, combined_unified_diff)`.
/// Paths are iterated in deterministic sorted order (BTreeMap).
pub fn diff_trees(
    old: &BTreeMap<String, Vec<u8>>,
    new: &BTreeMap<String, Vec<u8>>,
) -> (Vec<Change>, String) {
    let mut changes = Vec::new();
    let mut combined = String::new();
    let mut old_iter = old.iter().peekable();
    let mut new_iter = new.iter().peekable();

    loop {
        match (old_iter.peek(), new_iter.peek()) {
            (Some(&(old_path, old_bytes)), Some(&(new_path, new_bytes))) => {
                match old_path.cmp(new_path) {
                    Ordering::Less => {
                        changes.push(Change {
                            kind: ChangeKind::Deleted,
                            path: old_path.clone(),
                        });
                        combined.push_str(&unified_diff(old_path, Some(old_bytes), None));
                        old_iter.next();
                    }
                    Ordering::Greater => {
                        changes.push(Change {
                            kind: ChangeKind::Added,
                            path: new_path.clone(),
                        });
                        combined.push_str(&unified_diff(new_path, None, Some(new_bytes)));
                        new_iter.next();
                    }
                    Ordering::Equal => {
                        if old_bytes != new_bytes {
                            changes.push(Change {
                                kind: ChangeKind::Modified,
                                path: old_path.clone(),
                            });
                            combined.push_str(&unified_diff(
                                old_path,
                                Some(old_bytes),
                                Some(new_bytes),
                            ));
                        }
                        old_iter.next();
                        new_iter.next();
                    }
                }
            }
            (Some(&(old_path, old_bytes)), None) => {
                changes.push(Change {
                    kind: ChangeKind::Deleted,
                    path: old_path.clone(),
                });
                combined.push_str(&unified_diff(old_path, Some(old_bytes), None));
                old_iter.next();
            }
            (None, Some(&(new_path, new_bytes))) => {
                changes.push(Change {
                    kind: ChangeKind::Added,
                    path: new_path.clone(),
                });
                combined.push_str(&unified_diff(new_path, None, Some(new_bytes)));
                new_iter.next();
            }
            (None, None) => break,
        }
    }

    (changes, combined)
}

/// Wrap a unified diff body with a clean Git patch header (comments + diff body) that `git apply` accepts directly.
pub fn format_patch(subject: &str, source_url: Option<&str>, rev_id: u32, diff_body: &str) -> String {
    let mut out = String::new();
    out.push_str("# vibeOS patch\n");
    let _ = writeln!(out, "# Revision: {rev_id}");
    out.push_str("# Subject: ");
    write_single_line(&mut out, subject);
    out.push('\n');
    if let Some(url) = source_url {
        if !url.is_empty() {
            out.push_str("# Source: ");
            write_single_line(&mut out, url);
            out.push('\n');
        }
    }
    if !diff_body.is_empty() {
        out.push('\n');
        out.push_str(diff_body);
        if !diff_body.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes.contains(&0) || core::str::from_utf8(bytes).is_err()
}

fn split_lines(text: &str) -> Vec<Line<'_>> {
    text.split_inclusive('\n')
        .map(|segment| match segment.strip_suffix('\n') {
            Some(line) => Line { text: line, has_newline: true },
            None => Line { text: segment, has_newline: false },
        })
        .collect()
}

fn write_single_line(out: &mut String, text: &str) {
    for ch in text.chars() {
        if ch == '\n' || ch == '\r' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
}

fn diff_lines<'a>(old: &[Line<'a>], new: &[Line<'a>]) -> Vec<Op<'a>> {
    let mut prefix = 0;
    while prefix < old.len() && prefix < new.len() && old[prefix] == new[prefix] {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < old.len() - prefix
        && suffix < new.len() - prefix
        && old[old.len() - 1 - suffix] == new[new.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid = &old[prefix..old.len() - suffix];
    let new_mid = &new[prefix..new.len() - suffix];

    let mut ops = Vec::with_capacity(old.len() + new.len() - prefix - suffix);
    for &line in &old[..prefix] {
        ops.push(Op::Equal(line));
    }

    match (old_mid.len(), new_mid.len()) {
        (0, 0) => {}
        (0, _) => {
            for &line in new_mid {
                ops.push(Op::Insert(line));
            }
        }
        (_, 0) => {
            for &line in old_mid {
                ops.push(Op::Delete(line));
            }
        }
        (1, _) => {
            if let Some(pos) = new_mid.iter().position(|&line| line == old_mid[0]) {
                for &line in &new_mid[..pos] {
                    ops.push(Op::Insert(line));
                }
                ops.push(Op::Equal(old_mid[0]));
                for &line in &new_mid[pos + 1..] {
                    ops.push(Op::Insert(line));
                }
            } else {
                ops.push(Op::Delete(old_mid[0]));
                for &line in new_mid {
                    ops.push(Op::Insert(line));
                }
            }
        }
        (_, 1) => {
            if let Some(pos) = old_mid.iter().position(|&line| line == new_mid[0]) {
                for &line in &old_mid[..pos] {
                    ops.push(Op::Delete(line));
                }
                ops.push(Op::Equal(new_mid[0]));
                for &line in &old_mid[pos + 1..] {
                    ops.push(Op::Delete(line));
                }
            } else {
                for &line in old_mid {
                    ops.push(Op::Delete(line));
                }
                ops.push(Op::Insert(new_mid[0]));
            }
        }
        (m, n) if (m + 1).saturating_mul(n + 1) <= MAX_LCS_CELLS => {
            lcs_ops(old_mid, new_mid, &mut ops);
        }
        _ => {
            // Bounded-memory fallback: single prefix/suffix-trimmed replacement block.
            for &line in old_mid {
                ops.push(Op::Delete(line));
            }
            for &line in new_mid {
                ops.push(Op::Insert(line));
            }
        }
    }

    for &line in &old[old.len() - suffix..] {
        ops.push(Op::Equal(line));
    }

    ops
}

fn lcs_ops<'a>(old: &[Line<'a>], new: &[Line<'a>], ops: &mut Vec<Op<'a>>) {
    let m = old.len();
    let n = new.len();
    let cols = n + 1;
    let mut dp = vec![0u32; (m + 1) * cols];

    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i * cols + j] = if old[i] == new[j] {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }

    let mut i = 0;
    let mut j = 0;
    while i < m && j < n {
        if old[i] == new[j] {
            ops.push(Op::Equal(old[i]));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            ops.push(Op::Delete(old[i]));
            i += 1;
        } else {
            ops.push(Op::Insert(new[j]));
            j += 1;
        }
    }
    while i < m {
        ops.push(Op::Delete(old[i]));
        i += 1;
    }
    while j < n {
        ops.push(Op::Insert(new[j]));
        j += 1;
    }
}

/// Put all deletions before insertions inside each contiguous changed region.
fn order_deletes_before_inserts(ops: &mut [Op<'_>]) {
    let mut start = 0;
    while start < ops.len() {
        if !ops[start].is_change() {
            start += 1;
            continue;
        }
        let mut end = start;
        while end < ops.len() && ops[end].is_change() {
            end += 1;
        }
        ops[start..end].sort_by_key(|op| match op {
            Op::Delete(_) => 0u8,
            Op::Insert(_) => 1u8,
            Op::Equal(_) => 2u8,
        });
        start = end;
    }
}

fn write_hunks(out: &mut String, ops: &[Op<'_>]) {
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for (idx, op) in ops.iter().enumerate() {
        if !op.is_change() {
            continue;
        }
        let start = idx.saturating_sub(CONTEXT_LINES);
        let end = (idx + 1 + CONTEXT_LINES).min(ops.len());
        if let Some(last) = hunks.last_mut() {
            if start <= last.1 {
                last.1 = end;
                continue;
            }
        }
        hunks.push((start, end));
    }

    let mut old_pos = 0usize;
    let mut new_pos = 0usize;
    let mut op_cursor = 0usize;

    for (start, end) in hunks {
        while op_cursor < start {
            match ops[op_cursor] {
                Op::Equal(_) => {
                    old_pos += 1;
                    new_pos += 1;
                }
                Op::Delete(_) => old_pos += 1,
                Op::Insert(_) => new_pos += 1,
            }
            op_cursor += 1;
        }

        let slice = &ops[start..end];
        let mut old_count = 0usize;
        let mut new_count = 0usize;
        for op in slice {
            match op {
                Op::Equal(_) => {
                    old_count += 1;
                    new_count += 1;
                }
                Op::Delete(_) => old_count += 1,
                Op::Insert(_) => new_count += 1,
            }
        }

        let old_start = if old_count == 0 { old_pos } else { old_pos + 1 };
        let new_start = if new_count == 0 { new_pos } else { new_pos + 1 };
        let _ = writeln!(out, "@@ -{old_start},{old_count} +{new_start},{new_count} @@");

        for &op in slice {
            match op {
                Op::Equal(line) => write_diff_line(out, ' ', line),
                Op::Delete(line) => write_diff_line(out, '-', line),
                Op::Insert(line) => write_diff_line(out, '+', line),
            }
        }

        old_pos += old_count;
        new_pos += new_count;
        op_cursor = end;
    }
}

fn write_diff_line(out: &mut String, prefix: char, line: Line<'_>) {
    out.push(prefix);
    out.push_str(line.text);
    out.push('\n');
    if !line.has_newline {
        out.push_str(NO_NEWLINE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn unchanged_returns_empty() {
        assert_eq!(unified_diff("a.txt", None, None), "");
        assert_eq!(unified_diff("a.txt", Some(b"hi\n"), Some(b"hi\n")), "");
    }

    #[test]
    fn add_and_delete_single_line() {
        assert_eq!(
            unified_diff("new.txt", None, Some(b"hello\n")),
            "diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,1 @@\n+hello\n"
        );
        assert_eq!(
            unified_diff("new.txt", None, Some(b"hello")),
            "diff --git a/new.txt b/new.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,1 @@\n+hello\n\\ No newline at end of file\n"
        );
        assert_eq!(
            unified_diff("old.txt", Some(b"a\nb\n"), None),
            "diff --git a/old.txt b/old.txt\ndeleted file mode 100644\n--- a/old.txt\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-a\n-b\n"
        );
    }

    #[test]
    fn empty_file_transitions() {
        assert_eq!(
            unified_diff("e.txt", Some(b""), Some(b"x\ny\n")),
            "diff --git a/e.txt b/e.txt\n--- a/e.txt\n+++ b/e.txt\n@@ -0,0 +1,2 @@\n+x\n+y\n"
        );
        assert_eq!(
            unified_diff("e.txt", Some(b"x\ny\n"), Some(b"")),
            "diff --git a/e.txt b/e.txt\n--- a/e.txt\n+++ b/e.txt\n@@ -1,2 +0,0 @@\n-x\n-y\n"
        );
    }

    #[test]
    fn trailing_newline_change_emits_hunk() {
        let diff = unified_diff("t.txt", Some(b"a\nb"), Some(b"a\nb\n"));
        assert!(diff.contains("@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n"));
    }

    #[test]
    fn context_merging_and_splitting() {
        let base: Vec<String> = (1..=20).map(|i| alloc::format!("line {i}")).collect();
        let make = |items: &[String]| {
            let mut s = items.join("\n");
            s.push('\n');
            s
        };
        let mut merged = base.clone();
        merged[3] = String::from("LINE 4");
        merged[10] = String::from("LINE 11"); // 6 unchanged lines between (5..=10)
        let diff_merged = unified_diff("m.txt", Some(make(&base).as_bytes()), Some(make(&merged).as_bytes()));
        assert_eq!(diff_merged.matches("@@ ").count(), 1);
        assert!(diff_merged.contains("@@ -1,14 +1,14 @@\n"));

        let mut split = base.clone();
        split[3] = String::from("LINE 4");
        split[11] = String::from("LINE 12"); // 7 unchanged lines between (5..=11)
        let diff_split = unified_diff("s.txt", Some(make(&base).as_bytes()), Some(make(&split).as_bytes()));
        assert_eq!(diff_split.matches("@@ ").count(), 2);
        assert!(diff_split.contains("@@ -1,7 +1,7 @@\n"));
        assert!(diff_split.contains("@@ -9,7 +9,7 @@\n"));
    }

    #[test]
    fn binary_detection() {
        let nul = unified_diff("b.bin", Some(b"abc\0def"), Some(b"abc\0xyz"));
        assert_eq!(
            nul,
            "diff --git a/b.bin b/b.bin\nBinary files a/b.bin and b/b.bin differ\n"
        );
        let bad_utf8 = unified_diff("u.bin", None, Some(&[0xff, 0xfe]));
        assert_eq!(
            bad_utf8,
            "diff --git a/u.bin b/u.bin\nnew file mode 100644\nBinary files /dev/null and b/u.bin differ\n"
        );
    }

    #[test]
    fn diff_trees_is_sorted() {
        let mut old = BTreeMap::new();
        old.insert(String::from("b.txt"), b"same\n".to_vec());
        old.insert(String::from("c.txt"), b"old\n".to_vec());
        old.insert(String::from("a.txt"), b"gone\n".to_vec());
        let mut new = BTreeMap::new();
        new.insert(String::from("b.txt"), b"same\n".to_vec());
        new.insert(String::from("c.txt"), b"new\n".to_vec());
        new.insert(String::from("d.txt"), b"added\n".to_vec());

        let (changes, body) = diff_trees(&old, &new);
        assert_eq!(
            changes,
            vec![
                Change { kind: ChangeKind::Deleted, path: String::from("a.txt") },
                Change { kind: ChangeKind::Modified, path: String::from("c.txt") },
                Change { kind: ChangeKind::Added, path: String::from("d.txt") },
            ]
        );
        let patch = format_patch("sync\nwork", Some("https://example.invalid/r"), 7, &body);
        assert!(patch.starts_with("# vibeOS patch\n# Revision: 7\n# Subject: sync work\n# Source: https://example.invalid/r\n\n"));
        assert!(patch.contains("diff --git a/a.txt b/a.txt\n"));
        assert!(patch.contains("diff --git a/c.txt b/c.txt\n"));
        assert!(patch.contains("diff --git a/d.txt b/d.txt\n"));
    }

    #[test]
    fn large_file_fallback_stays_bounded() {
        let old: String = (0..500).map(|i| alloc::format!("old {i}\n")).collect();
        let new: String = (0..500).map(|i| alloc::format!("new {i}\n")).collect();
        let diff = unified_diff("big.txt", Some(old.as_bytes()), Some(new.as_bytes()));
        assert!(diff.contains("@@ -1,500 +1,500 @@\n"));
    }
}
