//! A file change a tool call shows, and its lines.

use std::path::PathBuf;

use gpui_shared_string::SharedString;
use imara_diff::{Algorithm, Diff, InternedInput};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: PathBuf,
    pub old_text: Option<String>,
    pub new_text: String,
    /// The line in the file `new_text` starts at, when it's known: agents send a whole file,
    /// or a part of it with the line it's at.
    #[serde(default)]
    pub start_line: Option<u32>,
}

/// A line of a [`FileDiff`]'s hunk.
#[derive(Clone, Debug, PartialEq)]
pub struct HunkLine {
    pub kind: DiffLineKind,
    /// The line's number in the new file when it's known ([`FileDiff::start_line`]). Removed
    /// lines have none, as in Zed's editor.
    pub number: Option<u32>,
    pub text: SharedString,
}

impl FileDiff {
    /// The changes, each with up to `context` unchanged lines on both sides, as a diff editor
    /// shows them: a hunk for each run of changes whose lines around don't meet the next's. A
    /// whole file takes a while to compare, so a view keeps them rather than ask each frame.
    pub fn hunks(&self, context: usize) -> Vec<Vec<HunkLine>> {
        let (input, diff) = self.compare();
        let old_line = |index: u32| input.interner[input.before[index as usize]];
        let new_line = |index: usize| input.interner[input.after[index]];
        let numbered = |kind, index: usize| HunkLine {
            kind,
            number: self
                .start_line
                .map(|start| start.saturating_add(u32::try_from(index).unwrap_or(u32::MAX))),
            text: new_line(index).into(),
        };
        let mut hunks: Vec<Vec<HunkLine>> = Vec::new();
        // The new text's lines before this one are shown, or left out between two hunks.
        let mut done = 0;
        let mut changes = diff.hunks().peekable();
        while let Some(change) = changes.next() {
            let added = change.after.start as usize..change.after.end as usize;
            let context_start = added.start.saturating_sub(context);
            let mut hunk = match hunks.pop() {
                Some(hunk) if context_start <= done => hunk,
                earlier => {
                    hunks.extend(earlier);
                    done = context_start;
                    Vec::new()
                }
            };
            hunk.extend((done..added.start).map(|index| numbered(DiffLineKind::Context, index)));
            hunk.extend(change.before.map(|index| HunkLine {
                kind: DiffLineKind::Removed,
                number: None,
                text: old_line(index).into(),
            }));
            hunk.extend(
                added
                    .clone()
                    .map(|index| numbered(DiffLineKind::Added, index)),
            );
            let next = changes
                .peek()
                .map_or(input.after.len(), |next| next.after.start as usize);
            done = (added.end + context).min(next);
            hunk.extend((added.end..done).map(|index| numbered(DiffLineKind::Context, index)));
            hunks.push(hunk);
        }
        hunks
    }

    /// Line counts added and removed, for the "+84 −12" summary.
    pub fn line_counts(&self) -> (usize, usize) {
        if self.old_text.is_none() {
            return (self.new_text.lines().count(), 0);
        }
        let (_, diff) = self.compare();
        (
            diff.count_additions() as usize,
            diff.count_removals() as usize,
        )
    }

    /// The lines that differ, as Zed's editor finds them (`language::text_diff`), with changes
    /// that could be in several places put where a person would read them.
    fn compare(&self) -> (InternedInput<&str>, Diff) {
        let mut input = InternedInput::default();
        input.update_before(self.old_text.as_deref().unwrap_or_default().lines());
        input.update_after(self.new_text.lines());
        let mut diff = Diff::compute(Algorithm::Histogram, &input);
        diff.postprocess_lines(&input);
        (input, diff)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffLineKind {
    Context,
    Removed,
    Added,
}
