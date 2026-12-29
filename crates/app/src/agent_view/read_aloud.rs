//! t3code's Read Aloud: a finished reply spoken by the system's voice, one at a time in the
//! whole app, until it ends, is stopped or its thread is left.

use agentz_protocol::thread::Entry;
use gpui::{Context, Global, Task, WeakEntity};
use util::ResultExt as _;

use crate::attachment_image::without_image_links;
use crate::markdown_text::markdown_text;

use super::AgentView;
use voice::Voice;

/// The view that last read a reply aloud, which stops as another starts: native voices would
/// talk over each other, where a browser's has one queue.
#[derive(Default)]
struct LastReader(Option<WeakEntity<AgentView>>);

impl Global for LastReader {}

/// A reply being read aloud. Dropping it stops the voice.
pub(super) struct Reading {
    _task: Task<()>,
    _voice: Voice,
}

impl AgentView {
    /// Reads the reply at `index` aloud, or stops reading it.
    pub(super) fn read_aloud(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.stop_reading_aloud(cx) == Some(index) {
            return;
        }
        let Some(Entry::AgentMessage(text)) = self.thread.read(cx).entries().get(index) else {
            return;
        };
        let words = spoken_text(text);
        let voice = Voice::new(cx);
        let speech = voice.read(words);
        self.start_reading_aloud(index, voice, speech, cx);
    }

    /// Stops the reply being read, and says which it was.
    fn stop_reading_aloud(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        let (index, _) = self.reading_aloud.take()?;
        cx.notify();
        Some(index)
    }

    /// [`Self::read_aloud`] with `speech` in place of the system's voice.
    #[cfg(test)]
    pub(super) fn read_aloud_for_test(
        &mut self,
        index: usize,
        speech: impl Future<Output = anyhow::Result<()>> + 'static,
        cx: &mut Context<Self>,
    ) {
        let voice = Voice::new(cx);
        self.start_reading_aloud(index, voice, speech, cx);
    }

    /// Follows `speech`, `voice` reading the reply at `index`, and says why when it fails.
    fn start_reading_aloud(
        &mut self,
        index: usize,
        voice: Voice,
        speech: impl Future<Output = anyhow::Result<()>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.continue_error = None;
        let this = cx.weak_entity();
        let last_reader = cx.default_global::<LastReader>().0.replace(this);
        if let Some(reader) = last_reader.and_then(|reader| reader.upgrade())
            && reader.entity_id() != cx.entity_id()
        {
            reader.update(cx, |reader, cx| reader.stop_reading_aloud(cx));
        }
        // Stopped, or replaced by another, the task is dropped and doesn't get to the end.
        let task = cx.spawn(async move |this, cx| {
            let read = speech.await;
            this.update(cx, |this, cx| {
                if let Err(error) = read {
                    log::error!("couldn't read the reply aloud: {error:#}");
                    this.continue_error = Some(format!("Couldn't read it aloud: {error:#}").into());
                }
                this.reading_aloud = None;
                cx.notify();
            })
            .log_err();
        });
        self.reading_aloud = Some((
            index,
            Reading {
                _task: task,
                _voice: voice,
            },
        ));
        cx.notify();
    }
}

/// Speech Dispatcher's voice, through its `spd-say`. That's only a client: the daemon goes on
/// speaking what it was given once `spd-say` is gone, so stopping it takes a second one.
#[cfg(all(unix, not(target_os = "macos")))]
mod voice {
    use std::cell::{Cell, RefCell};
    use std::io::ErrorKind;
    use std::process::Stdio;
    use std::rc::Rc;

    use anyhow::{Context as _, Result, anyhow, ensure};
    use futures::FutureExt as _;
    use futures::channel::oneshot;
    use futures::future::Shared;
    use gpui::{App, BackgroundExecutor};
    use smol::process::Command;
    use util::ResultExt as _;

    thread_local! {
        /// The end of the last stop. It stops whatever is being spoken, so the next reading
        /// waits for it.
        static LAST_STOP: RefCell<Option<Shared<oneshot::Receiver<()>>>> =
            const { RefCell::new(None) };
    }

    pub(super) struct Voice {
        is_speaking: Rc<Cell<bool>>,
        executor: BackgroundExecutor,
    }

    impl Voice {
        pub(super) fn new(cx: &App) -> Self {
            Self {
                is_speaking: Rc::default(),
                executor: cx.background_executor().clone(),
            }
        }

        /// Reads `words` aloud, to their end.
        pub(super) fn read(&self, words: String) -> impl Future<Output = Result<()>> + use<> {
            let is_speaking = self.is_speaking.clone();
            async move {
                let last_stop = LAST_STOP.with_borrow(|last_stop| last_stop.clone());
                if let Some(last_stop) = last_stop {
                    last_stop.await.ok();
                }
                let mut speech = Command::new("spd-say")
                    // Until it's spoken, so the button stays Stop meanwhile.
                    .arg("--wait")
                    .arg("--")
                    .arg(words)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .kill_on_drop(true)
                    .spawn()
                    .map_err(|error| match error.kind() {
                        ErrorKind::NotFound => anyhow!("spd-say isn't installed"),
                        _ => anyhow!("spd-say didn't start: {error}"),
                    })?;
                is_speaking.set(true);
                let status = speech.status().await;
                is_speaking.set(false);
                let status = status.context("waiting for spd-say")?;
                ensure!(status.success(), "spd-say failed ({status})");
                Ok(())
            }
        }
    }

    impl Drop for Voice {
        fn drop(&mut self) {
            // Once it has ended by itself, a stop would only cut what another program says.
            if !self.is_speaking.get() {
                return;
            }
            let (stopped, last_stop) = oneshot::channel();
            LAST_STOP.set(Some(last_stop.shared()));
            self.executor
                .spawn(async move {
                    Command::new("spd-say")
                        .arg("--stop")
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .await
                        .log_err();
                    stopped.send(()).ok();
                })
                .detach();
        }
    }
}

/// The voice of macOS (`say`) or of Windows (its .NET speech, through PowerShell). Both speak
/// in the process itself, so it stops as the reading is dropped and the process killed.
#[cfg(any(target_os = "macos", windows))]
mod voice {
    use std::process::Stdio;

    use anyhow::{Context as _, Result, ensure};
    use gpui::App;
    use smol::process::Command;

    pub(super) struct Voice;

    impl Voice {
        pub(super) fn new(_: &App) -> Self {
            Self
        }

        /// Reads `words` aloud, to their end.
        pub(super) fn read(&self, words: String) -> impl Future<Output = Result<()>> + use<> {
            async move {
                let mut speech = command(words)?
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .kill_on_drop(true)
                    .spawn()
                    .context("the system's voice didn't start")?;
                let status = speech.status().await?;
                ensure!(status.success(), "the system's voice failed ({status})");
                Ok(())
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn command(words: String) -> Result<Command> {
        let mut command = Command::new("/usr/bin/say");
        command.arg("--").arg(words).stdin(Stdio::null());
        Ok(command)
    }

    #[cfg(windows)]
    fn command(words: String) -> Result<Command> {
        use smol::process::windows::CommandExt as _;

        /// `CREATE_NO_WINDOW`: a console PowerShell can use, with no window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // The words come as input, where nothing in them reads as a command.
        const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
            Add-Type -AssemblyName System.Speech; \
            $reader = New-Object System.IO.StreamReader(\
            [Console]::OpenStandardInput(), [System.Text.Encoding]::UTF8); \
            (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak($reader.ReadToEnd())";
        let mut command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .stdin(child_process::input(words.as_bytes())?)
            .creation_flags(CREATE_NO_WINDOW);
        Ok(command)
    }
}

/// The browser's voice, which stops as the reading is dropped.
#[cfg(target_family = "wasm")]
mod voice {
    use anyhow::Result;
    use gpui::App;

    pub(super) struct Voice;

    impl Voice {
        pub(super) fn new(_: &App) -> Self {
            Self
        }

        /// Reads `words` aloud, to their end.
        pub(super) fn read(&self, words: String) -> impl Future<Output = Result<()>> + use<> {
            // It starts in the task, once the reading before it is gone: that one cancels all
            // of the page's speech as it goes.
            async move { crate::web_media::speak(words).await }
        }
    }
}

/// A reply as a voice reads it: its words, without Markdown's marks, code fences, images and
/// the addresses of its links.
fn spoken_text(text: &str) -> String {
    let words = without_image_links(text)
        .lines()
        // A quote's marks first, so what it quotes is read as any other line.
        .map(|line| line.trim_start_matches(['>', ' ']))
        .filter(|line| !line.starts_with("```"))
        .collect::<Vec<_>>()
        .join("\n");
    markdown_text(&words)
}

#[cfg(test)]
mod tests {
    use super::spoken_text;

    #[test]
    fn a_voice_reads_words_not_markdown() {
        let reply = "## Fixed\n\n> **Note:** see [panes.rs](file:///home/me/src/panes.rs#L12)\n\n\
                     ```rust\nlet total = 1;\n```\n- Run `cargo test`";
        assert_eq!(
            spoken_text(reply),
            "Fixed\n\nNote: see panes.rs\n\nlet total = 1;\nRun cargo test"
        );
    }
}
