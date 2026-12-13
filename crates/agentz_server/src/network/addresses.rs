//! This network's addresses: the machine's IPv4 addresses that aren't its own loopback, a
//! link-local one or its tailnet's (Tailscale's switch comes with its own step), on interfaces
//! with a link that aren't a container's or a virtual machine's bridge.

use std::net::{IpAddr, Ipv4Addr};

/// The addresses of the interfaces that are up, in the system's order.
///
/// Up isn't enough: Docker's bridge stays up with no link while no container runs (its
/// address announced over Bonjour beside the machine's), and its address, like a virtual
/// machine's bridge's, can't be reached from another device anyway.
pub(crate) fn this_network() -> Vec<Ipv4Addr> {
    let mut addresses = Vec::new();
    #[cfg(unix)]
    match nix::ifaddrs::getifaddrs() {
        Ok(interfaces) => {
            for interface in interfaces {
                let up = interface.flags.contains(
                    nix::net::if_::InterfaceFlags::IFF_UP
                        | nix::net::if_::InterfaceFlags::IFF_RUNNING,
                ) && !is_virtual_bridge(&interface.interface_name);
                let Some(address) = interface
                    .address
                    .as_ref()
                    .and_then(|address| address.as_sockaddr_in())
                    .map(|address| address.ip())
                else {
                    continue;
                };
                if up && is_this_network(IpAddr::V4(address)) && !addresses.contains(&address) {
                    addresses.push(address);
                }
            }
        }
        Err(error) => log::error!("failed to list the network interfaces: {error}"),
    }
    addresses
}

/// Docker's, other container networks' and libvirt's bridges and their ends.
fn is_virtual_bridge(name: &str) -> bool {
    ["docker", "br-", "veth", "virbr", "cni", "podman"]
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
