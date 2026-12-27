//! macOS's processes, from `libproc` and `KERN_PROCARGS2`.

use std::collections::HashMap;
use std::time::SystemTime;

use agentz_protocol::agents::LAUNCH_VARIABLE;

use super::launch_arguments::{is_app, parse};
use super::{Launch, Process};

/// Every process running now.
pub(super) fn processes() -> HashMap<u32, Process> {
    all_pids()
        .into_iter()
        .filter_map(|pid| Some((pid, read(pid)?)))
        .collect()
}

/// `pid` as it is now, unless it ended: one whose parent hasn't waited for it stays listed.
pub(super) fn read(pid: u32) -> Option<Process> {
    let Some(info) = bsd_info(pid) else {
        return is_another_users(pid).then_some(Process {
            parent: 0,
            group: 0,
            started: 0,
            launch: Launch::Unreadable,
            is_app: false,
        });
    };
    if info.pbi_status == libc::SZOMB {
        return None;
    }
    let (executable, launch) = launch_arguments(pid)
        .and_then(|buffer| parse(&buffer, LAUNCH_VARIABLE))
        .unwrap_or((String::new(), Launch::Unreadable));
    Some(Process {
        parent: info.pbi_ppid,
        group: info.pbi_pgid,
        started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        launch,
        is_app: is_app(&executable),
    })
}

/// The time by the clock a process's start is told in: microseconds since the epoch.
pub(super) fn now() -> u64 {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(now.as_micros()).unwrap_or(u64::MAX)
}

fn is_another_users(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists and may be signalled.
    let refused = unsafe { libc::kill(pid, 0) } != 0;
    refused && std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn all_pids() -> Vec<u32> {
    // SAFETY: a null buffer asks for the count.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let mut capacity = usize::try_from(count).unwrap_or_default() + 128;
    loop {
        let mut pids = vec![0 as libc::pid_t; capacity];
        // SAFETY: the buffer holds `capacity` pids, and is told its size in bytes.
        let count = unsafe {
            libc::proc_listallpids(
                pids.as_mut_ptr() as *mut libc::c_void,
                (pids.len() * std::mem::size_of::<libc::pid_t>()) as libc::c_int,
            )
        };
        let Ok(count) = usize::try_from(count) else {
            log::error!(
                "couldn't list the processes: {}",
                std::io::Error::last_os_error()
            );
            return Vec::new();
        };
        // Full, it may have left some out: more started since they were counted.
        if count < capacity {
            pids.truncate(count);
            return pids
                .into_iter()
                .filter_map(|pid| u32::try_from(pid).ok().filter(|pid| *pid > 0))
                .collect();
        }
        capacity *= 2;
    }
}

fn bsd_info(pid: u32) -> Option<libc::proc_bsdinfo> {
    // SAFETY: `info` is plain data the size `proc_pidinfo` is told to fill.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: the buffer is `size` bytes.
    let filled = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        )
    };
    (filled == size).then_some(info)
}

fn launch_arguments(pid: u32) -> Option<Vec<u8>> {
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    let mut size: libc::size_t = 0;
    // SAFETY: a null buffer asks for the size.
    let status = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            3,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || size == 0 {
        return None;
    }
    let mut buffer = vec![0u8; size];
    // SAFETY: the buffer is `size` bytes, and `size` says so.
    let status = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            3,
            buffer.as_mut_ptr() as *mut libc::c_void,
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 {
        return None;
    }
    buffer.truncate(size);
    Some(buffer)
}
