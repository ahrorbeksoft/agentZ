//! Telling the machines the Mac joined another network or left one (t3code's
//! `NetworkChanged`, from its platform's connectivity): the routes above the one in use are
//! tried at once rather than at the next probe, a connection that may have died with the old
//! network is asked to answer, and a machine waiting to reconnect is tried now
//! (`ServerClient::network_changed`). The tailnet is asked again too, for its routes.
//!
//! The network is told apart by the addresses the system sends from toward the internet, by
//! IPv4 and IPv6, looked at every couple of seconds: they change as it joins another Wi-Fi,
//! Ethernet, a phone's hotspot or a VPN's default route, and are none while it's offline. A
//! browser has its page's `online` event instead, which GPUI's web platform reports as a wake.

use std::net::{IpAddr, UdpSocket};
use std::time::Duration;

use gpui::{AppContext as _, Context, Task};

use super::Machines;

/// How often the network is looked at: about as long as joining one takes anyway.
const CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// Where traffic toward the internet leaves from, by IPv4 and IPv6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NetworkPath {
    v4: Option<IpAddr>,
    v6: Option<IpAddr>,
}

impl NetworkPath {
    fn current() -> Self {
        Self {
            v4: source_address("0.0.0.0:0", "192.0.2.1:9"),
            v6: source_address("[::]:0", "[2001:db8::1]:9"),
        }
    }
}

/// The address the system would send from toward `toward` (a documentation address, never
/// reached): connecting a UDP socket sends nothing, it only picks the route. None without a
/// route there, as while offline, which is what's looked for, not a failure.
fn source_address(bind: &str, toward: &str) -> Option<IpAddr> {
    let socket = UdpSocket::bind(bind).ok()?;
    socket.connect(toward).ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_unspecified()).then_some(address)
}

impl Machines {
    /// Watches the network while the app runs, telling every machine as it changes.
    pub(super) fn watch_network(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut known = cx.background_spawn(async { NetworkPath::current() }).await;
            loop {
                cx.background_executor().timer(CHECK_INTERVAL).await;
                let now = cx.background_spawn(async { NetworkPath::current() }).await;
                if now == known {
                    continue;
                }
                log::info!("the network changed: {known:?} to {now:?}");
                known = now;
                let told = this.update(cx, |this, cx| {
                    for client in &this.clients {
                        client.update(cx, |client, _| client.network_changed());
                    }
                    if let Some(discovery) = crate::discovery::Discovery::try_global(cx) {
                        discovery.read(cx).ask_tailnet_now();
                    }
                });
                if told.is_err() {
                    return;
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The loopback route answers from the loopback address; what the internet's route
    /// answers depends on the machine, but it's never the unspecified address.
    #[test]
    fn the_source_address_is_the_routes() {
        assert_eq!(
            source_address("127.0.0.1:0", "127.0.0.1:9"),
            Some(IpAddr::from([127, 0, 0, 1]))
        );
        let path = NetworkPath::current();
        assert!(path.v4.is_none_or(|address| !address.is_unspecified()));
    }
}
