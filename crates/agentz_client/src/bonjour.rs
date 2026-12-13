//! Bonjour on this network (design/network-access, round topic 2 A): a server announces
//! `_agentz._tcp` while This network is on, with its machine id, name, version and
//! certificate's fingerprint in the TXT record, and the app browses for it.
//!
//! - **macOS** ([`dns_sd`]): the system's dns-sd API, which mDNSResponder serves.
//! - **Linux and the rest** ([`mdns`]): a small mDNS responder and browser in Rust, rather
//!   than Avahi over D-Bus. Headless machines (devbox1, a VPS) often lack Avahi, and where it
//!   runs the two share port 5353. The browser asks with one-shot queries from a port of its
//!   own, which Avahi and mDNSResponder answer directly too.
//!
//! [`packets`] reads and writes the DNS messages for the latter, and the TXT record for both.

pub mod packets;

#[cfg(target_os = "macos")]
mod dns_sd;
#[cfg(unix)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod mdns;

use std::net::Ipv4Addr;

use agentz_protocol::network::ServerIdentity;
use anyhow::Result;

/// The service type servers announce.
pub const SERVICE_TYPE: &str = "_agentz._tcp";

/// What a server announces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub identity: ServerIdentity,
    /// The SHA-256 of its certificate, in hex, which an app pins when it pairs.
    pub fingerprint: String,
    pub port: u16,
    /// This network's addresses, which the mDNS responder answers for its host name.
    pub addresses: Vec<Ipv4Addr>,
}

impl Announcement {
    /// The instance's name: the host's, as one DNS label. agentZ's own mDNS responder
    /// adds the machine id's start, since it doesn't probe and rename on a conflict as
    /// mDNSResponder does: two machines can share a host name, and two scratch servers
    /// share one machine's.
    pub fn instance(&self) -> String {
        let base = instance_name(&self.identity.name);
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let suffix: String = self
                .identity
                .machine_id
                .chars()
                .filter(|character| character.is_ascii_alphanumeric())
                .take(8)
                .collect();
            if suffix.is_empty() {
                return base;
            }
            let suffix = format!("-{suffix}");
            let mut base = base;
            while base.len() + suffix.len() > 63 {
                base.pop();
            }
            return format!("{base}{suffix}");
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        base
    }

    /// The TXT record's strings, each a length and `key=value`.
    pub fn txt_record(&self) -> Vec<u8> {
        packets::txt_record(&[
            ("id", &self.identity.machine_id),
            ("name", &self.identity.name),
            ("version", &self.identity.version),
            ("fp", &self.fingerprint),
        ])
    }
}

/// A server found on this network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundServer {
    pub identity: ServerIdentity,
    pub fingerprint: String,
    /// Its IPv4 address, or the host name it announced when that couldn't be resolved.
    pub host: String,
    pub port: u16,
}

impl FoundServer {
    /// `host:port`, to connect to.
    pub fn address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    /// Reads a TXT record as a server announces it; `None` for one that isn't agentZ's.
    pub fn from_txt(txt: &[u8], host: String, port: u16) -> Option<Self> {
        let entries = packets::read_txt(txt);
        let get = |key: &str| {
            entries
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, value)| value.clone())
        };
        let machine_id = get("id").filter(|id| !id.is_empty())?;
        Some(Self {
            identity: ServerIdentity {
                machine_id,
                name: get("name").unwrap_or_default(),
                version: get("version").unwrap_or_default(),
            },
            fingerprint: get("fp").unwrap_or_default(),
            host,
            port,
        })
    }
}

/// One DNS label of at most 63 bytes, with no dots, so the instance's name reads plainly.
fn instance_name(name: &str) -> String {
    let mut instance: String = name
        .trim_end_matches(".local")
        .chars()
        .map(|character| if character == '.' { '-' } else { character })
        .collect();
    while instance.len() > 63 {
        instance.pop();
    }
    if instance.is_empty() {
        "agentZ".to_string()
    } else {
        instance
    }
}

/// Announced for as long as it's kept.
pub struct Registration {
    #[cfg(target_os = "macos")]
    _inner: dns_sd::Registration,
    #[cfg(all(unix, not(target_os = "macos")))]
    _inner: mdns::Responder,
}

/// Announces the server on this network until the registration is dropped.
pub fn announce(announcement: &Announcement) -> Result<Registration> {
    #[cfg(target_os = "macos")]
    let inner = dns_sd::Registration::new(announcement)?;
    #[cfg(all(unix, not(target_os = "macos")))]
    let inner = mdns::Responder::start(announcement.clone())?;
    #[cfg(not(unix))]
    anyhow::bail!("Bonjour isn't available here ({})", announcement.instance());
    #[cfg(unix)]
    Ok(Registration { _inner: inner })
}

/// Browses until dropped.
pub struct Browser {
    #[cfg(target_os = "macos")]
    _inner: dns_sd::Browser,
    #[cfg(all(unix, not(target_os = "macos")))]
    _inner: mdns::Browser,
}

/// Browses for servers on this network, calling `on_change` with every one found whenever
/// that changes, on a thread of its own.
pub fn browse(on_change: impl Fn(Vec<FoundServer>) + Send + 'static) -> Result<Browser> {
    #[cfg(target_os = "macos")]
    let inner = dns_sd::Browser::start(Box::new(on_change))?;
    #[cfg(all(unix, not(target_os = "macos")))]
    let inner = mdns::Browser::start(Box::new(on_change))?;
    #[cfg(not(unix))]
    {
        drop(on_change);
        anyhow::bail!("Bonjour isn't available here");
    }
    #[cfg(unix)]
    Ok(Browser { _inner: inner })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn announcement() -> Announcement {
        Announcement {
            identity: ServerIdentity {
                machine_id: "0b8f6c1e-machine".into(),
                name: "studio.local".into(),
                version: "0.5.0".into(),
            },
            fingerprint: "ab".repeat(32),
            port: 7400,
            addresses: vec![Ipv4Addr::new(192, 168, 1, 40)],
        }
    }

    #[test]
    fn the_txt_record_names_the_server() {
        let announcement = announcement();
        let txt = announcement.txt_record();
        // Each string is its length, then `key=value`.
        assert_eq!(txt[0] as usize, "id=0b8f6c1e-machine".len());
        assert_eq!(&txt[1..20], b"id=0b8f6c1e-machine");
        let found = FoundServer::from_txt(&txt, "192.168.1.40".into(), 7400).expect("agentZ's");
        assert_eq!(found.identity, announcement.identity);
        assert_eq!(found.fingerprint, announcement.fingerprint);
        assert_eq!(found.address(), "192.168.1.40:7400");
        #[cfg(all(unix, not(target_os = "macos")))]
        assert_eq!(announcement.instance(), "studio-0b8f6c1e");
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        assert_eq!(announcement.instance(), "studio");
        assert_eq!(
            FoundServer::from_txt(&packets::txt_record(&[("name", "x")]), "h".into(), 1),
            None
        );
    }

    #[test]
    fn instance_names_are_one_label() {
        assert_eq!(
            instance_name("ip-10-0-0-7.ec2.internal"),
            "ip-10-0-0-7-ec2-internal"
        );
        assert_eq!(instance_name(&"x".repeat(80)).len(), 63);
        assert_eq!(instance_name(""), "agentZ");
    }
}
