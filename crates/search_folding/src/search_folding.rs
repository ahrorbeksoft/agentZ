//! Matching what's typed in a search, ignoring case and accents: t3code's `foldSearchText`
//! (`packages/shared/src/path.ts`), so "tim" finds "tìm" and "strasse" finds "Straße", in
//! either Unicode spelling of an accent. Marks on other scripts' letters stay, and curly quotes
//! match straight ones. The app's searches and the server's search of threads' messages fold
//! alike. `ranking.rs` puts what matches in order.

mod ranking;

use std::iter;
use std::ops::Range;

use icu_normalizer::DecomposingNormalizerBorrowed;
use unicode_script::{Script, UnicodeScript as _};

pub use ranking::{MatchRank, RankedFile, SearchQuery, rank_files, typed_line};

/// The combining marks folding drops from Latin letters (t3code's `[\u0300-\u036f]`).
const COMBINING_MARKS: std::ops::RangeInclusive<char> = '\u{300}'..='\u{36f}';

/// t3code's `foldSearchText`: lowercase, with accented Latin letters as plain ones. Other
/// scripts keep their marks, spelled decomposed so either spelling of them matches.
pub fn fold_search_text(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    let mut folded = String::with_capacity(text.len());
    for_each_folded(text, |_, character| {
        folded.push(character);
        true
    });
    folded
}

/// The regular expression that finds `query` in a message's Markdown as it reads on the screen:
/// between two words there can be marks beside the space ("run vp test" in "run **`vp`**
/// _test_") and a line break in its place, but no blank line, which ends a paragraph (t3code's
/// `EXACT_PHRASE_GAP`).
pub fn phrase_pattern(query: &str) -> String {
    const SPACE: &str = r"(?:[^\S\n]+|[^\S\n]*\n[^\S\n]*)";
    const MARKS: &str = "[*_~`]{0,8}";
    let is_mark = |character: char| "*_~`".contains(character);
    let trimmed = query.trim();
    let Some(start) = query.find(trimmed).filter(|_| !trimmed.is_empty()) else {
        return regex::escape(query);
    };
    let mut pattern = regex::escape(&query[..start]);
    let mut before: Option<&str> = None;
    for word in trimmed.split_whitespace() {
        if let Some(before) = before.replace(word) {
            // A word typed with a mark of its own there means that one.
            if before.ends_with(is_mark) || word.starts_with(is_mark) {
                pattern.push_str(SPACE);
            } else {
                pattern.push_str(&format!("{MARKS}{SPACE}{MARKS}"));
            }
        }
        pattern.push_str(&regex::escape(word));
    }
    pattern.push_str(&regex::escape(&query[start + trimmed.len()..]));
    pattern
}

/// Matching a text against what's typed, ignoring case and accents.
pub trait SearchText {
    /// Whether it holds `query`, both folded ([`fold_search_text`]).
    fn search_contains(&self, query: &str) -> bool;
    /// Whether it starts with `query`, both folded ([`fold_search_text`]).
    fn search_starts_with(&self, query: &str) -> bool;
}

impl SearchText for str {
    fn search_contains(&self, query: &str) -> bool {
        fold_search_text(self).contains(&fold_search_text(query))
    }

    fn search_starts_with(&self, query: &str) -> bool {
        fold_search_text(self).starts_with(&fold_search_text(query))
    }
}

/// Where `query` matches `candidate`, ignoring case and accents, as the byte positions of its
/// characters: as a whole where it appears, or else its letters in order.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<Vec<usize>> {
    SearchQuery::new(query)
        .rank(candidate)
        .map(|(_, positions)| positions)
}

/// Where in `text` the part of its folded form ([`fold_search_text`]) at `folded` comes from:
/// the characters that folded into it, with the marks folding dropped after them.
pub fn folded_range(text: &str, folded: Range<usize>) -> Range<usize> {
    if text.is_ascii() {
        return folded.start.min(text.len())..folded.end.min(text.len());
    }
    let mut start = None;
    let mut end = text.len();
    let mut offset = 0;
    for_each_folded(text, |position, character| {
        offset += character.len_utf8();
        if start.is_none() && offset > folded.start {
            start = Some(position);
        }
        if offset >= folded.end {
            end = position;
            return false;
        }
        true
    });
    let start = start.unwrap_or(text.len());
    // Past the character the match ends in, and any marks of it folding dropped.
    let last = end.max(start);
    let end = text[last..]
        .char_indices()
        .skip(1)
        .find(|(_, character)| !COMBINING_MARKS.contains(character))
        .map_or(text.len(), |(offset, _)| last + offset);
    start..end
}

/// Calls `each` with every character of the folded text and where in `text` the character it
/// comes from starts, until it returns false.
fn for_each_folded(text: &str, mut each: impl FnMut(usize, char) -> bool) {
    const NFD: DecomposingNormalizerBorrowed<'static> = DecomposingNormalizerBorrowed::new_nfd();
    const NFKD: DecomposingNormalizerBorrowed<'static> = DecomposingNormalizerBorrowed::new_nfkd();
    // A mark after a Latin letter is the letter's, as t3code's `\p{Script=Latin}\p{M}*` takes
    // it: written decomposed, the accent is a character of its own.
    let mut after_latin = false;
    for (position, character) in text.char_indices() {
        if character.is_ascii() {
            after_latin = character.is_ascii_alphabetic();
            if !each(position, character.to_ascii_lowercase()) {
                return;
            }
            continue;
        }
        // Agents and macOS write the curly ones, and keyboards type the straight ones.
        let straight_quote = match character {
            '\u{2018}' | '\u{2019}' => Some('\''),
            '\u{201c}' | '\u{201d}' => Some('"'),
            _ => None,
        };
        if let Some(quote) = straight_quote {
            after_latin = false;
            if !each(position, quote) {
                return;
            }
            continue;
        }
        for lower in character.to_lowercase() {
            let script = lower.script();
            let keeps_going = if script == Script::Latin {
                after_latin = true;
                match latin_fold(lower) {
                    Some(folded) => folded.chars().all(|folded| each(position, folded)),
                    None => NFKD
                        .normalize_iter(iter::once(lower))
                        .filter(|part| !COMBINING_MARKS.contains(part))
                        .all(|part| each(position, part)),
                }
            } else if after_latin && COMBINING_MARKS.contains(&lower) {
                true
            } else {
                after_latin &= script == Script::Inherited;
                NFD.normalize_iter(iter::once(lower))
                    .all(|part| each(position, part))
            };
            if !keeps_going {
                return;
            }
        }
    }
}

/// t3code's `LATIN_FOLDS`, lowercased as folding lowercases first: Latin letters NFKD leaves
/// whole (ł, ø, ß) or splits with a spacing mark (ŀ, ŉ).
fn latin_fold(letter: char) -> Option<&'static str> {
    Some(match letter {
        'ŀ' => "l",
        'ŉ' => "n",
        'đ' | 'ð' => "d",
        'ß' => "ss",
        'ł' => "l",
        'ø' => "o",
        'æ' => "ae",
        'œ' => "oe",
        'þ' => "th",
        'ħ' => "h",
        'ı' => "i",
        'ĸ' => "q",
        'ŋ' => "n",
        'ŧ' => "t",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_fold_out_of_latin_letters() {
        assert_eq!(fold_search_text("Tìm Kiếm"), "tim kiem");
        assert_eq!(fold_search_text("Straße Łódź Ærø"), "strasse lodz aero");
        // Spelled decomposed, as macOS writes file names.
        assert_eq!(fold_search_text("Cafe\u{301}"), "cafe");
        assert_eq!(fold_search_text("ＡＢＣ"), "abc");
        // Other scripts keep their marks, in either spelling.
        assert_eq!(fold_search_text("ά"), fold_search_text("α\u{301}"));
        assert_ne!(fold_search_text("ά"), "α");
        assert_eq!(
            fold_search_text("한국"),
            fold_search_text("\u{1112}\u{1161}\u{11ab}국")
        );
    }

    #[test]
    fn matches_ignore_case_and_accents() {
        assert!("Tìm kiếm luồng".search_contains("tim"));
        assert!("tim".search_contains("TÌM"));
        assert!("Rèview".search_starts_with("rev"));
        assert!(!"Tìm".search_contains("tom"));
        assert_eq!(fuzzy_match("shp", "shop-landing"), Some(vec![0, 1, 3]));
        assert_eq!(fuzzy_match("all", "All projects"), Some(vec![0, 1, 2]));
        assert_eq!(fuzzy_match("xyz", "shop-landing"), None);
        assert_eq!(fuzzy_match("", "anything"), Some(vec![]));
        assert_eq!(fuzzy_match("é", "café"), Some(vec![3]));
        assert_eq!(fuzzy_match("cafe", "café"), Some(vec![0, 1, 2, 3]));
        assert_eq!(fuzzy_match("tim", "tìm"), Some(vec![0, 1, 3]));
        assert_eq!(
            fuzzy_match("strasse", "Straße"),
            Some(vec![0, 1, 2, 3, 4, 6])
        );
    }

    /// The whole of what's typed lights up where it appears, at a word's start if it's at one,
    /// not letter by letter from the first ones on.
    #[test]
    fn a_whole_match_lights_up_before_scattered_letters() {
        assert_eq!(fuzzy_match("the", "Plot the loss"), Some(vec![5, 6, 7]));
        assert_eq!(fuzzy_match("test", "Latest tests"), Some(vec![7, 8, 9, 10]));
        let name = "agentz: toggle side panel";
        assert_eq!(fuzzy_match("side", name), Some(vec![15, 16, 17, 18]));
        assert_eq!(fuzzy_match("tsp", name), Some(vec![4, 15, 20]));
        assert_eq!(fuzzy_match("diff", name), None);
        assert_eq!(fuzzy_match("kiem", "Tìm kiếm"), Some(vec![5, 6, 7, 10]));
    }

    #[test]
    fn curly_quotes_match_straight_ones() {
        assert!("Don\u{2019}t retry".search_contains("don't"));
        assert!("Don't retry".search_contains("don\u{2019}t"));
        assert!("Say \u{201c}hi\u{201d}".search_contains("\"hi\""));
        assert_eq!(
            fuzzy_match("a's", "Ada\u{2019}s MacBook"),
            Some(vec![2, 3, 6])
        );
    }

    /// Where a match in the folded text is in the text as written.
    #[test]
    fn folded_matches_map_back_to_the_text() {
        let range = |text: &str, query: &str| {
            let folded = fold_search_text(text);
            let start = folded.find(query).expect("a match");
            let range = folded_range(text, start..start + query.len());
            text[range].to_string()
        };
        assert_eq!(range("Wire the Pay Button", "pay button"), "Pay Button");
        assert_eq!(range("Le café ouvert", "cafe"), "café");
        assert_eq!(range("Le cafe\u{301} ouvert", "cafe"), "cafe\u{301}");
        assert_eq!(range("Die Straße hier", "strasse"), "Straße");
        assert_eq!(range("Tìm kiếm", "kiem"), "kiếm");
        assert_eq!(range("Ada\u{2019}s Mac", "ada's"), "Ada\u{2019}s");
    }
}
