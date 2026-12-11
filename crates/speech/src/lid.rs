//! tinylid's verdicts on the user's speech, as Telegram takes them (`DictationLid`): it hears only
//! the speech (pauses and the room's noise cut out), at most 30 s of it, and how sure it has to be
//! of a language grows less strict as it hears more.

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
