//! v1's diffs from v2's git patches: parsing a patch into files and hunks, each hunk a diff with
//! the lines before and after it. Apart because it reads text, not messages.

use serde_json::{Value, json};

/// v1's diffs for a v2 diff, from its git patch: one for each hunk, with the lines it has
/// before and after the change. v1 can't say what a diff without a patch changed.
pub(super) fn v1_diffs(diff: &Value) -> Vec<Value> {
    let Some(text) = diff.pointer("/patch/text").and_then(Value::as_str) else {
        return Vec::new();
    };
    let paths: Vec<&str> = diff
        .get("changes")
        .and_then(Value::as_array)
        .map(|changes| {
            changes
                .iter()
                .filter_map(|change| change.get("path").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    let files = parse_patch(text);
    let named_by_changes = files.len() == paths.len();
    let mut diffs = Vec::new();
    for (index, file) in files.into_iter().enumerate() {
        let path = if named_by_changes {
            paths[index].to_string()
        } else {
            file.path
        };
        for hunk in file.hunks {
            diffs.push(json!({
                "type": "diff",
                "path": path,
                "oldText": (!file.created).then_some(hunk.old),
                "newText": hunk.new,
            }));
        }
    }
    diffs
}

struct PatchFile {
    path: String,
    created: bool,
    hunks: Vec<Hunk>,
}

#[derive(Default)]
struct Hunk {
    old: String,
    new: String,
}

#[derive(Clone, Copy)]
enum Side {
    Old,
    New,
    Both,
}

/// The files of a git patch, with their hunks. A hunk's line counts say where it ends, so a
/// removed line that reads like a header ("-- x") stays in it.
fn parse_patch(text: &str) -> Vec<PatchFile> {
    let mut files: Vec<PatchFile> = Vec::new();
    let mut old_path: Option<String> = None;
    let mut remaining = (0usize, 0usize);
    let mut last_side = None;
    for line in text.lines() {
        // The line before it has no newline at its end.
        if line.starts_with('\\') {
            if let (Some(hunk), Some(side)) = (
                files.last_mut().and_then(|file| file.hunks.last_mut()),
                last_side,
            ) {
                if matches!(side, Side::Old | Side::Both) && hunk.old.ends_with('\n') {
                    hunk.old.pop();
                }
                if matches!(side, Side::New | Side::Both) && hunk.new.ends_with('\n') {
                    hunk.new.pop();
                }
            }
            continue;
        }
        if remaining != (0, 0) {
            let Some(hunk) = files.last_mut().and_then(|file| file.hunks.last_mut()) else {
                remaining = (0, 0);
                continue;
            };
            let (side, text) = match line.as_bytes().first() {
                Some(b'+') => (Side::New, &line[1..]),
                Some(b'-') => (Side::Old, &line[1..]),
                Some(b' ') => (Side::Both, &line[1..]),
                _ => (Side::Both, line),
            };
            if matches!(side, Side::Old | Side::Both) {
                hunk.old.push_str(text);
                hunk.old.push('\n');
                remaining.0 = remaining.0.saturating_sub(1);
            }
            if matches!(side, Side::New | Side::Both) {
                hunk.new.push_str(text);
                hunk.new.push('\n');
                remaining.1 = remaining.1.saturating_sub(1);
            }
            last_side = Some(side);
            continue;
        }
        if let Some(path) = line.strip_prefix("--- ") {
            old_path = Some(header_path(path));
        } else if let Some(path) = line.strip_prefix("+++ ") {
            let new_path = header_path(path);
            let created = old_path.as_deref() == Some("/dev/null");
            let path = if new_path == "/dev/null" {
                old_path.take().unwrap_or_default()
            } else {
                new_path
            };
            old_path = None;
            files.push(PatchFile {
                path,
                created,
                hunks: Vec::new(),
            });
        } else if let Some(header) = line.strip_prefix("@@ ")
            && let Some(file) = files.last_mut()
        {
            remaining = hunk_counts(header);
            file.hunks.push(Hunk::default());
            last_side = None;
        }
    }
    files
}

/// A `---` or `+++` line's path, without git's `a/` or `b/` and what follows a tab.
fn header_path(path: &str) -> String {
    let path = path.split('\t').next().unwrap_or(path);
    if path.starts_with('/') {
        return path.to_string();
    }
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
        .to_string()
}

/// The line counts before and after the change of a hunk header's `-a,b +c,d`.
fn hunk_counts(header: &str) -> (usize, usize) {
    let mut ranges = header.split_whitespace();
    let count = |range: Option<&str>, sign: char| {
        range
            .and_then(|range| range.strip_prefix(sign))
            .map(|range| match range.split_once(',') {
                Some((_, count)) => count.parse().unwrap_or(0),
                None => 1,
            })
            .unwrap_or(0)
    };
    let old = count(ranges.next(), '-');
    let new = count(ranges.next(), '+');
    (old, new)
}
