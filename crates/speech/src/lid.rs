//! tinylid's verdicts on the user's speech, as Telegram takes them (`DictationLid`): it hears only
//! the speech (pauses and the room's noise cut out), at most 30 s of it, and how sure it has to be
//! of a language grows less strict as it hears more.

use crate::route::{Route, Router};

/// The most speech tinylid hears: 30 s.
pub const MAX_SPEECH_SAMPLES: usize = 30 * 16_000;

/// Speech heard (ms, pauses cut) at which a dictation asks tinylid again (Telegram's
/// `ASR_LID_STEPS`); after the last, only after pauses.
pub const STEPS: [usize; 4] = [1_000, 2_000, 5_000, 10_000];

/// Less new speech than this over a tick is a pause.
pub const PAUSE_GROWTH_MS: usize = 100;

/// A language tinylid was sure of moves to another only when it's this sure of that one (no
/// Russian / Ukrainian flip-flop).
pub const SWITCH_CONFIRMED: f32 = 0.8;

/// How much more audio tinylid needs to look again.
const MIN_NEW_SAMPLES: usize = 8_000;

/// Speech the stop's verdict needs.
const STOP_MIN_SPEECH_MS: usize = 500;

/// How sure the top language must be after `speech_ms` of speech: a short window is often unsure
/// or wrong. Above 1: never.
pub fn min_confidence(speech_ms: usize) -> f32 {
    match speech_ms {
        0..1_000 => 2.,
        1_000..2_000 => 0.85,
        2_000..5_000 => 0.75,
        5_000..10_000 => 0.6,
        _ => 0.5,
    }
}

/// The step after `speech_ms` of speech, or `STEPS.len()` past the last.
pub fn next_step(speech_ms: usize) -> usize {
    STEPS
        .iter()
        .position(|step| *step > speech_ms)
        .unwrap_or(STEPS.len())
}

/// tinylid's top language and how sure it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub language: String,
    pub probability: f32,
    /// At least as sure as asked, and speech in a language (not "other" or "nospeech").
    pub sure: bool,
}

/// The top language of `probabilities` (one for each of `languages`).
pub fn verdict(
    languages: &[String],
    probabilities: &[f32],
    min_probability: f32,
) -> Option<Verdict> {
    if languages.is_empty() || languages.len() != probabilities.len() {
        return None;
    }
    let mut top = 0;
    for index in 1..probabilities.len() {
        if probabilities[index] > probabilities[top] {
            top = index;
        }
    }
    let language = languages[top].clone();
    let speech = language != "other" && language != "nospeech";
    Some(Verdict {
        sure: speech && probabilities[top] >= min_probability,
        probability: probabilities[top],
        language,
    })
}

/// tinylid's probabilities for `speech`, among the languages a pack can take from `route`.
pub fn predict(
    model: &tinyasr::lid::Model,
    languages: &[String],
    speech: &[f32],
    router: &Router,
    route: &Route,
) -> Vec<f32> {
    let speech = &speech[..speech.len().min(MAX_SPEECH_SAMPLES)];
    let probabilities = model.predict(speech, tinyasr::lid::Mode::Fast);
    let allowed = router.lid_languages(languages, route);
    if allowed.is_empty() {
        return probabilities;
    }
    let allowed: Vec<&str> = allowed.iter().map(String::as_str).collect();
    model.restrict(&probabilities, &allowed)
}

/// The language a dictation is in by tinylid, and the route that recognizes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub language: String,
    /// tinylid was sure of it, so the next dictation starts in it.
    pub sure: bool,
    pub route: Route,
}

/// When a dictation asks tinylid and what it makes of the answers (Telegram's `asrLid…`
/// fields), for the threaded dictation and the browser's alike. It never runs the model, so the
/// threaded one can do that without holding its state.
#[derive(Clone, Default)]
pub struct Detector {
    confirmed: bool,
    step: usize,
    last_size: usize,
    prev_speech_ms: usize,
    answered_ms: usize,
    last_probabilities: Option<Vec<f32>>,
}

impl Detector {
    /// tinylid was sure of a language, so the stop needs no verdict.
    pub fn is_confirmed(&self) -> bool {
        self.confirmed
    }

    /// Whether a capture of `samples` is worth a look: enough of it is new, and tinylid hasn't
    /// answered for all the speech it can hear, after which nothing changes its answer.
    pub fn looks(&mut self, samples: usize) -> bool {
        if self.answered_ms * 16 >= MAX_SPEECH_SAMPLES || samples < self.last_size + MIN_NEW_SAMPLES
        {
            return false;
        }
        self.last_size = samples;
        true
    }

    /// Whether to ask tinylid now that there are `speech_ms` of speech: at each step, and after
    /// each pause.
    pub fn is_due(&mut self, speech_ms: usize) -> bool {
        let step = self.step < STEPS.len() && speech_ms >= STEPS[self.step];
        let pause = speech_ms >= STEPS[0]
            && speech_ms < self.prev_speech_ms + PAUSE_GROWTH_MS
            && speech_ms >= self.answered_ms + PAUSE_GROWTH_MS;
        self.prev_speech_ms = speech_ms;
        step || pause
    }

    /// tinylid's answer for `speech_ms` of speech in a dictation on `route`: the language it's
    /// sure of, whose route may be another one to move to.
    pub fn answered(
        &mut self,
        speech_ms: usize,
        languages: &[String],
        probabilities: Vec<f32>,
        router: &Router,
        route: &Route,
    ) -> Option<Heard> {
        let verdict = verdict(languages, &probabilities, min_confidence(speech_ms));
        self.answered_ms = speech_ms;
        self.step = next_step(speech_ms);
        self.last_probabilities = Some(probabilities);
        let verdict = verdict?;
        log::debug!("tinylid at {speech_ms} ms of speech: {verdict:?}");
        if !verdict.sure {
            return None;
        }
        let next = router.route_for(&verdict.language, route)?;
        if next != *route && self.confirmed && verdict.probability < SWITCH_CONFIRMED {
            return None;
        }
        self.confirmed = true;
        Some(Heard {
            language: verdict.language,
            sure: true,
            route: next,
        })
    }

    /// The stop, with a language tinylid wasn't sure of: one verdict on all the speech in
    /// `samples`, which `predict` hears if tinylid hasn't yet. `None` leaves the dictation as
    /// it is.
    pub fn stop(
        &self,
        samples: &[f32],
        languages: &[String],
        router: &Router,
        route: &Route,
        predict: impl FnOnce(&[f32]) -> Vec<f32>,
    ) -> Option<Heard> {
        if self.confirmed {
            return None;
        }
        let speech = speech_only(samples);
        let speech_ms = speech_ms(&speech);
        let probabilities = match &self.last_probabilities {
            Some(last) if speech_ms <= self.answered_ms => last.clone(),
            _ if speech_ms < STOP_MIN_SPEECH_MS => return None,
            _ => predict(&speech),
        };
        let min_probability = min_confidence(speech_ms).min(0.6);
        let verdict = verdict(languages, &probabilities, min_probability)?;
        let next = if verdict.sure {
            router.route_for(&verdict.language, route)
        } else if verdict.language == "other" && verdict.probability >= 0.6 {
            None
        } else {
            router.route_among(languages, &probabilities, route)
        };
        log::info!("dictation stop: tinylid {speech_ms} ms of speech: {verdict:?} → {next:?}");
        let next = next?;
        Some(Heard {
            language: if verdict.sure {
                verdict.language
            } else {
                next.first().to_string()
            },
            sure: verdict.sure,
            route: next,
        })
    }
}

/// The speech in 16 kHz `samples` only: 30 ms frames louder than the microphone's own noise
/// floor (its quietest tenth, +12 dB, at least −55 dBFS), with 200 ms around them.
pub fn speech_only(samples: &[f32]) -> Vec<f32> {
    const HOP: usize = 480;
    let frames = samples.len() / HOP;
    if frames == 0 {
        return Vec::new();
    }
    let loudness: Vec<f32> = samples
        .chunks_exact(HOP)
        .map(|frame| {
            let energy = frame
                .iter()
                .map(|sample| f64::from(*sample) * f64::from(*sample))
                .sum::<f64>();
            (10. * (energy / HOP as f64 + 1e-12).log10()) as f32
        })
        .collect();
    let mut sorted = loudness.clone();
    sorted.sort_by(f32::total_cmp);
    let threshold = (sorted[(frames as f32 * 0.1) as usize] + 12.).max(-55.);
    let pad = (0.2f32 / 0.03).round() as usize;
    let mut keep = vec![false; frames];
    for (frame, level) in loudness.iter().enumerate() {
        if *level <= threshold {
            continue;
        }
        let end = (frame + pad).min(frames - 1);
        for kept in &mut keep[frame.saturating_sub(pad)..=end] {
            *kept = true;
        }
    }
    let mut out = Vec::with_capacity(keep.iter().filter(|kept| **kept).count() * HOP);
    for (frame, kept) in keep.iter().enumerate() {
        if *kept {
            out.extend_from_slice(&samples[frame * HOP..(frame + 1) * HOP]);
        }
    }
    out
}

/// How much speech `samples` hold, in ms, capped at 30 s.
pub fn speech_ms(speech: &[f32]) -> usize {
    speech.len().min(MAX_SPEECH_SAMPLES) / 16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::pack;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    /// English and Russian in one pack, Uzbek in another.
    fn router() -> (Router, Route) {
        let packs = ["en-ru-uk", "uz"].into_iter().filter_map(pack).collect();
        let router = Router::new(packs, &strings(&["en", "ru", "uz"]));
        let route = router.route().expect("a route");
        (router, route)
    }

    #[test]
    fn asks_at_each_step_and_after_a_pause() {
        let (router, route) = router();
        let languages = strings(&["en", "uz"]);
        let mut detector = Detector::default();
        assert!(!detector.is_due(900));
        assert!(detector.is_due(1_200), "the first step");
        detector.answered(1_200, &languages, vec![0.5, 0.5], &router, &route);
        assert!(!detector.is_due(1_700), "still speaking");
        assert!(detector.is_due(1_750), "a pause, with more said since");
        detector.answered(1_750, &languages, vec![0.5, 0.5], &router, &route);
        assert!(!detector.is_due(1_750), "nothing new");
        assert!(detector.is_due(2_300), "the next step");
    }

    #[test]
    fn looks_at_new_audio_until_all_the_speech_it_can_hear_is_answered() {
        let (router, route) = router();
        let mut detector = Detector::default();
        assert!(!detector.looks(7_999));
        assert!(detector.looks(8_000));
        assert!(!detector.looks(15_999));
        assert!(detector.looks(16_000));
        detector.answered(
            30_000,
            &strings(&["en", "uz"]),
            vec![0.5, 0.5],
            &router,
            &route,
        );
        assert!(!detector.looks(100 * 16_000));
    }

    #[test]
    fn a_sure_answer_moves_the_dictation_and_a_confirmed_one_needs_more() {
        let (router, english) = router();
        let languages = strings(&["en", "ru", "uz"]);
        let mut detector = Detector::default();
        let unsure = detector.answered(1_000, &languages, vec![0.2, 0., 0.8], &router, &english);
        assert_eq!(unsure, None);
        assert!(!detector.is_confirmed());
        let uzbek = detector
            .answered(2_000, &languages, vec![0.2, 0., 0.8], &router, &english)
            .expect("sure of Uzbek");
        assert_eq!((uzbek.language.as_str(), uzbek.route.pack.id), ("uz", "uz"));
        assert!(detector.is_confirmed());
        // Sure enough at first, not once another language was confirmed.
        let answer = vec![0., 0.7, 0.3];
        let russian = detector.answered(5_000, &languages, answer, &router, &uzbek.route);
        assert_eq!(russian, None);
        let answer = vec![0., 0.9, 0.1];
        let russian = detector.answered(10_000, &languages, answer, &router, &uzbek.route);
        assert_eq!(russian.map(|heard| heard.route.pack.id), Some("en-ru-uk"));
    }

    #[test]
    fn the_stop_asks_only_about_speech_not_answered_yet() {
        let (router, route) = router();
        let languages = strings(&["en", "ru", "uz"]);
        // Loud in its second half, so that half is the speech.
        let mut samples = vec![0.0001f32; 16_000];
        samples.extend((0..16_000).map(|index| (index as f32 * 0.07).sin() * 0.3));
        let mut detector = Detector::default();

        let sure = detector
            .stop(&samples, &languages, &router, &route, |_| {
                vec![0.1, 0.1, 0.8]
            })
            .expect("sure of Uzbek");
        assert_eq!((sure.language.as_str(), sure.sure), ("uz", true));
        assert_eq!(sure.route.pack.id, "uz");

        let unsure = detector
            .stop(&samples, &languages, &router, &route, |_| {
                vec![0.4, 0.15, 0.45]
            })
            .expect("its best guess");
        assert_eq!((unsure.language.as_str(), unsure.sure), ("en", false));

        let silence = detector.stop(&[0.; 16_000], &languages, &router, &route, |_| {
            panic!("nothing was said")
        });
        assert_eq!(silence, None);

        detector.answered(2_000, &languages, vec![0.3, 0.4, 0.3], &router, &route);
        let last = detector
            .stop(&samples, &languages, &router, &route, |_| {
                panic!("tinylid has heard all of it")
            })
            .expect("its last answer");
        assert_eq!(last.language, "ru");
    }

    #[test]
    fn confidence_relaxes_as_more_speech_is_heard() {
        assert!(min_confidence(999) > 1.);
        assert_eq!(min_confidence(1_000), 0.85);
        assert_eq!(min_confidence(4_999), 0.75);
        assert_eq!(min_confidence(9_999), 0.6);
        assert_eq!(min_confidence(60_000), 0.5);
        assert_eq!(next_step(0), 0);
        assert_eq!(next_step(1_000), 1);
        assert_eq!(next_step(12_000), STEPS.len());
    }

    #[test]
    fn a_verdict_is_sure_only_of_a_language() {
        let languages = vec!["en".to_string(), "ru".to_string(), "other".to_string()];
        let sure = verdict(&languages, &[0.1, 0.9, 0.0], 0.85);
        assert_eq!(
            sure.as_ref().map(|v| (v.language.as_str(), v.sure)),
            Some(("ru", true))
        );
        let unsure = verdict(&languages, &[0.4, 0.6, 0.0], 0.85);
        assert_eq!(unsure.map(|v| v.sure), Some(false));
        let other = verdict(&languages, &[0.0, 0.0, 1.0], 0.5);
        assert_eq!(other.map(|v| v.sure), Some(false));
        assert_eq!(verdict(&languages, &[1.0], 0.5), None);
    }

    #[test]
    fn keeps_the_speech_and_drops_the_silence_around_it() {
        let mut samples = vec![0.0001f32; 16_000];
        let tone: Vec<f32> = (0..8_000)
            .map(|index| (index as f32 * 0.07).sin() * 0.3)
            .collect();
        samples.extend(&tone);
        samples.extend(vec![0.0001f32; 16_000]);
        let speech = speech_only(&samples);
        // The tone's half second, with up to 200 ms of padding on either side.
        assert!(
            speech.len() >= 8_000 && speech.len() <= 8_000 + 2 * 7 * 480 + 480,
            "{}",
            speech.len()
        );
        assert_eq!(speech_ms(&speech), speech.len() / 16);
        assert!(speech_only(&[0.0; 100]).is_empty());
    }
}
