//! The listeners themselves: moving them keeps the port.

use std::net::{IpAddr, Ipv4Addr};

use super::Network;

/// Listening again on the same host, as a switch that adds or drops another host does,
/// takes the same port: the listener before is closed first, so it can't make the port look
/// taken and move it (paired devices and Found's probe of 7400 look there). On one thread,
/// nothing else drops the stopped listener before the rebind, so without the wait the first
/// rebind fails; and other tests' processes, forked while it listened, hold it a moment.
#[tokio::test(flavor = "current_thread")]
async fn listening_again_keeps_the_port() {
    let data_dir = tempfile::tempdir().expect("a data directory");
    let (inputs, _received) = futures::channel::mpsc::unbounded();
    let network = Network::new(data_dir.path(), tokio::runtime::Handle::current(), inputs);
    let hosts = [IpAddr::V4(Ipv4Addr::LOCALHOST)];
    let port = free_port();
    network.listen_on(&hosts, Some(port), false).await;
    assert_eq!(network.port(), Some(port));
    for _ in 0..3 {
        network.listen_on(&hosts, Some(port), false).await;
        assert_eq!(network.port(), Some(port));
    }
}

/// A free port outside every system's ephemeral range, as 7400 is: a port from that range,
/// once given back, can go to another test's socket before it's bound again.
fn free_port() -> u16 {
    (17_400..17_600)
        .find(|port| std::net::TcpListener::bind(("127.0.0.1", *port)).is_ok())
        .expect("a free port")
}
