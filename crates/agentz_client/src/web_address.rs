//! Where a browser reaches a machine: its address as `agentz-server pair` prints it, made a
//! WebSocket URL. Apart from [`crate::web`] so it's tested natively.

use anyhow::{Result, bail};

/// Where a server takes browsers' WebSockets (`agentz_server/src/network/websocket.rs`).
const CONNECT_PATH: &str = "/connect";

/// The WebSocket URL for an address as `agentz-server pair` prints it (`host` or
/// `host:port`), or as typed with its scheme. Only `wss://` reaches a machine from an https
/// page; `ws://` is kept when typed, for a page served over plain HTTP.
pub fn connect_url(address: &str) -> Result<String> {
    let address = address.trim().trim_end_matches('/');
    let (scheme, rest) = match address.split_once("://") {
        Some(("wss" | "https", rest)) => ("wss", rest),
        Some(("ws" | "http", rest)) => ("ws", rest),
        Some((scheme, _)) => bail!("{scheme}:// addresses can't be reached from a browser"),
        None => ("wss", address),
    };
    let host = rest.strip_suffix(CONNECT_PATH).unwrap_or(rest);
    if host.is_empty() || host.contains(['/', ' ', '#', '?']) {
        bail!("{address:?} isn't a machine's address");
    }
    Ok(format!("{scheme}://{host}{CONNECT_PATH}"))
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
        assert!(connect_url("ssh://devbox1").is_err());
        assert!(connect_url("").is_err());
    }
}
