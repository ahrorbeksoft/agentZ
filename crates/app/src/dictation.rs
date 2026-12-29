//! Dictation in the composer (`design/dictation-2`): recording the microphone and knowing
//! whether the app can. The Mac app records with its helper, `agentz-dictation` ([`helper`]),
//! the Linux and Windows apps through cpal ([`microphone`]), and the web app with the
//! browser's microphone ([`web`]); each hands the session the same [`SourceEvent`]s. The app recognizes the audio with tinyasr
//! ([`models`]: on its own threads natively, in a worker in the browser), the app-wide
//! [`session`] puts the words in the composer ([`insertion`]), and [`cleanup`] has a CLI tidy
//! them, both spelling the user's terms as [`vocabulary`] says. The composer's side is `agent_view/dictation.rs`.

pub mod cleanup;
#[cfg(target_os = "macos")]
pub mod fn_key;
#[cfg(not(target_family = "wasm"))]
pub mod helper;
pub mod insertion;
#[cfg(all(not(target_os = "macos"), not(target_family = "wasm")))]
pub mod microphone;
pub mod models;
pub mod session;
#[cfg(test)]
mod tests;
pub mod vocabulary;
#[cfg(target_family = "wasm")]
mod web;

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(not(target_family = "wasm"))]
use anyhow::Context as _;
use anyhow::Result;
use futures::channel::mpsc::UnboundedSender;
#[cfg(not(target_family = "wasm"))]
use gpui::AppContext as _;
use gpui::{App, Global};
use serde::Deserialize;

/// What a recording tells, from the helper or the browser.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceEvent {
    /// The keyboard's languages (the browser's), the current one first, which choose the pack
    /// and its languages as Telegram's keyboard languages do.
    Languages(Vec<String>),
    /// The microphone is on.
    Recording,
    /// The microphone's loudness, from 0 to 1, about ten times a second.
    Level(f32),
    /// The microphone's next samples, 16 kHz mono.
    Audio(Vec<f32>),
    /// The microphone is off and every sample was sent.
    Stopped,
    Error {
        code: ErrorCode,
        message: String,
    },
}

/// Whether the app may use the microphone (macOS's answer to the helper, or the browser's). `NotDetermined` isn't a blocker:
/// starting dictation is what asks. Only a refusal or restriction greys the mic before it is
/// tried.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionStatus {
    #[default]
    Unknown,
    Authorized,
    NotDetermined,
    Denied,
    Restricted,
}

impl PermissionStatus {
    pub fn is_blocked(self) -> bool {
        matches!(self, Self::Denied | Self::Restricted)
    }
}

/// An audio input the app can use.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct InputDeviceInfo {
    /// Its CoreAudio UID (the browser's device id), stable across reconnects of the same
    /// device.
    pub uid: String,
    pub name: String,
}

/// What the app can hear through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub microphones: Vec<InputDeviceInfo>,
    /// The input the automatic choice makes now.
    pub automatic_microphone: Option<String>,
    pub microphone_permission: PermissionStatus,
}

/// Why a dictation failed: the recorder's codes (Dictator's and t3code's failures), and the
/// composer's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    MicrophoneBlocked,
    MicrophoneFailed,
    /// No language's pack is downloaded.
    ModelMissing,
    NoSpeech,
    /// Another composer has the microphone.
    AlreadyRecording,
    /// The helper didn't run, or stopped without a word.
    StartFailed,
    /// The draft was edited where the words were going.
    DraftChanged,
    #[serde(other)]
    Failed,
}

impl ErrorCode {
    /// t3code's short label for the error pill (`VoiceInputErrorPill.tsx`); the message is in
    /// its tooltip.
    pub fn label(self) -> &'static str {
        match self {
            Self::MicrophoneBlocked => "Mic blocked",
            Self::MicrophoneFailed => "Mic failed",
            Self::ModelMissing => "No language picked",
            Self::NoSpeech => "No speech heard",
            Self::Failed => "Transcription failed",
            Self::AlreadyRecording => "Already recording",
            Self::StartFailed => "Couldn't start",
            Self::DraftChanged => "Draft changed",
        }
    }

    /// What the error's capsule offers (`design/dictation-2`, topic 14 B).
    pub fn action(self) -> ErrorAction {
        match self {
            Self::MicrophoneBlocked | Self::ModelMissing => ErrorAction::Settings,
            Self::Failed => ErrorAction::Retry,
            Self::NoSpeech => ErrorAction::None,
            Self::MicrophoneFailed
            | Self::AlreadyRecording
            | Self::StartFailed
            | Self::DraftChanged => ErrorAction::RecordAgain,
        }
    }
}

/// The one action a failed dictation's capsule offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorAction {
    RecordAgain,
    /// Recognizes the kept audio again.
    Retry,
    /// Opens Settings › Dictation.
    Settings,
    /// Clears itself.
    None,
}

/// A recording under way. Dropping it cancels it.
pub struct Recording {
    #[cfg(not(target_family = "wasm"))]
    input: NativeInput,
    #[cfg(target_family = "wasm")]
    recording: web::WebRecording,
}

/// The desktop app's recorder: the helper on a Mac (and in tests, which fake it), the
/// microphone through cpal elsewhere.
#[cfg(not(target_family = "wasm"))]
enum NativeInput {
    Helper(helper::HelperInput),
    #[cfg(not(target_os = "macos"))]
    Microphone(microphone::MicrophoneInput),
}

impl Recording {
    /// The microphone goes off once what it heard is sent.
    pub fn stop(&mut self, cx: &App) {
        self.send(Command::Stop, cx);
    }

    /// The microphone goes off at once.
    pub fn cancel(&mut self, cx: &App) {
        self.send(Command::Cancel, cx);
    }

    fn send(&mut self, command: Command, cx: &App) {
        #[cfg(not(target_family = "wasm"))]
        match &mut self.input {
            NativeInput::Helper(input) => {
                let word = match command {
                    Command::Stop => "stop",
                    Command::Cancel => "cancel",
                };
                if let Some(write) = input.send(word) {
                    cx.background_spawn(write).detach();
                }
            }
            #[cfg(not(target_os = "macos"))]
            NativeInput::Microphone(input) => input.send(command),
        }
        #[cfg(target_family = "wasm")]
        {
            let _ = cx;
            match command {
                Command::Stop => self.recording.stop(),
                Command::Cancel => self.recording.cancel(),
            }
        }
    }
}

/// What a recorder is told.
enum Command {
    /// Off once what it heard is sent.
    Stop,
    /// Off at once.
    Cancel,
}

/// Records from `microphone` (`None` for the automatic choice); what it tells goes to
/// `events`.
pub fn record(
    microphone: Option<String>,
    events: UnboundedSender<SourceEvent>,
    cx: &App,
) -> Result<Recording> {
    #[cfg(not(target_family = "wasm"))]
    {
        let input = match self::helper_path(cx) {
            Some(helper) => {
                let arguments = helper::listen_arguments(microphone.as_deref());
                let executor = cx.background_executor().clone();
                NativeInput::Helper(helper::record(&helper, &arguments, events, executor)?)
            }
            #[cfg(target_os = "macos")]
            None => anyhow::bail!("no dictation helper"),
            #[cfg(not(target_os = "macos"))]
            None => NativeInput::Microphone(microphone::record(microphone, events)?),
        };
        Ok(Recording { input })
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = cx;
        Ok(Recording {
            recording: web::record(microphone, events)?,
        })
    }
}

/// Whether this app can dictate: its recorder is there and answers. Whether a language is
/// downloaded is [`models`]'.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Support {
    #[default]
    Unknown,
    Available,
    Unavailable,
}

struct DictationSupport {
    support: Support,
    #[cfg(not(target_family = "wasm"))]
    helper: Option<std::path::PathBuf>,
    inventory: Inventory,
}

impl Global for DictationSupport {}

impl DictationSupport {
    fn with_inventory(&self, inventory: Inventory) -> Self {
        Self {
            support: self.support,
            #[cfg(not(target_family = "wasm"))]
            helper: self.helper.clone(),
            inventory,
        }
    }
}

pub fn support(cx: &App) -> Support {
    cx.try_global::<DictationSupport>()
        .map_or(Support::Unknown, |global| global.support)
}

/// What the app already knows about its microphone permission, without asking.
pub fn microphone_permission(cx: &App) -> PermissionStatus {
    cx.try_global::<DictationSupport>()
        .map_or(PermissionStatus::Unknown, |global| {
            global.inventory.microphone_permission
        })
}

/// The microphones last reported.
pub fn inventory(cx: &App) -> Inventory {
    cx.try_global::<DictationSupport>()
        .map_or_else(Inventory::default, |global| global.inventory.clone())
}

/// Notes a permission found refused while listening, so the mic turns grey without waiting for
/// the next app start.
pub(crate) fn note_permission_error(code: ErrorCode, cx: &mut App) {
    if code != ErrorCode::MicrophoneBlocked {
        return;
    }
    let Some(global) = cx.try_global::<DictationSupport>() else {
        return;
    };
    let mut inventory = global.inventory.clone();
    inventory.microphone_permission = PermissionStatus::Denied;
    cx.set_global(global.with_inventory(inventory));
    cx.refresh_windows();
}

/// Where the helper is, once [`init`] found it (only the Mac app has one; tests give one too).
#[cfg(not(target_family = "wasm"))]
pub fn helper_path(cx: &App) -> Option<std::path::PathBuf> {
    cx.try_global::<DictationSupport>()
        .and_then(|global| global.helper.clone())
}

/// Asks the recorder whether this app can record, as t3code probes its helper once, so the
/// composer shows its microphone only where it works.
pub fn init(cx: &mut App) {
    session::init(cx);
    models::init(cx);
    cx.set_global(DictationSupport {
        support: Support::Unknown,
        #[cfg(not(target_family = "wasm"))]
        helper: None,
        inventory: Inventory::default(),
    });
    #[cfg(target_family = "wasm")]
    web::init(cx);
    #[cfg(target_os = "macos")]
    {
        let Some(helper) = std::env::current_exe()
            .ok()
            .and_then(|executable| Some(executable.parent()?.join(helper::HELPER_NAME)))
            .filter(|helper| helper.exists())
        else {
            log::info!("no dictation helper beside the app, so no dictation");
            set_support(Support::Unavailable, cx);
            return;
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let probed = helper::probe(&helper, executor).await;
            let support = match &probed {
                Ok(_) => Support::Available,
                Err(error) => {
                    log::info!("dictation is unavailable: {error:#}");
                    Support::Unavailable
                }
            };
            let inventory = probed.unwrap_or_default();
            cx.update(|cx| {
                cx.set_global(DictationSupport {
                    support,
                    helper: Some(helper),
                    inventory,
                });
                cx.refresh_windows();
            })
        })
        .detach();
    }
    #[cfg(all(not(target_os = "macos"), not(target_family = "wasm")))]
    probe_microphones(cx);
}

/// Linux and Windows record in the app, so dictation is there wherever cpal finds the audio
/// system; whether a microphone is plugged in shows once it starts.
#[cfg(all(not(target_os = "macos"), not(target_family = "wasm")))]
fn probe_microphones(cx: &mut App) {
    // A test's app has no audio system to ask; tests set the support they need.
    if cfg!(test) {
        set_support(Support::Unavailable, cx);
        return;
    }
    let probe = cx.background_spawn(async { microphone::probe() });
    cx.spawn(async move |cx| {
        let probed = probe.await;
        cx.update(|cx| match probed {
            Ok(inventory) => {
                cx.set_global(DictationSupport {
                    support: Support::Available,
                    helper: None,
                    inventory,
                });
                cx.refresh_windows();
            }
            Err(error) => {
                log::info!("dictation is unavailable: {error:#}");
                set_support(Support::Unavailable, cx);
            }
        })
    })
    .detach();
}

#[cfg(not(target_family = "wasm"))]
fn set_support(support: Support, cx: &mut App) {
    cx.set_global(DictationSupport {
        support,
        helper: None,
        inventory: Inventory::default(),
    });
    cx.refresh_windows();
}

/// Notes what a probe of the recorder found again, keeping whether it's there.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn probed(inventory: Inventory, cx: &mut App) {
    let Some(global) = cx.try_global::<DictationSupport>() else {
        return;
    };
    cx.set_global(global.with_inventory(inventory));
    cx.refresh_windows();
}

/// agentZ's window came to the front: back from the system's or the browser's settings, a
/// microphone that was refused may be allowed.
pub(crate) fn window_activated(cx: &mut App) {
    if microphone_permission(cx).is_blocked() {
        probe_again(cx);
    }
}

/// Looks for the microphones and their permission again, as Settings › Dictation does when
/// it opens.
pub(crate) fn probe_again(cx: &mut App) {
    #[cfg(not(target_family = "wasm"))]
    {
        let executor = cx.background_executor().clone();
        let probe = match helper_path(cx) {
            Some(helper) => cx.background_spawn(async move {
                helper::probe(&helper, executor)
                    .await
                    .context("asking the dictation helper again")
            }),
            #[cfg(target_os = "macos")]
            None => return,
            // A test's app has no audio system to ask.
            #[cfg(not(target_os = "macos"))]
            None if cfg!(test) => return,
            #[cfg(not(target_os = "macos"))]
            None => cx.background_spawn(async {
                microphone::probe().context("listing the microphones again")
            }),
        };
        cx.spawn(async move |cx| match probe.await {
            Ok(inventory) => cx.update(|cx| probed(inventory, cx)),
            Err(error) => log::info!("{error:#}"),
        })
        .detach();
    }
    #[cfg(target_family = "wasm")]
    web::probe(cx);
}

#[cfg(test)]
pub fn set_support_for_test(support: Support, helper: Option<std::path::PathBuf>, cx: &mut App) {
    cx.set_global(DictationSupport {
        support,
        helper,
        inventory: Inventory::default(),
    });
    cx.refresh_windows();
}

#[cfg(test)]
pub fn set_microphone_permission_for_test(permission: PermissionStatus, cx: &mut App) {
    if let Some(global) = cx.try_global::<DictationSupport>() {
        let mut inventory = global.inventory.clone();
        inventory.microphone_permission = permission;
        cx.set_global(global.with_inventory(inventory));
        cx.refresh_windows();
    }
}

#[cfg(test)]
pub fn set_inventory_for_test(inventory: Inventory, cx: &mut App) {
    if let Some(global) = cx.try_global::<DictationSupport>() {
        cx.set_global(global.with_inventory(inventory));
        cx.refresh_windows();
    }
}

/// The process-wide mutex tests that open the one microphone take, as Rust runs them in
/// parallel although two real apps couldn't use it at once.
#[cfg(test)]
pub(crate) fn microphone_test_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    &LOCK
}

/// The one microphone: only one composer dictates at a time, as in t3code.
static MICROPHONE_IN_USE: AtomicBool = AtomicBool::new(false);

/// Holds the microphone until it's dropped.
pub struct MicrophoneClaim(());

impl MicrophoneClaim {
    pub fn take() -> Option<Self> {
        MICROPHONE_IN_USE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            .then_some(Self(()))
    }
}

impl Drop for MicrophoneClaim {
    fn drop(&mut self) {
        MICROPHONE_IN_USE.store(false, Ordering::Release);
    }
}
