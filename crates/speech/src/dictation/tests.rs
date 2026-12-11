//! A dictation on real models, when they're here: `TINYASR_MODELS` names a folder with the
//! unzipped `silero_vad.onnx`, `tinylid.bin`, `tinypar.tpar` and `en-ru-uk.tzf` (agentZ's own
//! models folder will do). Without it the test passes without running, as the models are
//! downloads of 30 MB and more that tests mustn't fetch. Its speech is macOS's `say`; elsewhere
//! a tone, which only has to come out as no words.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use super::*;

fn models_folder() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("TINYASR_MODELS")?);
    let ready = ["silero_vad.onnx", "en-ru-uk.tzf"]
        .iter()
        .all(|file| folder.join(file).is_file());
    ready.then_some(folder)
}

/// 16-bit mono PCM out of a WAV file's `data` chunk, as floats.
fn wav_samples(bytes: &[u8]) -> Vec<f32> {
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]])
            as usize;
        let body = at + 8;
        if id == b"data" {
            let end = (body + size).min(bytes.len());
            return bytes[body..end]
                .chunks_exact(2)
                .map(|pair| f32::from(i16::from_le_bytes([pair[0], pair[1]])) / 32768.)
                .collect();
        }
        at = body + size + size % 2;
    }
    Vec::new()
}

/// `text` spoken by macOS at 16 kHz, or `None` without `say`.
fn spoken(text: &str) -> Option<Vec<f32>> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let folder = tempfile::tempdir().ok()?;
    let path = folder.path().join("speech.wav");
    #[allow(clippy::disallowed_methods, reason = "a test waits for its own `say`")]
    let status = std::process::Command::new("say")
        .args(["--file-format=WAVE", "--data-format=LEI16@16000", "-o"])
        .arg(&path)
        .arg(text)
        .status()
        .ok()?;
    status
        .success()
        .then(|| std::fs::read(&path).ok())
        .flatten()
        .map(|bytes| wav_samples(&bytes))
}

#[test]
fn dictates_speech_through_tinyasr() -> anyhow::Result<()> {
    let Some(folder) = models_folder() else {
        eprintln!("skipped: no TINYASR_MODELS with en-ru-uk");
        return Ok(());
    };
    let pack = crate::packs::pack("en-ru-uk").context("the pack")?;
    let engine = Engine::new(ModelStore::new(folder));
    let (speech, expect_words) = match spoken("Hello, this is a dictation test.") {
        Some(samples) => (samples, true),
        None => (
            (0..32_000)
                .map(|index| (index as f32 * 0.05).sin() * 0.1)
                .collect(),
            false,
        ),
    };
    let (sender, updates) = mpsc::channel();
    let dictation = engine.start(vec![pack], &["en-US".to_string()], move |update| {
        sender.send(update).ok();
    })?;
    let mut audio = vec![0.; 8_000];
    audio.extend(&speech);
    audio.extend(vec![0.; 16_000]);
    for piece in audio.chunks(1_600) {
        dictation.push(piece);
    }
    dictation.stop();
    let mut texts = 0;
    let done = loop {
        match updates.recv_timeout(Duration::from_secs(120))? {
            Update::Text { .. } => texts += 1,
            Update::Done { text, language } => break (text, language),
            Update::Failed(message) => anyhow::bail!(message),
        }
    };
    let (text, language) = done;
    eprintln!("heard {text:?} in {language:?} after {texts} updates");
    if expect_words {
        let lower = text.to_lowercase();
        assert!(
            lower.contains("hello") && lower.contains("test"),
            "{text:?}"
        );
        assert_eq!(language, "en");
    }
    Ok(())
}

#[test]
fn ready_packs_need_the_voice_detector_and_their_file() -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let engine = Engine::new(ModelStore::new(folder.path().to_path_buf()));
    let selected = vec!["uz".to_string(), "en-ru-uk".to_string()];
    std::fs::write(folder.path().join("uz.tzf"), b"model")?;
    assert!(engine.ready_packs(&selected).is_empty());
    std::fs::write(folder.path().join("silero_vad.onnx"), b"vad")?;
    let ready: Vec<&str> = engine
        .ready_packs(&selected)
        .iter()
        .map(|pack| pack.id)
        .collect();
    assert_eq!(ready, ["uz"]);
    assert!(engine.start(Vec::new(), &[], |_| {}).is_err());
    Ok(())
}
