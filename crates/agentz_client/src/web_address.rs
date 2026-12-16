//! Where a browser reaches a machine: its address as `agentz-server pair` prints it, made a
//! WebSocket URL. Apart from [`crate::web`] so it's tested natively.

use anyhow::{Result, bail};

/// Where a server takes browsers' WebSockets (`agentz_server/src/network/websocket.rs`).
const CONNECT_PATH: &str = "/connect";

/// The WebSocket URL for an address as `agentz-server pair` prints it (`host` or
/// `host:port`), or as typed with its scheme. Only `wss://` reaches a machine from an https
/// page, except on this machine: the server takes plain WebSockets only from `127.0.0.1`
/// (where `tailscale serve` hands them over), which is also what `agentz-server pair` prints
/// with Browsers alone, and browsers trust loopback as they trust https. `ws://` is kept when
/// typed, for a page served over plain HTTP.
pub fn connect_url(address: &str) -> Result<String> {
    let address = address.trim().trim_end_matches('/');
    let (scheme, rest) = match address.split_once("://") {
        Some(("wss" | "https", rest)) => ("wss", rest),
        Some(("ws" | "http", rest)) => ("ws", rest),
        Some((scheme, _)) => bail!("{scheme}:// addresses can't be reached from a browser"),
        None if is_loopback(address) => ("ws", address),
        None => ("wss", address),
    };
    let host = rest.strip_suffix(CONNECT_PATH).unwrap_or(rest);
    if host.is_empty() || host.contains(['/', ' ', '#', '?']) {
        bail!("{address:?} isn't a machine's address");
    }
    Ok(format!("{scheme}://{host}{CONNECT_PATH}"))
}

/// [`connect_url`] for a full connection: the server says who it is as the socket opens
/// ([`agentz_protocol::network::IDENTITY_FIRST_QUERY`]).
pub fn identity_first_url(address: &str) -> Result<String> {
    Ok(format!(
        "{}?{}",
        connect_url(address)?,
        agentz_protocol::network::IDENTITY_FIRST_QUERY
    ))
}

/// Where a browser opens the machine's pages (artifacts' documents and designs), which its
/// network listener passes to its pages server: the origin [`connect_url`]'s WebSocket is at,
/// as `https://host` or `http://host`.
pub fn page_origin(address: &str) -> Result<String> {
    let url = connect_url(address)?;
    let origin = url.strip_suffix(CONNECT_PATH).unwrap_or(&url);
    Ok(match origin.split_once("://") {
        Some(("wss", host)) => format!("https://{host}"),
        Some((_, host)) => format!("http://{host}"),
        None => origin.to_string(),
    })
}

fn is_loopback(address: &str) -> bool {
    let host = match address.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|character| character.is_ascii_digit()) => host,
        _ => address,
    };
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_websocket_urls() {
        assert_eq!(
            connect_url("devbox1.tail4c2e.ts.net").ok().as_deref(),
            Some("wss://devbox1.tail4c2e.ts.net/connect")
        );
        assert_eq!(
            connect_url(" https://devbox1.tail4c2e.ts.net:443/ ")
                .ok()
                .as_deref(),
            Some("wss://devbox1.tail4c2e.ts.net:443/connect")
        );
        assert_eq!(
            connect_url("ws://127.0.0.1:7400/connect").ok().as_deref(),
            Some("ws://127.0.0.1:7400/connect")
        );
        assert_eq!(
            connect_url("127.0.0.1:7400").ok().as_deref(),
            Some("ws://127.0.0.1:7400/connect")
        );
        assert!(connect_url("ssh://devbox1").is_err());
        assert!(connect_url("").is_err());
    }

    #[test]
    fn pages_are_at_the_websockets_origin() {
        assert_eq!(
            page_origin("devbox1.tail4c2e.ts.net").ok().as_deref(),
            Some("https://devbox1.tail4c2e.ts.net")
        );
        assert_eq!(
            page_origin("127.0.0.1:7400").ok().as_deref(),
            Some("http://127.0.0.1:7400")
        );
        assert_eq!(
            page_origin("wss://devbox1.tail4c2e.ts.net:443/connect")
                .ok()
                .as_deref(),
            Some("https://devbox1.tail4c2e.ts.net:443")
        );
    }
}
