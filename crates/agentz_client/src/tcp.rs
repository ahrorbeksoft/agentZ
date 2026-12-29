//! Opening a TCP connection to a name with several addresses, as browsers do (Happy Eyeballs,
//! RFC 8305): the next address is tried beside the last rather than after it gave up, or a
//! network whose IPv6 loses every packet would hold up a machine that IPv4 reaches at once.

use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use futures::StreamExt as _;
use futures::stream::FuturesUnordered;
use tokio::net::{TcpStream, ToSocketAddrs};

/// How long an address has before the next is tried too.
const NEXT_ADDRESS_AFTER: Duration = Duration::from_millis(250);

/// Connects to the first of `address`' addresses that answers.
pub(crate) async fn connect(address: impl ToSocketAddrs) -> io::Result<TcpStream> {
    connect_any(tokio::net::lookup_host(address).await?.collect()).await
}

async fn connect_any(addresses: Vec<SocketAddr>) -> io::Result<TcpStream> {
    let mut waiting = alternating(addresses).into_iter();
    let mut connecting = FuturesUnordered::new();
    let mut failed = None;
    loop {
        let next = waiting.next();
        let more = next.is_some();
        if let Some(address) = next {
            connecting.push(TcpStream::connect(address));
        }
        tokio::select! {
            connected = connecting.next() => match connected {
                Some(Ok(stream)) => return Ok(stream),
                // The next address at once.
                Some(Err(error)) => failed = Some(error),
                None => {
                    return Err(failed.unwrap_or_else(|| {
                        io::Error::new(io::ErrorKind::NotFound, "the name has no address")
                    }));
                }
            },
            () = tokio::time::sleep(NEXT_ADDRESS_AFTER), if more => {}
        }
    }
}

/// The addresses with IPv6 and IPv4 taking turns, the first's family first.
fn alternating(addresses: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let Some(first) = addresses.first() else {
        return addresses;
    };
    let first_is_ipv6 = first.is_ipv6();
    let (preferred, others): (Vec<_>, Vec<_>) = addresses
        .into_iter()
        .partition(|address| address.is_ipv6() == first_is_ipv6);
    let mut others = others.into_iter();
    let mut ordered = Vec::new();
    for address in preferred {
        ordered.push(address);
        ordered.extend(others.next());
    }
    ordered.extend(others);
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_take_turns() {
        let addresses = |texts: &[&str]| -> Vec<SocketAddr> {
            texts
                .iter()
                .map(|text| text.parse().expect("an address"))
                .collect()
        };
        assert_eq!(
            alternating(addresses(&["[::1]:1", "[::2]:1", "[::3]:1", "1.1.1.1:1"])),
            addresses(&["[::1]:1", "1.1.1.1:1", "[::2]:1", "[::3]:1"])
        );
    }

    /// An address that loses every packet doesn't hold up one that answers.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_silent_address_holds_up_no_other() {
        use socket2::{Domain, Socket, Type};

        // With its queue full, Linux drops what else comes.
        let silent = Socket::new(Domain::IPV4, Type::STREAM, None).expect("a socket");
        let any: SocketAddr = "127.0.0.1:0".parse().expect("an address");
        silent.bind(&any.into()).expect("binds");
        silent.listen(0).expect("listens");
        let silent_address = silent
            .local_addr()
            .expect("its address")
            .as_socket()
            .expect("an IP address");
        let _filling = std::net::TcpStream::connect(silent_address).expect("fills its queue");

        let answering = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listens");
        let address = answering.local_addr().expect("its address");
        let connected = tokio::time::timeout(
            Duration::from_secs(5),
            connect_any(vec![silent_address, address]),
        )
        .await
        .expect("in time")
        .expect("connects");
        assert_eq!(connected.peer_addr().expect("its peer"), address);
    }
}
