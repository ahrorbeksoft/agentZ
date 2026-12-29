//! Who opened a connection to 127.0.0.1, for the login `tailscale serve` names in a header: any
//! program can write that header, another user's of this machine included. Linux says whose a
//! socket is; elsewhere that takes more rights than the server has, and it's believed.

use std::net::SocketAddr;

/// Whether the connection from `peer` to `local` can be `tailscaled`'s: root's, its socket's
/// owner's, or this user's own, who reaches the server's own socket anyway.
#[cfg(target_os = "linux")]
pub(super) fn may_be_tailscale(peer: SocketAddr, local: SocketAddr) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    const TAILSCALED_SOCKET: &str = "/var/run/tailscale/tailscaled.sock";

    let table = match std::fs::read_to_string("/proc/net/tcp") {
        Ok(table) => table,
        Err(error) => {
            log::warn!("reading /proc/net/tcp: {error}");
            return false;
        }
    };
    owner_of(&table, peer, local).is_some_and(|owner| {
        owner == 0
            || owner == nix::unistd::getuid().as_raw()
            || std::fs::metadata(TAILSCALED_SOCKET).is_ok_and(|socket| socket.uid() == owner)
    })
}

#[cfg(not(target_os = "linux"))]
pub(super) fn may_be_tailscale(_peer: SocketAddr, _local: SocketAddr) -> bool {
    true
}

/// The user whose socket goes from `from` to `to`, in the text of `/proc/net/tcp`: its lines
/// are "<number>: <address>:<port> <address>:<port> <state> <queues> <timer> <retries> <uid> …",
/// each address the hex of its bytes as this processor reads them.
#[cfg(target_os = "linux")]
fn owner_of(table: &str, from: SocketAddr, to: SocketAddr) -> Option<u32> {
    let written = |address: SocketAddr| match address {
        SocketAddr::V4(address) => Some(format!(
            "{:08X}:{:04X}",
            u32::from_ne_bytes(address.ip().octets()),
            address.port()
        )),
        SocketAddr::V6(_) => None,
    };
    let (from, to) = (written(from)?, written(to)?);
    table.lines().skip(1).find_map(|line| {
        let mut fields = line.split_whitespace().skip(1);
        let is_it = fields.next() == Some(from.as_str()) && fields.next() == Some(to.as_str());
        is_it.then(|| fields.nth(4)?.parse().ok())?
    })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_loopback_connection_is_its_openers() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listens");
        let local = listener.local_addr().expect("its address");
        let stream = std::net::TcpStream::connect(local).expect("connects");
        let peer = stream.local_addr().expect("its address");
        let table = std::fs::read_to_string("/proc/net/tcp").expect("the table");
        let own = nix::unistd::getuid().as_raw();
        assert_eq!(owner_of(&table, peer, local), Some(own));
        assert!(may_be_tailscale(peer, local));

        // Another user's socket, as the table shows it, and one that isn't there.
        let others = table.replace(&format!(" {own:>5} "), " 54321 ");
        assert_eq!(owner_of(&others, peer, local), Some(54321));
        assert_eq!(owner_of("header\n", peer, local), None);
    }
}
