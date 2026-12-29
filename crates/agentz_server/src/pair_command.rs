//! `agentz-server pair` and `agentz-server devices` (round topic 10 B): pairing a browser or
//! app from a terminal, on a machine with or without the app, and listing and revoking the
//! devices let in. Both ask the running server, starting it if needed.
//!
//! `pair` prints the address and code on a line of their own (`<address>  <code>`) and the
//! link, so either pasted at agent.1lc.uz fills both fields.

use std::io::IsTerminal as _;
use std::time::{SystemTime, UNIX_EPOCH};

use agentz_protocol::network::{
    Device, NetworkRequest, NetworkResponse, NetworkSettings, NetworkStatus,
    TAILSCALE_DNS_ADMIN_URL, TAILSCALE_INSTALL_URL, TailscaleState, WEB_APP_ORIGIN,
};
use agentz_protocol::{ClientKind, Request, Response};
use anyhow::{Context as _, Result, bail};
use clap::Subcommand;
use qrcodegen::{QrCode, QrCodeEcc};

use crate::connect_to;

/// This data directory's server, which `start` started: not `AGENTZ_SOCKET`'s, which an agent's
/// tools reach.
async fn connect() -> Result<agentz_client::Connection> {
    connect_to(&paths::server_socket(), ClientKind::Cli).await
}

#[derive(Subcommand)]
pub(crate) enum DevicesCommand {
    /// Removes a device (by its name, or its id) and closes its connections; it must pair
    /// again to come back.
    Revoke { name: String },
}

async fn network(
    connection: &agentz_client::Connection,
    request: NetworkRequest,
) -> Result<NetworkResponse> {
    match connection.request(Request::Network(request)).await? {
        Response::Network(response) => Ok(response),
        response => bail!("unexpected response: {response:?}"),
    }
}

async fn status(connection: &agentz_client::Connection) -> Result<NetworkStatus> {
    match network(connection, NetworkRequest::Status).await? {
        NetworkResponse::Status(status) => Ok(status),
        response => bail!("unexpected response: {response:?}"),
    }
}

/// Prints a code, its link and QR code, and waits until a device uses it.
pub(crate) async fn pair(this_network: bool, tailscale: bool, browsers: bool) -> Result<()> {
    let connection = connect().await?;
    let mut status = status(&connection).await?;
    let auto_enable = !this_network && !tailscale && !browsers && !status.settings.is_on();
    let wanted = if auto_enable {
        let mut next = status.settings;
        next.set_remote_access(true);
        next
    } else {
        NetworkSettings {
            this_network: status.settings.this_network || this_network,
            tailscale: status.settings.tailscale || tailscale,
            browsers: status.settings.browsers || browsers,
            ..status.settings
        }
    };
    let turned_on = NetworkSettings {
        this_network: wanted.this_network && !status.settings.this_network,
        tailscale: wanted.tailscale && !status.settings.tailscale,
        browsers: wanted.browsers && !status.settings.browsers,
        ..wanted
    };
    // Refresh Tailscale and ensure listeners are up before creating the offer, even when the
    // requested switch was already saved (e.g. a freshly started server).
    if wanted != status.settings
        || (wanted.is_on() && (status.port.is_none() || tailscale || browsers || auto_enable))
    {
        status = match network(&connection, NetworkRequest::Set(wanted)).await? {
            NetworkResponse::Status(status) => status,
            response => bail!("unexpected response: {response:?}"),
        };
        if turned_on.is_on() {
            println!("Turned on {} (Settings › Sharing).", switches(&turned_on));
        }
    }
    let tailscale_browsers_ready = status.settings.browsers
        && status.tailscale.state == TailscaleState::Running
        && status.tailscale.https
        && status.tailscale.dns_name.is_some()
        && status.tailscale.serve_error.is_none();
    let tailscale_direct_ready = status.settings.tailscale
        && status.tailscale.state == TailscaleState::Running
        && status.tailscale.address.is_some();
    let for_browsers = browsers || (!this_network && !tailscale && tailscale_browsers_ready);
    let for_tailscale =
        tailscale || (!this_network && !browsers && !for_browsers && tailscale_direct_ready);
    check_ready(&status, for_tailscale, for_browsers, browsers)?;
    let offer = match network(
        &connection,
        NetworkRequest::CreatePairing {
            browsers: for_browsers,
            tailscale: for_tailscale,
        },
    )
    .await?
    {
        NetworkResponse::Pairing(offer) => offer,
        response => bail!("unexpected response: {response:?}"),
    };
    let machine = &connection.welcome().machine.hostname;
    println!();
    println!(
        "  Pair a device with {machine}: paste in Settings › Machines › Add Machine, or open \
         {WEB_APP_ORIGIN} and enter"
    );
    println!();
    println!("      {}  {}", offer.address, offer.spaced_code());
    println!();
    println!("  or open {}", offer.link);
    println!();
    let colored = std::io::stdout().is_terminal();
    for line in qr_lines(&offer.link)? {
        if colored {
            // Black on white whatever the terminal's colors, so every scanner reads it.
            println!("  \x1b[30;107m{line}\x1b[0m");
        } else {
            println!("  {line}");
        }
    }
    println!();
    // Only a page over `tailscale serve`'s certificate reaches this machine from elsewhere.
    if browsers && status.tailscale.serve_url.is_none() {
        println!(
            "  Only a browser on this computer can use this code: {}",
            match status.tailscale.state {
                TailscaleState::NotInstalled => "Tailscale isn't installed.",
                TailscaleState::Stopped => "Tailscale isn't running.",
                TailscaleState::SignedOut => "Tailscale is signed out.",
                TailscaleState::Running => "Tailscale isn't serving it yet.",
            }
        );
        println!();
    }
    println!("  Works once, for 10 minutes. Waiting…");

    let waited = tokio::select! {
        waited = network(&connection, NetworkRequest::WaitForPairing(offer.id)) => waited,
        _ = tokio::signal::ctrl_c() => {
            network(&connection, NetworkRequest::CancelPairing(offer.id)).await.ok();
            bail!("withdrew the code");
        }
    };
    match waited? {
        NetworkResponse::Paired(device) => {
            println!("  ✓ Paired {}", device.name);
            Ok(())
        }
        response => bail!("unexpected response: {response:?}"),
    }
}

/// Checks listener and Tailscale state before asking for a pairing offer, giving t3code-style
/// errors for each Tailscale failure.
fn check_ready(
    status: &NetworkStatus,
    for_tailscale: bool,
    for_browsers: bool,
    browsers_requested: bool,
) -> Result<()> {
    if for_tailscale {
        check_tailscale_direct(status)?;
    }
    if let Some(error) = &status.error {
        let lower = error.to_ascii_lowercase();
        if lower.contains("address already in use") || lower.contains("already taken") {
            bail!("the listener port is already taken: {error}");
        }
        bail!("the server can't listen: {error}");
    }
    if for_browsers && status.tailscale.state == TailscaleState::Running {
        check_tailscale_serve(status, browsers_requested)?;
    }
    Ok(())
}

fn check_tailscale_direct(status: &NetworkStatus) -> Result<()> {
    match status.tailscale.state {
        TailscaleState::NotInstalled => bail!(
            "Tailscale isn't installed on this machine. Install it from {TAILSCALE_INSTALL_URL}, \
             then run this command again."
        ),
        TailscaleState::Stopped => {
            bail!("Could not talk to Tailscale. Is tailscaled running? Try `tailscale status`.")
        }
        TailscaleState::SignedOut => bail!(
            "Tailscale is signed out on this machine. Run `tailscale up`, then run this command \
             again."
        ),
        TailscaleState::Running => {}
    }
    if status.tailscale.address.is_none() {
        bail!("This machine has no Tailscale address yet. Run `tailscale status` to check.");
    }
    Ok(())
}

fn check_tailscale_serve(status: &NetworkStatus, strict: bool) -> Result<()> {
    if !strict {
        return Ok(());
    }
    if !status.tailscale.magic_dns || status.tailscale.dns_name.is_none() {
        bail!("This machine has no MagicDNS name. Run `tailscale up` and enable MagicDNS.");
    }
    if !status.tailscale.https {
        bail!(
            "Tailscale Serve is not enabled on your tailnet. Enable HTTPS certificates at \
             {TAILSCALE_DNS_ADMIN_URL}, then run this command again."
        );
    }
    if let Some(error) = &status.tailscale.serve_error {
        let lower = error.to_ascii_lowercase();
        if lower.contains("operator")
            || lower.contains("access denied")
            || lower.contains("permission denied")
        {
            bail!(
                "Tailscale refused the Serve config because this user is not its operator. Run \
                 `sudo tailscale set --operator=$USER` once, then run this command again."
            );
        }
        if lower.contains("already in use")
            || lower.contains("already serves")
            || lower.contains("port")
        {
            bail!("HTTPS port 443 on the tailnet is already taken: {error}");
        }
        bail!("tailscale serve failed: {error}");
    }
    Ok(())
}

fn switches(settings: &NetworkSettings) -> String {
    let mut names = Vec::new();
    if settings.this_network {
        names.push("This network");
    }
    if settings.tailscale {
        names.push("Tailscale");
    }
    if settings.browsers {
        names.push("Browsers");
    }
    match names.as_slice() {
        [] => String::new(),
        [only] => (*only).to_string(),
        [first, second] => format!("{first} and {second}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        _ => names.join(", "),
    }
}

/// The QR code in half blocks, two rows of modules to a line, with its quiet zone: dark
/// modules drawn, light ones blank.
fn qr_lines(text: &str) -> Result<Vec<String>> {
    const QUIET: i32 = 2;
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).context("making the QR code")?;
    let size = code.size();
    let dark = |x: i32, y: i32| code.get_module(x, y);
    let mut lines = Vec::new();
    let mut y = -QUIET;
    while y < size + QUIET {
        let line: String = (-QUIET..size + QUIET)
            .map(|x| match (dark(x, y), dark(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            })
            .collect();
        lines.push(line);
        y += 2;
    }
    Ok(lines)
}

/// Lists the devices let in, or revokes one.
pub(crate) async fn devices(command: Option<DevicesCommand>) -> Result<()> {
    let connection = connect().await?;
    let status = status(&connection).await?;
    match command {
        None => {
            if status.devices.is_empty() {
                println!("No devices are paired with this machine.");
            }
            let width = status
                .devices
                .iter()
                .map(|device| device.name.chars().count())
                .max()
                .unwrap_or(0);
            for device in &status.devices {
                println!(
                    "{:width$}  {}",
                    device.name,
                    device_line(device, now()),
                    width = width
                );
            }
            Ok(())
        }
        Some(DevicesCommand::Revoke { name }) => {
            let matching: Vec<&Device> = status
                .devices
                .iter()
                .filter(|device| {
                    device.name.eq_ignore_ascii_case(name.trim()) || device.id.0 == name.trim()
                })
                .collect();
            if matching.is_empty() {
                bail!("no device is named {name}; `agentz-server devices` lists them");
            }
            for device in matching {
                let request = Request::Network(NetworkRequest::Revoke(device.id.clone()));
                match connection.request(request).await? {
                    Response::Ok => println!("Revoked {}", device.name),
                    response => bail!("unexpected response: {response:?}"),
                }
            }
            Ok(())
        }
    }
}

/// "Browser · Tailscale · 2h ago", as Sharing shows it.
fn device_line(device: &Device, now: u64) -> String {
    let route = device.route.map_or("SSH", |route| route.label());
    let seen = if device.connected {
        "now".to_string()
    } else {
        ago(now.saturating_sub(device.last_seen))
    };
    format!("{} · {route} · {seen}", device.kind.label())
}

fn ago(milliseconds: u64) -> String {
    let minutes = milliseconds / 60_000;
    match minutes {
        0 => "just now".to_string(),
        1..60 => format!("{minutes}m ago"),
        60..1440 => format!("{}h ago", minutes / 60),
        1440..10_080 => format!("{}d ago", minutes / 1440),
        _ => format!("{}w ago", minutes / 10_080),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_codes_have_their_quiet_zone() {
        let lines = qr_lines("https://agent.1lc.uz/pair#192.168.1.40:7400/abc").expect("made");
        assert!(lines.len() > 10);
        assert!(lines[0].chars().all(|character| character == ' '));
        // The top-left finder's corner.
        assert_eq!(lines[1].chars().nth(2), Some('█'));
    }

    #[test]
    fn how_long_ago() {
        assert_eq!(ago(30_000), "just now");
        assert_eq!(ago(60_000), "1m ago");
        assert_eq!(ago(3 * 3_600_000), "3h ago");
        assert_eq!(ago(2 * 86_400_000), "2d ago");
        assert_eq!(ago(15 * 86_400_000), "2w ago");
    }
}
