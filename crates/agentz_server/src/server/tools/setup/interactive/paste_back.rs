//! A login card's paste-back (topic 6 A): in the web app, a browser login's page sends the
//! browser back to `localhost` on the user's phone, where nothing listens, so the user pastes
//! the address it ended on and the server replays it against the loopback listener the
//! agent's login opened on its own machine ([`Request::CompleteSetupLogin`]). Only an address
//! naming the login page's own `redirect_uri` — a loopback host, its port and path — is
//! replayed, so the request can't reach anything else.

use std::time::Duration;

use agentz_protocol::Response;
use agentz_protocol::thread::SetupKind;
use anyhow::{Context as _, anyhow, bail};
use projects::ThreadId;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use url::Url;

use super::{ClientId, Server};

/// How long the agent's listener has to answer.
const REPLAY_TIMEOUT: Duration = Duration::from_secs(10);

impl Server {
    /// Replays `address` to the card's login listener once it checks out, answering once the
    /// listener did; the login session then reports the login as any other does.
    pub(in crate::server) fn complete_setup_login(
        &mut self,
        client: ClientId,
        id: u64,
        thread_id: ThreadId,
        card_id: u64,
        address: String,
    ) {
        let checked = (|| {
            if !self.client_is_app(client) {
                bail!("only the app completes a login card");
            }
            let pending = self
                .setup
                .pending
                .get(&(thread_id, card_id))
                .with_context(|| format!("there's no open card {card_id}"))?;
            let (SetupKind::Login { .. }, Some(session)) = (&pending.kind, pending.login_session)
            else {
                bail!("that card isn't a login in progress");
            };
            let page = self
                .login_sessions
                .get(&session)
                .and_then(|login_session| login_session.thread.login_page().cloned())
                .context("this login has no page waiting for the browser to come back")?;
            callback_target(&page, &address)
        })();
        match checked {
            Ok((port, path)) => self.spawn_then(replay(port, path), move |server, result| {
                server.respond(client, id, result.map(|()| Response::Ok));
            }),
            Err(error) => self.respond(client, id, Err(error)),
        }
    }
}

/// The loopback port and path-and-query to replay: `address` must be the login page's
/// `redirect_uri` (scheme, loopback host, port and path) with the query the vendor added.
fn callback_target(page: &str, address: &str) -> anyhow::Result<(u16, String)> {
    let page = Url::parse(page).context("the login page isn't an address")?;
    let redirect = page
        .query_pairs()
        .find(|(key, _)| key == "redirect_uri")
        .map(|(_, value)| value.into_owned())
        .context("this login's page names no address to come back to")?;
    let redirect = Url::parse(&redirect).context("the login's return address is malformed")?;
    let pasted = Url::parse(address.trim())
        .map_err(|_| anyhow!("paste the whole address the browser ended on"))?;
    for url in [&redirect, &pasted] {
        if url.scheme() != "http" || !is_loopback(url) {
            bail!("that isn't the address this login comes back to");
        }
    }
    let port = redirect
        .port()
        .context("the login's return address names no port")?;
    if pasted.port() != Some(port) || pasted.path() != redirect.path() {
        bail!("that isn't the address this login comes back to");
    }
    let path = match pasted.query() {
        Some(query) => format!("{}?{query}", pasted.path()),
        None => pasted.path().to_string(),
    };
    Ok((port, path))
}

fn is_loopback(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    )
}

/// One plain GET to the listener on this machine, never through a proxy: success is any
/// answer below 400.
async fn replay(port: u16, path: String) -> anyhow::Result<()> {
    let exchange = async move {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .context("the login stopped waiting for the browser")?;
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await?;
        let mut head = vec![0; 64];
        let read = stream.read(&mut head).await?;
        let status = String::from_utf8_lossy(&head[..read])
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse::<u16>().ok())
            .context("the login answered with something other than HTTP")?;
        if status >= 400 {
            bail!("the login refused that address ({status})");
        }
        Ok(())
    };
    tokio::time::timeout(REPLAY_TIMEOUT, exchange)
        .await
        .map_err(|_| anyhow!("the login didn't answer"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://auth.example.com/authorize?client_id=x&redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback";

    #[test]
    fn only_the_logins_own_return_address_is_replayed() {
        assert_eq!(
            callback_target(PAGE, "http://localhost:1455/auth/callback?code=abc&state=s")
                .expect("its own address"),
            (1455, "/auth/callback?code=abc&state=s".to_string())
        );
        assert!(callback_target(PAGE, " http://127.0.0.1:1455/auth/callback?code=a ").is_ok());
        for wrong in [
            "http://localhost:1456/auth/callback?code=a",
            "http://localhost:1455/other?code=a",
            "http://example.com:1455/auth/callback?code=a",
            "https://localhost:1455/auth/callback?code=a",
            "code=a",
        ] {
            assert!(callback_target(PAGE, wrong).is_err(), "{wrong}");
        }
        assert!(
            callback_target("https://auth.example.com/device", "http://localhost:1455/").is_err()
        );
    }
}
