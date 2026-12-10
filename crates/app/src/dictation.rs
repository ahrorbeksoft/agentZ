//! Dictation's helper, `agentz-dictation` (`native/dictation`, built by `build.rs`): finding it
//! beside the app, asking it once whether this Mac can transcribe, and running a dictation
//! with it, whose JSON lines arrive as [`HelperEvent`]s. Only macOS has it; elsewhere the
//! composer offers no microphone. The composer's side is `agent_view/dictation.rs`, and where
//! the words go in the message is [`insertion`].

pub mod insertion;
pub mod session;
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

    /// The text to show: the decided words, then those still being heard.
    pub fn transcript(committed: &str, tentative: &str) -> String {
        match (committed.trim(), tentative.trim()) {
            ("", tentative) => tentative.to_string(),
            (committed, "") => committed.to_string(),
            (committed, tentative) => format!("{committed} {tentative}"),
        }
    }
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

/// What a dictation asks the helper for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListenOptions {
    /// The language the last dictation was in, which it tries first.
    pub last_language: Option<String>,
    /// Words it should expect, as the project's name.
    pub words: Vec<String>,
}

impl ListenOptions {
    pub fn arguments(&self) -> Vec<String> {
        let mut arguments = vec!["listen".to_string()];
        if let Some(language) = &self.last_language {
            arguments.extend(["--last".to_string(), language.clone()]);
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
}

impl Global for DictationSupport {}

pub fn support(cx: &App) -> Support {
    cx.try_global::<DictationSupport>()
        .map_or(Support::Unknown, |global| global.support)
}

/// Where the helper is, once [`init`] found it.
pub fn helper(cx: &App) -> Option<PathBuf> {
    cx.try_global::<DictationSupport>()
        .and_then(|global| global.helper.clone())
}

/// Asks the helper beside the app whether this Mac can transcribe, as t3code probes its Apple
/// Speech helper once, so the composer shows its microphone only where it works.
pub fn init(cx: &mut App) {
    cx.set_global(DictationSupport {
        support: Support::Unknown,
        helper: None,
    });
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
            });
            return;
        };
        let executor = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            let support = match probe(&helper, executor).await {
                Ok(locales) if !locales.is_empty() => Support::Available,
                Ok(_) => Support::Unavailable,
                Err(error) => {
                    log::info!("dictation is unavailable: {error:#}");
                    Support::Unavailable
                }
            };
            cx.update(|cx| {
                cx.set_global(DictationSupport {
                    support,
                    helper: Some(helper),
                });
                cx.refresh_windows();
            })
        })
        .detach();
    }
}

#[cfg(test)]
pub fn set_support_for_test(support: Support, helper: Option<PathBuf>, cx: &mut App) {
    cx.set_global(DictationSupport { support, helper });
}

/// The languages the helper can transcribe.
pub async fn probe(helper: &Path, executor: gpui::BackgroundExecutor) -> Result<Vec<String>> {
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
        Some(HelperEvent::Locales { locales }) => Ok(locales),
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
