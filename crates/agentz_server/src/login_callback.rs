//! Completing a browser login with the address its page sent the browser back to, pasted
//! where nothing on the user's computer listens for it: the web app, or a machine reached
//! over the network or the relay. A login's page (OAuth's) names a `redirect_uri` on the
//! agent's own `localhost`, where its login waits; the browser lands there on the user's
//! computer instead. The server replays the pasted address against the agent's listener on
//! its machine. Only an address naming the page's own `redirect_uri` — a loopback host, its
//! port and path — is replayed, so the request can't reach anything else. Login cards
//! ([`agentz_protocol::Request::CompleteSetupLogin`]) and the login panel
//! ([`agentz_protocol::Request::CompleteLoginPage`]) both take it.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use anyhow::{Context as _, anyhow, bail};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use url::Url;

/// How long the agent's listener has to answer.
const REPLAY_TIMEOUT: Duration = Duration::from_secs(10);

/// The loopback port and path-and-query to replay: `address` must be the login page's
/// `redirect_uri` (scheme, loopback host, port and path) with the query the vendor added.
pub(crate) fn callback_target(page: &str, address: &str) -> anyhow::Result<(u16, String)> {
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
pub(crate) async fn replay(port: u16, path: String) -> anyhow::Result<()> {
    // `localhost` is both loopbacks, and an agent listens on whichever its system names first.
    let addresses = [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ];
    let exchange = async move {
        let mut stream = tokio::net::TcpStream::connect(&addresses[..])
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
            "http://localhost.example.com:1455/auth/callback?code=a",
            "http://user@evil.com:1455/auth/callback?code=a",
            "code=a",
            "",
        ] {
            assert!(callback_target(PAGE, wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_page_must_name_a_loopback_return_address() {
        // No `redirect_uri` at all (a device login's page).
        assert!(
            callback_target("https://auth.example.com/device", "http://localhost:1455/").is_err()
        );
        // One that comes back to the vendor, as Claude Code's manual login does: its code is
        // pasted in the agent's own prompt, never replayed here.
        let vendor = "https://claude.ai/oauth/authorize?redirect_uri=https%3A%2F%2Fconsole.anthropic.com%2Foauth%2Fcode%2Fcallback";
        assert!(
            callback_target(
                vendor,
                "https://console.anthropic.com/oauth/code/callback?code=a"
            )
            .is_err()
        );
        // A loopback one with no port names nothing to replay to.
        let portless = "https://auth.example.com/a?redirect_uri=http%3A%2F%2Flocalhost%2Fcallback";
        assert!(callback_target(portless, "http://localhost/callback?code=a").is_err());
        // Claude Code's own: `localhost`, a port of its choosing, `/callback`.
        let claude = "https://claude.ai/oauth/authorize?code=true&redirect_uri=http%3A%2F%2Flocalhost%3A54321%2Fcallback&state=s";
        assert_eq!(
            callback_target(claude, "http://localhost:54321/callback?code=c&state=s")
                .expect("its own address"),
            (54321, "/callback?code=c&state=s".to_string())
        );
    }

    #[tokio::test]
    async fn replays_to_the_listener_and_reports_its_refusal() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("listen");
        let port = listener.local_addr().expect("address").port();
        let answers = tokio::spawn(async move {
            let mut requests = Vec::new();
            for status in ["200 OK", "400 Bad Request"] {
                let (mut stream, _) = listener.accept().await.expect("accept");
                let mut request = vec![0; 1024];
                let read = stream.read(&mut request).await.expect("read");
                requests.push(String::from_utf8_lossy(&request[..read]).into_owned());
                stream
                    .write_all(format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").as_bytes())
                    .await
                    .expect("answer");
            }
            requests
        });
        replay(port, "/callback?code=a".into())
            .await
            .expect("the listener took it");
        let refused = replay(port, "/callback?code=b".into())
            .await
            .expect_err("the listener refused it");
        assert!(format!("{refused:#}").contains("400"), "{refused:#}");
        let requests = answers.await.expect("the listener ran");
        assert!(requests[0].starts_with("GET /callback?code=a HTTP/1.1\r\n"));
    }

    #[tokio::test]
    async fn replays_to_a_listener_on_ipv6s_localhost_alone() {
        let Ok(listener) = tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).await else {
            eprintln!("skipping: no IPv6 here");
            return;
        };
        let port = listener.local_addr().expect("address").port();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let read = stream.read(&mut [0; 1024]).await.expect("read");
            assert!(read > 0, "the callback's request");
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                .await
                .expect("answer");
        });
        replay(port, "/callback?code=a".into())
            .await
            .expect("the listener took it");
    }
}
