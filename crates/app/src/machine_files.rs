//! Opening a machine's files and folders, as t3code's `remoteOpen.ts` decides how. The desktop
//! app opens This Mac's with the system (`open_with_system`, `reveal_path`). The web app has
//! no system of its own: for a machine it reaches on this computer (`127.0.0.1`, t3code's
//! `local-exec`), that machine's server opens them as the system would; for any other, a file
//! is read through its server and shown in a browser tab, or downloaded when a browser can't
//! show it, and a folder can't be shown.

use std::path::Path;
#[cfg(target_family = "wasm")]
use std::path::PathBuf;

use agentz_protocol::Request;
use agentz_protocol::browser_files::BrowserFilesRequest;
use anyhow::{Result, anyhow};
use gpui::{App, Task};

use crate::machines::{MachineId, Machines};

/// Whether the machine's files open with a system the user is at: This Mac's on the desktop,
/// or in a browser, a machine it reaches at this computer's own address.
pub fn opens_on_this_device(machine: MachineId, cx: &App) -> bool {
    if cfg!(not(target_family = "wasm")) {
        return machine == MachineId::Local;
    }
    Machines::global(cx)
        .read(cx)
        .client(machine, cx)
        .is_some_and(|client| {
            client
                .read(cx)
                .route_in_use()
                .is_some_and(|route| is_loopback(&route.address))
        })
}

/// Whether a `host:port` (or a URL's) is this computer's own address.
pub fn is_loopback(address: &str) -> bool {
    let address = address
        .split_once("://")
        .map_or(address, |(_, rest)| rest)
        .split('/')
        .next()
        .unwrap_or_default();
    let host = match address.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => address.rsplit_once(':').map_or(address, |(host, _)| host),
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Whether [`reveal`] can show the machine's folders.
pub fn can_reveal(machine: MachineId, cx: &App) -> bool {
    opens_on_this_device(machine, cx)
}

/// Whether [`open`] can open the machine's files: in a browser it always can, as it shows or
/// downloads what it can't open.
pub fn can_open(machine: MachineId, cx: &App) -> bool {
    cfg!(target_family = "wasm") || opens_on_this_device(machine, cx)
}

/// Opens a file or folder on the machine: with the system where it [opens on this
/// device](opens_on_this_device), otherwise, in a browser, the file shown or downloaded.
pub fn open(machine: MachineId, path: &Path, cx: &mut App) -> Task<Result<()>> {
    #[cfg(not(target_family = "wasm"))]
    {
        if machine != MachineId::Local {
            return Task::ready(Err(anyhow!("{} is on another machine", path.display())));
        }
        cx.open_with_system(path);
        Task::ready(Ok(()))
    }
    #[cfg(target_family = "wasm")]
    {
        if opens_on_this_device(machine, cx) {
            return request(
                machine,
                BrowserFilesRequest::OpenWithSystem(path.to_path_buf()),
                cx,
            );
        }
        show_in_browser(machine, path.to_path_buf(), cx)
    }
}

/// Opens it as [`open`] does, logging what goes wrong, for a click with nowhere to show it.
pub fn open_and_log(machine: MachineId, path: &Path, cx: &mut App) {
    let opened = open(machine, path, cx);
    cx.spawn(async move |_| {
        if let Err(error) = opened.await {
            log::error!("couldn't open the file: {error:#}");
        }
    })
    .detach();
}

/// What [`reveal`] is called in a menu, by the computer the user is at.
pub fn reveal_label(cx: &App) -> &'static str {
    match cx.platform_info().os {
        gpui::OperatingSystem::Mac => "Show in Finder",
        gpui::OperatingSystem::Windows => "Show in File Explorer",
        _ => "Show in Files",
    }
}

/// Shows a file or folder in the machine's file manager, where [`can_reveal`].
pub fn reveal(machine: MachineId, path: &Path, cx: &mut App) {
    let task = if cfg!(target_family = "wasm") {
        request(machine, BrowserFilesRequest::Reveal(path.to_path_buf()), cx)
    } else {
        cx.reveal_path(path);
        Task::ready(Ok(()))
    };
    cx.spawn(async move |_| {
        if let Err(error) = task.await {
            log::error!("couldn't show the folder: {error:#}");
        }
    })
    .detach();
}

fn request(machine: MachineId, request: BrowserFilesRequest, cx: &mut App) -> Task<Result<()>> {
    let Some(client) = Machines::global(cx).read(cx).client(machine, cx) else {
        return Task::ready(Err(anyhow!("the machine isn't connected")));
    };
    let answer = client.read(cx).request(Request::BrowserFiles(request));
    cx.spawn(async move |_| answer.await.map(|_| ()))
}

/// Reads the file through the machine's server and has the browser show it.
#[cfg(target_family = "wasm")]
fn show_in_browser(machine: MachineId, path: PathBuf, cx: &mut App) -> Task<Result<()>> {
    use agentz_protocol::Response;
    use agentz_protocol::browser_files::BrowserFilesResponse;
    use anyhow::Context as _;
    use base64::Engine as _;

    let Some(client) = Machines::global(cx).read(cx).client(machine, cx) else {
        return Task::ready(Err(anyhow!("the machine isn't connected")));
    };
    let read = client
        .read(cx)
        .request(Request::BrowserFiles(BrowserFilesRequest::ReadFile {
            path,
            known: None,
        }));
    cx.spawn(async move |_| match read.await? {
        Response::BrowserFiles(BrowserFilesResponse::File { name, data }) => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .context("decoding the file")?;
            crate::browser_files::show(&name, &bytes)
        }
        response => Err(anyhow!("unexpected response: {response:?}")),
    })
}

#[cfg(test)]
mod tests {
    use super::is_loopback;

    #[test]
    fn this_computers_addresses_are_loopback() {
        for address in [
            "127.0.0.1:7400",
            "localhost:7400",
            "ws://127.0.0.1:7400",
            "[::1]:7400",
            "http://LOCALHOST:7400/connect",
        ] {
            assert!(is_loopback(address), "{address}");
        }
        for address in [
            "devbox1.tail4c2e.ts.net",
            "wss://devbox1.tail4c2e.ts.net",
            "192.168.1.40:7400",
            "127.0.0.1.example.com",
        ] {
            assert!(!is_loopback(address), "{address}");
        }
    }
}
