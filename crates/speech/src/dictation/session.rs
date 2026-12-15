//! One route's tinyasr session on a thread of its own (Telegram's `DictationAsr.Session`): it
//! hears the capture from the start, live, in pieces of at most 320 ms, and once the audio has
//! ended (a route tinylid chose at the stop) only the full-context pass over all of it. Beam 4
//! and not low-CPU, as Telegram runs it on a fast device; its words go out as text.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tinyasr::{Models, Options, Session, Transcription};

use super::{Shared, Update, platform};
use crate::route::Route;
use crate::text::append_words;
use crate::words::{BEAM, MAX_PUSH, Words, codes};

/// How long the session waits for more audio before looking again.
const WAIT: Duration = Duration::from_millis(40);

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
    let codes = codes(
        &file_codes,
        &route.languages,
        &shared.options.writing_systems,
    );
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
        // No words in a language that may not be the one spoken: the whole capture once more,
        // in all the candidates.
        Ok(Some(words)) if words.text().trim().is_empty() => match shared.router.widened(&route) {
            Some(wider) => {
                log::info!(
                    "dictation heard no words in {}: again in {:?}",
                    codes.join(","),
                    wider.languages
                );
                super::run_route(shared, wider);
            }
            None => done(shared, epoch, &route, &words),
        },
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
        let none = std::collections::BTreeMap::new();
        let file = ["uz-Cyrl", "uz-Latin-Russian", "uz-Latn"];
        assert_eq!(codes(&file, &["uz".to_string()], &none), ["uz-Latn"]);
        let file = ["en", "ru", "uk"];
        assert_eq!(
            codes(&file, &["ru".to_string(), "en".to_string()], &none),
            ["ru", "en"]
        );
        let file = ["zh-Hans", "zh-Hant"];
        assert_eq!(codes(&file, &["zh".to_string()], &none), ["zh-Hans"]);
        assert_eq!(codes(&file, &["de".to_string()], &none), ["de"]);
    }

    #[test]
    fn the_picked_writing_system_wins() {
        let picked = std::collections::BTreeMap::from([
            ("uz".to_string(), "uz-Cyrl".to_string()),
            ("sr".to_string(), "sr_latn".to_string()),
        ]);
        let file = ["en", "uz-Latn", "uz-Latin-Russian", "uz-Cyrl"];
        assert_eq!(
            codes(&file, &["uz".to_string(), "en".to_string()], &picked),
            ["uz-Cyrl", "en"]
        );
        let file = ["sr", "sr_latn", "hr"];
        assert_eq!(codes(&file, &["sr".to_string()], &picked), ["sr_latn"]);
        // A pick the file doesn't have falls back as before.
        let file = ["zh-Hans", "zh-Hant"];
        let odd = std::collections::BTreeMap::from([("zh".to_string(), "zh-XX".to_string())]);
        assert_eq!(codes(&file, &["zh".to_string()], &odd), ["zh-Hans"]);
    }
}
