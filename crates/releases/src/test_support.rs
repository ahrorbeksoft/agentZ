//! A fake release served over HTTP from this machine, answering as GitHub's site, downloads
//! and API (under `/api`) do, so tests never reach GitHub.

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
    site_refuses: Arc<AtomicBool>,
}

/// An answer: its status, its `Location` when it redirects, and its body.
struct Answer {
    status: &'static str,
    location: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    fn ok(body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            location: None,
            body,
        }
    }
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
        let tag = format!("v{version}");
        let download_url = |name: &str| format!("{url}/releases/download/{tag}/{name}");
        let release = serde_json::json!({
            "tag_name": tag,
            "assets": files
                .iter()
                .map(|(name, _)| serde_json::json!({
                    "name": name,
                    "browser_download_url": download_url(name),
                }))
                .collect::<Vec<_>>(),
        })
        .to_string()
        .into_bytes();
        let mut routes = vec![
            (
                "/releases/latest".to_string(),
                Answer {
                    status: "302 Found",
                    location: Some(format!("{url}/releases/tag/{tag}")),
                    body: Vec::new(),
                },
            ),
            (
                "/api/releases/latest".to_string(),
                Answer::ok(release.clone()),
            ),
            (format!("/api/releases/tags/{tag}"), Answer::ok(release)),
        ];
        routes.extend(files.into_iter().map(|(name, bytes)| {
            (
                format!("/releases/download/{tag}/{name}"),
                Answer::ok(bytes),
            )
        }));
        let routes = Arc::new(routes);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let site_refuses = Arc::new(AtomicBool::new(false));
        listener.set_nonblocking(true).expect("doesn't block");
        std::thread::spawn({
            let requests = requests.clone();
            let stopped = stopped.clone();
            let site_refuses = site_refuses.clone();
            move || {
                while !stopped.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let routes = routes.clone();
                            let requests = requests.clone();
                            let site_refuses = site_refuses.load(Ordering::Relaxed);
                            std::thread::spawn(move || {
                                answer(stream, &routes, &requests, site_refuses)
                            });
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
            site_refuses,
        }
    }

    /// Has the site's `releases/latest` answer 403 from now on, so the API is asked instead.
    pub fn refuse_site(&self) {
        self.site_refuses.store(true, Ordering::Relaxed);
    }

    /// What answers as the repository's page on GitHub does.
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

fn answer(
    stream: TcpStream,
    routes: &[(String, Answer)],
    requests: &Mutex<Vec<String>>,
    site_refuses: bool,
) {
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
    let refused = Answer {
        status: "403 Forbidden",
        location: None,
        body: b"Forbidden".to_vec(),
    };
    let not_found = Answer {
        status: "404 Not Found",
        location: None,
        body: b"Not Found".to_vec(),
    };
    let answer = if site_refuses && path == "/releases/latest" {
        &refused
    } else {
        routes
            .iter()
            .find(|(route, _)| *route == path)
            .map_or(&not_found, |(_, answer)| answer)
    };
    let body = answer.body.as_slice();
    let location = answer
        .location
        .as_ref()
        .map(|location| format!("Location: {location}\r\n"))
        .unwrap_or_default();
    let mut stream = &stream;
    let head = format!(
        "HTTP/1.1 {}\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n",
        answer.status,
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

/// What `release.yml` publishes as this machine's app: a DMG holding `agentZ.app` on a Mac, a
/// tar.xz holding `agentz.app` on Linux, the app's folder filled by `fill`. Made in `scratch`;
/// returns the asset's name and bytes.
#[cfg(unix)]
pub fn packaged_app(
    scratch: &std::path::Path,
    fill: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
) -> anyhow::Result<(String, Vec<u8>)> {
    use anyhow::Context as _;

    let app_name = crate::app_install::APP_NAME;
    let source = scratch.join("package-source");
    let app = source.join(app_name);
    std::fs::create_dir_all(&app)?;
    fill(&app)?;
    let name = crate::app_asset_name(std::env::consts::OS, std::env::consts::ARCH)
        .context("agentZ publishes no app here")?;
    let package = scratch.join(&name);
    let mut command = if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("hdiutil");
        command
            .args(["create", "-quiet", "-volname", "agentZ", "-format", "UDZO"])
            .arg("-srcfolder")
            .arg(&source)
            .arg(&package);
        command
    } else {
        let mut command = std::process::Command::new("tar");
        command
            .arg("-cJf")
            .arg(&package)
            .arg("-C")
            .arg(&source)
            .arg(app_name);
        command
    };
    let status = command.status().context("packaging the app")?;
    anyhow::ensure!(status.success(), "packaging the app failed: {status}");
    std::fs::remove_dir_all(&source)?;
    Ok((name, std::fs::read(&package)?))
}

/// A stand-in for an app's server that prints `version` for `--version`, as
/// `releases::app_install::installed_version` reads it, at the server's path in `app`.
#[cfg(unix)]
pub fn fake_app_server(app: &std::path::Path, version: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    let server = crate::app_install::server_in(app);
    if let Some(folder) = server.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(
        &server,
        format!("#!/bin/sh\necho \"agentz-server {version}\"\n"),
    )?;
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755))
}
