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
    #[cfg(windows)]
    match windows_interfaces() {
        Ok(interfaces) => {
            for (name, address) in interfaces {
                if !is_virtual_bridge(&name)
                    && is_this_network(IpAddr::V4(address))
                    && !addresses.contains(&address)
                {
                    addresses.push(address);
                }
            }
        }
        Err(error) => log::error!("failed to list the network interfaces: {error}"),
    }
    addresses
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
