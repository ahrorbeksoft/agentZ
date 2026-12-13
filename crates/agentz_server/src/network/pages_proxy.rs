//! Artifacts' pages for browsers (design/network-access, decision 7 A: the web app opens
//! documents and designs as the app does). The pages server listens on `127.0.0.1` alone, out
//! of a browser's reach on another device, so while Browsers is on the listener passes it
//! every HTTP request that isn't the WebSocket, as it came: the pages server checks the token
//! in each link as it does for the app's, and what an agent made keeps its sandbox.

use anyhow::{Context as _, Result};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpStream;

use super::Network;

pub(super) async fn serve(
    network: &Network,
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
) -> Result<()> {
    let address = network
        .pages_address()
        .filter(|_| network.settings().browsers);
    let Some(address) = address else {
        // Closing with the request unread would reset the connection rather than answer it.
        read_headers(&mut stream).await.ok();
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await
            .ok();
        stream.shutdown().await.ok();
        return Ok(());
    };
    let mut pages = TcpStream::connect(&address)
        .await
        .with_context(|| format!("reaching the pages server at {address}"))?;
    pages.set_nodelay(true).ok();
    tokio::io::copy_bidirectional(&mut stream, &mut pages)
        .await
        .context("passing a page's request")?;
    Ok(())
}

/// Reads a request's headers, up to its blank line, within a second and 64 KiB.
async fn read_headers(stream: &mut (impl AsyncRead + Unpin)) -> Result<()> {
    let read = async {
        let mut request = Vec::new();
        let mut chunk = [0; 1024];
        while !request.windows(4).any(|window| window == b"\r\n\r\n") {
            anyhow::ensure!(request.len() < 64 * 1024, "its headers are too long");
            let read = stream.read(&mut chunk).await?;
            anyhow::ensure!(read > 0, "it closed mid-request");
            request.extend_from_slice(&chunk[..read]);
        }
        anyhow::Ok(())
    };
    tokio::time::timeout(Duration::from_secs(1), read)
        .await
        .context("its request didn't end")?
}
