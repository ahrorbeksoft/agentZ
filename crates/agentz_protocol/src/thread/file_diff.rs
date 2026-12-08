//! A file change a tool call shows, and its lines.

use std::path::PathBuf;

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

impl FileDiff {
    /// The lines that differ between the old and new text, as one removed and one added block.
    /// The shared prefix and suffix are trimmed, which is enough for a summary card.
    pub fn changed_lines(&self) -> (Vec<&str>, Vec<&str>) {
        let new_lines: Vec<&str> = self.new_text.lines().collect();
        let Some(old_text) = &self.old_text else {
            return (Vec::new(), new_lines);
        };
        let old_lines: Vec<&str> = old_text.lines().collect();
        let common_prefix = old_lines
            .iter()
            .zip(&new_lines)
            .take_while(|(old, new)| old == new)
            .count();
        let common_suffix = old_lines[common_prefix..]
            .iter()
            .rev()
            .zip(new_lines[common_prefix..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        (
            old_lines[common_prefix..old_lines.len() - common_suffix].to_vec(),
            new_lines[common_prefix..new_lines.len() - common_suffix].to_vec(),
        )
    }

    /// The changed region with up to `context` unchanged lines on each side, as a diff editor
    /// would show it.
    pub fn hunk(&self, context: usize) -> Vec<(DiffLineKind, &str)> {
        self.numbered_hunk(context)
            .into_iter()
            .map(|(kind, _, line)| (kind, line))
            .collect()
    }

    /// [`Self::hunk`], with each line's number in the new file when it's known
    /// ([`Self::start_line`]). Removed lines have none, as in Zed's editor.
    pub fn numbered_hunk(&self, context: usize) -> Vec<(DiffLineKind, Option<u32>, &str)> {
        let number = |index: usize| {
            self.start_line
                .map(|start| start.saturating_add(u32::try_from(index).unwrap_or(u32::MAX)))
        };
        let new_lines: Vec<&str> = self.new_text.lines().collect();
        let old_lines: Vec<&str> = self
            .old_text
            .as_deref()
            .map(|text| text.lines().collect())
            .unwrap_or_default();
        let common_prefix = old_lines
            .iter()
            .zip(&new_lines)
            .take_while(|(old, new)| old == new)
            .count();
        let common_suffix = old_lines[common_prefix..]
            .iter()
            .rev()
            .zip(new_lines[common_prefix..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();

        let mut lines = Vec::new();
        for index in common_prefix.saturating_sub(context)..common_prefix {
            lines.push((DiffLineKind::Context, number(index), new_lines[index]));
        }
        for line in &old_lines[common_prefix..old_lines.len() - common_suffix] {
            lines.push((DiffLineKind::Removed, None, *line));
        }
        for index in common_prefix..new_lines.len() - common_suffix {
            lines.push((DiffLineKind::Added, number(index), new_lines[index]));
        }
        let suffix_start = new_lines.len() - common_suffix;
        for index in suffix_start..(suffix_start + context).min(new_lines.len()) {
            lines.push((DiffLineKind::Context, number(index), new_lines[index]));
        }
        lines
    }

    /// Line counts added and removed, for the "+84 −12" summary.
    pub fn line_counts(&self) -> (usize, usize) {
        let (removed, added) = self.changed_lines();
        (added.len(), removed.len())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffLineKind {
    Context,
    Removed,
    Added,
}
