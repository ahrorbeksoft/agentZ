//! A loopback stand-in for `agent.1lc.uz`'s relay API (`site/web/worker/relay.ts`), and a
//! script for `cloudflared`: never the real ones. Linking with a session (`Bearer session-…`)
//! gives the machine a relay credential of its own (`azrelay_…`), which its heartbeats and
//! later ensures must carry; it notes every request with the credential it came with.

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::network::TestSigner;

pub(crate) const HOSTNAME: &str = "t-0123456789ab.1lc.uz";

/// A request the fake was sent: its request line and the credential it carried.
#[derive(Clone, Debug)]
pub(crate) struct Seen {
    pub(crate) line: String,
    pub(crate) credential: String,
    pub(crate) body: String,
}

#[derive(Default)]
struct State {
    seen: Vec<Seen>,
    /// The relay credential last given, which heartbeats and ensures must carry.
    relay_token: Option<String>,
    links: usize,
}

pub(crate) struct FakeRelay {
    pub(crate) url: String,
    /// Signs access credentials as its Worker would; its public key is what links answer.
    pub(crate) signer: Arc<TestSigner>,
    ensures: Arc<AtomicUsize>,
    /// While set, ensures answer 503.
    pub(crate) failing: Arc<AtomicBool>,
    /// What heartbeats answer, while not 0: 410 has the machine provision again, 401 says
    /// its link was removed.
    pub(crate) heartbeat_status: Arc<AtomicU16>,
    state: Arc<Mutex<State>>,
}

impl FakeRelay {
    pub(crate) async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binding the fake relay");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let relay = Self {
            url,
            signer: Arc::new(TestSigner::new()),
            ensures: Arc::new(AtomicUsize::new(0)),
            failing: Arc::new(AtomicBool::new(false)),
            heartbeat_status: Arc::new(AtomicU16::new(0)),
            state: Arc::new(Mutex::new(State::default())),
        };
        let shared = relay.shared();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let shared = shared.clone();
                tokio::spawn(async move { shared.answer(stream).await });
            }
        });
        relay
    }

    fn shared(&self) -> Shared {
        Shared {
            access_key: self.signer.public_key(),
            ensures: self.ensures.clone(),
            failing: self.failing.clone(),
            heartbeat_status: self.heartbeat_status.clone(),
            state: self.state.clone(),
        }
    }

    pub(crate) fn ensures(&self) -> usize {
        self.ensures.load(Ordering::SeqCst)
    }

    /// How many times it linked a machine with a session.
    pub(crate) fn links(&self) -> usize {
        self.state.lock().links
    }

    pub(crate) fn seen(&self) -> Vec<Seen> {
        self.state.lock().seen.clone()
    }

    /// The relay credential it last gave.
    pub(crate) fn relay_token(&self) -> Option<String> {
        self.state.lock().relay_token.clone()
    }

    /// Waits until it was sent `count` heartbeats.
    pub(crate) async fn heartbeats(&self, count: usize) -> Vec<Seen> {
        tokio::time::timeout(crate::tests::TIMEOUT, async {
            loop {
                let beats: Vec<Seen> = self
                    .seen()
                    .into_iter()
                    .filter(|seen| seen.line.contains("/heartbeat"))
                    .collect();
                if beats.len() >= count {
                    return beats;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("heartbeats in time")
    }
}

/// The account access credentials name.
pub(crate) const ACCOUNT_ID: &str = "user-alex";

#[derive(Clone)]
struct Shared {
    access_key: String,
    ensures: Arc<AtomicUsize>,
    failing: Arc<AtomicBool>,
    heartbeat_status: Arc<AtomicU16>,
    state: Arc<Mutex<State>>,
}

impl Shared {
    async fn answer(&self, mut stream: tokio::net::TcpStream) {
        let Some(request) = read_request(&mut stream).await else {
            return;
        };
        let line = request.lines().next().unwrap_or_default().to_string();
        let credential = request
            .lines()
            .find_map(|header| {
                let (name, value) = header.split_once(':')?;
                name.eq_ignore_ascii_case("authorization")
                    .then(|| value.trim().trim_start_matches("Bearer ").to_string())
            })
            .unwrap_or_default();
        self.state.lock().seen.push(Seen {
            line: line.clone(),
            credential: credential.clone(),
            body: request
                .split_once("\r\n\r\n")
                .map(|(_, body)| body.to_string())
                .unwrap_or_default(),
        });
        let (status, body) = self.respond(&line, &credential).await;
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        );
        if let Err(error) = stream.write_all(response.as_bytes()).await {
            log::debug!("answering the relay client: {error}");
        }
    }

    async fn respond(&self, line: &str, credential: &str) -> (&'static str, String) {
        let unauthorized = (
            "401 Unauthorized",
            r#"{"error":"Cloud Relay's link to this machine was removed."}"#.to_string(),
        );
        let machine_credential = |state: &State| state.relay_token.as_deref() == Some(credential);
        let keys = format!(
            r#""account_id":"{ACCOUNT_ID}","access_key":"{}""#,
            self.access_key
        );
        if line.starts_with("POST /api/relay/tunnels/ensure") {
            self.ensures.fetch_add(1, Ordering::SeqCst);
            // Slow enough that a second app's enable arrives while the first links.
            tokio::time::sleep(Duration::from_millis(300)).await;
            if self.failing.load(Ordering::SeqCst) {
                return (
                    "503 Service Unavailable",
                    r#"{"error":"Relay is busy."}"#.to_string(),
                );
            }
            let mut state = self.state.lock();
            if credential.starts_with("session-") {
                state.links += 1;
                let token = format!("azrelay_test-{}", state.links);
                state.relay_token = Some(token.clone());
                return (
                    "200 OK",
                    format!(
                        r#"{{"hostname":"{HOSTNAME}","tunnel_token":"tunnel","relay_token":"{token}",{keys}}}"#
                    ),
                );
            }
            if machine_credential(&state) {
                return (
                    "200 OK",
                    format!(r#"{{"hostname":"{HOSTNAME}","tunnel_token":"tunnel",{keys}}}"#),
                );
            }
            return unauthorized;
        }
        if line.contains("/heartbeat") {
            if !machine_credential(&self.state.lock()) {
                return unauthorized;
            }
            return match self.heartbeat_status.load(Ordering::SeqCst) {
                410 => (
                    "410 Gone",
                    r#"{"error":"Tunnel was reclaimed while offline.","reclaimed":true}"#
                        .to_string(),
                ),
                401 => unauthorized,
                _ => ("200 OK", format!(r#"{{"ok":true,{keys}}}"#)),
            };
        }
        ("200 OK", "{}".to_string())
    }
}

/// The head, then as much of the body as it says it has.
async fn read_request(stream: &mut tokio::net::TcpStream) -> Option<String> {
    let mut request = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        let read = stream.read(&mut buffer).await.ok()?;
        if read == 0 {
            return None;
        }
        request.extend_from_slice(&buffer[..read]);
        let text = String::from_utf8_lossy(&request);
        if let Some(head_end) = text.find("\r\n\r\n") {
            let length = text[..head_end]
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            if request.len() >= head_end + 4 + length {
                return Some(text.into_owned());
            }
        }
    }
}

/// A `cloudflared` that runs until it's stopped.
pub(crate) fn fake_cloudflared(folder: &std::path::Path) -> std::path::PathBuf {
    cloudflared_running(folder, "cloudflared", "exec sleep 600")
}

/// A `cloudflared` that is a shell script of these `commands`.
pub(super) fn cloudflared_running(
    folder: &std::path::Path,
    name: &str,
    commands: &str,
) -> std::path::PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{commands}\n"))
        .expect("writing the fake cloudflared");
    #[cfg(unix)]
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("making it runnable");
    path
}

/// A `cloudflared` that answers `/ready` on its metrics address: 200 while a `connected` file
/// is in `folder`, else 503.
pub(super) fn cloudflared_answering_ready(folder: &std::path::Path) -> std::path::PathBuf {
    let server = folder.join("ready.py");
    std::fs::write(
        &server,
        r#"import http.server, os, sys
class Ready(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        connected = os.path.join(os.path.dirname(sys.argv[0]), "connected")
        up = self.path == "/ready" and os.path.exists(connected)
        self.send_response(200 if up else 503)
        self.end_headers()
    def log_message(self, *arguments):
        pass
host, port = sys.argv[sys.argv.index("--metrics") + 1].split(":")
http.server.HTTPServer((host, int(port)), Ready).serve_forever()
"#,
    )
    .expect("writing the fake's server");
    let commands = format!("exec python3 '{}' \"$@\"", server.display());
    cloudflared_running(folder, "answers-ready", &commands)
}
