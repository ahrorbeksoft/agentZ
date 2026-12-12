//! A fake release served over HTTP from this machine, answering as GitHub's API and downloads
//! do, so tests never reach GitHub.

#![allow(
    clippy::disallowed_methods,
    reason = "a plain test server, on threads of its own"
)]

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::AsyncReadExt as _;
use sha2::{Digest as _, Sha256};

/// Serves one release until dropped. Point [`super::RELEASES_URL_VARIABLE`] at [`Self::url`].
pub struct FakeRelease {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
    stopped: Arc<AtomicBool>,
}

impl FakeRelease {
    /// Release `version` with `assets`, and `SHA256SUMS` over them unless `checksums` replaces
    /// it.
    pub fn serve(version: &str, assets: Vec<(String, Vec<u8>)>, checksums: Option<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binds a port");
        let address = listener.local_addr().expect("has an address");
        let url = format!("http://{address}");
        let checksums = checksums.unwrap_or_else(|| {
            assets
                .iter()
                .map(|(name, bytes)| format!("{}  {name}\n", sha256_hex(bytes)))
                .collect()
        });
        let mut files: Vec<(String, Vec<u8>)> = assets;
        files.push(("SHA256SUMS".to_string(), checksums.into_bytes()));
        let release = serde_json::json!({
            "tag_name": format!("v{version}"),
            "assets": files
                .iter()
                .map(|(name, _)| serde_json::json!({
                    "name": name,
                    "browser_download_url": format!("{url}/download/{name}"),
                }))
                .collect::<Vec<_>>(),
        })
        .to_string()
        .into_bytes();
        let mut routes = vec![
            ("/releases/latest".to_string(), release.clone()),
            (format!("/releases/tags/v{version}"), release),
        ];
        routes.extend(
            files
                .into_iter()
                .map(|(name, bytes)| (format!("/download/{name}"), bytes)),
        );
        let routes = Arc::new(routes);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        listener.set_nonblocking(true).expect("doesn't block");
        std::thread::spawn({
            let requests = requests.clone();
            let stopped = stopped.clone();
            move || {
                while !stopped.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let routes = routes.clone();
                            let requests = requests.clone();
                            std::thread::spawn(move || answer(stream, &routes, &requests));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(5)),
                    }
                }
            }
        });
        Self {
            url,
            requests,
            stopped,
        }
    }

    /// What answers as GitHub's API for the repository does.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The paths asked for so far.
    pub fn requests(&self) -> Vec<String> {
        self.requests
            .lock()
            .map(|requests| requests.clone())
            .unwrap_or_default()
    }
}

impl Drop for FakeRelease {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

fn answer(stream: TcpStream, routes: &[(String, Vec<u8>)], requests: &Mutex<Vec<String>>) {
    stream.set_nonblocking(false).ok();
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            Ok(0) | Err(_) => return,
            Ok(_) if header == "\r\n" || header == "\n" => break,
            Ok(_) => {}
        }
    }
    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();
    if let Ok(mut requests) = requests.lock() {
        requests.push(path.clone());
    }
    let (status, body) = match routes.iter().find(|(route, _)| *route == path) {
        Some((_, body)) => ("200 OK", body.as_slice()),
        None => ("404 Not Found", &b"Not Found"[..]),
    };
    let mut stream = &stream;
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body))
        .ok();
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut compressed = Vec::new();
    futures::executor::block_on(
        async_compression::futures::bufread::GzipEncoder::new(bytes).read_to_end(&mut compressed),
    )
    .expect("compresses");
    compressed
}
