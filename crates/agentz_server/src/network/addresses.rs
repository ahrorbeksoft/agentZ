//! This network's addresses: the machine's IPv4 addresses that aren't its own loopback, a
//! link-local one or its tailnet's (Tailscale's switch comes with its own step), on interfaces
//! with a link that aren't a container's or a virtual machine's bridge. And how the machine
//! reaches the internet ([`InternetRoute`]), whose change leaves open connections dead.

use std::net::{IpAddr, Ipv4Addr};

/// The addresses of the interfaces that are up, in the system's order.
///
/// Up isn't enough: Docker's bridge stays up with no link while no container runs (its
/// address announced over Bonjour beside the machine's), and its address, like a virtual
/// machine's bridge's, can't be reached from another device anyway.
pub(crate) fn this_network() -> Vec<Ipv4Addr> {
    let mut addresses = Vec::new();
    for (name, address) in interfaces_up() {
        if !is_virtual_bridge(&name)
            && is_this_network(IpAddr::V4(address))
            && !addresses.contains(&address)
        {
            addresses.push(address);
        }
    }
    addresses
}

/// This machine's tailnet address, as its interfaces have it, read without running
/// `tailscale`.
pub(crate) fn tailnet() -> Option<Ipv4Addr> {
    interfaces_up()
        .into_iter()
        .map(|(_, address)| address)
        .find(|address| is_tailnet(IpAddr::V4(*address)))
}

/// The IPv4 addresses of the interfaces that are up and have a link, with their names.
fn interfaces_up() -> Vec<(String, Ipv4Addr)> {
    #[cfg(unix)]
    let interfaces = nix::ifaddrs::getifaddrs().map(|interfaces| {
        interfaces
            .filter(|interface| {
                interface.flags.contains(
                    nix::net::if_::InterfaceFlags::IFF_UP
                        | nix::net::if_::InterfaceFlags::IFF_RUNNING,
                )
            })
            .filter_map(|interface| {
                let address = interface.address.as_ref()?.as_sockaddr_in()?.ip();
                Some((interface.interface_name, address))
            })
            .collect()
    });
    #[cfg(windows)]
    let interfaces = windows_interfaces();
    interfaces.unwrap_or_else(|error| {
        log::error!("failed to list the network interfaces: {error}");
        Vec::new()
    })
}

/// How the machine reaches the internet now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct InternetRoute {
    /// The local address new connections use; `None` offline.
    pub address: Option<Ipv4Addr>,
    /// The addresses of the network cards that are up. `None` when the system doesn't say, as
    /// a sandbox can forbid it.
    pub cards: Option<Vec<Ipv4Addr>>,
}

impl InternetRoute {
    /// Reads it from the system, which sends nothing.
    pub(crate) fn read() -> Self {
        let Some(address) = internet_address() else {
            return Self::default();
        };
        Self {
            address: Some(address),
            cards: network_cards(),
        }
    }

    /// Whether a connection opened from `address` is dead now (t3code's `areOnNetworkCards`):
    /// its network is gone, or a tunnel took over or ended. It usually lives on when the
    /// machine moves between two network cards that are both up.
    pub(crate) fn leaves_dead(&self, address: Ipv4Addr) -> bool {
        let (Some(now), Some(cards)) = (self.address, &self.cards) else {
            return false;
        };
        now != address && !(cards.contains(&address) && cards.contains(&now))
    }
}

/// The local IPv4 address new internet connections use. Connecting a UDP socket only asks the
/// system for its route. The target is a documentation address, as t3code's: a DNS server
/// such as 1.1.1.1 can have a route of its own past a VPN.
#[cfg(unix)]
fn internet_address() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 443)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

/// Not read on Windows, as in t3code: its firewall may ask the user about the socket.
#[cfg(not(unix))]
fn internet_address() -> Option<Ipv4Addr> {
    None
}

/// The IPv4 addresses of the interfaces that are up and have a hardware address, which a
/// tunnel (a VPN's `utun`, `tun` or `wg` interface) lacks.
#[cfg(unix)]
fn network_cards() -> Option<Vec<Ipv4Addr>> {
    use nix::net::if_::InterfaceFlags;

    let interfaces = match nix::ifaddrs::getifaddrs() {
        Ok(interfaces) => interfaces,
        Err(error) => {
            log::warn!("failed to list the network interfaces: {error}");
            return None;
        }
    };
    let mut hardware = std::collections::HashSet::new();
    let mut addresses = Vec::new();
    for interface in interfaces {
        if !interface
            .flags
            .contains(InterfaceFlags::IFF_UP | InterfaceFlags::IFF_RUNNING)
        {
            continue;
        }
        let Some(address) = interface.address else {
            continue;
        };
        if let Some(link) = address.as_link_addr() {
            // Linux names one of zeros for an interface without any.
            if link.addr().is_some_and(|address| address != [0; 6]) {
                hardware.insert(interface.interface_name);
            }
        } else if let Some(address) = address.as_sockaddr_in() {
            addresses.push((interface.interface_name, address.ip()));
        }
    }
    Some(
        addresses
            .into_iter()
            .filter(|(name, _)| hardware.contains(name))
            .map(|(_, address)| address)
            .collect(),
    )
}

#[cfg(not(unix))]
fn network_cards() -> Option<Vec<Ipv4Addr>> {
    None
}

/// The IPv4 addresses of the adapters that are up, with each adapter's name, from
/// `GetAdaptersAddresses` (what `ipconfig` shows).
#[cfg(windows)]
fn windows_interfaces() -> std::io::Result<Vec<(String, Ipv4Addr)>> {
    use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        GetAdaptersAddresses, IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    // Microsoft's suggested first size; 8-byte units for the structures' alignment.
    let mut size: u32 = 15_000;
    let mut buffer: Vec<u64>;
    let mut tries = 0;
    loop {
        buffer = vec![0; (size as usize).div_ceil(8)];
        size = (buffer.len() * 8) as u32;
        // SAFETY: the buffer holds `size` bytes.
        let result = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET),
                GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
                std::ptr::null(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match result {
            NO_ERROR => break,
            ERROR_BUFFER_OVERFLOW if tries < 4 => tries += 1,
            error => return Err(std::io::Error::from_raw_os_error(error as i32)),
        }
    }
    let mut interfaces = Vec::new();
    let mut adapter = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    // SAFETY: Windows filled the buffer with a list of adapters, each with a list of its
    // addresses, all within the buffer, which outlives the walk.
    unsafe {
        while !adapter.is_null() {
            let current = &*adapter;
            adapter = current.Next;
            if current.OperStatus != IfOperStatusUp || current.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let name = if current.FriendlyName.is_null() {
                String::new()
            } else {
                let length = (0..)
                    .take_while(|i| *current.FriendlyName.add(*i) != 0)
                    .count();
                String::from_utf16_lossy(std::slice::from_raw_parts(current.FriendlyName, length))
            };
            let mut unicast = current.FirstUnicastAddress;
            while !unicast.is_null() {
                let address = (*unicast).Address.lpSockaddr;
                unicast = (*unicast).Next;
                if address.is_null() || (*address).sa_family != AF_INET {
                    continue;
                }
                let address = &*address.cast::<SOCKADDR_IN>();
                interfaces.push((
                    name.clone(),
                    Ipv4Addr::from(u32::from_be(address.sin_addr.S_un.S_addr)),
                ));
            }
        }
    }
    Ok(interfaces)
}

/// Docker's, other container networks' and libvirt's bridges and their ends, and on Windows
/// Hyper-V's switches for WSL, Docker and its Default Switch (an external switch, which
/// carries the machine's own network, is kept).
fn is_virtual_bridge(name: &str) -> bool {
    [
        "docker",
        "br-",
        "veth",
        "virbr",
        "cni",
        "podman",
        "vEthernet (WSL",
        "vEthernet (Default Switch)",
        "vEthernet (DockerNAT)",
        "vEthernet (nat)",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

/// Whether a connection that arrived at `address` came over this network.
pub(crate) fn is_this_network(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            !address.is_loopback()
                && !address.is_link_local()
                && !address.is_unspecified()
                && !is_tailnet(IpAddr::V4(address))
        }
        // The listener takes IPv4 only.
        IpAddr::V6(_) => false,
    }
}

/// Tailscale's addresses: 100.64.0.0/10 and fd7a:115c:a1e0::/48.
pub(crate) fn is_tailnet(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            let [first, second, ..] = address.octets();
            first == 100 && (64..128).contains(&second)
        }
        IpAddr::V6(address) => {
            let segments = address.segments();
            segments[0] == 0xfd7a && segments[1] == 0x115c && segments[2] == 0xa1e0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailnet_and_loopback_are_not_this_network() {
        let address = |text: &str| text.parse::<IpAddr>().expect("an address");
        assert!(is_this_network(address("192.168.1.40")));
        assert!(is_this_network(address("10.0.0.7")));
        assert!(!is_this_network(address("127.0.0.1")));
        assert!(!is_this_network(address("100.101.7.12")));
        assert!(is_this_network(address("100.128.0.1")));
        assert!(is_tailnet(address("fd7a:115c:a1e0::1")));
        assert!(!is_this_network(address("169.254.3.4")));
    }

    /// A connection dies with its network, and as a tunnel takes over or ends, but not between
    /// two cards that are both up, nor while nothing says which network the machine is on.
    #[test]
    fn a_connection_dies_with_its_network() {
        let wifi = Ipv4Addr::new(10, 0, 1, 2);
        let ethernet = Ipv4Addr::new(10, 0, 1, 3);
        let elsewhere = Ipv4Addr::new(192, 168, 7, 5);
        let vpn = Ipv4Addr::new(10, 9, 0, 2);
        let route = |address: Option<Ipv4Addr>, cards: &[Ipv4Addr]| InternetRoute {
            address,
            cards: Some(cards.to_vec()),
        };
        assert!(!route(Some(wifi), &[wifi]).leaves_dead(wifi));
        assert!(
            route(Some(elsewhere), &[elsewhere]).leaves_dead(wifi),
            "another Wi-Fi network"
        );
        assert!(route(Some(vpn), &[wifi]).leaves_dead(wifi), "a VPN started");
        assert!(route(Some(wifi), &[wifi]).leaves_dead(vpn), "a VPN ended");
        assert!(
            !route(Some(ethernet), &[wifi, ethernet]).leaves_dead(wifi),
            "Ethernet plugged in beside Wi-Fi"
        );
        assert!(!route(None, &[]).leaves_dead(wifi), "offline");
        assert!(
            !InternetRoute {
                address: Some(elsewhere),
                cards: None
            }
            .leaves_dead(wifi),
            "the interfaces can't be listed"
        );
    }

    #[test]
    fn container_and_vm_bridges_are_left_out() {
        for name in [
            "docker0",
            "br-3f2a9c1d",
            "veth12ab",
            "virbr0",
            "cni0",
            "podman0",
        ] {
            assert!(is_virtual_bridge(name), "{name}");
        }
        for name in ["en0", "eth0", "ens5", "wlan0", "wlp2s0", "bridge0"] {
            assert!(!is_virtual_bridge(name), "{name}");
        }
    }
}
