//! The callback of a login page on a machine reached without SSH (over the network,
//! Tailscale or the relay), carried to it over the agentZ connection. A login's page (an
//! agent's or an MCP sign-in's) sends the browser back to a `localhost` port on the machine,
//! where its login waits; the browser lands on this computer instead. Over SSH that port is
//! forwarded (`agentz_client::ssh::HeldForward`); elsewhere the app listens on it here, sends
//! the path and query a request brings to the server ([`CallbackHit`]), which replays them
//! there, and answers the browser with how it went. Where the port is taken here, the app
//! falls back to the address being pasted, as the web app, which can't listen, always does.

use std::time::Duration;

use agentz_protocol::Response;
use agentz_protocol::artifacts::PageTheme;
use agentz_protocol::sign_in_page::{SignInOutcome, sign_in_page};
use anyhow::{Context as _, Result};
use futures::FutureExt as _;
use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use gpui::{Context, Task};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::page_callback::AnswerWords;

/// How long the listener stays once its login is over, as a forward does: the browser may
/// still be on its way back.
const LINGER: Duration = Duration::from_secs(30);
/// How often a listener that stays looks whether anyone still takes what comes back.
const LINGER_CHECK: Duration = Duration::from_millis(250);
/// How long a browser has to send its request.
const READ_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the server has to replay a callback.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// The most of a request's head read: a callback's query is short.
const MAX_HEAD: usize = 16 * 1024;

/// The loopback address a login page sends the browser back to: its `redirect_uri`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Callback {
    /// As the page names it (`localhost`, `127.0.0.1`, `[::1]`), so the address sent back is
    /// the one the server checks against the page.
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Callback {
    /// The page's `redirect_uri`, when it's an `http` address on this computer's loopback
    /// with a port.
    pub(crate) fn of_page(page: &str) -> Option<Self> {
        let page = url::Url::parse(page).ok()?;
        let (_, redirect) = page.query_pairs().find(|(key, _)| key == "redirect_uri")?;
        let redirect = url::Url::parse(&redirect).ok()?;
        if redirect.scheme() != "http" {
            return None;
        }
        let is_loopback = match redirect.host()? {
            url::Host::Domain(domain) => domain == "localhost",
            url::Host::Ipv4(address) => address.is_loopback(),
            url::Host::Ipv6(address) => address.is_loopback(),
        };
        if !is_loopback {
            return None;
        }
        Some(Self {
            host: redirect.host_str()?.to_string(),
            port: redirect.port()?,
            path: redirect.path().to_string(),
        })
    }

    /// The addresses to listen on for it: `localhost` is both loopbacks, which a browser
    /// tries in turn.
    fn addresses(&self) -> (std::net::SocketAddr, Option<std::net::SocketAddr>) {
        let v4 = std::net::SocketAddr::from(([127, 0, 0, 1], self.port));
        let v6 = std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, self.port));
        match self.host.as_str() {
            "localhost" => (v4, Some(v6)),
            host if host.contains(':') => (v6, None),
            _ => (v4, None),
        }
    }
}

/// A request that came back to the callback, for the app to send on to the server.
pub(crate) struct CallbackHit {
    /// The callback's whole address, its path and query as the browser brought them.
    pub address: String,
    answer: oneshot::Sender<std::result::Result<(), String>>,
}

impl CallbackHit {
    /// What the browser is told: logged in, or why not.
    fn answer(self, result: std::result::Result<(), String>) {
        // The browser may have gone: nobody is left to tell.
        self.answer.send(result).ok();
    }
}

/// What the browser is shown once its request is answered, in the app's theme.
#[derive(Clone)]
pub(crate) struct AnswerPages {
    pub theme: PageTheme,
    pub words: AnswerWords,
}

impl AnswerPages {
    fn render(&self, status: &str, message: &str) -> String {
        let worked = status.starts_with("200");
        sign_in_page(
            &self.theme,
            SignInOutcome {
                worked,
                title: if worked {
                    &self.words.worked
                } else {
                    self.words.failed
                },
                message,
            },
        )
    }
}

/// The callback listening on this computer. Dropping it closes it [`LINGER`] later, or at once
/// when its hits aren't taken any more: it could only say that the login is over, and the same
/// login started again needs the port (Codex's is always 1455).
pub(crate) struct CallbackListener {
    close: Option<oneshot::Sender<()>>,
    hits: mpsc::UnboundedSender<CallbackHit>,
    runtime: tokio::runtime::Handle,
}

impl Drop for CallbackListener {
    fn drop(&mut self) {
        let Some(close) = self.close.take() else {
            return;
        };
        let hits = self.hits.clone();
        self.runtime.spawn(async move {
            let over = tokio::time::Instant::now() + LINGER;
            while !hits.is_closed() && tokio::time::Instant::now() < over {
                tokio::time::sleep(LINGER_CHECK).await;
            }
            drop(close);
        });
    }
}

/// Listens on `callback` here, until the returned listener is dropped; the requests that
/// come back to it arrive as hits. Fails at once when the port is taken here (the paste
/// field is the way then). `pages` is what the browser is shown.
pub(crate) fn listen(
    callback: &Callback,
    pages: AnswerPages,
) -> Result<(CallbackListener, mpsc::UnboundedReceiver<CallbackHit>)> {
    let runtime = reqwest_client::runtime().handle().clone();
    let (primary, secondary) = callback.addresses();
    let primary = std::net::TcpListener::bind(primary)
        .with_context(|| format!("listening on {primary} for the login"))?;
    // `localhost`'s other loopback, where this computer has one free.
    let secondary = secondary.and_then(|address| match std::net::TcpListener::bind(address) {
        Ok(listener) => Some(listener),
        Err(error) => {
            log::info!("not listening on {address} for the login: {error}");
            None
        }
    });
    let listeners = {
        let _entered = runtime.enter();
        std::iter::once(primary)
            .chain(secondary)
            .map(|listener| {
                listener.set_nonblocking(true)?;
                tokio::net::TcpListener::from_std(listener)
            })
            .collect::<std::io::Result<Vec<_>>>()
            .context("listening for the login")?
    };
    let (hits_sender, hits) = mpsc::unbounded();
    let (close, closed) = oneshot::channel::<()>();
    let closed = closed.shared();
    let callback = callback.clone();
    for listener in listeners {
        let closed = closed.clone();
        let hits = hits_sender.clone();
        let callback = callback.clone();
        let pages = pages.clone();
        runtime.spawn(async move {
            let accepting = async {
                loop {
                    match listener.accept().await {
                        Ok((stream, _)) => {
                            tokio::spawn(answer(
                                stream,
                                callback.clone(),
                                hits.clone(),
                                pages.clone(),
                            ));
                        }
                        Err(error) => {
                            log::warn!("the login's callback didn't accept: {error}");
                            // Out of descriptors, say: don't spin.
                            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        }
                    }
                }
            };
            tokio::select! {
                () = accepting => {}
                _ = closed => {}
            }
        });
    }
    Ok((
        CallbackListener {
            close: Some(close),
            hits: hits_sender,
            runtime,
        },
        hits,
    ))
}

/// Reads one request, sends a callback on to the app, and answers the browser.
async fn answer(
    mut stream: tokio::net::TcpStream,
    callback: Callback,
    hits: mpsc::UnboundedSender<CallbackHit>,
    pages: AnswerPages,
) {
    let (status, message) = match tokio::time::timeout(READ_TIMEOUT, read_target(&mut stream)).await
    {
        Ok(Ok(target)) => {
            let path = target.split('?').next().unwrap_or_default();
            if path != callback.path {
                ("404 Not Found", "Not found.".to_string())
            } else {
                let (answer, answered) = oneshot::channel();
                let address = format!("http://{}:{}{target}", callback.host, callback.port);
                if hits
                    .unbounded_send(CallbackHit { address, answer })
                    .is_err()
                {
                    (
                        "410 Gone",
                        "This login is over. Go back to agentZ.".to_string(),
                    )
                } else {
                    match tokio::time::timeout(ANSWER_TIMEOUT, answered).await {
                        Ok(Ok(Ok(()))) => (
                            "200 OK",
                            "You can close this tab and go back to agentZ.".to_string(),
                        ),
                        Ok(Ok(Err(error))) if pages.words.shows_reason => {
                            ("400 Bad Request", error)
                        }
                        Ok(Ok(Err(_))) => (
                            "400 Bad Request",
                            "Go back to agentZ to try again.".to_string(),
                        ),
                        Ok(Err(_)) => (
                            "410 Gone",
                            "This login is over. Go back to agentZ.".to_string(),
                        ),
                        Err(_) => (
                            "504 Gateway Timeout",
                            "agentZ didn't hear back from the machine.".to_string(),
                        ),
                    }
                }
            }
        }
        Ok(Err(error)) => ("400 Bad Request", format!("{error:#}")),
        Err(_) => return,
    };
    let body = pages.render(status, &message);
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    if let Err(error) = stream.write_all(response.as_bytes()).await {
        log::info!("couldn't answer the browser: {error}");
        return;
    }
    stream.shutdown().await.ok();
}

/// The target of a `GET`'s request line.
async fn read_target(stream: &mut tokio::net::TcpStream) -> Result<String> {
    let mut head = Vec::new();
    let mut buffer = [0; 2048];
    while !head.windows(4).any(|window| window == b"\r\n\r\n") {
        let read = stream.read(&mut buffer).await?;
        anyhow::ensure!(read > 0, "the browser closed the connection");
        head.extend_from_slice(&buffer[..read]);
        anyhow::ensure!(head.len() <= MAX_HEAD, "the request is too long");
    }
    let head = String::from_utf8_lossy(&head);
    let mut words = head.lines().next().unwrap_or_default().split_whitespace();
    let (Some("GET"), Some(target)) = (words.next(), words.next()) else {
        anyhow::bail!("expected a GET");
    };
    anyhow::ensure!(target.starts_with('/'), "expected a path");
    Ok(target.to_string())
}

/// Sends each hit on to the server with `request` (made on the view that holds the
/// listener), and tells the browser how it went.
pub(crate) fn send_hits<T: 'static>(
    mut hits: mpsc::UnboundedReceiver<CallbackHit>,
    request: impl Fn(&mut T, String, &mut Context<T>) -> BoxFuture<'static, Result<Response>> + 'static,
    cx: &mut Context<T>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        while let Some(hit) = hits.next().await {
            let address = hit.address.clone();
            let sent = this.update(cx, |this, cx| request(this, address, cx));
            let result = match sent {
                Ok(response) => response
                    .await
                    .map(drop)
                    .map_err(|error| format!("{error:#}")),
                Err(error) => Err(format!("{error:#}")),
            };
            hit.answer(result);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A login closed while its page is open leaves its port to the next one, as Codex's is
    /// always the same; one that's over in a view that's still there keeps it a while, for a
    /// browser on its way back.
    #[test]
    fn a_closed_login_frees_its_port() {
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
            listener.local_addr().expect("its address").port()
        };
        let callback = Callback {
            host: "127.0.0.1".into(),
            port,
            path: "/callback".into(),
        };
        let is_free = || std::net::TcpListener::bind(("127.0.0.1", port)).is_ok();
        let pages = AnswerPages {
            theme: PageTheme::default(),
            words: AnswerWords {
                worked: "Logged in".into(),
                failed: "The login didn't work",
                shows_reason: true,
            },
        };
        let (listener, hits) = listen(&callback, pages).expect("the port is free");
        drop(listener);
        std::thread::sleep(LINGER_CHECK * 3);
        assert!(!is_free(), "its view still takes what comes back");
        drop(hits);
        let freed = (0..20).any(|_| {
            std::thread::sleep(LINGER_CHECK);
            is_free()
        });
        assert!(freed, "nothing takes what comes back");
    }

    #[test]
    fn listens_only_for_a_pages_loopback_return_address() {
        let callback = |page: &str| Callback::of_page(page);
        assert_eq!(
            callback(
                "https://claude.ai/oauth/authorize?code=true&redirect_uri=\
                 http%3A%2F%2Flocalhost%3A54321%2Fcallback&state=s"
            ),
            Some(Callback {
                host: "localhost".into(),
                port: 54321,
                path: "/callback".into(),
            })
        );
        assert_eq!(
            callback("https://a.example/?redirect_uri=http%3A%2F%2F127.0.0.1%3A9%2F")
                .map(|callback| callback.host),
            Some("127.0.0.1".into())
        );
        for page in [
            "https://auth.openai.com/codex/device",
            "https://claude.ai/oauth/authorize?redirect_uri=https%3A%2F%2F\
             console.anthropic.com%2Foauth%2Fcode%2Fcallback",
            "https://a.example/?redirect_uri=http%3A%2F%2Flocalhost%2Fcallback",
            "https://a.example/?redirect_uri=http%3A%2F%2Fexample.com%3A80%2F",
            "not a page",
        ] {
            assert_eq!(callback(page), None, "{page}");
        }
    }
}
