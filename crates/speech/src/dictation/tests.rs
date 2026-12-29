//! Dictations on real models are ignored, as the models are downloads of 30 MB and more that
//! tests mustn't fetch. Run them with `--ignored` and `TINYASR_MODELS` naming a folder with the
//! unzipped files each names (agentZ's own models folder will do). Their speech is macOS's
//! `say`; the first also runs elsewhere, on a tone that only has to come out as no words.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use super::*;

/// A folder with only `files` of `TINYASR_MODELS`, so a dictation finds no others.
fn models(files: &[&str]) -> anyhow::Result<tempfile::TempDir> {
    let models = PathBuf::from(std::env::var_os("TINYASR_MODELS").context("TINYASR_MODELS")?);
    let folder = tempfile::tempdir()?;
    for file in files {
        std::fs::copy(models.join(file), folder.path().join(file))
            .with_context(|| format!("copying {file} from TINYASR_MODELS"))?;
    }
    Ok(folder)
}

/// Dictates `speech` with quiet around it, a tenth of a second every `pace`, and returns what
/// was heard, in which language, and what showed last before that.
fn dictate(
    engine: &std::sync::Arc<Engine>,
    pack: &str,
    candidates: &[&str],
    options: crate::Options,
    speech: &[f32],
    pace: Duration,
) -> anyhow::Result<(String, String, String)> {
    let (sender, updates) = mpsc::channel();
    let candidates: Vec<String> = candidates.iter().map(ToString::to_string).collect();
    let pack = crate::packs::pack(pack).context("the pack")?;
    let dictation = engine.start(vec![pack], &candidates, options, move |update| {
        sender.send(update).ok();
    })?;
    let mut audio = vec![0.; 8_000];
    audio.extend(speech);
    audio.extend(vec![0.; 16_000]);
    for piece in audio.chunks(1_600) {
        dictation.push(piece);
        std::thread::sleep(pace);
    }
    dictation.stop();
    let mut last_shown = String::new();
    loop {
        match updates.recv_timeout(Duration::from_secs(300))? {
            Update::Text {
                committed,
                tentative,
                ..
            } => last_shown = format!("{committed} | {tentative}"),
            Update::Done { text, language } => {
                eprintln!("heard {text:?} in {language:?}, last shown {last_shown:?}");
                return Ok((text, language, last_shown));
            }
            Update::Failed(message) => anyhow::bail!(message),
        }
    }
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

/// `text` spoken by macOS at 16 kHz, by `voice` or the system's.
fn spoken(voice: Option<&str>, text: &str) -> anyhow::Result<Vec<f32>> {
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("speech.wav");
    let mut command = std::process::Command::new("say");
    if let Some(voice) = voice {
        command.args(["-v", voice]);
    }
    #[allow(clippy::disallowed_methods, reason = "a test waits for its own `say`")]
    let status = command
        .args(["--file-format=WAVE", "--data-format=LEI16@16000", "-o"])
        .arg(&path)
        .arg(text)
        .status()
        .context("running macOS's say")?;
    anyhow::ensure!(status.success(), "say has no such voice: {voice:?}");
    Ok(wav_samples(&std::fs::read(&path)?))
}

#[test]
#[ignore = "needs TINYASR_MODELS with en-ru-uk.tzf and silero_vad.onnx"]
fn dictates_speech_through_tinyasr() -> anyhow::Result<()> {
    let folder = models(&["en-ru-uk.tzf", "silero_vad.onnx"])?;
    let engine = Engine::new(ModelStore::new(folder.path().to_path_buf()));
    let expect_words = cfg!(target_os = "macos");
    let speech = if expect_words {
        spoken(None, "Hello, this is a dictation test.")?
    } else {
        (0..32_000)
            .map(|index| (index as f32 * 0.05).sin() * 0.1)
            .collect()
    };
    let (text, language, _) = dictate(
        &engine,
        "en-ru-uk",
        &["en-US"],
        crate::Options::default(),
        &speech,
        Duration::ZERO,
    )?;
    let lower = text.to_lowercase();
    if expect_words {
        assert!(
            lower.contains("hello") && lower.contains("test"),
            "{text:?}"
        );
        assert_eq!(language, "en");
    } else {
        assert_eq!(lower.trim(), "", "a tone has no words");
    }
    Ok(())
}

/// The writing system picked for Uzbek is the one the words come in. macOS's Kazakh voice is
/// the nearest to Uzbek `say` has.
#[test]
#[ignore = "needs TINYASR_MODELS with uz.tzf and silero_vad.onnx, and macOS's Aru voice"]
fn uzbek_comes_in_the_picked_writing_system() -> anyhow::Result<()> {
    let folder = models(&["uz.tzf", "silero_vad.onnx"])?;
    let speech = spoken(Some("Aru"), "Сәлеметсіз бе, бүгін ауа райы өте жақсы")?;
    let engine = Engine::new(ModelStore::new(folder.path().to_path_buf()));
    let mut heard = Vec::new();
    for script in ["uz-Latn", "uz-Cyrl"] {
        let options = crate::Options {
            writing_systems: [("uz".to_string(), script.to_string())].into(),
            detect: false,
            ..crate::Options::default()
        };
        heard.push(dictate(&engine, "uz", &["uz"], options, &speech, Duration::ZERO)?.0);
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
/// capture is heard again in all the candidates.
#[test]
#[ignore = "needs TINYASR_MODELS with uz.tzf, tinylid.bin and silero_vad.onnx, and macOS's Aru voice"]
fn speech_tinylid_misses_is_heard_again_in_every_language() -> anyhow::Result<()> {
    let folder = models(&["uz.tzf", "tinylid.bin", "silero_vad.onnx"])?;
    std::fs::write(folder.path().join(LAST_LANGUAGE_FILE), "en")?;
    let speech = spoken(
        Some("Aru"),
        "Сәлеметсіз бе, бүгін ауа райы өте жақсы. Ертең сағат үште кездесеміз, кешікпеңіз.",
    )?;
    let engine = Engine::new(ModelStore::new(folder.path().to_path_buf()));
    let options = crate::Options {
        writing_systems: [("uz".to_string(), "uz-Cyrl".to_string())].into(),
        ..crate::Options::default()
    };
    let pace = Duration::from_millis(25);
    let (text, ..) = dictate(&engine, "uz", &["en", "uz"], options, &speech, pace)?;
    assert!(!text.trim().is_empty(), "no words");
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
    let speech = spoken(None, text)?;
    let engine = Engine::new(ModelStore::new(folder));
    let options = crate::Options {
        writing_systems: [("uz".to_string(), "uz-Cyrl".to_string())].into(),
        ..crate::Options::default()
    };
    // Starting in Uzbek, so tinylid moves it to English on the way or at the stop.
    let pace = Duration::from_millis(50);
    let (text, _, last_shown) = dictate(&engine, "uz", &["uz", "en"], options, &speech, pace)?;
    assert!(!last_shown.is_empty(), "nothing was shown on the way");
    assert!(!text.trim().is_empty(), "the words were lost");
    Ok(())
}
