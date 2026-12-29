//! Words dictation should spell your way (`design/upstream-features`, topic 9 B): the terms in
//! Settings › Dictation › Vocabulary, Dictator's vocabulary (`DictationVocabulary.swift`, from
//! its commits cf87d1a, a6608ef and 4a22102). The written words go to tinyasr as phrases to
//! lean to (`speech::Options::phrases`), which can hear one it would have missed but knows
//! nothing of how the user says it. So once words are heard, a term's "sounds like" spellings
//! are replaced by its written one as whole words in every dictation, and the written words go
//! to clean-up ([`crate::dictation::cleanup`]) as words to spell exactly. A term that would
//! make the replacements ambiguous (repeated, chained, inside or overlapping another) isn't
//! applied, and Settings lists it with why.

mod matching;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use unicode_segmentation::UnicodeSegmentation as _;

use crate::app_settings::DictationTerm;

/// Dictator's limits: how many spellings in all, and how long each may be.
pub const MAXIMUM_LINES: usize = 300;
pub const MAXIMUM_LENGTH: usize = 100;
pub const MAXIMUM_WORDS: usize = 5;
/// How many words clean-up is given to spell, before its 2,000 characters. tinyasr takes the
/// first 64 of them.
const MAXIMUM_HINTS: usize = 100;

/// Why a spelling isn't applied, as Dictator's `Rejection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    Lines,
    Length,
    Words,
    Empty,
    Duplicate,
    Chain,
    Nested,
    Overlap,
    Conflict,
}

impl Rejection {
    /// Dictator's reasons, for terms in rows rather than lines.
    pub fn label(self) -> &'static str {
        match self {
            Self::Lines => "over 300 spellings",
            Self::Length => "over 100 characters",
            Self::Words => "over 5 words",
            Self::Empty => "empty",
            Self::Duplicate => "repeated",
            Self::Chain => "written as another term sounds",
            Self::Nested => "inside another term",
            Self::Overlap => "overlaps another term",
            Self::Conflict => "conflicts with another term",
        }
    }
}

/// A spelling heard and what it's written as.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pair {
    heard: String,
    written: String,
}

/// A pair with its keys and words, as the checks compare them.
struct Row {
    pair: Pair,
    heard_key: String,
    written_key: String,
    heard: Vec<String>,
    written: Vec<String>,
}

impl Row {
    fn new(pair: Pair) -> Self {
        Self {
            heard_key: key(&pair.heard),
            written_key: key(&pair.written),
            heard: words(&pair.heard),
            written: words(&pair.written),
            pair,
        }
    }

    /// The spellings the replacement matches: what's heard, and the written words too when
    /// they differ, so `agentz` is written `agentZ` as well.
    fn alternatives(&self) -> Vec<&[String]> {
        if self.heard_key == self.written_key {
            vec![&self.heard]
        } else {
            vec![&self.heard, &self.written]
        }
    }
}

/// Phrases by their words, to find those sharing a word with another without comparing each
/// with all.
#[derive(Default)]
struct TokenIndex {
    items: Vec<(usize, Vec<String>)>,
    buckets: HashMap<String, Vec<usize>>,
}

impl TokenIndex {
    fn add(&mut self, words: &[String], owner: usize) {
        let id = self.items.len();
        self.items.push((owner, words.to_vec()));
        let unique: HashSet<&String> = words.iter().collect();
        for word in unique {
            self.buckets.entry(word.clone()).or_default().push(id);
        }
    }

    fn near(&self, words: &[String]) -> Vec<&(usize, Vec<String>)> {
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        let unique: HashSet<&String> = words.iter().collect();
        for word in unique {
            for id in self.buckets.get(word).into_iter().flatten() {
                if seen.insert(*id) {
                    found.push(&self.items[*id]);
                }
            }
        }
        found
    }

    fn blocks(&self, words: &[String]) -> bool {
        self.near(words)
            .iter()
            .any(|(_, other)| overlaps(words, other))
    }
}

/// The vocabulary as dictation applies it: the replacements, the words clean-up is given, and
/// the spellings it couldn't use.
#[derive(Default)]
pub struct Vocabulary {
    /// What wasn't applied, and why, in the order found.
    pub rejected: Vec<(String, Rejection)>,
    /// The written words recognition leans to and clean-up is told to spell exactly, the first
    /// 100.
    pub hints: Vec<String>,
    /// Each spelling's key to its written form; `None` for a plain term, matched so no
    /// replacement overlaps it but left as it was said.
    table: HashMap<String, Option<String>>,
    /// The phrases of more than one word by their first word, for [`Self::hold_back`].
    phrases_by_first_word: HashMap<String, Vec<Vec<String>>>,
    /// The keys to match, longest first; empty when nothing is replaced.
    phrases: Vec<Vec<char>>,
}

impl Vocabulary {
    pub fn new(entries: &[DictationTerm]) -> Self {
        let validated = validate(entries);
        let mut hinted = HashSet::new();
        let hints = validated
            .terms
            .iter()
            .chain(validated.kept.iter().map(|row| &row.pair.written))
            .filter(|hint| hinted.insert(key(hint)))
            .take(MAXIMUM_HINTS)
            .cloned()
            .collect();
        let mut table = HashMap::new();
        for term in &validated.terms {
            table.insert(key(term), None);
        }
        for row in &validated.kept {
            table.insert(row.written_key.clone(), Some(row.pair.written.clone()));
        }
        for row in &validated.kept {
            table.insert(row.heard_key.clone(), Some(row.pair.written.clone()));
        }
        let mut phrases_by_first_word: HashMap<String, Vec<Vec<String>>> = HashMap::new();
        for phrase in table.keys() {
            let words: Vec<String> = phrase.split(' ').map(str::to_string).collect();
            if words.len() > 1 {
                phrases_by_first_word
                    .entry(strip(&words[0]).to_string())
                    .or_default()
                    .push(words);
            }
        }
        // A vocabulary of plain terms changes nothing, so it matches nothing (4a22102).
        let phrases = if validated.kept.is_empty() {
            Vec::new()
        } else {
            matching::longest_first(table.keys())
        };
        Self {
            rejected: validated.rejected,
            hints,
            table,
            phrases_by_first_word,
            phrases,
        }
    }

    /// `text` with each spelling heard written as its term, as whole words, case aside. A
    /// lower-case term starting a sentence gets a capital.
    pub fn apply(&self, text: &str) -> String {
        if self.phrases.is_empty() {
            return text.to_string();
        }
        matching::replace(text, &self.phrases, |phrase| {
            self.table.get(phrase).cloned().flatten()
        })
    }

    /// The decided words and those still heard, applied, with any words at the end of the
    /// decided ones that could start a longer spelling moved to those still heard, so the
    /// replacement isn't split between them.
    pub fn apply_parts(&self, committed: &str, tentative: &str) -> (String, String) {
        let held = self.hold_back(committed);
        if held == 0 {
            return (self.apply(committed), self.apply(tentative));
        }
        let words: Vec<&str> = committed.split_whitespace().collect();
        let split = words.len() - held;
        let rest = words[split..]
            .iter()
            .copied()
            .chain(Some(tentative.trim()).filter(|tentative| !tentative.is_empty()))
            .collect::<Vec<_>>()
            .join(" ");
        (self.apply(&words[..split].join(" ")), self.apply(&rest))
    }

    /// How many words at the end of `stable` could be the start of a longer spelling (Dictator's
    /// `holdBack`, a6608ef).
    fn hold_back(&self, stable: &str) -> usize {
        if self.phrases_by_first_word.is_empty() {
            return 0;
        }
        let reversed: Vec<String> = stable
            .split_whitespace()
            .rev()
            .take(MAXIMUM_WORDS - 1)
            .map(str::to_lowercase)
            .collect();
        for count in (1..=reversed.len()).rev() {
            let tail: Vec<&str> = reversed[..count].iter().rev().map(String::as_str).collect();
            let holds = self
                .phrases_by_first_word
                .get(strip(tail[0]))
                .is_some_and(|candidates| {
                    candidates
                        .iter()
                        .any(|phrase| phrase.len() > count && holds_after_first_word(&tail, phrase))
                });
            if holds {
                return count;
            }
        }
        0
    }
}

/// Whether `tail` is how `phrase` starts, its first word already matched: the same words, and
/// none but the last ending a sentence or clause the phrase doesn't.
fn holds_after_first_word(tail: &[&str], phrase: &[String]) -> bool {
    tail.iter().enumerate().all(|(index, heard)| {
        let word = &phrase[index];
        if index > 0 && strip(heard) != strip(word) {
            return false;
        }
        index == tail.len() - 1
            || *heard == word
            || !heard
                .chars()
                .next_back()
                .is_some_and(|last| ".,!?;:".contains(last))
    })
}

struct Validated {
    terms: Vec<String>,
    kept: Vec<Row>,
    rejected: Vec<(String, Rejection)>,
}

/// Dictator's checks, in its order: what's too long or too many, then repeated spellings,
/// chains, spellings inside another's written words, overlaps, and conflicting spellings.
fn validate(entries: &[DictationTerm]) -> Validated {
    let mut rejected = Vec::new();
    let mut lines: Vec<(Option<&str>, &str)> = Vec::new();
    for entry in entries {
        if entry.heard.is_empty() {
            lines.push((None, &entry.written));
        } else {
            lines.extend(
                entry
                    .heard
                    .iter()
                    .map(|heard| (Some(heard.as_str()), entry.written.as_str())),
            );
        }
    }
    let mut terms: Vec<String> = Vec::new();
    let mut heard_pairs = Vec::new();
    for (number, (heard, written)) in lines.iter().enumerate() {
        let label = heard.unwrap_or(written);
        let long = length(label) > MAXIMUM_LENGTH || length(written) > MAXIMUM_LENGTH;
        let reason = if number >= MAXIMUM_LINES {
            Some(Rejection::Lines)
        } else if long {
            Some(Rejection::Length)
        } else if key(label).is_empty() || key(written).is_empty() {
            Some(Rejection::Empty)
        } else {
            None
        };
        if let Some(reason) = reason {
            rejected.push((label.to_string(), reason));
            continue;
        }
        match heard {
            Some(heard) => heard_pairs.push(Pair {
                heard: heard.to_string(),
                written: written.to_string(),
            }),
            None => terms.push(written.to_string()),
        }
    }
    terms.retain(|term| {
        let fits = words(term).len() <= MAXIMUM_WORDS;
        if !fits {
            rejected.push((term.clone(), Rejection::Words));
        }
        fits
    });

    let mut rows = Vec::new();
    let mut seen = HashSet::new();
    for pair in heard_pairs {
        let row = Row::new(pair);
        let long = row.heard.len() > MAXIMUM_WORDS || row.written.len() > MAXIMUM_WORDS;
        if long || !seen.insert(row.heard_key.clone()) {
            let reason = if long {
                Rejection::Words
            } else {
                Rejection::Duplicate
            };
            rejected.push((row.pair.heard, reason));
            continue;
        }
        rows.push(row);
    }

    // A spelling written as another is heard would replace twice.
    let mut by_written: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        by_written
            .entry(row.written_key.clone())
            .or_default()
            .push(index);
    }
    let chained: Vec<bool> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            by_written.get(&row.heard_key).is_some_and(|others| {
                others
                    .iter()
                    .any(|other| *other != index && rows[*other].written_key != row.written_key)
            })
        })
        .collect();
    let rows = keep(rows, &chained, Rejection::Chain, &mut rejected);

    // A spelling inside or at the edge of another's written words would rewrite them.
    let mut written = TokenIndex::default();
    for (index, row) in rows.iter().enumerate() {
        if row.written_key != row.heard_key {
            written.add(&row.written, index);
        }
    }
    let nested: Vec<bool> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let both: Vec<String> = row.heard.iter().chain(&row.written).cloned().collect();
            written.near(&both).iter().any(|(owner, other)| {
                if *owner != index && other.len() >= row.heard.len() && contains(other, &row.heard)
                {
                    return true;
                }
                let top = if *owner == index {
                    row.heard.len() - 1
                } else {
                    row.heard.len()
                };
                if edge(&row.heard, other, top) {
                    return true;
                }
                if *owner != index
                    && row.written.len() > row.heard.len()
                    && contains(&row.written, &row.heard)
                {
                    return edge(&row.written, other, row.written.len().min(other.len()));
                }
                false
            })
        })
        .collect();
    let rows = keep(rows, &nested, Rejection::Nested, &mut rejected);

    let mut accepted = TokenIndex::default();
    let mut kept = Vec::new();
    for row in rows {
        let overlapping = self_overlap(&row.heard)
            || accepted
                .near(&row.heard)
                .iter()
                .any(|(_, other)| edge(&row.heard, other, row.heard.len().min(other.len()) - 1));
        if overlapping {
            rejected.push((row.pair.heard, Rejection::Overlap));
        } else {
            accepted.add(&row.heard, kept.len());
            kept.push(row);
        }
    }
    terms.retain(|term| {
        let blocked = accepted.blocks(&words(term));
        if blocked {
            rejected.push((term.clone(), Rejection::Overlap));
        }
        !blocked
    });

    let mut alternatives = TokenIndex::default();
    let mut spellings: HashMap<String, HashSet<String>> = HashMap::new();
    let rows = std::mem::take(&mut kept);
    for row in rows {
        let mine = row.alternatives();
        let blocked = mine.iter().any(|words| self_overlap(words))
            || spellings
                .get(&row.written_key)
                .is_some_and(|known| known.iter().any(|known| *known != row.pair.written))
            || mine.iter().any(|words| {
                alternatives
                    .near(words)
                    .iter()
                    .any(|(_, other)| edge(words, other, words.len().min(other.len()) - 1))
            });
        if blocked {
            rejected.push((row.pair.heard, Rejection::Conflict));
            continue;
        }
        for words in mine {
            alternatives.add(words, kept.len());
        }
        spellings
            .entry(row.written_key.clone())
            .or_default()
            .insert(row.pair.written.clone());
        kept.push(row);
    }
    terms.retain(|term| {
        let blocked = alternatives.blocks(&words(term));
        if blocked {
            rejected.push((term.clone(), Rejection::Conflict));
        }
        !blocked
    });

    Validated {
        terms,
        kept,
        rejected,
    }
}

/// The rows not marked, the marked ones rejected for `reason`.
fn keep(
    rows: Vec<Row>,
    marked: &[bool],
    reason: Rejection,
    rejected: &mut Vec<(String, Rejection)>,
) -> Vec<Row> {
    rows.into_iter()
        .zip(marked)
        .filter_map(|(row, marked)| {
            if *marked {
                rejected.push((row.pair.heard, reason));
                None
            } else {
                Some(row)
            }
        })
        .collect()
}

/// How long a spelling is, in characters as they're seen.
fn length(text: &str) -> usize {
    text.graphemes(true).count()
}

/// A spelling's key: lower-case, its spaces collapsed.
pub(super) fn key(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// `word` without the punctuation around it.
fn strip(word: &str) -> &str {
    word.trim_matches(matching::is_punctuation)
}

#[cfg(test)]
thread_local! {
    /// How often two spellings' words were compared, for the test that it's few.
    static COMPARISONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn contains(big: &[String], small: &[String]) -> bool {
    !small.is_empty() && small.len() <= big.len() && big.windows(small.len()).any(|w| w == small)
}

/// Whether one ends with up to `top` words the other starts with.
fn edge(first: &[String], second: &[String], top: usize) -> bool {
    #[cfg(test)]
    COMPARISONS.with(|comparisons| comparisons.set(comparisons.get() + 1));
    let limit = top.min(first.len()).min(second.len());
    (1..=limit).any(|count| {
        first[first.len() - count..] == second[..count]
            || first[..count] == second[second.len() - count..]
    })
}

fn self_overlap(words: &[String]) -> bool {
    words.len() > 1 && edge(words, words, words.len() - 1)
}

fn overlaps(term: &[String], heard: &[String]) -> bool {
    edge(term, heard, term.len().min(heard.len()) - 1)
        || (term != heard && heard.len() < term.len() && contains(term, heard))
}
