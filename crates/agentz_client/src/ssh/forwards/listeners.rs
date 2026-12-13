//! Whether a process listens on a TCP port, from Windows' table of listening sockets and the
//! processes they belong to (what `netstat -ano` shows). The Windows app's forwards are told
//! ready this way rather than by connecting to them: ssh carries a connection to the machine,
//! where it reaches the agent's login callback, and a callback that takes one request (as
//! many CLIs' do) would take that empty connection for the browser and fail the login.

use std::io;

use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

/// Whether process `pid` listens on `port`, on IPv4 or IPv6: ssh listens on every address
/// the forward's host names (`localhost` may be both).
pub(super) fn listens(pid: u32, port: u16) -> io::Result<bool> {
    let ipv4 = listener_table(AF_INET)?;
    // SAFETY: Windows filled the buffer with an IPv4 table: its count, then that many rows.
    let ipv4_rows = unsafe {
        let table = ipv4.as_ptr().cast::<MIB_TCPTABLE_OWNER_PID>();
        std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).table).cast::<MIB_TCPROW_OWNER_PID>(),
            (*table).dwNumEntries as usize,
        )
    };
    if ipv4_rows
        .iter()
        .any(|row| row.dwOwningPid == pid && local_port(row.dwLocalPort) == port)
    {
        return Ok(true);
    }
    let ipv6 = listener_table(AF_INET6)?;
    // SAFETY: as above, with the IPv6 table's rows.
    let ipv6_rows = unsafe {
        let table = ipv6.as_ptr().cast::<MIB_TCP6TABLE_OWNER_PID>();
        std::slice::from_raw_parts(
            std::ptr::addr_of!((*table).table).cast::<MIB_TCP6ROW_OWNER_PID>(),
            (*table).dwNumEntries as usize,
        )
    };
    Ok(ipv6_rows
        .iter()
        .any(|row| row.dwOwningPid == pid && local_port(row.dwLocalPort) == port))
}

/// A row's port, which Windows keeps in network order in the low 16 bits.
fn local_port(raw: u32) -> u16 {
    u16::from_be(raw as u16)
}

/// The listening sockets of one address family with their processes, in 8-byte units for
/// the rows' alignment.
fn listener_table(family: u16) -> io::Result<Vec<u64>> {
    let mut size: u32 = 0;
    let mut buffer: Vec<u64> = vec![0; 1];
    for _ in 0..4 {
        size = size.max((buffer.len() * 8) as u32);
        buffer = vec![0; (size as usize).div_ceil(8)];
        size = (buffer.len() * 8) as u32;
        // SAFETY: the buffer holds `size` bytes, and Windows writes no more than that.
        let result = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut size,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match result {
            NO_ERROR => return Ok(buffer),
            // Sockets came and went since the size was asked: ask with the new one.
            ERROR_INSUFFICIENT_BUFFER => continue,
            error => return Err(io::Error::from_raw_os_error(error as i32)),
        }
    }
    Err(io::Error::other(
        "the table of listening sockets kept growing",
    ))
}

#[cfg(test)]
mod tests {
    use super::listens;

    #[test]
    fn finds_this_process_listening() {
        let ipv4 = std::net::TcpListener::bind("127.0.0.1:0").expect("listens on IPv4");
        let ipv4_port = ipv4.local_addr().expect("its address").port();
        assert_eq!(listens(std::process::id(), ipv4_port).ok(), Some(true));

        // Only `ssh`'s own listener counts, not another process's on that port.
        assert_eq!(listens(std::process::id() + 4, ipv4_port).ok(), Some(false));

        let Ok(ipv6) = std::net::TcpListener::bind("[::1]:0") else {
            eprintln!("skipping IPv6: no ::1 here");
            return;
        };
        let ipv6_port = ipv6.local_addr().expect("its address").port();
        assert_eq!(listens(std::process::id(), ipv6_port).ok(), Some(true));
    }

    #[test]
    fn a_closed_port_isnt_listened_on() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listens");
        let port = listener.local_addr().expect("its address").port();
        drop(listener);
        assert_eq!(listens(std::process::id(), port).ok(), Some(false));
    }
}
