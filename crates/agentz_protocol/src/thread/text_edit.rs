//! Changes to texts that grow while a tool runs, so an update carries what changed rather than
//! the whole text again: a command's output streams into the middle of its code block, and the
//! oldest of it falls off the start once it's long ([`TextEdit`]); the messages an agent sent
//! of a call are kept as a list whose oldest middle ones go as new ones come ([`TextsEdit`]).

use serde::{Deserialize, Serialize};

/// The longest needle [`TextEdit::between`] searches the old text for, when the new text
/// starts somewhere inside it.
const NEEDLE_LEN: usize = 64;

/// A change from one text to another: of the old text, the first `start` bytes are kept, the
/// `removed` bytes after them dropped, and the rest kept, with `inserted` put before its last
/// `tail` bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    pub start: usize,
    pub removed: usize,
    pub tail: usize,
    pub inserted: String,
}

impl TextEdit {
    /// The change from `old` to `new`, as small as the two shapes texts change in allow: an
    /// insertion (at the end, or before a closing fence), and that with the start of the old
    /// text dropped, as a bounded output that slid.
    pub fn between(old: &str, new: &str) -> TextEdit {
        let tail = common_suffix(old, new);
        let old_body = &old[..old.len() - tail];
        let new_body = &new[..new.len() - tail];
        let start = common_prefix(old_body, new_body);
        let old_rest = &old_body[start..];
        let new_rest = &new_body[start..];
        let removed = slid_off(old_rest, new_rest);
        let kept = old_rest.len() - removed;
        TextEdit {
            start,
            removed,
            tail,
            inserted: new_rest[kept..].to_string(),
        }
    }

    /// Makes the change to `text`, which must be the text it was made from: one it doesn't
    /// fit is left as it was, and the change refused.
    pub fn apply(&self, text: &mut String) -> anyhow::Result<()> {
        let end = self
            .start
            .checked_add(self.removed)
            .filter(|end| end.saturating_add(self.tail) <= text.len())
            .ok_or_else(|| anyhow::anyhow!("a text edit past the end of the text"))?;
        let insert_at = text.len() - self.tail;
        anyhow::ensure!(
            [self.start, end, insert_at]
                .iter()
                .all(|at| text.is_char_boundary(*at)),
            "a text edit inside a character"
        );
        if self.removed == 0 && self.tail == 0 {
            text.push_str(&self.inserted);
            return Ok(());
        }
        text.insert_str(insert_at, &self.inserted);
        text.replace_range(self.start..end, "");
        Ok(())
    }
}

/// A change from one list of texts to another: of the old list, `removed` texts after the
/// first `start` are dropped; then the texts at `edits`' indices changed, the list cut to
/// `len`, and `added` put at its end.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextsEdit {
    #[serde(default)]
    pub start: usize,
    #[serde(default)]
    pub removed: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<(usize, TextEdit)>,
    pub len: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
}

impl TextsEdit {
    /// The change from `old` to `new`: texts dropped from the middle (the oldest of a bounded
    /// list but its first), texts that changed in place, and texts added at the end.
    pub fn between(old: &[String], new: &[String]) -> TextsEdit {
        let (start, removed) = dropped_texts(old, new).unwrap_or((0, 0));
        let kept: Vec<&String> = old[..start].iter().chain(&old[start + removed..]).collect();
        let edits = kept
            .iter()
            .zip(new)
            .enumerate()
            .filter(|(_, (old, new))| old.as_str() != new.as_str())
            .map(|(index, (old, new))| (index, TextEdit::between(old, new)))
            .collect();
        let len = kept.len().min(new.len());
        TextsEdit {
            start,
            removed,
            edits,
            len,
            added: new[len..].to_vec(),
        }
    }

    /// Makes the change to `texts`, which must be the list it was made from.
    pub fn apply(&self, texts: &mut Vec<String>) -> anyhow::Result<()> {
        let end = self
            .start
            .checked_add(self.removed)
            .filter(|end| *end <= texts.len())
            .ok_or_else(|| anyhow::anyhow!("texts removed past the end of the list"))?;
        let mut changed = texts.clone();
        changed.drain(self.start..end);
        for (index, edit) in &self.edits {
            let text = changed
                .get_mut(*index)
                .ok_or_else(|| anyhow::anyhow!("an edit of text {index}, past the list's end"))?;
            edit.apply(text)?;
        }
        anyhow::ensure!(self.len <= changed.len(), "a list cut longer than it is");
        changed.truncate(self.len);
        changed.extend(self.added.iter().cloned());
        *texts = changed;
        Ok(())
    }
}

/// The texts dropped from `old` that make the rest of it a start of `new`, as `(start,
/// removed)`: a bounded list keeps its first text and drops the next ones as more come.
fn dropped_texts(old: &[String], new: &[String]) -> Option<(usize, usize)> {
    let start = old
        .iter()
        .zip(new)
        .take_while(|(old, new)| old == new)
        .count();
    let rest = &old[start..];
    let new_rest = &new[start..];
    (0..=rest.len())
        .find(|removed| new_rest.starts_with(&rest[*removed..]))
        .filter(|removed| *removed < rest.len() || rest.is_empty())
        .map(|removed| (start, removed))
}

/// How many bytes `old` and `new` end with alike, at a character boundary.
fn common_suffix(old: &str, new: &str) -> usize {
    let mut len = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take_while(|(old, new)| old == new)
        .count();
    // The same bytes end both, so a boundary in one is a boundary in the other.
    while !old.is_char_boundary(old.len() - len) {
        len -= 1;
    }
    len
}

/// How many bytes `old` and `new` start with alike, at a character boundary.
fn common_prefix(old: &str, new: &str) -> usize {
    let mut len = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(old, new)| old == new)
        .count();
    while !old.is_char_boundary(len) {
        len -= 1;
    }
    len
}

/// How many bytes to drop from the start of `old` for the rest of it to start `new`: none
/// when `new` only adds to it, and all of it when they share nothing.
fn slid_off(old: &str, new: &str) -> usize {
    if new.starts_with(old) {
        return 0;
    }
    if new.is_empty() {
        return old.len();
    }
    let mut needle_len = new.len().min(NEEDLE_LEN);
    while !new.is_char_boundary(needle_len) {
        needle_len -= 1;
    }
    let needle = &new[..needle_len];
    // The first match keeps the most of the old text.
    old.match_indices(needle)
        .map(|(at, _)| at)
        .find(|at| new.starts_with(&old[*at..]))
        .unwrap_or(old.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(old: &str, new: &str) -> TextEdit {
        let edit = TextEdit::between(old, new);
        let mut text = old.to_string();
        edit.apply(&mut text).expect("the edit fits");
        assert_eq!(text, new, "{old:?} to {new:?} by {edit:?}");
        edit
    }

    #[test]
    fn text_that_grows_goes_as_what_it_gained() {
        let edit = round_trip("Hello", "Hello there");
        assert_eq!(edit.inserted, " there");
        assert_eq!((edit.removed, edit.tail), (0, 0));
    }

    #[test]
    fn output_grows_inside_its_code_block() {
        let edit = round_trip("```live\nline 1\n\n```", "```live\nline 1\nline 2\n\n```");
        assert_eq!(edit.inserted.len(), "line 2\n".len());
        assert_eq!(edit.removed, 0);
    }

    #[test]
    fn bounded_output_that_slid_drops_its_start() {
        let old_output: String = (0..200).map(|line| format!("line {line}\n")).collect();
        let new_output: String = (20..230).map(|line| format!("line {line}\n")).collect();
        let old = format!("```live\n{old_output}\n```");
        let new = format!("```live\n{new_output}\n```");
        let edit = round_trip(&old, &new);
        assert!(edit.removed > 0);
        assert!(
            edit.inserted.len() < 400,
            "sent again: {}",
            edit.inserted.len()
        );
    }

    #[test]
    fn unrelated_texts_go_whole() {
        let edit = round_trip("abc", "xyz");
        assert_eq!(edit.inserted, "xyz");
        round_trip("", "new");
        round_trip("old", "");
        round_trip("same", "same");
    }

    #[test]
    fn edits_keep_to_characters() {
        round_trip("héllo wörld", "héllo wörld, ça va");
        round_trip("日本語のテキスト", "日本語テキスト");
        round_trip("ééé", "éé");
        round_trip("aé", "aè");
        round_trip("ü", "üü");
    }

    #[test]
    fn edits_round_trip_whatever_the_texts() {
        // A small generator, so the texts mix shared starts, ends and middles.
        let mut seed = 0x2545_f491_u64;
        let mut next = move |bound: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % bound as u64) as usize
        };
        let pieces = ["a", "b", "ab", "é", "\n", "```", "line ", "日本", "x"];
        for _ in 0..2_000 {
            let text = |next: &mut dyn FnMut(usize) -> usize| {
                (0..next(12))
                    .map(|_| pieces[next(pieces.len())])
                    .collect::<String>()
            };
            let old = text(&mut next);
            let new = match next(3) {
                0 => text(&mut next),
                1 => format!("{}{}", old, text(&mut next)),
                _ => {
                    let cut = old
                        .char_indices()
                        .map(|(at, _)| at)
                        .nth(next(old.chars().count().max(1)))
                        .unwrap_or(0);
                    format!("{}{}", &old[cut..], text(&mut next))
                }
            };
            round_trip(&old, &new);
        }
    }

    #[test]
    fn an_edit_that_does_not_fit_is_refused() {
        let edit = TextEdit::between("Hello there", "Hello here");
        let mut text = "Hi".to_string();
        assert!(edit.apply(&mut text).is_err());
        assert_eq!(text, "Hi");
    }

    fn texts(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    fn texts_round_trip(old: &[String], new: &[String]) -> TextsEdit {
        let edit = TextsEdit::between(old, new);
        let mut list = old.to_vec();
        edit.apply(&mut list).expect("the edit fits");
        assert_eq!(list, new, "{old:?} to {new:?} by {edit:?}");
        edit
    }

    #[test]
    fn a_bounded_list_drops_its_middle_and_adds_at_the_end() {
        let edit = texts_round_trip(&texts(&["a", "b", "c", "d"]), &texts(&["a", "c", "d", "e"]));
        assert_eq!((edit.start, edit.removed), (1, 1));
        assert_eq!(edit.added, texts(&["e"]));
        assert!(edit.edits.is_empty());
    }

    #[test]
    fn a_list_whose_text_grows_sends_what_it_gained() {
        let edit = texts_round_trip(&texts(&["```live\na\n```"]), &texts(&["```live\nab\n```"]));
        assert_eq!(edit.edits.len(), 1);
        assert_eq!(edit.edits[0].1.inserted, "b");
        let edit = texts_round_trip(&texts(&["one"]), &texts(&["one two", "three"]));
        assert_eq!(edit.added, texts(&["three"]));
        texts_round_trip(&texts(&["a", "b"]), &texts(&[]));
        texts_round_trip(&texts(&[]), &texts(&["a", "b"]));
        texts_round_trip(&texts(&["a", "b", "c"]), &texts(&["x"]));
        texts_round_trip(&texts(&["a", "b", "c"]), &texts(&["a", "b"]));
    }
}
