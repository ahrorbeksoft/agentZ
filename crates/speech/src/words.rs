//! A tinyasr session's words as the dictation shows them, and the codes it's started with:
//! shared by the threaded dictation (`dictation/session.rs`) and the browser's (`step.rs`).

use tinyasr::{DEFAULT_CONTEXT_SCORE, Event, Models, Session, Transcription};

use crate::text::{append_words, base, concat, first_joins};

/// The full-context passes' beam (tinyasr's default; Telegram's on a fast device).
const BEAM: usize = 4;
/// The most audio pushed at once, so the text keeps coming while the capture is replayed.
pub(crate) const MAX_PUSH: usize = 320 * 16;

/// A live session in `codes`, starting in the first, leaning to `phrases` in its full-context
/// passes: the streaming pass, whose words are the tentative ones, takes none.
pub(crate) fn live<'m>(
    models: &'m Models,
    codes: &[&str],
    phrases: &[String],
    clock: Option<Box<dyn Fn() -> f64>>,
) -> Session<'m> {
    let mut session = Session::new(
        models,
        codes,
        tinyasr::Options {
            start_lang: codes
                .first()
                .map_or_else(String::new, |code| code.to_string()),
            clock,
            beam: BEAM,
            low_cpu: false,
            ..tinyasr::Options::default()
        },
    );
    session.set_context_phrases(&borrowed(phrases), DEFAULT_CONTEXT_SCORE);
    session
}

/// All of `samples` at once in `codes`, the full-context pass alone, leaning to `phrases`: the
/// words come piece by piece.
pub(crate) fn whole<'m>(
    models: &'m Models,
    samples: &[f32],
    codes: &[&str],
    phrases: &[String],
) -> Transcription<'m> {
    let mut transcription = Transcription::new(models, codes, BEAM);
    transcription.set_context_phrases(&borrowed(phrases), DEFAULT_CONTEXT_SCORE);
    transcription.push(samples);
    transcription.finish();
    transcription
}

fn borrowed(phrases: &[String]) -> Vec<&str> {
    phrases.iter().map(String::as_str).collect()
}

/// The session's words: final ones, and the ones after them that may still change (of which
/// `open_len` bytes came from the full-context pass).
#[derive(Default)]
pub(crate) struct Words {
    pub(crate) committed: String,
    partial: String,
    open_len: usize,
    join: bool,
    pub(crate) heard_language: Option<String>,
}

impl Words {
    pub(crate) fn handle(&mut self, events: Vec<Event>) -> bool {
        let mut changed = false;
        for event in events {
            match event {
                Event::Commit(words) => {
                    append_words(&mut self.committed, &words);
                    changed = true;
                }
                Event::Partial { open, tail } => {
                    self.join = first_joins(&open, &tail);
                    let mut partial = String::new();
                    append_words(&mut partial, &open);
                    self.open_len = partial.len();
                    append_words(&mut partial, &tail);
                    self.partial = partial;
                    changed = true;
                }
                // With tinypar, at the finish: all the words again, in paragraphs.
                Event::Replace(words) => {
                    self.committed.clear();
                    append_words(&mut self.committed, &words);
                    changed = true;
                }
                Event::Language(code) => self.heard_language = Some(base(&code)),
                Event::Eou { .. } => {}
            }
        }
        changed
    }

    /// The shown text's settled part (the final words and the full-context pass's open ones,
    /// Telegram's `[DICT-DRAFT]`) and the streaming pass's guess after it.
    pub(crate) fn shown(&self) -> (String, String) {
        let open = self.partial.get(..self.open_len).unwrap_or_default();
        let tail = self.partial.get(self.open_len..).unwrap_or_default();
        (
            concat(&self.committed, open, self.join),
            tail.trim_start().to_string(),
        )
    }

    pub(crate) fn text(&self) -> String {
        concat(&self.committed, &self.partial, self.join)
    }
}

/// The file's codes for the route's languages: each base language as the variant tinyasr calls
/// it, the writing system the user picked if the file has it, else the plain code if the file
/// has it, else Uzbek's Latin first (Telegram's `FIXED_ORDER`), else the file's first. tinyasr
/// takes only its own codes.
pub(crate) fn codes(
    file_codes: &[&str],
    languages: &[String],
    writing_systems: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    const FIXED_ORDER: [&str; 3] = ["uz-Latn", "uz-Latin-Russian", "uz-Cyrl"];
    languages
        .iter()
        .map(|language| {
            let variants: Vec<&str> = file_codes
                .iter()
                .copied()
                .filter(|code| base(code) == *language)
                .collect();
            let picked = writing_systems.get(language);
            variants
                .iter()
                .find(|code| picked.is_some_and(|picked| code.eq_ignore_ascii_case(picked)))
                .or_else(|| {
                    variants
                        .iter()
                        .find(|code| code.eq_ignore_ascii_case(language))
                })
                .or_else(|| {
                    FIXED_ORDER.iter().find_map(|fixed| {
                        variants
                            .iter()
                            .find(|code| code.eq_ignore_ascii_case(fixed))
                    })
                })
                .or(variants.first())
                .map_or_else(|| language.clone(), |code| code.to_string())
        })
        .collect()
}
