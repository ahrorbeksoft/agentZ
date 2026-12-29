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

/// What a transcript shows: perhaps an edit, and where its still-changing guess is in the
/// replacement (whose start is the dictation range's even when the text is already right).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub edit: Option<Edit>,
    pub volatile: Option<Range<usize>>,
}

/// The text to show: the decided words, then those still being heard.
#[cfg(test)]
pub(crate) fn transcript(committed: &str, tentative: &str) -> String {
    join_transcript(committed, tentative).0
}

/// The transcript and the separator's length between its parts, as Dictator's
/// `LanguageText.join` decides: punctuation and opening characters join without a space.
fn join_transcript(committed: &str, tentative: &str) -> (String, usize) {
    let committed = committed.trim();
    let tentative = tentative.trim();
    if committed.is_empty() {
        return (tentative.to_string(), 0);
    }
    if tentative.is_empty() {
        return (committed.to_string(), 0);
    }
    let opening = |character: char| {
        matches!(
            character,
            '(' | '[' | '{' | '«' | '“' | '‘' | '"' | '\'' | '@' | '#' | '/'
        )
    };
    let closing = |character: char| {
        matches!(
            character,
            '.' | ',' | '!' | '?' | ';' | ':' | ')' | ']' | '}' | '»' | '”' | '’' | '…'
        )
    };
    let separated = committed
        .chars()
        .next_back()
        .is_some_and(|last| !opening(last))
        && tentative
            .chars()
            .next()
            .is_some_and(|first| !closing(first));
    let separator = usize::from(separated);
    (
        format!("{committed}{}{tentative}", if separated { " " } else { "" }),
        separator,
    )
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
    /// Whether an edit was made for the dictation yet.
    has_edited: bool,
}

impl Placement {
    /// At the cursor, or in place of the selection, of `text`.
    pub fn new(text: &str, selection: Range<usize>) -> Self {
        let selection = selection.start.min(text.len())..selection.end.min(text.len());
        Self {
            original: text.get(selection.clone()).unwrap_or_default().to_string(),
            text: text.to_string(),
            range: selection,
            has_edited: false,
        }
    }

    /// The edit that shows `transcript` (empty for none) in `current`, the message's text now,
    /// or `None` when it's shown already. The transcript is all settled here; the session uses
    /// [`Self::show_parts`], which knows the guess still changing.
    pub fn show(
        &mut self,
        current: &str,
        transcript: &str,
        language: &str,
    ) -> Result<Option<Edit>, DraftChanged> {
        self.show_parts(current, transcript, "", language)
            .map(|shown| shown.edit)
    }

    /// The edit that shows the decided and still-changing words in `current`. `volatile` is
    /// relative to the replacement's start, so it can be dimmed even when the replacement is
    /// already in the text and no edit is needed.
    pub fn show_parts(
        &mut self,
        current: &str,
        committed: &str,
        tentative: &str,
        language: &str,
    ) -> Result<Shown, DraftChanged> {
        self.follow(current)?;
        let committed = committed.trim();
        let tentative = tentative.trim();
        let (transcript, separator) = join_transcript(committed, tentative);
        let (replacement, transcript_start) = if transcript.is_empty() {
            (self.original.clone(), 0)
        } else {
            spaced(
                &current[..self.range.start],
                &current[self.range.end..],
                &transcript,
                language,
                self.original.is_empty(),
            )
        };
        let volatile = if tentative.is_empty() {
            None
        } else {
            // The parts are in the replacement in bytes, as the input's ranges are.
            let in_transcript = if committed.is_empty() {
                0
            } else {
                committed.len() + separator
            };
            let start = transcript_start + in_transcript;
            let end = start + tentative.len();
            (end <= replacement.len()).then_some(start..end)
        };
        let edit = (current[self.range.clone()] != replacement).then_some(Edit {
            range: self.range.clone(),
            text: replacement,
        });
        Ok(Shown { edit, volatile })
    }

    /// Whether the message was edited for this dictation, so its next words replace a guess of
    /// its own.
    pub fn has_edited(&self) -> bool {
        self.has_edited
    }

    /// Where the dictation range starts in the message, for a volatile range that needed no
    /// edit.
    pub fn start(&self) -> usize {
        self.range.start
    }

    /// Where the dictation's words are in `current`, the message's text now, as clean-up dims
    /// them; an error once the user edited them.
    pub fn words(&mut self, current: &str) -> Result<Range<usize>, DraftChanged> {
        self.follow(current)?;
        Ok(self.range.clone())
    }

    /// The edit that takes the dictation's words back out, leaving what was selected.
    pub fn restore(&mut self, current: &str) -> Result<Option<Edit>, DraftChanged> {
        self.show(current, "", "")
    }

    /// Notes the message's text after `edit` was made in it, with the dictation's words at
    /// `start`, where the input put them (a mention it touched widens the range).
    pub fn applied(&mut self, text_after: &str, start: usize, edit: &Edit) {
        self.has_edited = true;
        self.text = text_after.to_string();
        self.range = start..(start + edit.text.len()).min(text_after.len());
    }

    /// Goes on in another composer, which holds `text` with the words at `range`.
    pub fn move_to(&mut self, text: &str, range: Range<usize>) {
        if !self.has_edited {
            // Its mentions can read differently there.
            self.original = text.get(range.clone()).unwrap_or_default().to_string();
        }
        self.text = text.to_string();
        self.range = range;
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
fn spaced(
    before: &str,
    after: &str,
    transcript: &str,
    language: &str,
    at_cursor: bool,
) -> (String, usize) {
    let language = language
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    if !at_cursor || WORD_SPACELESS_LANGUAGES.contains(&language.as_str()) {
        return (transcript.to_string(), 0);
    }
    let left = before.chars().next_back();
    let right = after.chars().next();
    let starts_word = |character: char| character.is_alphanumeric() || "([{'\"".contains(character);
    let left_needs_space = ends_word(before, transcript) && right.is_none_or(char::is_whitespace);
    let right_needs_space = right.is_some_and(starts_word) && left.is_none_or(char::is_whitespace);
    let before_space = if left_needs_space { " " } else { "" };
    (
        format!(
            "{before_space}{transcript}{}",
            if right_needs_space { " " } else { "" }
        ),
        before_space.len(),
    )
}

/// Whether `transcript` needs a space after `before`. Past t3code's letters, digits and marks,
/// a closing quote, a degree and an emoji end a word, and so do a percent sign and a currency
/// right after a number: `$HOME` and `%s` stay whole.
fn ends_word(before: &str, transcript: &str) -> bool {
    let mut characters = before.chars().rev().peekable();
    // An emoji's own variation mark.
    characters.next_if_eq(&'\u{fe0f}');
    let Some(last) = characters.next() else {
        return false;
    };
    if last.is_alphanumeric() || ".!?,:;)]}'\"".contains(last) {
        return true;
    }
    let is_mark = "’”…°℃℉".contains(last)
        || is_emoji(last)
        || "%‰$€£¥₩₽₴₸₺₹".contains(last)
            && characters
                .next()
                .is_some_and(|character| character.is_ascii_digit());
    is_mark
        && !transcript
            .starts_with(|character: char| character.is_ascii_punctuation() || character == '…')
}

fn is_emoji(character: char) -> bool {
    matches!(character, '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
}
