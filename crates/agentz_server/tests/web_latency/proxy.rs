//! The proxy between the browser and the server: it delays each chunk one way and paces it
//! to a bandwidth cap, and counts the bytes each way.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::Result;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

/// What the proxy does to what it carries, each way.
#[derive(Clone, Copy)]
pub(super) struct Link {
    pub(super) one_way: Duration,
    pub(super) bits_per_second: Option<u64>,
}

impl Link {
    pub(super) const NONE: Link = Link {
        one_way: Duration::ZERO,
        bits_per_second: None,
    };

    pub(super) fn rtt_300(bits_per_second: Option<u64>) -> Self {
        Link {
            one_way: Duration::from_millis(150),
            bits_per_second,
        }
    }

    pub(super) fn round_trip(self) -> Duration {
        self.one_way * 2
    }
}

/// Bytes the proxy carried each way.
#[derive(Default)]
pub(super) struct Wire {
    up: AtomicU64,
    down: AtomicU64,
}

impl Wire {
    pub(super) fn read(&self) -> (u64, u64) {
        (
            self.up.load(Ordering::SeqCst),
            self.down.load(Ordering::SeqCst),
        )
    }
}

pub(super) async fn start_proxy(port: u16, upstream: u16, link: Link) -> Result<(u16, Arc<Wire>)> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    let wire = Arc::new(Wire::default());
    let counted = wire.clone();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let wire = counted.clone();
            tokio::spawn(async move {
                let server = match TcpStream::connect(("127.0.0.1", upstream)).await {
                    Ok(server) => server,
                    Err(error) => {
                        eprintln!("proxy: {error}");
                        return;
                    }
                };
                client.set_nodelay(true).ok();
                server.set_nodelay(true).ok();
                let (client_read, client_write) = client.into_split();
                let (server_read, server_write) = server.into_split();
                let up = carry(client_read, server_write, link, wire.clone(), true);
                let down = carry(server_read, client_write, link, wire, false);
                tokio::join!(up, down);
            });
        }
    });
    Ok((port, wire))
}

/// Carries one direction: each chunk leaves once the link has sent the ones before it at
/// its bandwidth, and arrives `one_way` later.
async fn carry(
    mut from: tokio::net::tcp::OwnedReadHalf,
    mut to: tokio::net::tcp::OwnedWriteHalf,
    link: Link,
    wire: Arc<Wire>,
    up: bool,
) {
    let (sender, mut chunks) = mpsc::unbounded_channel::<(tokio::time::Instant, Vec<u8>)>();
    let reading = async move {
        let mut link_free = tokio::time::Instant::now();
        let mut buffer = vec![0; 1 << 16];
        loop {
            let read = match from.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(read) => read,
            };
            let counter = if up { &wire.up } else { &wire.down };
            counter.fetch_add(read as u64, Ordering::SeqCst);
            let now = tokio::time::Instant::now();
            let sending = link
                .bits_per_second
                .map(|rate| Duration::from_secs_f64(read as f64 * 8.0 / rate as f64))
                .unwrap_or_default();
            link_free = link_free.max(now) + sending;
            if sender
                .send((link_free + link.one_way, buffer[..read].to_vec()))
                .is_err()
            {
                break;
            }
        }
    };
    let writing = async move {
        while let Some((at, chunk)) = chunks.recv().await {
            tokio::time::sleep_until(at).await;
            if to.write_all(&chunk).await.is_err() {
                return;
            }
        }
        to.shutdown().await.ok();
    };
    tokio::join!(reading, writing);
}
