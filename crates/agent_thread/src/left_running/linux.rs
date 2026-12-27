//! Linux's processes, from `/proc`.

use std::collections::HashMap;

use agentz_protocol::agents::LAUNCH_VARIABLE;

use super::{Launch, Process};

/// Every process running now.
pub(super) fn processes() -> HashMap<u32, Process> {
    let entries = match std::fs::read_dir("/proc") {
        Ok(entries) => entries,
        Err(error) => {
            log::error!("couldn't list the processes: {error}");
            return HashMap::new();
        }
    };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
        .filter_map(|pid| Some((pid, read(pid)?)))
        .collect()
}

/// `pid` as it is now, unless it ended. One whose environment can't be read (another user's)
/// isn't an agent's.
pub(super) fn read(pid: u32) -> Option<Process> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    let (parent, group, started) = parse_stat(&String::from_utf8_lossy(&stat))?;
    let environment = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    let mark = variable(&environment, LAUNCH_VARIABLE);
    let is_app = mark.is_some()
        && (std::fs::read(format!("/proc/{pid}/maps"))
            .is_ok_and(|maps| shows_windows(&environment, &String::from_utf8_lossy(&maps)))
            || holds_an_app(pid));
    Some(Process {
        parent,
        group,
        started,
        launch: mark.map_or(Launch::Unmarked, Launch::Marked),
        is_app,
    })
}

/// The time by the clock `/proc/<pid>/stat` counts a process's start in: ticks since boot.
pub(super) fn now() -> u64 {
    // SAFETY: `time` is plain data the call fills, and `sysconf` only reads.
    let (time, ticks) = unsafe {
        let mut time: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time);
        (time, libc::sysconf(libc::_SC_CLK_TCK))
    };
    let ticks = u64::try_from(ticks).unwrap_or(100).max(1);
    let seconds = u64::try_from(time.tv_sec).unwrap_or_default();
    let nanoseconds = u64::try_from(time.tv_nsec).unwrap_or_default();
    seconds * ticks + nanoseconds * ticks / 1_000_000_000
}

/// The parent, group and start time in `/proc/<pid>/stat`, whose fields follow the command in
/// parentheses, which can hold spaces and parentheses itself. `None` for one that ended and
/// whose parent hasn't waited for it, which stays listed.
pub(super) fn parse_stat(stat: &str) -> Option<(u32, u32, u64)> {
    let (_, fields) = stat.rsplit_once(')')?;
    let mut fields = fields.split_whitespace();
    if matches!(fields.next()?, "Z" | "X") {
        return None;
    }
    let parent = fields.next()?.parse().ok()?;
    let group = fields.next()?.parse().ok()?;
    // Field 22, and the state just after the command is field 3.
    let started = fields.nth(16)?.parse().ok()?;
    Some((parent, group, started))
}

fn variable(environment: &[u8], name: &str) -> Option<String> {
    environment.split(|byte| *byte == 0).find_map(|entry| {
        let value = entry.strip_prefix(name.as_bytes())?.strip_prefix(b"=")?;
        Some(String::from_utf8_lossy(value).into_owned())
    })
}

/// Whether a process shows windows on a desktop, by its environment and memory maps: it has a
/// display and a library that draws there. Linux has nothing like macOS's app bundles to tell
/// an app from a job by. A headless browser loads them too, and is left alone on a desktop.
pub(super) fn shows_windows(environment: &[u8], maps: &str) -> bool {
    let has_display = ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|name| variable(environment, name).is_some_and(|display| !display.is_empty()));
    has_display
        && ["/libwayland-client.so", "/libX11.so", "/libxcb.so"]
            .iter()
            .any(|library| maps.contains(library))
}

/// Whether a process that shows no windows itself runs what an app needs, away from the app,
/// which would end with it: the file system an AppImage runs from, which its runtime serves with
/// FUSE from a daemon (`type2-runtime`), or a Flatpak app's D-Bus proxy, which Flatpak starts
/// apart (`flatpak_run_maybe_start_dbus_proxy`) and is told by the file its sandbox has. Each
/// ends by itself once its app has.
fn holds_an_app(pid: u32) -> bool {
    let serves_files = std::fs::read_dir(format!("/proc/{pid}/fd")).is_ok_and(|descriptors| {
        descriptors.flatten().any(|descriptor| {
            std::fs::read_link(descriptor.path())
                .is_ok_and(|file| file == std::path::Path::new("/dev/fuse"))
        })
    });
    serves_files || std::path::Path::new(&format!("/proc/{pid}/root/.flatpak-info")).exists()
}
