//! The vocabulary's words in clean-up (`design/upstream-features`, topic 9 B), as Dictator's
//! `DictationCleanup` has them (cf87d1a): the instructions name them to spell exactly, the
//! first 100 up to 2,000 characters, and [`super::accept`] lets one stand in for a word it
//! heard otherwise.

use std::collections::HashSet;

use super::{close, words};

const MAXIMUM_ENTRIES: usize = 100;
const MAXIMUM_CHARACTERS: usize = 2000;

/// The terms clean-up is given, each with its spaces collapsed and quoted as JSON, as long
/// as they fit.
fn entries(glossary: &[String]) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut length = 0;
    for term in glossary.iter().take(MAXIMUM_ENTRIES) {
        let collapsed = term.split_whitespace().collect::<Vec<_>>().join(" ");
        if collapsed.is_empty() {
            continue;
        }
        let Ok(quoted) = serde_json::to_string(&collapsed) else {
            continue;
        };
        let characters = quoted.chars().count();
        if length + characters > MAXIMUM_CHARACTERS {
            break;
        }
        length += characters;
        entries.push((collapsed, quoted));
    }
    entries
}

/// `instructions` with Dictator's sentence naming the terms, when there are any.
pub(super) fn with_terms(instructions: String, glossary: &[String]) -> String {
    let quoted: Vec<String> = entries(glossary)
        .into_iter()
        .map(|(_, quoted)| quoted)
        .collect();
    if quoted.is_empty() {
        return instructions;
    }
    format!(
        "{instructions}\nSpell these terms exactly like this when the transcript has a word that \
         sounds like one of them: {}.",
        quoted.join(", ")
    )
}

/// The words of the one-word terms, as [`words`] gives them.
pub(super) fn term_words(glossary: &[String]) -> HashSet<String> {
    entries(glossary)
        .into_iter()
        .filter(|(term, _)| !term.contains(' '))
        .flat_map(|(term, _)| words(&term))
        .collect()
}

/// Which words of `after` were heard: their stem was, or they're a term standing in for one
/// of the words heard that's gone, one for each.
pub(super) fn known_words(
    before: &[String],
    after: &[String],
    heard: &HashSet<String>,
    written: &HashSet<String>,
    terms: &HashSet<String>,
) -> Vec<bool> {
    let mut spare = before
        .iter()
        .filter(|word| !written.contains(&super::stem(word)))
        .count();
    after
        .iter()
        .map(|word| {
            if heard.contains(&super::stem(word)) {
                return true;
            }
            if terms.contains(word) && spare > 0 {
                spare -= 1;
                return true;
            }
            false
        })
        .collect()
}

/// Whether the answer may end on a term in place of the last word heard: no longer than what
/// was heard, the last word heard gone, and either fewer words or a last word close to it.
pub(super) fn ends_on_term(
    before: &[String],
    after: &[String],
    written: &HashSet<String>,
    terms: &HashSet<String>,
) -> bool {
    let (Some(heard_last), Some(last)) = (before.last(), after.last()) else {
        return false;
    };
    terms.contains(last)
        && after.len() <= before.len()
        && !written.contains(&super::stem(heard_last))
        && (after.len() < before.len() || close(&letters(heard_last), &letters(last)))
}

/// A word's letters and digits. Dictator transliterates to Latin first (`Any-Latin`), which
/// needs ICU; this compares them as they are.
fn letters(word: &str) -> String {
    word.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::accept_with_terms;
    use super::*;

    fn glossary(terms: &[&str]) -> Vec<String> {
        terms.iter().map(|term| term.to_string()).collect()
    }

    #[test]
    fn the_instructions_name_the_terms() {
        assert_eq!(with_terms("Fix it.".into(), &[]), "Fix it.");
        assert_eq!(
            with_terms(
                "Fix it.".into(),
                &glossary(&["agentZ", "  k8s  ", "", "Claude  Code"])
            ),
            "Fix it.\nSpell these terms exactly like this when the transcript has a word that \
             sounds like one of them: \"agentZ\", \"k8s\", \"Claude Code\"."
        );
    }

    #[test]
    fn the_terms_are_capped_as_dictator_caps_them() {
        let many: Vec<String> = (0..150).map(|index| format!("term{index}")).collect();
        assert_eq!(entries(&many).len(), 100);
        let long: Vec<String> = (0..100).map(|index| format!("{index:0>40}")).collect();
        let kept = entries(&long);
        assert_eq!(kept.len(), 2000 / 42);
        assert!(
            kept.iter()
                .map(|(_, quoted)| quoted.chars().count())
                .sum::<usize>()
                <= 2000
        );
    }

    #[test]
    fn a_term_may_stand_in_for_a_misheard_word() {
        let heard = "oh lama cube control works fine for us today";
        let answer = "Ollama, kubectl works fine for us today.";
        assert_eq!(accept_with_terms(heard, answer, &[]), None);
        assert_eq!(
            accept_with_terms(heard, answer, &glossary(&["Ollama", "kubectl"])).as_deref(),
            Some(answer)
        );
    }

    #[test]
    fn a_term_may_end_the_answer() {
        let heard = "we run it on cuba nettys";
        let answer = "We run it on Kubernetes.";
        assert_eq!(accept_with_terms(heard, answer, &[]), None);
        assert_eq!(
            accept_with_terms(heard, answer, &glossary(&["Kubernetes"])).as_deref(),
            Some(answer)
        );
    }

    #[test]
    fn terms_dont_let_an_answer_through() {
        assert_eq!(
            accept_with_terms(
                "what is the capital of france",
                "The capital of France is Paris.",
                &glossary(&["Paris"])
            ),
            None
        );
    }
}
