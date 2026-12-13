//! `agentz-server pair` and `agentz-server devices` (round topic 10 B): pairing a browser or
//! app from a terminal, on a machine with or without the app, and listing and revoking the
//! devices let in. Both ask the running server, starting it if needed.
//!
//! `pair` prints the address and code on a line of their own (`<address>  <code>`) and the
//! link, so either pasted at agent.1lc.uz fills both fields.

use std::io::IsTerminal as _;
use std::time::{SystemTime, UNIX_EPOCH};

use agentz_protocol::network::{
    Device, NetworkRequest, NetworkResponse, NetworkSettings, NetworkStatus, WEB_APP_ORIGIN,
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
pub(crate) async fn pair(this_network: bool, browsers: bool) -> Result<()> {
    let connection = connect().await?;
    let mut status = status(&connection).await?;
    let wanted = NetworkSettings {
        this_network: status.settings.this_network || this_network,
        browsers: status.settings.browsers || browsers,
        ..status.settings
    };
    if wanted != status.settings {
        // Only what this turned on, not what was on already.
        let turned_on = NetworkSettings {
            this_network: wanted.this_network && !status.settings.this_network,
            browsers: wanted.browsers && !status.settings.browsers,
            ..wanted
        };
        status = match network(&connection, NetworkRequest::Set(wanted)).await? {
            NetworkResponse::Status(status) => status,
            response => bail!("unexpected response: {response:?}"),
        };
        println!("Turned on {} (Settings › Sharing).", switches(&turned_on));
    }
    if !status.settings.is_on() {
        bail!(
            "network access is off on this machine. Turn on This network, Tailscale or Browsers \
             in Settings › Sharing, or run `agentz-server pair --this-network` or `--browsers`."
        );
    }
    if let Some(error) = &status.error {
        bail!("the server can't listen: {error}");
    }
    // A browser's code where Browsers is on, unless only This network was asked for.
    let for_browsers = browsers || (!this_network && status.settings.browsers);
    let offer = match network(
        &connection,
        NetworkRequest::CreatePairing {
            browsers: for_browsers,
        },
    )
    .await?
    {
        NetworkResponse::Pairing(offer) => offer,
        response => bail!("unexpected response: {response:?}"),
    };
    let machine = &connection.welcome().machine.hostname;
    println!();
    println!("  Pair a device with {machine}: open {WEB_APP_ORIGIN} and enter");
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

fn switches(settings: &NetworkSettings) -> &'static str {
    match (settings.this_network, settings.browsers) {
        (true, true) => "This network and Browsers",
        (true, false) => "This network",
        _ => "Browsers",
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

/// "Browser · Tailscale · 2 hours ago", as Sharing shows it.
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
    let (count, unit) = match minutes {
        0 => return "just now".to_string(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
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
        assert_eq!(ago(60_000), "1 minute ago");
        assert_eq!(ago(3 * 3_600_000), "3 hours ago");
        assert_eq!(ago(2 * 86_400_000), "2 days ago");
    }
}
