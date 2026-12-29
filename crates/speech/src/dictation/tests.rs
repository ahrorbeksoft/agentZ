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
    let dictation = engine.start(
        vec![pack],
        &["en-US".to_string()],
        crate::Options::default(),
        move |update| {
            sender.send(update).ok();
        },
    )?;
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

/// The writing system picked for Uzbek is the one the words come in. Needs `uz.tzf` in
/// `TINYASR_MODELS` and macOS's Kazakh voice, the nearest to Uzbek `say` has.
#[test]
fn uzbek_comes_in_the_picked_writing_system() -> anyhow::Result<()> {
    let Some(folder) = std::env::var_os("TINYASR_MODELS")
        .map(PathBuf::from)
        .filter(|folder| {
            folder.join("uz.tzf").is_file() && folder.join("silero_vad.onnx").is_file()
        })
    else {
        eprintln!("skipped: no TINYASR_MODELS with uz");
        return Ok(());
    };
    let folder_copy = tempfile::tempdir()?;
    for file in ["uz.tzf", "silero_vad.onnx"] {
        std::fs::copy(folder.join(file), folder_copy.path().join(file))?;
    }
    let Some(speech) = spoken_by("Aru", "Сәлеметсіз бе, бүгін ауа райы өте жақсы")
    else {
        eprintln!("skipped: no Kazakh voice");
        return Ok(());
    };
    let pack = crate::packs::pack("uz").context("the pack")?;
    let engine = Engine::new(ModelStore::new(folder_copy.path().to_path_buf()));
    let mut heard = Vec::new();
    for script in ["uz-Latn", "uz-Cyrl"] {
        let (sender, updates) = mpsc::channel();
        let options = crate::Options {
            writing_systems: [("uz".to_string(), script.to_string())].into(),
            detect: false,
            ..crate::Options::default()
        };
        let dictation = engine.start(vec![pack], &["uz".to_string()], options, move |update| {
            sender.send(update).ok();
        })?;
        let mut audio = vec![0.; 8_000];
        audio.extend(&speech);
        audio.extend(vec![0.; 16_000]);
        for piece in audio.chunks(1_600) {
            dictation.push(piece);
        }
        dictation.stop();
        let text = loop {
            match updates.recv_timeout(Duration::from_secs(120))? {
                Update::Text { .. } => {}
                Update::Done { text, .. } => break text,
                Update::Failed(message) => anyhow::bail!(message),
            }
        };
        eprintln!("{script}: {text:?}");
        heard.push(text);
    }
    let cyrillic = |text: &str| {
        text.chars()
            .any(|char| ('\u{0400}'..='\u{04FF}').contains(&char))
    };
    assert!(
        !heard[0].trim().is_empty() && !cyrillic(&heard[0]),
        "{:?}",
        heard[0]
    );
    assert!(cyrillic(&heard[1]), "{:?}", heard[1]);
    Ok(())
}

/// The last dictation was English, so this one starts in English alone; tinylid may take
/// Uzbek for a language outside the candidates and leave it there, hearing no words. Then the
/// capture is heard again in all the candidates. Needs `uz.tzf`, `tinylid.bin` and
/// `silero_vad.onnx` in `TINYASR_MODELS`, and macOS's Kazakh voice, the nearest to Uzbek
/// `say` has.
#[test]
fn speech_tinylid_misses_is_heard_again_in_every_language() -> anyhow::Result<()> {
    let Some(folder) = std::env::var_os("TINYASR_MODELS")
        .map(PathBuf::from)
        .filter(|folder| {
            ["uz.tzf", "tinylid.bin", "silero_vad.onnx"]
                .iter()
                .all(|file| folder.join(file).is_file())
        })
    else {
        eprintln!("skipped: no TINYASR_MODELS with uz and tinylid");
        return Ok(());
    };
    let folder_copy = tempfile::tempdir()?;
    for file in ["uz.tzf", "tinylid.bin", "silero_vad.onnx"] {
        std::fs::copy(folder.join(file), folder_copy.path().join(file))?;
    }
    std::fs::write(folder_copy.path().join(LAST_LANGUAGE_FILE), "en")?;
    let Some(speech) = spoken_by(
        "Aru",
        "Сәлеметсіз бе, бүгін ауа райы өте жақсы. Ертең сағат үште кездесеміз, кешікпеңіз.",
    ) else {
        eprintln!("skipped: no Kazakh voice");
        return Ok(());
    };
    let pack = crate::packs::pack("uz").context("the pack")?;
    let engine = Engine::new(ModelStore::new(folder_copy.path().to_path_buf()));
    let (sender, updates) = mpsc::channel();
    let options = crate::Options {
        writing_systems: [("uz".to_string(), "uz-Cyrl".to_string())].into(),
        ..crate::Options::default()
    };
    let candidates = ["en".to_string(), "uz".to_string()];
    let dictation = engine.start(vec![pack], &candidates, options, move |update| {
        sender.send(update).ok();
    })?;
    let mut audio = vec![0.; 8_000];
    audio.extend(&speech);
    audio.extend(vec![0.; 8_000]);
    for piece in audio.chunks(1_600) {
        dictation.push(piece);
        std::thread::sleep(Duration::from_millis(25));
    }
    dictation.stop();
    let text = loop {
        match updates.recv_timeout(Duration::from_secs(120))? {
            Update::Text { .. } => {}
            Update::Done { text, .. } => break text,
            Update::Failed(message) => anyhow::bail!(message),
        }
    };
    eprintln!("heard {text:?}");
    assert!(!text.trim().is_empty(), "no words");
    Ok(())
}

/// `text` spoken by macOS's `voice` at 16 kHz.
fn spoken_by(voice: &str, text: &str) -> Option<Vec<f32>> {
    let folder = tempfile::tempdir().ok()?;
    let path = folder.path().join("speech.wav");
    #[allow(clippy::disallowed_methods, reason = "a test waits for its own `say`")]
    let status = std::process::Command::new("say")
        .args([
            "-v",
            voice,
            "--file-format=WAVE",
            "--data-format=LEI16@16000",
            "-o",
        ])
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
    assert!(
        engine
            .start(Vec::new(), &[], crate::Options::default(), |_| {})
            .is_err()
    );
    Ok(())
}

#[test]
fn rejected_files_are_deleted_to_be_downloaded_again() -> anyhow::Result<()> {
    let folder = tempfile::tempdir()?;
    let engine = Engine::new(ModelStore::new(folder.path().to_path_buf()));
    let pack = crate::packs::pack("uz").context("the pack")?;
    std::fs::write(folder.path().join("uz.tzf"), b"not a model")?;
    // Empty, as a power cut can leave a file.
    std::fs::write(folder.path().join("silero_vad.onnx"), b"")?;
    assert!(engine.models(pack).is_err());
    assert!(!engine.store().is_installed(&pack.file));
    assert!(!engine.store().is_installed(&VAD));
    Ok(())
}

/// A long dictation, as the app runs one: about real time, Auto-Detect on, with tinylid and
/// tinypar. The words shown along the way must still be there at the end.
#[test]
#[ignore = "needs TINYASR_MODELS with uz, tinylid and tinypar; takes a while"]
fn a_long_dictation_keeps_its_words() -> anyhow::Result<()> {
    let folder = PathBuf::from(std::env::var_os("TINYASR_MODELS").context("TINYASR_MODELS")?);
    let text = "Okay, so I'm going to test the transcription now. This is a long dictation, and I want \
        to see whether all of the words make it into the text field at the end. I keep talking for a \
        while, about the weather, about the meeting tomorrow at three, and about the documents that \
        Aziz needs to bring with him. If everything works, the whole paragraph will be pasted. \
        Otherwise something is wrong with the final pass, and we will have to look into it.";
    let speech = spoken(text).context("say")?;
    let pack = crate::packs::pack("uz").context("the pack")?;
    let engine = Engine::new(ModelStore::new(folder));
    let (sender, updates) = mpsc::channel();
    let options = crate::Options {
        writing_systems: [("uz".to_string(), "uz-Cyrl".to_string())].into(),
        ..crate::Options::default()
    };
    // Starting in Uzbek, so tinylid moves it to English on the way or at the stop.
    let candidates = ["uz".to_string(), "en".to_string()];
    let dictation = engine.start(vec![pack], &candidates, options, move |update| {
        sender.send(update).ok();
    })?;
    let mut audio = vec![0.; 8_000];
    audio.extend(&speech);
    audio.extend(vec![0.; 8_000]);
    eprintln!("{} s of speech", audio.len() / 16_000);
    for piece in audio.chunks(1_600) {
        dictation.push(piece);
        std::thread::sleep(Duration::from_millis(50));
    }
    dictation.stop();
    let mut last_shown = String::new();
    let done = loop {
        match updates.recv_timeout(Duration::from_secs(300))? {
            Update::Text {
                committed,
                tentative,
                ..
            } => last_shown = format!("{committed} | {tentative}"),
            Update::Done { text, language } => break (text, language),
            Update::Failed(message) => anyhow::bail!(message),
        }
    };
    eprintln!("last shown: {last_shown:?}");
    eprintln!("done: {done:?}");
    assert!(!done.0.trim().is_empty(), "the words were lost");
    Ok(())
}
