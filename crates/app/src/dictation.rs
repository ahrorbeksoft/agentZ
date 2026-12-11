//! Dictation's helper, `agentz-dictation` (`native/dictation`, built by `build.rs`): finding it
//! beside the app, asking it once whether this Mac can transcribe, and running a dictation
//! with it, whose JSON lines arrive as [`HelperEvent`]s. Only macOS has it; elsewhere the
//! composer offers no microphone. The composer's side is `agent_view/dictation.rs`, and where
//! the words go in the message is [`insertion`].

#[cfg(target_os = "macos")]
pub(crate) mod hotkey;
mod hud;
pub mod insertion;
pub(crate) mod output;
mod push_gesture;
pub mod session;

/// Marks key events agentZ posts itself, so its own push-to-talk tap never reads typing a
/// transcript as the user pressing its key again. Dictator uses the same marker field.
#[cfg(target_os = "macos")]
pub(crate) const SYNTHETIC_EVENT_MARKER: i64 = 0x0056_4f49_4345;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context as _, Result};
use futures::channel::mpsc::UnboundedSender;
use futures::{AsyncBufReadExt as _, AsyncWriteExt as _, FutureExt as _, StreamExt as _};
use gpui::{App, Global};
use serde::Deserialize;

/// The helper's file name, beside the app's executable.
pub const HELPER_NAME: &str = "agentz-dictation";
/// How long the helper's output is still read once it has exited: what it wrote is in the pipe
/// by then, and anything holding the pipe open after that is a process that inherited its end
/// (`child_process`'s reason).
const OUTPUT_AFTER_EXIT: Duration = Duration::from_millis(200);

/// What the helper prints, one JSON object a line (`native/dictation/Dictation.swift`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum HelperEvent {
    Locales {
        locales: Vec<String>,
        /// The languages the automatic choice races, from the Mac's languages and keyboards.
        #[serde(default)]
        automatic: Vec<String>,
        /// The audio inputs it can use.
        #[serde(default)]
        devices: Vec<InputDeviceInfo>,
        /// The input the automatic choice makes now.
        #[serde(default)]
        automatic_microphone: Option<String>,
        #[serde(default)]
        speech: PermissionStatus,
        #[serde(default)]
        microphone: PermissionStatus,
    },
    /// The language's model is downloading, which only its first use needs.
    Downloading {
        locale: String,
    },
    /// The microphone is on: what's said from now is transcribed.
    Recording {
        locale: String,
    },
    /// The microphone's loudness, from 0 to 1, about ten times a second.
    Level {
        level: f32,
    },
    /// The words so far: those decided, and those still being heard.
    Text {
        committed: String,
        tentative: String,
        #[serde(default)]
        language: Option<String>,
    },
    Done {
        text: String,
        #[serde(default)]
        language: Option<String>,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
}

impl HelperEvent {
    pub fn parse(line: &str) -> Result<Self> {
        serde_json::from_str(line).with_context(|| format!("reading the helper's {line:?}"))
    }

    /// The helper's last word.
    fn ends(&self) -> bool {
        matches!(
            self,
            Self::Locales { .. } | Self::Done { .. } | Self::Error { .. }
        )
    }
}

/// Whether macOS lets the helper use Speech Recognition or the microphone. `NotDetermined`
/// isn't a blocker: starting dictation is what asks. Only a refusal or restriction greys the
/// mic before it is tried.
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

/// An audio input the helper can use.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct InputDeviceInfo {
    /// Its CoreAudio UID, stable across reconnects of the same device.
    pub uid: String,
    pub name: String,
}

/// The helper's two privacy permissions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    pub speech: PermissionStatus,
    pub microphone: PermissionStatus,
}

/// What the helper can transcribe and hear through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub locales: Vec<String>,
    /// The languages the automatic choice races, from the Mac's languages and keyboards.
    pub automatic_languages: Vec<String>,
    pub microphones: Vec<InputDeviceInfo>,
    /// The input the automatic choice makes now.
    pub automatic_microphone: Option<String>,
    pub permissions: Permissions,
}

/// Why a dictation failed: the helper's codes (Dictator's and t3code's failures), and the
/// composer's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ErrorCode {
    MicrophoneBlocked,
    MicrophoneFailed,
    SpeechBlocked,
    LanguageUnsupported,
    Unavailable,
    ModelMissing,
    NoSpeech,
    TimedOut,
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
            Self::SpeechBlocked => "Speech Recognition off",
            Self::LanguageUnsupported => "Language unsupported",
            Self::Unavailable => "Voice input unavailable",
            Self::ModelMissing => "Model not downloaded",
            Self::NoSpeech => "No speech heard",
            Self::TimedOut | Self::Failed => "Transcription failed",
            Self::AlreadyRecording => "Already recording",
            Self::StartFailed => "Couldn’t start",
            Self::DraftChanged => "Draft changed",
        }
    }
}

/// A language's name in the Mac's own language, for Settings' Automatic and its menu.
pub fn language_name(identifier: &str) -> String {
    let code = identifier
        .split(['-', '_'])
        .next()
        .unwrap_or(identifier)
        .to_string();
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSLocale, NSString};
        let code = NSString::from_str(&code);
        if let Some(name) = NSLocale::currentLocale().localizedStringForLanguageCode(&code) {
            return name.to_string();
        }
    }
    code
}

/// What a dictation asks the helper for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListenOptions {
    /// The languages to race, or empty for the Mac's automatic ones.
    pub languages: Vec<String>,
    /// The language the last dictation was in, which it tries first.
    pub last_language: Option<String>,
    /// The input device's CoreAudio UID, or `None` for the automatic choice.
    pub microphone: Option<String>,
    /// Words it should expect, as the project's name.
    pub words: Vec<String>,
}

impl ListenOptions {
    pub fn arguments(&self) -> Vec<String> {
        let mut arguments = vec!["listen".to_string()];
        for language in &self.languages {
            arguments.extend(["--locale".to_string(), language.clone()]);
        }
        if let Some(language) = &self.last_language {
            arguments.extend(["--last".to_string(), language.clone()]);
        }
        if let Some(microphone) = &self.microphone {
            arguments.extend(["--microphone".to_string(), microphone.clone()]);
        }
        for word in &self.words {
            arguments.extend(["--word".to_string(), word.clone()]);
        }
        arguments
    }
}

/// The helper's input, where the composer stops or cancels it. Dropping it closes the input,
/// which ends the helper too.
pub struct HelperInput {
    stdin: Option<smol::process::ChildStdin>,
}

impl HelperInput {
    /// Writes `command` (`stop` or `cancel`) and closes the input; nothing once it's closed.
    pub fn send(&mut self, command: &'static str) -> Option<impl Future<Output = ()> + use<>> {
        let mut stdin = self.stdin.take()?;
        Some(async move {
            if let Err(error) = stdin.write_all(format!("{command}\n").as_bytes()).await {
                // It has exited already, which its events tell.
                log::debug!("couldn't tell the dictation helper to {command}: {error}");
            }
        })
    }
}

/// Starts the helper with `arguments`. Its events go to `events` as the returned future, run
/// in the background, reads them; it ends with the helper's last word, or with a
/// [`ErrorCode::StartFailed`] error once it exits without one. `sleep` waits on the executor's
/// clock.
pub fn run_helper<Sleep: Future<Output = ()> + Send + 'static>(
    helper: &Path,
    arguments: &[String],
    events: UnboundedSender<HelperEvent>,
    sleep: impl FnOnce(Duration) -> Sleep + Send + 'static,
) -> Result<(HelperInput, impl Future<Output = ()> + Send + 'static)> {
    let mut child = smol::process::Command::new(helper)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("starting {}", helper.display()))?;
    let stdout = child.stdout.take().context("the helper's output")?;
    let input = HelperInput {
        stdin: child.stdin.take(),
    };
    let pump = async move {
        let mut lines = smol::io::BufReader::new(stdout).lines();
        let mut exited = std::pin::pin!(child.status().fuse());
        loop {
            futures::select_biased! {
                line = lines.next().fuse() => match line {
                    Some(Ok(line)) => {
                        if forward(&line, &events) {
                            return;
                        }
                    }
                    Some(Err(error)) => {
                        log::warn!("couldn't read the dictation helper: {error}");
                        break;
                    }
                    None => break,
                },
                status = exited => {
                    log::debug!("the dictation helper exited: {status:?}");
                    let rest = async {
                        while let Some(Ok(line)) = lines.next().await {
                            if forward(&line, &events) {
                                return true;
                            }
                        }
                        false
                    };
                    let ended = futures::select_biased! {
                        ended = rest.fuse() => ended,
                        () = sleep(OUTPUT_AFTER_EXIT).fuse() => false,
                    };
                    if !ended {
                        stopped_without_a_word(&events);
                    }
                    return;
                }
            }
        }
        // Its output ended without its last word: it's exiting, or was killed.
        log::debug!("the dictation helper exited: {:?}", exited.await);
        stopped_without_a_word(&events);
    };
    Ok((input, pump))
}

/// Passes on one line of the helper's, and says whether it was its last word.
fn forward(line: &str, events: &UnboundedSender<HelperEvent>) -> bool {
    match HelperEvent::parse(line) {
        Ok(event) => {
            let ends = event.ends();
            // The composer may have let go of the dictation already.
            events.unbounded_send(event).ok();
            ends
        }
        Err(error) => {
            log::warn!("{error:#}");
            false
        }
    }
}

fn stopped_without_a_word(events: &UnboundedSender<HelperEvent>) {
    events
        .unbounded_send(HelperEvent::Error {
            code: ErrorCode::StartFailed,
            message: "The dictation helper stopped unexpectedly.".to_string(),
        })
        .ok();
}

/// Whether this Mac can dictate: the helper is there and has languages ([`probe`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Support {
    #[default]
    Unknown,
    Available,
    Unavailable,
}

struct DictationSupport {
    support: Support,
    helper: Option<PathBuf>,
    inventory: Inventory,
}

impl Global for DictationSupport {}

pub fn support(cx: &App) -> Support {
    cx.try_global::<DictationSupport>()
        .map_or(Support::Unknown, |global| global.support)
}

/// What macOS already knows about the helper's permissions, without asking for either.
pub fn permissions(cx: &App) -> Permissions {
    cx.try_global::<DictationSupport>()
        .map_or(Permissions::default(), |global| {
            global.inventory.permissions
        })
}

/// The languages and microphones the helper last reported.
pub fn inventory(cx: &App) -> Inventory {
    cx.try_global::<DictationSupport>()
        .map_or_else(Inventory::default, |global| global.inventory.clone())
}

/// Notes a permission the helper found refused while listening, so the mic turns grey without
/// waiting for the next app start.
pub(crate) fn note_permission_error(code: ErrorCode, cx: &mut App) {
    let Some(global) = cx.try_global::<DictationSupport>() else {
        return;
    };
    let mut inventory = global.inventory.clone();
    match code {
        ErrorCode::SpeechBlocked => inventory.permissions.speech = PermissionStatus::Denied,
        ErrorCode::MicrophoneBlocked => inventory.permissions.microphone = PermissionStatus::Denied,
        _ => return,
    }
    cx.set_global(DictationSupport {
        support: global.support,
        helper: global.helper.clone(),
        inventory,
    });
    cx.refresh_windows();
}

/// Where the helper is, once [`init`] found it.
pub fn helper(cx: &App) -> Option<PathBuf> {
    cx.try_global::<DictationSupport>()
        .and_then(|global| global.helper.clone())
}

/// Asks the helper beside the app whether this Mac can transcribe, as t3code probes its Apple
/// Speech helper once, so the composer shows its microphone only where it works.
pub fn init(cx: &mut App) {
    session::init(cx);
    cx.set_global(DictationSupport {
        support: Support::Unknown,
        helper: None,
        inventory: Inventory::default(),
    });
    hud::init(cx);
    #[cfg(target_os = "macos")]
    hotkey::init(cx);
    #[cfg(target_os = "macos")]
    {
        let Some(helper) = std::env::current_exe()
            .ok()
            .and_then(|executable| Some(executable.parent()?.join(HELPER_NAME)))
            .filter(|helper| helper.exists())
        else {
            log::info!("no dictation helper beside the app, so no dictation");
            cx.set_global(DictationSupport {
                support: Support::Unavailable,
                helper: None,
                inventory: Inventory::default(),
            });
            return;
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let probed = probe(&helper, executor).await;
            let support = match &probed {
                Ok(inventory) if !inventory.locales.is_empty() => Support::Available,
                Ok(_) => Support::Unavailable,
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
}

/// Notes what a probe of the helper found again, keeping whether the helper itself is there.
pub(crate) fn probed(inventory: Inventory, cx: &mut App) {
    if let Some(global) = cx.try_global::<DictationSupport>() {
        cx.set_global(DictationSupport {
            support: global.support,
            helper: global.helper.clone(),
            inventory,
        });
    } else {
        cx.set_global(DictationSupport {
            support: Support::Available,
            helper: None,
            inventory,
        });
    }
    cx.refresh_windows();
}

#[cfg(test)]
pub fn set_support_for_test(support: Support, helper: Option<PathBuf>, cx: &mut App) {
    cx.set_global(DictationSupport {
        support,
        helper,
        inventory: Inventory::default(),
    });
    cx.refresh_windows();
}

#[cfg(test)]
pub fn set_permissions_for_test(permissions: Permissions, cx: &mut App) {
    if let Some(global) = cx.try_global::<DictationSupport>() {
        let mut inventory = global.inventory.clone();
        inventory.permissions = permissions;
        cx.set_global(DictationSupport {
            support: global.support,
            helper: global.helper.clone(),
            inventory,
        });
        cx.refresh_windows();
    }
}

#[cfg(test)]
pub fn set_inventory_for_test(inventory: Inventory, cx: &mut App) {
    if let Some(global) = cx.try_global::<DictationSupport>() {
        cx.set_global(DictationSupport {
            support: global.support,
            helper: global.helper.clone(),
            inventory,
        });
        cx.refresh_windows();
    }
}

/// What the helper can transcribe and hear through.
pub async fn probe(helper: &Path, executor: gpui::BackgroundExecutor) -> Result<Inventory> {
    let (sender, mut events) = futures::channel::mpsc::unbounded();
    let timer = executor.clone();
    let (_input, pump) = run_helper(
        helper,
        &["available".to_string()],
        sender,
        move |duration| timer.timer(duration),
    )?;
    executor.spawn(pump).detach();
    match events.next().await {
        Some(HelperEvent::Locales {
            locales,
            automatic,
            devices,
            automatic_microphone,
            speech,
            microphone,
        }) => Ok(Inventory {
            locales,
            automatic_languages: automatic,
            microphones: devices,
            automatic_microphone,
            permissions: Permissions { speech, microphone },
        }),
        Some(HelperEvent::Error { message, .. }) => anyhow::bail!(message),
        other => anyhow::bail!("the helper answered {other:?}"),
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
