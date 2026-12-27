//! Measures dictation on this machine, with models already downloaded and unzipped into a folder:
//!
//!   measure <models folder> load-all
//!       loads every pack there (tinyasr must read each), with its time and languages, and
//!       tinylid's languages
//!   measure <models folder> dictate <pack> <language tag> <16 kHz WAV> [phrase]…
//!       dictates the WAV through the app's engine twice, as if spoken (the second run with the
//!       model loaded), leaning to the phrases as to a vocabulary's words, and prints how long
//!       recognition took against the audio's length
//!
//! Run it under `/usr/bin/time -l` for its peak memory.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use speech::packs::{PACKS, VAD};
use speech::{Engine, ModelStore, Update};

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let folder = PathBuf::from(arguments.first().context("the models folder")?);
    match arguments.get(1).map(String::as_str) {
        Some("load-all") => load_all(&folder),
        Some("dictate") => {
            let pack = arguments.get(2).context("the pack")?;
            let language = arguments.get(3).context("the language tag")?;
            let wav = arguments.get(4).context("the WAV file")?;
            let options = speech::Options {
                phrases: arguments[5..].to_vec(),
                ..speech::Options::default()
            };
            dictate(&folder, pack, language, Path::new(wav), &options)
        }
        _ => bail!("measure <models folder> load-all | dictate <pack> <language> <wav> [phrase]…"),
    }
}

fn load_all(folder: &Path) -> Result<()> {
    let store = ModelStore::new(folder.to_path_buf());
    let vad = store.path(&VAD);
    for pack in &PACKS {
        let path = store.path(&pack.file);
        let Ok(file) = path.metadata() else {
            println!("{:>20}  not downloaded", pack.id);
            continue;
        };
        let started = Instant::now();
        match tinyasr::Models::load_file(&path, &vad) {
            Ok(models) => println!(
                "{:>20}  loaded in {:>4} ms  {:>3} MB  {}",
                pack.id,
                started.elapsed().as_millis(),
                file.len() / 1_000_000,
                models.langs().join(" ")
            ),
            Err(reason) => println!("{:>20}  REJECTED: {reason}", pack.id),
        }
    }
    let lid = std::fs::read(store.path(&speech::packs::LID))?;
    let lid =
        tinyasr::lid::Model::from_bytes(&lid).map_err(|reason| anyhow::anyhow!("{reason}"))?;
    println!("tinylid: {}", lid.languages().join(" "));
    Ok(())
}

fn wav_samples(bytes: &[u8]) -> Vec<f32> {
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let size = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]])
            as usize;
        let body = at + 8;
        if &bytes[at..at + 4] == b"data" {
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

fn dictate(
    folder: &Path,
    pack: &str,
    language: &str,
    wav: &Path,
    options: &speech::Options,
) -> Result<()> {
    let samples = wav_samples(&std::fs::read(wav)?);
    let audio_ms = samples.len() / 16;
    let engine = Engine::new(ModelStore::new(folder.to_path_buf()));
    let packs = engine.ready_packs(&[pack.to_string()]);
    if packs.is_empty() {
        bail!("{pack} isn't in {}", folder.display());
    }
    for run in ["cold (loads the models)", "warm"] {
        let (sender, updates) = mpsc::channel();
        let started = Instant::now();
        let dictation = engine.start(
            packs.clone(),
            &[language.to_string()],
            options.clone(),
            move |update| {
                sender.send((Instant::now(), update)).ok();
            },
        )?;
        // As the microphone gives it: 100 ms at a time, in real time.
        let mut first_text = None;
        for piece in samples.chunks(1_600) {
            dictation.push(piece);
            std::thread::sleep(Duration::from_millis(100));
            while let Ok((at, update)) = updates.try_recv() {
                if let Update::Text {
                    committed,
                    tentative,
                    ..
                } = update
                    && !(committed.is_empty() && tentative.is_empty())
                {
                    first_text.get_or_insert(at - started);
                }
            }
        }
        let stopped = Instant::now();
        dictation.stop();
        let (text, language) = loop {
            match updates.recv_timeout(Duration::from_secs(300))?.1 {
                Update::Text { .. } => {}
                Update::Done { text, language } => break (text, language),
                Update::Failed(message) => bail!(message),
            }
        };
        println!(
            "{run}: {audio_ms} ms of audio; first words after {} ms; final words {} ms after the stop; {language}: {text:?}",
            first_text.map_or(0, |at| at.as_millis()),
            stopped.elapsed().as_millis(),
        );
    }

    // Speed alone: the same audio pushed as fast as the recognizer takes it.
    let (sender, updates) = mpsc::channel();
    let dictation = engine.start(
        packs,
        &[language.to_string()],
        options.clone(),
        move |update| {
            sender.send(update).ok();
        },
    )?;
    let started = Instant::now();
    dictation.push(&samples);
    dictation.stop();
    loop {
        match updates.recv_timeout(Duration::from_secs(300))? {
            Update::Done { .. } => break,
            Update::Failed(message) => bail!(message),
            Update::Text { .. } => {}
        }
    }
    let elapsed = started.elapsed().as_millis().max(1);
    println!(
        "all at once: {audio_ms} ms of audio recognized in {elapsed} ms ({:.1}x real time)",
        audio_ms as f64 / elapsed as f64
    );
    Ok(())
}
