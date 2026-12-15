//! A session's words as text, as Telegram writes them (`DictationAsr.appendWords`, `concat`):
//! words with a space between them, none before one that joins (a Khmer syllable, a Chinese
//! character), and tinypar's line and paragraph breaks as they are.

use tinyasr::Word;

fn is_break(text: &str) -> bool {
    text == "\n" || text == "\n\n"
}

/// Appends `words` to `out`.
pub(crate) fn append_words(out: &mut String, words: &[Word]) {
    for word in words {
        if word.text.is_empty() {
            continue;
        }
        if is_break(&word.text) {
            if !out.is_empty() {
                out.push_str(&word.text);
            }
            continue;
        }
        if !out.is_empty() && !word.join {
            out.push(' ');
        }
        out.push_str(&word.text);
    }
}

/// `text` then `more`, with a space between them unless `join`.
pub(crate) fn concat(text: &str, more: &str, join: bool) -> String {
    if text.is_empty() {
        more.to_string()
    } else if more.is_empty() {
        text.to_string()
    } else if join {
        format!("{text}{more}")
    } else {
        format!("{text} {more}")
    }
}

/// Whether the first of `open`'s words, else of `tail`'s, goes on without a space.
pub(crate) fn first_joins(open: &[Word], tail: &[Word]) -> bool {
    open.first().or(tail.first()).is_some_and(|word| word.join)
}

/// A language code's base language: "uz-Latin-Russian" and "uz_cyrillic" are "uz". The
/// keyboard's codes for Norwegian (Bokmål "nb", Nynorsk "nn") are the packs' and tinylid's
/// "no", and Java's old codes for Hebrew and Indonesian ("iw", "in") theirs.
pub fn base(code: &str) -> String {
    let base = code
        .split(['-', '_'])
        .next()
        .unwrap_or(code)
        .to_ascii_lowercase();
    match base.as_str() {
        "nb" | "nn" => "no".to_string(),
        "iw" => "he".to_string(),
        "in" => "id".to_string(),
        _ => base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, join: bool) -> Word {
        Word {
            text: text.to_string(),
            start: 0.,
            end: 0.,
            join,
        }
    }

    #[test]
    fn base_languages_match_the_packs_codes() {
        assert_eq!(base("uz-Latin-Russian"), "uz");
        assert_eq!(base("sr_latn"), "sr");
        assert_eq!(base("nb-NO"), "no");
        assert_eq!(base("iw"), "he");
        assert_eq!(base("EN-us"), "en");
    }

    #[test]
    fn joins_words_as_telegram_does() {
        let mut out = String::new();
        append_words(&mut out, &[word("\n", true), word("Hello,", false)]);
        append_words(&mut out, &[word("world.", false), word("\n\n", true)]);
        append_words(
            &mut out,
            &[word("Next", true), word("ក", false), word("ា", true)],
        );
        assert_eq!(out, "Hello, world.\n\nNext កា");
        assert_eq!(concat("a", "b", false), "a b");
        assert_eq!(concat("a", "b", true), "ab");
        assert_eq!(concat("", "b", false), "b");
        assert!(first_joins(&[], &[word("x", true)]));
        assert_eq!(base("uz-Latin-Russian"), "uz");
        assert_eq!(base("UZ_cyrillic"), "uz");
    }
}
