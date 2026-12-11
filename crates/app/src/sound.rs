//! The sounds an agent makes as it finishes its turn or starts waiting for the user
//! (`design/sounds-2`): t3code's `notification-completion.mp3` (`agent_finished.wav`, at
//! −8 dB), and t3code's `notification-input.mp3` for input. A turn that ends with the agent
//! still waiting on its background work gets a soft wooden tap (`agent_waiting.wav`, made by
//! `design/sounds-2/synth.py`), so the finish sound means it's done. Played with AppKit's
//! `NSSound` on macOS and the desktop's own player on Linux, where Zed brings in rodio, at the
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
            ThreadStatus::Working | ThreadStatus::Completed => Self::Finished,
        }
    }

    #[cfg_attr(all(test, not(target_os = "macos")), allow(dead_code))]
    fn asset_path(self) -> &'static str {
        match self {
            Self::Finished => "sounds/agent_finished.wav",
            Self::Waiting => "sounds/agent_waiting.wav",
            Self::NeedsInput => "sounds/agent_needs_input.mp3",
            Self::DictationStart => "sounds/dictation_start.wav",
            Self::DictationStop => "sounds/dictation_stop.wav",
        }
    }
}

/// Plays the status's sound if the settings ask for it, as Zed's
/// `PlaySoundWhenAgentDone::should_play` decides: `is_visible` is whether the user can see the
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
        ThreadStatus::Waiting | ThreadStatus::Working | ThreadStatus::Completed => {
            settings.play_sound_when_finished
        }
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
    #[cfg(all(not(target_os = "macos"), not(test)))]
    linux::play(sound, volume, cx);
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
#[cfg(all(not(target_os = "macos"), not(test)))]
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
