//! One route's tinyasr session on a thread of its own (Telegram's `DictationAsr.Session`): it
//! hears the capture from the start, live, in pieces of at most 320 ms, and once the audio has
//! ended (a route tinylid chose at the stop) only the full-context pass over all of it. Beam 4
//! and not low-CPU, as Telegram runs it on a fast device; its words go out as text.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tinyasr::{Event, Models, Options, Session, Transcription};

use super::{Shared, Update, platform};
use crate::route::Route;
use crate::text::{append_words, base, concat, first_joins};

/// The full-context passes' beam (tinyasr's default; Telegram's on a fast device).
const BEAM: usize = 4;
/// The most audio pushed at once, so the text keeps coming while the capture is replayed.
const MAX_PUSH: usize = 320 * 16;
/// How long the session waits for more audio before looking again.
const WAIT: Duration = Duration::from_millis(40);

/// The session's words: final ones, and the ones after them that may still change (of which
/// `open_len` bytes came from the full-context pass).
#[derive(Default)]
struct Words {
    committed: String,
    partial: String,
    open_len: usize,
    join: bool,
    heard_language: Option<String>,
}

impl Words {
    fn handle(&mut self, events: Vec<Event>) -> bool {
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
    fn shown(&self) -> (String, String) {
        let open = self.partial.get(..self.open_len).unwrap_or_default();
        let tail = self.partial.get(self.open_len..).unwrap_or_default();
        (
            concat(&self.committed, open, self.join),
            tail.trim_start().to_string(),
        )
    }

    fn text(&self) -> String {
        concat(&self.committed, &self.partial, self.join)
    }
}

/// The file's codes for the route's languages: each base language as the variant tinyasr calls
/// it, the plain code if the file has it, else Uzbek's Latin first (Telegram's `FIXED_ORDER`),
/// else the file's first. tinyasr takes only its own codes.
fn codes(file_codes: &[&str], languages: &[String]) -> Vec<String> {
    const FIXED_ORDER: [&str; 3] = ["uz-Latn", "uz-Latin-Russian", "uz-Cyrl"];
    languages
        .iter()
        .map(|language| {
            let variants: Vec<&str> = file_codes
                .iter()
                .copied()
                .filter(|code| base(code) == *language)
                .collect();
            variants
                .iter()
                .find(|code| code.eq_ignore_ascii_case(language))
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

pub(super) fn run(shared: &Arc<Shared>, epoch: u64, route: Route) {
    platform::raise_priority();
    let models = match shared.engine.models(route.pack) {
        Ok(models) => models,
        Err(error) => {
            shared.fail(epoch, &error);
            return;
        }
    };
    {
        let mut state = shared.state.lock();
        if state.cancelled || state.done || state.requested != epoch {
            return;
        }
        state.running = epoch;
    }
    let file_codes = models.langs();
    let codes = codes(&file_codes, &route.languages);
    let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
    log::info!(
        "dictation session {} in {} (file: {})",
        route.pack.id,
        codes.join(","),
        file_codes.join(",")
    );
    let ended = shared.audio.lock().ended;
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if ended {
            run_file(shared, epoch, &route, &models, &codes)
        } else {
            run_live(shared, epoch, &route, &models, &codes)
        }
    }));
    match outcome {
        Ok(Some(words)) => done(shared, epoch, &route, &words),
        Ok(None) => {}
        Err(_) => shared.fail(epoch, &anyhow::anyhow!("The speech recognizer failed.")),
    }
}

/// The capture, live; `None` once another session took over or the dictation was cancelled.
fn run_live(
    shared: &Shared,
    epoch: u64,
    route: &Route,
    models: &Models,
    codes: &[&str],
) -> Option<Words> {
    let started = Instant::now();
    let mut session = Session::new(
        models,
        codes,
        Options {
            start_lang: codes
                .first()
                .map_or_else(String::new, |code| code.to_string()),
            clock: Some(Box::new(move || started.elapsed().as_secs_f64())),
            beam: BEAM,
            low_cpu: false,
            ..Options::default()
        },
    );
    let mut words = Words::default();
    let mut position = 0;
    let mut busy = Duration::ZERO;
    loop {
        let finishing = {
            let state = shared.state.lock();
            if state.cancelled || state.running != epoch {
                return None;
            }
            state.finish_requested
        };
        let piece = {
            let mut audio = shared.audio.lock();
            if audio.samples.len() > position {
                let end = audio.samples.len().min(position + MAX_PUSH);
                Some(audio.samples[position..end].to_vec())
            } else if finishing {
                None
            } else {
                shared.audio_changed.wait_for(&mut audio, WAIT);
                continue;
            }
        };
        let Some(piece) = piece else {
            words.handle(session.finish());
            log::info!(
                "dictation session finished: {} ms of audio, {} ms busy, {} ms in all",
                position / 16,
                busy.as_millis(),
                started.elapsed().as_millis()
            );
            return Some(words);
        };
        let pushed = Instant::now();
        let events = session.push(&piece);
        busy += pushed.elapsed();
        position += piece.len();
        if words.handle(events) {
            publish(shared, epoch, route, &words);
        }
    }
}

/// All the capture at once, the full-context pass alone: the audio ended before this session
/// started.
fn run_file(
    shared: &Shared,
    epoch: u64,
    route: &Route,
    models: &Models,
    codes: &[&str],
) -> Option<Words> {
    let samples = shared.audio.lock().samples.clone();
    let started = Instant::now();
    let mut words = Words::default();
    for piece in Transcription::new(models, &samples, codes, BEAM) {
        {
            let state = shared.state.lock();
            if state.cancelled || state.running != epoch {
                return None;
            }
        }
        append_words(&mut words.committed, &piece);
        publish(shared, epoch, route, &words);
    }
    log::info!(
        "dictation file pass in {}: {} ms of audio in {} ms",
        codes.join(","),
        samples.len() / 16,
        started.elapsed().as_millis()
    );
    Some(words)
}

/// Shows the words, while the dictation isn't stopping (only the final words come after).
fn publish(shared: &Shared, epoch: u64, route: &Route, words: &Words) {
    let mut state = shared.state.lock();
    if state.cancelled || state.done || state.running != epoch || state.stop_requested {
        return;
    }
    let (committed, tentative) = words.shown();
    if !committed.trim().is_empty() || !tentative.trim().is_empty() {
        state.language = words
            .heard_language
            .clone()
            .unwrap_or_else(|| route.first().to_string());
    }
    shared.send(Update::Text {
        committed,
        tentative,
        language: state.language.clone(),
    });
}

fn done(shared: &Shared, epoch: u64, route: &Route, words: &Words) {
    let mut state = shared.state.lock();
    if state.cancelled || state.done || state.running != epoch {
        return;
    }
    state.done = true;
    let text = words.text().trim().to_string();
    if state.language.is_empty() {
        state.language = words
            .heard_language
            .clone()
            .unwrap_or_else(|| route.first().to_string());
    }
    shared.send(Update::Done {
        text,
        language: state.language.clone(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_files_code_for_each_language() {
        let file = ["uz-Cyrl", "uz-Latin-Russian", "uz-Latn"];
        assert_eq!(codes(&file, &["uz".to_string()]), ["uz-Latn"]);
        let file = ["en", "ru", "uk"];
        assert_eq!(
            codes(&file, &["ru".to_string(), "en".to_string()]),
            ["ru", "en"]
        );
        let file = ["zh-Hans", "zh-Hant"];
        assert_eq!(codes(&file, &["zh".to_string()]), ["zh-Hans"]);
        assert_eq!(codes(&file, &["de".to_string()]), ["de"]);
    }
}
