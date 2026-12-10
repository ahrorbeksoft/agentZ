//! Where dictated words go in the message: at the cursor, in place of the selection, each
//! partial transcript replacing the one before and the final one replacing the last, with the
//! spaces t3code's `resolveTranscriptCommit` puts around them. Typing elsewhere in the message
//! meanwhile moves them along; editing the words themselves stops the dictation there.

use std::ops::Range;

/// Languages written without spaces between words (t3code's `WORD_SPACELESS_LANGUAGES`).
const WORD_SPACELESS_LANGUAGES: [&str; 8] = ["ja", "zh", "cmn", "yue", "th", "lo", "km", "my"];

/// A replacement to make in the message's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

/// The user edited the dictated words while they were coming.
#[derive(Debug, PartialEq, Eq)]
pub struct DraftChanged;

/// Where the dictation's words are in the message.
#[derive(Clone, Debug)]
pub struct Placement {
    /// The message's text after the last edit made for the dictation.
    text: String,
    /// The dictation's words in it, or the selection they replace until there are any.
    range: Range<usize>,
    /// What the selection was, put back if no words come.
    original: String,
}

impl Placement {
    /// At the cursor, or in place of the selection, of `text`.
    pub fn new(text: &str, selection: Range<usize>) -> Self {
        let selection = selection.start.min(text.len())..selection.end.min(text.len());
        Self {
            original: text.get(selection.clone()).unwrap_or_default().to_string(),
            text: text.to_string(),
            range: selection,
        }
    }

    /// The edit that shows `transcript` (empty for none) in `current`, the message's text now,
    /// or `None` when it's shown already.
    pub fn show(
        &mut self,
        current: &str,
        transcript: &str,
        language: &str,
    ) -> Result<Option<Edit>, DraftChanged> {
        self.follow(current)?;
        let transcript = transcript.trim();
        let replacement = if transcript.is_empty() {
            self.original.clone()
        } else {
            spaced(
                &current[..self.range.start],
                &current[self.range.end..],
                transcript,
                language,
                self.original.is_empty(),
            )
        };
        if current[self.range.clone()] == replacement {
            return Ok(None);
        }
        Ok(Some(Edit {
            range: self.range.clone(),
            text: replacement,
        }))
    }

    /// The edit that takes the dictation's words back out, leaving what was selected.
    pub fn restore(&mut self, current: &str) -> Result<Option<Edit>, DraftChanged> {
        self.show(current, "", "")
    }

    /// Notes the message's text after `edit` was made in it, with the dictation's words at
    /// `start`, where the input put them (a mention it touched widens the range).
    pub fn applied(&mut self, text_after: &str, start: usize, edit: &Edit) {
        self.text = text_after.to_string();
        self.range = start..(start + edit.text.len()).min(text_after.len());
    }

    /// Moves the words' range along with what the user typed since the last edit.
    fn follow(&mut self, current: &str) -> Result<(), DraftChanged> {
        if current == self.text {
            return Ok(());
        }
        let old = self.text.as_str();
        let prefix = common_prefix(old, current);
        let suffix = common_suffix(&old[prefix..], &current[prefix..]);
        let changed_end = old.len() - suffix;
        if changed_end <= self.range.start {
            // Before the words (or right at them while there are none yet): they move along.
            let shift = current.len() as isize - old.len() as isize;
            self.range = self.range.start.saturating_add_signed(shift)
                ..self.range.end.saturating_add_signed(shift);
        } else if prefix >= self.range.end {
            // After them: they stay where they are.
        } else if self.range.is_empty() {
            // Around the cursor before any words came: they go where the edit ended.
            let anchor = current.len() - suffix;
            self.range = anchor..anchor;
        } else {
            return Err(DraftChanged);
        }
        self.text = current.to_string();
        Ok(())
    }
}

fn common_prefix(a: &str, b: &str) -> usize {
    let mut length = 0;
    for ((index, x), y) in a.char_indices().zip(b.chars()) {
        if x != y {
            return index;
        }
        length = index + x.len_utf8();
    }
    length
}

fn common_suffix(a: &str, b: &str) -> usize {
    let mut length = 0;
    for (x, y) in a.chars().rev().zip(b.chars().rev()) {
        if x != y {
            break;
        }
        length += x.len_utf8();
    }
    length
}

/// `transcript` with a space before it after a word, and after it before one, unless it lands
/// inside a word (t3code's boundaries for a known language). A selection it replaces keeps the
/// spaces it had.
fn spaced(before: &str, after: &str, transcript: &str, language: &str, at_cursor: bool) -> String {
    let language = language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    if !at_cursor || WORD_SPACELESS_LANGUAGES.contains(&language.as_str()) {
        return transcript.to_string();
    }
    let left = before.chars().next_back();
    let right = after.chars().next();
    let ends_word =
        |character: char| character.is_alphanumeric() || ".!?,:;)]}'\"".contains(character);
    let starts_word = |character: char| character.is_alphanumeric() || "([{'\"".contains(character);
    let left_needs_space = left.is_some_and(ends_word) && right.is_none_or(char::is_whitespace);
    let right_needs_space = right.is_some_and(starts_word) && left.is_none_or(char::is_whitespace);
    format!(
        "{}{transcript}{}",
        if left_needs_space { " " } else { "" },
        if right_needs_space { " " } else { "" }
    )
}
