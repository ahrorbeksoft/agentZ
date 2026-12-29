//! mDNS where there's no dns-sd: a responder that answers for the server's records on port
//! 5353, sharing it with Avahi where that runs (and Windows' DNS Client service, which
//! binds it without excluding others), and a browser that asks with one-shot queries
//! from a port of its own (RFC 6762 5.1), which every responder answers directly.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use socket2::{Domain, Protocol, Socket, Type};

use super::packets::{self, Message, Question, TYPE_PTR};
use super::{Announcement, FoundServer};

const MDNS_ADDRESS: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
/// How often a stopping thread notices.
const READ_TIMEOUT: Duration = Duration::from_millis(500);
/// How long after an error that may stay the socket is read again.
const READ_FAILED_WAIT: Duration = Duration::from_secs(1);
/// How often the browser asks again, and how long a server not heard from since stays found.
const QUERY_INTERVAL: Duration = Duration::from_secs(10);
const FORGET_AFTER: Duration = Duration::from_secs(35);

/// Reading the socket that gave nothing. It goes on after any error, as nothing starts these
/// threads again.
#[derive(Default)]
struct ReadFailures {
    logged: bool,
}

impl ReadFailures {
    fn wait_after(&mut self, error: &std::io::Error) {
        use std::io::ErrorKind;
        match error.kind() {
            // Nothing came, a signal or the computer's sleep interrupted it, or, on Windows,
            // what was sent before went to a port that had closed.
            ErrorKind::WouldBlock
            | ErrorKind::TimedOut
            | ErrorKind::Interrupted
            | ErrorKind::ConnectionReset => {}
            _ => {
                if !std::mem::replace(&mut self.logged, true) {
                    log::warn!("reading mDNS messages: {error}");
                }
                std::thread::sleep(READ_FAILED_WAIT);
            }
        }
    }
}

/// Answers for the server until dropped, then says goodbye.
pub(super) struct Responder {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Responder {
    pub(super) fn start(announcement: Announcement) -> Result<Self> {
        let socket = multicast_socket(&announcement.addresses)?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name("mdns-responder".into())
            .spawn({
                let stop = stop.clone();
                move || respond(&socket, &announcement, &stop)
            })
            .context("starting the mDNS responder")?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Responder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the mDNS responder panicked");
        }
    }
}

/// Port 5353 shared with whatever else answers there, in the group on each address.
fn multicast_socket(addresses: &[Ipv4Addr]) -> Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .context("making the mDNS socket")?;
    socket
        .set_reuse_address(true)
        .context("sharing port 5353")?;
    // Windows has no `SO_REUSEPORT`: its `SO_REUSEADDR` alone shares the port.
    #[cfg(unix)]
    socket.set_reuse_port(true).context("sharing port 5353")?;
    let bind = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MDNS_PORT);
    socket
        .bind(&bind.into())
        .context("listening on port 5353")?;
    let mut joined = false;
    for address in addresses {
        match socket.join_multicast_v4(&MDNS_ADDRESS, address) {
            Ok(()) => joined = true,
            Err(error) => log::warn!("couldn't join mDNS on {address}: {error}"),
        }
    }
    if !joined {
        socket
            .join_multicast_v4(&MDNS_ADDRESS, &Ipv4Addr::UNSPECIFIED)
            .context("joining mDNS")?;
    }
    socket.set_multicast_loop_v4(true).ok();
    socket.set_multicast_ttl_v4(255).ok();
    socket.set_read_timeout(Some(READ_TIMEOUT)).ok();
    Ok(socket.into())
}

fn respond(socket: &UdpSocket, announcement: &Announcement, stop: &AtomicBool) {
    let group = SocketAddr::from((MDNS_ADDRESS, MDNS_PORT));
    let announce = |ttl: Option<u32>| {
        let message = Message {
            id: 0,
            is_response: true,
            questions: Vec::new(),
            records: packets::announcement_records(announcement, ttl),
        };
        if let Err(error) = socket.send_to(&message.encode(), group) {
            log::warn!("failed to announce over mDNS: {error}");
        }
    };
    // Announced twice a second apart, as RFC 6762 8.3 asks.
    announce(None);
    let mut second_announcement = Some(Instant::now() + Duration::from_secs(1));
    let mut buffer = [0; 9000];
    let mut failures = ReadFailures::default();
    while !stop.load(Ordering::Relaxed) {
        if second_announcement.is_some_and(|at| Instant::now() >= at) {
            second_announcement = None;
            announce(None);
        }
        let (length, sender) = match socket.recv_from(&mut buffer) {
            Ok(received) => received,
            Err(error) => {
                failures.wait_after(&error);
                continue;
            }
        };
        let Ok(query) = Message::decode(&buffer[..length]) else {
            continue;
        };
        let Some(mut response) = packets::answer(announcement, &query) else {
            continue;
        };
        // A one-shot query from a port of its own, or one asking for it, is answered
        // directly; the rest to the group, with no id or questions (RFC 6762 6).
        let unicast =
            sender.port() != MDNS_PORT || query.questions.iter().all(|question| question.unicast);
        let destination = if unicast { sender } else { group };
        if sender.port() == MDNS_PORT {
            response.id = 0;
            response.questions.clear();
        }
        if let Err(error) = socket.send_to(&response.encode(), destination) {
            log::warn!("failed to answer over mDNS: {error}");
        }
    }
    announce(Some(0));
}

/// Browses until dropped.
pub(super) struct Browser {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Browser {
    pub(super) fn start(on_change: Box<dyn Fn(Vec<FoundServer>) + Send>) -> Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).context("making a socket")?;
        socket.set_read_timeout(Some(READ_TIMEOUT)).ok();
        socket.set_multicast_ttl_v4(255).ok();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name("mdns-browser".into())
            .spawn({
                let stop = stop.clone();
                move || browse(&socket, &*on_change, &stop)
            })
            .context("starting the mDNS browser")?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the mDNS browser panicked");
        }
    }
}

fn browse(socket: &UdpSocket, on_change: &dyn Fn(Vec<FoundServer>), stop: &AtomicBool) {
    let group = SocketAddr::from((MDNS_ADDRESS, MDNS_PORT));
    let query = Message::query(
        0,
        vec![Question {
            name: packets::service_name(),
            kind: TYPE_PTR,
            unicast: true,
        }],
    )
    .encode();
    let mut found: HashMap<String, (FoundServer, Instant)> = HashMap::new();
    let mut shown: Vec<FoundServer> = Vec::new();
    let mut next_query = Instant::now();
    let mut buffer = [0; 9000];
    let mut failures = ReadFailures::default();
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= next_query {
            next_query = now + QUERY_INTERVAL;
            if let Err(error) = socket.send_to(&query, group) {
                log::debug!("failed to ask over mDNS: {error}");
            }
            found.retain(|_, (_, seen)| now.duration_since(*seen) < FORGET_AFTER);
        }
        match socket.recv_from(&mut buffer) {
            Ok((length, sender)) => {
                if let Ok(message) = Message::decode(&buffer[..length]) {
                    for (instance, server) in packets::servers_in(&message, sender) {
                        match server {
                            Some(server) => {
                                found.insert(instance, (server, Instant::now()));
                            }
                            None => {
                                found.remove(&instance);
                            }
                        }
                    }
                }
            }
            Err(error) => failures.wait_after(&error),
        }
        let mut servers: Vec<FoundServer> =
            found.values().map(|(server, _)| server.clone()).collect();
        servers.sort_by(|a, b| a.identity.machine_id.cmp(&b.identity.machine_id));
        if servers != shown {
            shown = servers.clone();
            on_change(servers);
        }
    }
}

// macOS announces and browses through dns-sd instead.
#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use agentz_protocol::network::ServerIdentity;

    use super::*;

    /// A responder on port 5353, shared with the system's own, is found by a browser on the
    /// same machine. Ignored by default: it needs multicast on the machine's network, which a
    /// CI runner's may not carry, and a free hand on 5353.
    #[test]
    #[ignore = "needs multicast on this machine's network"]
    fn a_browser_finds_a_responder() {
        let announcement = Announcement {
            identity: ServerIdentity {
                machine_id: format!("mdns-test-{}", std::process::id()),
                name: "mdns-test".into(),
                version: "0.0.0".into(),
            },
            fingerprint: "ab".repeat(32),
            port: 7400,
            addresses: Vec::new(),
        };
        let _responder = Responder::start(announcement.clone()).expect("announces");
        let (sender, found) = std::sync::mpsc::channel();
        let _browser = Browser::start(Box::new(move |servers| {
            sender.send(servers).ok();
        }))
        .expect("browses");
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let servers = found.recv_timeout(left).expect("found within 15 seconds");
            if let Some(server) = servers
                .iter()
                .find(|server| server.identity == announcement.identity)
            {
                assert_eq!(server.port, 7400);
                assert_eq!(server.fingerprint, announcement.fingerprint);
                return;
            }
        }
    }
}
