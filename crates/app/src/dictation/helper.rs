//! The desktop app's recorder, `agentz-dictation` (`native/dictation`, built by `build.rs` on
//! macOS): finding it beside the app, asking it once for the microphones and their permission,
//! and running a recording with it, whose JSON lines arrive as [`HelperEvent`]s and go on to
//! the session as [`SourceEvent`]s. The helper only records; the app recognizes its audio.
//! Linux and Windows record through cpal ([`super::microphone`]), unless a test gives them a
//! fake helper.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context as _, Result};
use futures::channel::mpsc::UnboundedSender;
use futures::{AsyncBufReadExt as _, AsyncWriteExt as _, FutureExt as _, StreamExt as _};
use serde::Deserialize;

use super::{ErrorCode, InputDeviceInfo, Inventory, PermissionStatus, SourceEvent};

/// The helper's file name, beside the app's executable, which only the Mac app has.
#[cfg(target_os = "macos")]
pub const HELPER_NAME: &str = "agentz-dictation";
/// How long the helper's output is still read once it has exited: what it wrote is in the pipe
/// by then, and anything holding the pipe open after that is a process that inherited its end
/// (`child_process`'s reason).
const OUTPUT_AFTER_EXIT: Duration = Duration::from_millis(200);

/// What the helper prints, one JSON object a line (`native/dictation/Dictation.swift`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum HelperEvent {
    /// `available`'s answer.
    Available {
        /// The audio inputs it can use.
        #[serde(default)]
        devices: Vec<InputDeviceInfo>,
        /// The input the automatic choice makes now.
        #[serde(default)]
        automatic_microphone: Option<String>,
        #[serde(default)]
        microphone: PermissionStatus,
    },
    /// The keyboard's languages, the current one first, which choose the pack and its
    /// languages as Telegram's keyboard languages do.
    Languages {
        languages: Vec<String>,
    },
    /// The microphone is on.
    Recording,
    /// The microphone's loudness, from 0 to 1, about ten times a second.
    Level {
        level: f32,
    },
    /// The microphone's next samples: 16 kHz mono 32-bit floats, little-endian, in base64.
    Audio {
        samples: String,
    },
    /// The microphone is off and every sample was sent.
    Stopped,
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
            Self::Available { .. } | Self::Stopped | Self::Error { .. }
        )
    }
}

/// An [`HelperEvent::Audio`]'s samples.
pub fn decode_audio(samples: &str) -> Result<Vec<f32>> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(samples)
        .context("reading the helper's audio")?;
    Ok(bytes
        .chunks_exact(4)
        .map(|sample| f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]))
        .collect())
}

/// What a dictation asks the helper for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListenOptions {
    /// The input device's CoreAudio UID, or `None` for the automatic choice.
    pub microphone: Option<String>,
}

impl ListenOptions {
    pub fn arguments(&self) -> Vec<String> {
        let mut arguments = vec!["listen".to_string()];
        if let Some(microphone) = &self.microphone {
            arguments.extend(["--microphone".to_string(), microphone.clone()]);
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

/// What the helper can hear through.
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
        Some(HelperEvent::Available {
            devices,
            automatic_microphone,
            microphone,
        }) => Ok(Inventory {
            microphones: devices,
            automatic_microphone,
            microphone_permission: microphone,
        }),
        Some(HelperEvent::Error { message, .. }) => anyhow::bail!(message),
        other => anyhow::bail!("the helper answered {other:?}"),
    }
}

impl HelperEvent {
    /// What the session hears of it: the audio decoded, `available` not at all.
    fn into_source(self) -> Option<SourceEvent> {
        Some(match self {
            Self::Available { .. } => return None,
            Self::Languages { languages } => SourceEvent::Languages(languages),
            Self::Recording => SourceEvent::Recording,
            Self::Level { level } => SourceEvent::Level(level),
            Self::Audio { samples } => match decode_audio(&samples) {
                Ok(samples) => SourceEvent::Audio(samples),
                Err(error) => {
                    log::warn!("{error:#}");
                    return None;
                }
            },
            Self::Stopped => SourceEvent::Stopped,
            Self::Error { code, message } => SourceEvent::Error { code, message },
        })
    }
}

/// Records with `helper` until stopped: its events, decoded off the UI thread, go to
/// `events`.
pub(super) fn record(
    helper: &Path,
    options: &ListenOptions,
    events: UnboundedSender<SourceEvent>,
    executor: gpui::BackgroundExecutor,
) -> Result<HelperInput> {
    let (sender, mut helper_events) = futures::channel::mpsc::unbounded();
    let timer = executor.clone();
    let (input, pump) = run_helper(helper, &options.arguments(), sender, move |duration| {
        timer.timer(duration)
    })?;
    executor.spawn(pump).detach();
    executor
        .spawn(async move {
            while let Some(event) = helper_events.next().await {
                if let Some(event) = event.into_source() {
                    events.unbounded_send(event).ok();
                }
            }
        })
        .detach();
    Ok(input)
}
