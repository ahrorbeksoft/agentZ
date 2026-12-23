//! `agentz-server proxy`: a session over SSH, its stdin going to this machine's server and the
//! server's messages to its stdout.

use anyhow::{Context as _, Result};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

const BUFFER_SIZE: usize = 64 * 1024;

pub(crate) fn run() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("starting the runtime")?;
    let result = runtime.block_on(proxy());
    // Stdin is read on a blocking thread that only returns when the client sends more or
    // hangs up. Waiting for it would keep the session open after the server has gone.
    runtime.shutdown_background();
    result
}

async fn proxy() -> Result<()> {
    let socket = paths::server_socket();
    let stream = agentz_client::connect_local_stream(&socket)
        .await
        .with_context(|| format!("connecting to {}", socket.display()))?;
    let (from_server, to_server) = tokio::io::split(stream);
    relay(
        tokio::io::stdin(),
        tokio::io::stdout(),
        from_server,
        to_server,
    )
    .await
}

/// Copies both ways until the client hangs up or the server does. All the server said goes
/// out before this returns, however it hung up: one refusing an app of another version
/// answers with its own and closes with the rest of what the app sent unread, which resets
/// the connection. Its answer was lost then, and the app took a machine that only needed an
/// update for one that's offline.
async fn relay(
    mut stdin: impl AsyncRead + Unpin,
    stdout: impl AsyncWrite + Unpin,
    from_server: impl AsyncRead + Unpin,
    mut to_server: impl AsyncWrite + Unpin,
) -> Result<()> {
    let mut answers = std::pin::pin!(copy_all(from_server, stdout));
    tokio::select! {
        result = &mut answers => return result,
        sent = tokio::io::copy(&mut stdin, &mut to_server) => match sent {
            // The client hung up.
            Ok(_) => return Ok(()),
            Err(error) => log::debug!("the server takes no more: {error}"),
        },
    }
    answers.await
}

/// Writes all `from` says to `to`, flushed as it comes: a reset ends the reading with an
/// error, which must not take what was read before it.
async fn copy_all(mut from: impl AsyncRead + Unpin, mut to: impl AsyncWrite + Unpin) -> Result<()> {
    let mut buffer = vec![0; BUFFER_SIZE];
    loop {
        let length = from
            .read(&mut buffer)
            .await
            .context("reading from the server")?;
        if length == 0 {
            return Ok(());
        }
        to.write_all(&buffer[..length]).await?;
        to.flush().await?;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A server refusing an app of another version answers and hangs up with the app's first
    /// requests unread, which resets the connection: the answer goes out all the same.
    #[tokio::test]
    async fn an_answer_goes_out_though_the_server_hung_up() {
        for _ in 0..50 {
            let (mut server, proxy) = tokio::net::UnixStream::pair().expect("a socket");
            let (from_server, to_server) = tokio::io::split(proxy);
            let (mut answers, stdout) = tokio::io::duplex(16);
            let (mut requests, stdin) = tokio::io::duplex(1 << 16);
            requests.write_all(&[7; 4096]).await.expect("asks");
            let refusing = tokio::spawn(async move {
                let mut hello = [0; 16];
                server.read_exact(&mut hello).await.expect("reads");
                server.write_all(&[1; 1000]).await.expect("answers");
            });
            let relaying = tokio::spawn(relay(stdin, stdout, from_server, to_server));
            let mut answer = Vec::new();
            answers.read_to_end(&mut answer).await.expect("reads");
            assert_eq!(answer, vec![1; 1000]);
            refusing.await.expect("refuses");
            // How it ended is the reset's to say: what matters is that it ended.
            relaying.await.expect("ends").ok();
        }
    }

    #[tokio::test]
    async fn ends_as_the_client_hangs_up() {
        let (_server, proxy) = tokio::net::UnixStream::pair().expect("a socket");
        let (from_server, to_server) = tokio::io::split(proxy);
        let (requests, stdin) = tokio::io::duplex(64);
        drop(requests);
        relay(stdin, tokio::io::sink(), from_server, to_server)
            .await
            .expect("ends");
    }
}
