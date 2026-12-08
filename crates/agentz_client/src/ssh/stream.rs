//! The proxy's output and input as one stream, which ends once ssh has exited.

use std::pin::Pin;
use std::task::{Context, Poll};

use anyhow::{Context as _, Result, bail};
use futures::channel::oneshot;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::process::{ChildStdin, ChildStdout};

/// The proxy's stdout and stdin as one stream. ssh is killed when it's dropped.
pub(super) struct SshStream {
    /// ssh's exit watch, which holds ssh, and its error log.
    pub(super) _tasks: [AbortOnDrop; 2],
    pub(super) reader: tokio::io::BufReader<SshOutput>,
    pub(super) writer: ChildStdin,
}

/// Stops a task when dropped.
pub(super) struct AbortOnDrop(pub(super) tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// ssh's output, which ends once ssh has exited and what it printed has been read, though a
/// process that inherited the pipe holds it open.
pub(super) struct SshOutput {
    pub(super) pipe: ChildStdout,
    pub(super) exit: Option<oneshot::Receiver<std::io::Result<std::process::ExitStatus>>>,
    pub(super) status: Option<std::io::Result<std::process::ExitStatus>>,
    /// From ssh's exit, when what it printed has all arrived.
    pub(super) ends_at: Option<Pin<Box<tokio::time::Sleep>>>,
}

impl SshOutput {
    fn poll_exit(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if let Some(exit) = &mut self.exit {
            let Poll::Ready(exited) = Pin::new(exit).poll(cx) else {
                return Poll::Pending;
            };
            self.exit = None;
            self.status = Some(exited.unwrap_or_else(|_| Err(std::io::Error::other("unwatched"))));
            self.ends_at = Some(Box::pin(tokio::time::sleep(
                child_process::OUTPUT_AFTER_EXIT,
            )));
        }
        Poll::Ready(())
    }

    /// How ssh exited, once it has.
    pub(super) async fn exit_status(&mut self) -> Result<std::process::ExitStatus> {
        std::future::poll_fn(|cx| self.poll_exit(cx)).await;
        match self.status.take() {
            Some(status) => status.context("waiting for ssh"),
            None => bail!("ssh's exit was read already"),
        }
    }
}

impl AsyncRead for SshOutput {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        if let Poll::Ready(read) = Pin::new(&mut this.pipe).poll_read(cx, buf) {
            return Poll::Ready(read);
        }
        if this.poll_exit(cx).is_pending() {
            return Poll::Pending;
        }
        // Nothing read past that is ssh's: its end.
        match &mut this.ends_at {
            Some(ends_at) => ends_at.as_mut().poll(cx).map(Ok),
            None => Poll::Ready(Ok(())),
        }
    }
}

impl AsyncRead for SshStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.reader).poll_read(cx, buf)
    }
}

impl AsyncWrite for SshStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.writer).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.writer).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.writer).poll_shutdown(cx)
    }
}
