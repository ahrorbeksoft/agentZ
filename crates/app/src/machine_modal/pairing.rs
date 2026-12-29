//! Pairing a desktop machine over the network (`design/` decisions 9 A & 13 B): either by
//! pasting a pairing link (`https://agent.1lc.uz/pair#<address>/<secret>`) or the line
//! `agentz-server pair` prints, typing an address and code, or picking a server found on the
//! network (`Found → Add`). All paths use the same dialog and one pairing routine: connect over
//! TLS, identify the server, redeem the code, keep the device token and pinned certificate
//! fingerprint, and save the machine with no SSH target.

use agentz_protocol::network::{
    DEFAULT_PORT, DeviceGrant, DeviceKind, NetworkHello, ServerIdentity,
};
use anyhow::{Context as _, Result};
use gpui::{Context, DismissEvent, Focusable as _, Task};
use ui::{ListItem, ListItemSpacing, prelude::*};

use super::{AddMode, MachineModal};
use crate::discovery::FoundMachine;
use crate::machines::Machines;
use crate::pairing;
use crate::server_client::{keep_token, this_mac_name};

/// Optional metadata when pairing with a server picked from Found, plus the in-flight task.
#[derive(Default)]
pub(super) struct PairingState {
    /// If the user picked a discovered server, its known routes and pinned certificate.
    pub(super) found: Option<FoundMachine>,
    pub(super) task: Option<Task<()>>,
}

/// Result of a completed pairing handshake, ready to save in `AppSettings`.
pub(super) struct PairedServer {
    pub(super) identity: ServerIdentity,
    pub(super) addresses: Vec<String>,
}

impl MachineModal {
    /// If a pairing link or `agentz-server pair` line was pasted into any input, switches to
    /// Pair mode and fills both Address and Code (`design/` decision 9 A).
    pub(super) fn fill_from_paste(
        &mut self,
        source: &gpui::Entity<text_input::TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editing.is_some() {
            return;
        }
        let text = source.read(cx).text().to_string();
        let Some(found) = pairing::parse(&text) else {
            return;
        };
        if self.mode != AddMode::Pair {
            self.mode = AddMode::Pair;
            // The field pasted into goes with SSH's, and the keys would go with it.
            window.focus(&self.code_input.focus_handle(cx), cx);
        }
        self.pairing.found = None;
        self.address_input
            .update(cx, |input, cx| input.set_text(found.address, cx));
        self.code_input
            .update(cx, |input, cx| input.set_text(found.code, cx));
        if source == &self.target_input {
            self.target_input
                .update(cx, |input, cx| input.set_text(String::new(), cx));
        }
        self.error = None;
        cx.notify();
    }

    /// Picks a found server from the list above Address/Code (decision 13 B).
    pub(super) fn pick_found_server(
        &mut self,
        found: FoundMachine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let address = found
            .routes
            .first()
            .map(|route| route.address.clone())
            .unwrap_or_default();
        self.pairing.found = Some(found);
        self.filled_address = address.clone();
        self.address_input
            .update(cx, |input, cx| input.set_text(address, cx));
        self.error = None;
        window.focus(&self.code_input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Pairs with the address and code in the dialog, then saves the machine with no SSH target.
    pub(super) fn pair(&mut self, cx: &mut Context<Self>) {
        if self.pairing.task.is_some() {
            return;
        }
        let raw_address = self.address_input.read(cx).text().trim().to_string();
        let raw_code = self.code_input.read(cx).text().trim().to_string();
        // Also support pasting a full link right before pressing Enter.
        let (address, code) = if let Some(parsed) = pairing::parse(&raw_address) {
            (parsed.address, parsed.code)
        } else if let Some(parsed) = pairing::parse(&raw_code) {
            (parsed.address, parsed.code)
        } else {
            (raw_address, pairing::normalize_code(&raw_code))
        };
        if address.is_empty() {
            self.error = Some("Enter the machine's address or paste a pairing link.".into());
            cx.notify();
            return;
        }
        if code.is_empty() {
            self.error = Some("Enter the code it shows.".into());
            cx.notify();
            return;
        }
        let address = normalize_desktop_address(&address);
        // Use the discovered server's extra routes and pinned certificate if its address still matches.
        let matched_found = self
            .pairing
            .found
            .as_ref()
            .filter(|found| found.routes.iter().any(|route| route.address == address))
            .cloned();
        let (routes, pinned_fingerprint) = match matched_found {
            Some(found) => (
                found
                    .routes
                    .iter()
                    .map(|route| route.address.clone())
                    .collect(),
                Some(found.fingerprint),
            ),
            None => (vec![address], None),
        };

        let runtime = reqwest_client::runtime().handle().clone();
        let paired = runtime.spawn(pair_over_addresses(routes, pinned_fingerprint, code));
        self.pairing.task = Some(cx.spawn(async move |this, cx| {
            let paired = match paired.await {
                Ok(paired) => paired,
                Err(error) => Err(anyhow::anyhow!("pairing ended: {error}")),
            };
            this.update(cx, |this, cx| {
                this.pairing.task = None;
                match paired {
                    Ok(server) => {
                        this.save_paired(server, cx);
                        cx.emit(DismissEvent);
                    }
                    Err(error) => {
                        this.error = Some(SharedString::from(format!("{error:#}")));
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
        self.error = None;
        cx.notify();
    }

    pub(super) fn save_paired(&self, server: PairedServer, cx: &mut Context<Self>) {
        let label = if server.identity.name.trim().is_empty() {
            server
                .addresses
                .first()
                .cloned()
                .unwrap_or_else(|| "Machine".to_string())
        } else {
            server.identity.name
        };
        let machine_id = server.identity.machine_id;
        let addresses = server.addresses;
        self.app_settings.update(cx, |store, cx| {
            store.update(
                |settings| {
                    // Update existing saved machine if the same machine_id is re-paired.
                    if let Some(existing) = settings
                        .machines
                        .iter_mut()
                        .find(|profile| profile.machine_id.as_deref() == Some(machine_id.as_str()))
                    {
                        for addr in addresses {
                            if !existing.addresses.contains(&addr) {
                                existing.addresses.push(addr);
                            }
                        }
                        return;
                    }
                    let id = settings.add_machine(label, String::new());
                    if let Some(profile) = settings
                        .machines
                        .iter_mut()
                        .find(|profile| profile.id == id)
                    {
                        profile.machine_id = Some(machine_id);
                        profile.addresses = addresses;
                    }
                },
                cx,
            )
        });
    }

    /// Servers found on the local network or tailnet that aren't saved yet (decision 13 B).
    pub(super) fn render_found_list(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        #[cfg(not(target_family = "wasm"))]
        crate::discovery::Discovery::shown(cx);
        let found: Vec<FoundMachine> = Machines::try_global(cx)?.read(cx).found().to_vec();
        if found.is_empty() {
            return None;
        }
        let border = cx.theme().colors().border;
        let surface = cx.theme().colors().surface_background;
        let address = self.address_input.read(cx).text().trim().to_string();
        Some(
            v_flex()
                .gap_1()
                .child(
                    Label::new("Found on your network")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    v_flex()
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .bg(surface)
                        .overflow_hidden()
                        .children(found.into_iter().enumerate().map(|(ix, server)| {
                            let name = server.name();
                            let detail = server
                                .routes
                                .first()
                                .map(|route| format!("{} · {}", route.kind.label(), route.shown))
                                .unwrap_or_default();
                            let is_picked = server
                                .routes
                                .first()
                                .is_some_and(|route| route.address == address);
                            ListItem::new(SharedString::from(format!("desktop-found-{ix}")))
                                .toggle_state(is_picked)
                                .spacing(ListItemSpacing::Dense)
                                .start_slot(
                                    Icon::new(IconName::Server)
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                )
                                .child(
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .justify_between()
                                        .gap_2()
                                        .child(Label::new(name).size(LabelSize::Small))
                                        .child(
                                            Label::new(detail)
                                                .size(LabelSize::XSmall)
                                                .color(Color::Muted)
                                                .truncate(),
                                        ),
                                )
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.pick_found_server(server.clone(), window, cx);
                                }))
                        })),
                )
                .into_any_element(),
        )
    }
}

/// Normalizes a pasted or typed desktop route address into `host:port` (adding `:7400` if no
/// port was given and stripping any `https://` / `/connect` wrapper).
pub(super) fn normalize_desktop_address(address: &str) -> String {
    let trimmed = address.trim().trim_end_matches('/');
    let without_scheme = trimmed.split_once("://").map_or(trimmed, |(_, rest)| rest);
    let without_path = without_scheme
        .split_once('/')
        .map_or(without_scheme, |(host_port, _)| host_port);
    // Already has `:port` (including bracketed IPv6 `[::1]:7400`)?
    let has_port = if let Some((_, after_bracket)) = without_path.rsplit_once(']') {
        after_bracket.starts_with(':')
    } else {
        without_path
            .rsplit_once(':')
            .is_some_and(|(_, port)| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()))
    };
    if has_port {
        without_path.to_string()
    } else if without_path.contains(':') && !without_path.starts_with('[') {
        format!("[{without_path}]:{DEFAULT_PORT}")
    } else {
        format!("{without_path}:{DEFAULT_PORT}")
    }
}

/// Pairs over the first address that takes `code`, learning (or checking) the TLS certificate
/// fingerprint and saving the device token + pinned fingerprint. Call on the tokio runtime.
async fn pair_over_addresses(
    routes: Vec<String>,
    pinned_fingerprint: Option<String>,
    code: String,
) -> Result<PairedServer> {
    let mut last_error = None;
    for address in &routes {
        let attempt = async {
            let (mut stream, fingerprint) =
                agentz_client::network::connect_tls(address, pinned_fingerprint.as_deref()).await?;
            let identity = agentz_client::network::identify(&mut stream).await?;
            let hello = NetworkHello::Pair {
                code: code.clone(),
                name: this_mac_name(),
                kind: DeviceKind::App,
            };
            let (device, token) = agentz_client::network::say_hello(&mut stream, &hello).await?;
            let token = token.context("the server gave no token")?;
            keep_token(
                &identity.machine_id,
                DeviceGrant {
                    device,
                    token: Some(token),
                    fingerprint,
                },
                None,
            )?;
            anyhow::Ok(PairedServer {
                identity,
                addresses: routes.clone(),
            })
        }
        .await;
        match attempt {
            Ok(paired) => return Ok(paired),
            Err(error) if format!("{error:#}").contains("code") => return Err(error),
            Err(error) if error.is::<agentz_client::network::Unreachable>() => {
                log::warn!("pairing: {error:#}");
                last_error = Some(anyhow::anyhow!(
                    "Couldn't reach {address}. Check the address, and that agentZ runs there."
                ));
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("no address to pair over")))
}
