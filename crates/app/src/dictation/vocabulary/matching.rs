//! Finding spellings as whole words, as Dictator's `wholeWords` pattern does: case aside, any
//! run of spaces or tabs between their words, and not inside a longer word, a URL, an address
//! or a number (`клод.ai`, `@клод`, `порт 3.5`). Rust's `regex` has no look-behind, so the
//! pattern's boundaries are checked by hand.

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory as _};

/// What counts as part of a word: letters, digits, combining marks and the joiners.
fn is_word(character: char) -> bool {
    matches!(character, '\u{200C}' | '\u{200D}')
        || matches!(
            character.general_category_group(),
            GeneralCategoryGroup::Letter
                | GeneralCategoryGroup::Number
                | GeneralCategoryGroup::Mark
        )
}

pub(super) fn is_punctuation(character: char) -> bool {
    character.general_category_group() == GeneralCategoryGroup::Punctuation
}

/// ICU's `\h`: a tab or a space separator.
fn is_horizontal_space(character: char) -> bool {
    character == '\t'
        || (character.general_category_group() == GeneralCategoryGroup::Separator
            && !matches!(character, '\u{2028}' | '\u{2029}'))
}

/// What joins a word to the next one when a letter follows, as in `x.com` or `3-й`.
fn is_joiner(character: char) -> bool {
    matches!(character, '.' | ',' | '-' | '/' | ':' | '\'' | '’')
}

/// The keys as the matcher tries them: longest first, then in order, as the pattern's
/// alternatives were sorted.
pub(super) fn longest_first<'a>(keys: impl Iterator<Item = &'a String>) -> Vec<Vec<char>> {
    let mut phrases: Vec<&String> = keys.filter(|key| !key.is_empty()).collect();
    phrases.sort_by(|a, b| {
        super::length(b)
            .cmp(&super::length(a))
            .then_with(|| a.cmp(b))
    });
    phrases
        .into_iter()
        .map(|phrase| phrase.chars().collect())
        .collect()
}

/// `text` with each phrase found replaced by what `written` gives for it; one it gives
/// nothing for stays as it was, but no other phrase matches inside it.
pub(super) fn replace(
    text: &str,
    phrases: &[Vec<char>],
    written: impl Fn(&str) -> Option<String>,
) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut result = String::with_capacity(text.len());
    let mut last = 0;
    let mut start = 0;
    let mut changed = false;
    while start < characters.len() {
        let found = starts_word(&characters, start)
            .then(|| {
                phrases.iter().find_map(|phrase| {
                    let end = match_at(&characters, start, phrase)?;
                    ends_word(&characters, end).then_some((phrase, end))
                })
            })
            .flatten();
        let Some((phrase, end)) = found else {
            start += 1;
            continue;
        };
        let phrase: String = phrase.iter().collect();
        if let Some(mut replacement) = written(&phrase) {
            if characters[start].is_uppercase()
                && replacement == replacement.to_lowercase()
                && starts_sentence(&characters[..start])
                && let Some(first) = replacement.chars().next()
                && first.is_alphabetic()
            {
                replacement = first
                    .to_uppercase()
                    .chain(replacement.chars().skip(1))
                    .collect();
            }
            result.extend(&characters[last..start]);
            result.push_str(&replacement);
            last = end;
            changed = true;
        }
        start = end;
    }
    if !changed {
        return text.to_string();
    }
    result.extend(&characters[last..]);
    result
}

/// Where `phrase` ends if it's at `start`: its letters case aside, a space in it standing for
/// any run of spaces and tabs.
fn match_at(characters: &[char], start: usize, phrase: &[char]) -> Option<usize> {
    let mut position = start;
    let mut wanted = phrase.iter().peekable();
    while let Some(&expected) = wanted.next() {
        if expected == ' ' {
            let spaces = characters[position..]
                .iter()
                .take_while(|character| is_horizontal_space(**character))
                .count();
            if spaces == 0 {
                return None;
            }
            position += spaces;
            continue;
        }
        let character = *characters.get(position)?;
        let mut lower = character.to_lowercase();
        if lower.next() != Some(expected) {
            return None;
        }
        // A letter whose lower case is longer (İ) matches as many of the phrase's.
        for more in lower {
            if wanted.next() != Some(&more) {
                return None;
            }
        }
        position += 1;
    }
    Some(position)
}

/// No word, `_` or `@` just before, nor a word joined to it by `.`, `-` and the like.
fn starts_word(characters: &[char], start: usize) -> bool {
    let Some(&before) = start.checked_sub(1).and_then(|index| characters.get(index)) else {
        return true;
    };
    if is_word(before) || matches!(before, '_' | '@') {
        return false;
    }
    let joined = is_joiner(before)
        && start
            .checked_sub(2)
            .and_then(|index| characters.get(index))
            .is_some_and(|character| is_word(*character));
    !joined
}

fn ends_word(characters: &[char], end: usize) -> bool {
    let Some(&after) = characters.get(end) else {
        return true;
    };
    if is_word(after) || matches!(after, '_' | '@') {
        return false;
    }
    !(is_joiner(after)
        && characters
            .get(end + 1)
            .is_some_and(|character| is_word(*character)))
}

/// Whether what comes before is nothing, a sentence's end and spaces, or a line break.
fn starts_sentence(before: &[char]) -> bool {
    if before.is_empty() {
        return true;
    }
    let spaces = before
        .iter()
        .rev()
        .take_while(|character| is_horizontal_space(**character))
        .count();
    match before[..before.len() - spaces].last() {
        Some('\n') => true,
        Some('.' | '!' | '?' | '…') => spaces > 0,
        _ => false,
    }
}
