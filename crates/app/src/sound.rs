//! The sounds an agent makes as it finishes its turn or starts waiting for the user
//! (`design/sounds-2`): t3code's `notification-completion.mp3` (`agent_finished.wav`, at
//! −8 dB), and t3code's `notification-input.mp3` for input. A turn that ends with the agent
//! still waiting on its background work gets a soft wooden tap (`agent_waiting.wav`, made by
//! `design/sounds-2/synth.py`), so the finish sound means it's done. Played with AppKit's
//! `NSSound` on macOS, the desktop's own player on Linux, where Zed brings in rodio, Windows'
//! `PlaySound` on Windows, and the page's audio in the web app (`web_media.rs`), at the
//! settings' volume.

use gpui::App;

use crate::app_settings::AppSettingsStore;
use crate::project_store::ThreadStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Finished,
    /// The turn ended, but the agent goes on once its background work ends.
    Waiting,
    NeedsInput,
    /// Dictation's short rising tone as the microphone comes on.
    DictationStart,
    /// Dictation's short falling tone as its final words come.
    DictationStop,
}

impl Sound {
    pub fn for_status(status: ThreadStatus) -> Self {
        match status {
            ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput => Self::NeedsInput,
            ThreadStatus::Waiting => Self::Waiting,
            ThreadStatus::Working | ThreadStatus::Completed | ThreadStatus::Failed(_) => {
                Self::Finished
            }
        }
    }

    #[cfg_attr(all(test, not(target_os = "macos")), allow(dead_code))]
    fn asset_path(self) -> &'static str {
        match self {
            Self::Finished => "sounds/agent_finished.wav",
            Self::Waiting => "sounds/agent_waiting.wav",
            Self::NeedsInput => "sounds/agent_needs_input.wav",
            Self::DictationStart => "sounds/dictation_start.wav",
            Self::DictationStop => "sounds/dictation_stop.wav",
        }
    }
}

/// Plays the status's sound if the settings ask for it, as Zed's
/// `PlaySoundWhenAgentDone::should_play` decides, and never a finished one while Only when a
/// thread needs you is on: `is_visible` is whether the user can see the
/// agent, and `is_window_active` whether agentZ is in front.
pub fn play_for_status(
    status: ThreadStatus,
    is_visible: bool,
    is_window_active: bool,
    cx: &mut App,
) {
    let sound = Sound::for_status(status);
    let settings = AppSettingsStore::global(cx).read(cx).settings();
    let when = match status {
        ThreadStatus::PendingApproval | ThreadStatus::AwaitingInput => {
            settings.play_sound_when_input_needed
        }
        // Only when a thread needs you: a finished turn, and its soft tap, stay quiet.
        ThreadStatus::Waiting
        | ThreadStatus::Working
        | ThreadStatus::Completed
        | ThreadStatus::Failed(_)
            if settings.notify_only_when_needed =>
        {
            return;
        }
        ThreadStatus::Waiting
        | ThreadStatus::Working
        | ThreadStatus::Completed
        | ThreadStatus::Failed(_) => settings.play_sound_when_finished,
    };
    if when.should_play(is_visible, is_window_active) {
        play(sound, cx);
    }
}

/// Plays a dictation cue when Settings › Dictation's sounds are on. The tones themselves are
/// already quiet (`tooling/dictation-tones.swift`, Dictator's loudness targets); the app's volume
/// setting still applies to them.
pub fn play_dictation_cue(sound: Sound, cx: &mut App) {
    if AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .dictation
        .sounds
    {
        play(sound, cx);
    }
}

/// Plays the sound at the settings' volume.
pub fn play(sound: Sound, cx: &mut App) {
    #[cfg(not(test))]
    let volume = AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .sound_volume
        .clamp(0., 1.);
    #[cfg(test)]
    cx.default_global::<PlayedForTest>().0.push(sound);
    #[cfg(all(target_os = "macos", not(test)))]
    macos::play(sound, volume, cx);
    #[cfg(all(
        not(target_os = "macos"),
        not(target_os = "windows"),
        not(target_family = "wasm"),
        not(test)
    ))]
    linux::play(sound, volume, cx);
    #[cfg(all(target_os = "windows", not(test)))]
    windows::play(sound, volume, cx);
    #[cfg(all(target_family = "wasm", not(test)))]
    {
        let path = sound.asset_path();
        if let Err(error) = crate::web_media::play_sound(path, volume) {
            log::error!("couldn't play {path}: {error:#}");
        }
    }
}

/// What tests played, in place of the speakers.
#[cfg(test)]
#[derive(Default)]
struct PlayedForTest(Vec<Sound>);

#[cfg(test)]
impl gpui::Global for PlayedForTest {}

/// The sounds played so far, which the next call no longer returns.
#[cfg(test)]
pub fn take_played_for_test(cx: &mut App) -> Vec<Sound> {
    std::mem::take(&mut cx.default_global::<PlayedForTest>().0)
}

// Tests decode the sounds but don't play them.
#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(dead_code))]
mod macos {
    use std::collections::HashMap;

    use anyhow::{Context as _, Result};
    use gpui::{App, Global};
    use objc2::AnyThread as _;
    use objc2::rc::Retained;
    use objc2_app_kit::NSSound;
    use objc2_foundation::NSData;
    use util::ResultExt as _;

    use super::Sound;

    /// Each sound, decoded the first time it plays. An `NSSound` stops when it's released, so
    /// they're kept.
    #[derive(Default)]
    struct Sounds(HashMap<Sound, Retained<NSSound>>);

    impl Global for Sounds {}

    pub(super) fn play(sound: Sound, volume: f32, cx: &mut App) {
        let is_loaded = cx
            .try_global::<Sounds>()
            .is_some_and(|sounds| sounds.0.contains_key(&sound));
        if !is_loaded {
            let Some(loaded) = load(sound, cx).log_err() else {
                return;
            };
            cx.default_global::<Sounds>().0.insert(sound, loaded);
        }
        let Some(player) = cx.global::<Sounds>().0.get(&sound) else {
            return;
        };
        // Playing again while it plays does nothing, so it starts over instead.
        if player.isPlaying() {
            player.stop();
        }
        player.setVolume(volume);
        if !player.play() {
            log::error!("couldn't play {}", sound.asset_path());
        }
    }

    fn load(sound: Sound, cx: &App) -> Result<Retained<NSSound>> {
        let path = sound.asset_path();
        let bytes = cx
            .asset_source()
            .load(path)?
            .with_context(|| format!("no asset at {path}"))?;
        decode(&bytes).with_context(|| format!("decoding {path}"))
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Retained<NSSound>> {
        NSSound::initWithData(NSSound::alloc(), &NSData::with_bytes(bytes))
    }
}

/// The desktop's own player, as no audio library is linked: PipeWire's `pw-play`, which takes
/// the MP3 too, else PulseAudio's `paplay`. It plays a copy of the sound in the cache folder.
#[cfg(all(
    not(target_os = "macos"),
    not(target_os = "windows"),
    not(target_family = "wasm"),
    not(test)
))]
mod linux {
    use std::path::PathBuf;

    use anyhow::{Context as _, Result};
    use gpui::{App, AppContext as _};
    use util::ResultExt as _;

    use super::Sound;

    pub(super) fn play(sound: Sound, volume: f32, cx: &mut App) {
        let Some(path) = cached(sound, cx).log_err() else {
            return;
        };
        cx.background_spawn(async move {
            // `pw-play` takes a factor, and `paplay` a level where 65536 is full.
            let pipewire_volume = volume.to_string();
            let pulseaudio_volume = ((volume * 65536.).round() as u32).to_string();
            for (player, volume) in [("pw-play", pipewire_volume), ("paplay", pulseaudio_volume)] {
                match smol::process::Command::new(player)
                    .arg("--volume")
                    .arg(volume)
                    .arg(&path)
                    .status()
                    .await
                {
                    Ok(status) if status.success() => return,
                    Ok(status) => log::warn!("{player} couldn't play {}: {status}", path.display()),
                    // Not installed: the next one may be.
                    Err(_) => {}
                }
            }
            log::warn!("found no player for {}", path.display());
        })
        .detach();
    }

    fn cached(sound: Sound, cx: &App) -> Result<PathBuf> {
        let asset = sound.asset_path();
        let file_name = asset.rsplit('/').next().unwrap_or(asset);
        let path = dirs::cache_dir()
            .context("finding the cache folder")?
            .join("agentz")
            .join("sounds")
            .join(file_name);
        if !path.exists() {
            let bytes = cx
                .asset_source()
                .load(asset)?
                .with_context(|| format!("no asset at {asset}"))?;
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("creating {}", folder.display()))?;
            }
            std::fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
        }
        Ok(path)
    }
}

/// Windows' `PlaySound`, which plays a WAV from memory but has no volume of its own, so the
/// samples are scaled to it first ([`scaled_wav`]). Played to its end on a thread of its own,
/// which keeps the bytes for as long as it plays; a new sound stops the one before.
#[cfg(all(target_os = "windows", not(test)))]
mod windows {
    use anyhow::Context as _;
    use gpui::App;
    use util::ResultExt as _;
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};

    use super::Sound;

    pub(super) fn play(sound: Sound, volume: f32, cx: &mut App) {
        let path = sound.asset_path();
        let Some(bytes) = cx
            .asset_source()
            .load(path)
            .and_then(|bytes| bytes.with_context(|| format!("no asset at {path}")))
            .log_err()
        else {
            return;
        };
        let wav = super::scaled_wav(&bytes, volume).unwrap_or_else(|| bytes.into_owned());
        let spawned = std::thread::Builder::new()
            .name("play-sound".into())
            .spawn(move || {
                // SAFETY: `wav` is a whole WAV file, kept until the call returns, which with
                // `SND_SYNC` is once the sound has played or another stopped it.
                let played = unsafe {
                    PlaySoundW(
                        wav.as_ptr().cast(),
                        std::ptr::null_mut(),
                        SND_MEMORY | SND_NODEFAULT | SND_SYNC,
                    )
                };
                if played == 0 {
                    log::error!("couldn't play {path}");
                }
            });
        if let Err(error) = spawned {
            log::error!("couldn't play {path}: {error}");
        }
    }
}

/// The WAV with its 16-bit PCM samples scaled to `volume` (0 to 1), for a player without a
/// volume of its own. None for anything else, which plays as it is.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn scaled_wav(bytes: &[u8], volume: f32) -> Option<Vec<u8>> {
    let read_u16 = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let read_u32 = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut is_pcm16 = false;
    let mut chunk = 12;
    while chunk + 8 <= bytes.len() {
        let id = &bytes[chunk..chunk + 4];
        let size = read_u32(chunk + 4)? as usize;
        let body = chunk + 8;
        if id == b"fmt " {
            // Format 1 is integer PCM.
            is_pcm16 = read_u16(body)? == 1 && read_u16(body + 14)? == 16;
        } else if id == b"data" {
            if !is_pcm16 {
                return None;
            }
            let end = body.checked_add(size)?.min(bytes.len());
            let mut scaled = bytes.to_vec();
            let volume = volume.clamp(0., 1.);
            for sample in scaled[body..end].chunks_exact_mut(2) {
                let value = i16::from_le_bytes([sample[0], sample[1]]);
                let value = (f32::from(value) * volume).round() as i16;
                sample.copy_from_slice(&value.to_le_bytes());
            }
            return Some(scaled);
        }
        chunk = body.checked_add(size)?.checked_add(size & 1)?;
    }
    None
}

#[cfg(test)]
mod wav_tests {
    use gpui::AssetSource as _;

    use super::{Sound, scaled_wav};

    #[test]
    fn the_bundled_sounds_scale_to_the_volume() {
        for sound in [Sound::Finished, Sound::Waiting, Sound::NeedsInput] {
            let bytes = assets::Assets
                .load(sound.asset_path())
                .ok()
                .flatten()
                .unwrap_or_else(|| panic!("{} is bundled", sound.asset_path()));
            let full = scaled_wav(&bytes, 1.).unwrap_or_else(|| panic!("{sound:?} is 16-bit PCM"));
            assert_eq!(full, bytes.as_ref(), "{sound:?} at full volume is as it is");
            let half = scaled_wav(&bytes, 0.5).expect("scales");
            assert_eq!(half.len(), bytes.len());
            let loudest = |wav: &[u8]| {
                wav[wav.len() / 2..]
                    .chunks_exact(2)
                    .map(|pair| i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs())
                    .max()
                    .unwrap_or_default()
            };
            let (full, half) = (loudest(&full), loudest(&half));
            assert!(full > 0 && half.abs_diff(full / 2) <= 1, "{full} {half}");
        }
        assert!(scaled_wav(b"ID3 not a wav", 0.5).is_none());
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use gpui::AssetSource as _;

    use super::{Sound, macos};

    #[test]
    fn the_bundled_sounds_decode() {
        for sound in [
            Sound::Finished,
            Sound::Waiting,
            Sound::NeedsInput,
            Sound::DictationStart,
            Sound::DictationStop,
        ] {
            let bytes = assets::Assets
                .load(sound.asset_path())
                .ok()
                .flatten()
                .unwrap_or_else(|| panic!("{} is bundled", sound.asset_path()));
            let decoded =
                macos::decode(&bytes).unwrap_or_else(|| panic!("{} decodes", sound.asset_path()));
            // The dictation cues are intentionally short; the agent sounds are longer.
            let shortest = match sound {
                Sound::DictationStart | Sound::DictationStop => 0.1,
                _ => 0.5,
            };
            assert!(decoded.duration() > shortest, "{sound:?} is a whole sound");
        }
    }
}
