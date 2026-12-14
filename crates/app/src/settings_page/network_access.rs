//! Settings › Sharing (design/network-access, topic 4 B): a machine's network access, set
//! through requests to that machine's server, so a headless one is set from this Mac. Under
//! the machine picker, as Skills and Storage have it: Network access's switches (This network,
//! Tailscale and Browsers, topic 6 A), Who can connect with Pair a Device (the code, the link
//! and its QR code, topic 10 A) and Trust my Tailscale account (topic 3 C), and the devices
//! let in, each with Revoke. The Tailscale parts are in `tailscale`, and the Agent HTTPS
//! exit's switch and the machines using it in `https_exit`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentz_protocol::network::{
    Device, DeviceKind, NetworkRequest, NetworkResponse, NetworkSettings, NetworkStatus,
    PairingOffer, TailscaleState,
};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, Hsla, Window, canvas, fill, point, size,
};
use qrcodegen::{QrCode, QrCodeEcc};
use ui::{Switch, ToggleState, Tooltip, prelude::*};
use util::ResultExt as _;

use super::header::PageHeader;
use super::rows::{render_row_with_details, render_row_with_status};
use super::{SettingsPage, render_row, render_section, render_section_with_actions};
use crate::machines::MachineId;
use crate::server_client::ServerClient;
use crate::sidebar::format_relative_time;

/// The QR code's side, with its quiet zone.
const QR_SIZE: Pixels = px(112.);
/// The quiet zone around it, in modules.
const QR_QUIET_MODULES: i32 = 2;

/// What Settings › Sharing remembers while it's open.
#[derive(Default)]
pub(super) struct SharingPage {
    /// The machine whose server was told the page shows it.
    pub(super) watched: Option<MachineId>,
    /// Pair a Device's open code, on the machine it's for.
    offer: Option<(MachineId, PairingOffer)>,
    /// Waits for a device to use it.
    waiting: Option<gpui::Task<()>>,
    /// The device that used the last code.
    paired: Option<(MachineId, SharedString)>,
    /// Why the last change failed.
    pub(super) error: Option<SharedString>,
}

impl SettingsPage {
    /// Has the machine the page shows send its status, and no other: as the page opens,
    /// switches machines and closes. A code shown for another machine is withdrawn.
    pub(super) fn sync_network_watch(&mut self, cx: &mut Context<Self>) {
        let shown = (self.section == super::Section::Sharing).then_some(self.agents_machine);
        if shown == self.sharing_page.watched {
            return;
        }
        let previous = std::mem::replace(&mut self.sharing_page.watched, shown);
        self.unwatch_network(previous, cx);
        if let Some((machine, offer)) = self.sharing_page.offer.take() {
            self.sharing_page.waiting = None;
            if let Some(client) = self.machines.read(cx).client(machine, cx) {
                client
                    .read(cx)
                    .network_request(NetworkRequest::CancelPairing(offer.id), cx)
                    .detach_and_log_err(cx);
            }
        }
        self.sharing_page.paired = None;
        self.sharing_page.error = None;
        if let Some(client) = shown.and_then(|machine| self.machines.read(cx).client(machine, cx)) {
            client.update(cx, |client, cx| client.watch_network(true, cx));
        }
    }

    pub(super) fn unwatch_network(&self, machine: Option<MachineId>, cx: &mut App) {
        if let Some(client) = machine.and_then(|machine| self.machines.read(cx).client(machine, cx))
        {
            client.update(cx, |client, cx| client.watch_network(false, cx));
        }
    }

    pub(super) fn sharing_header(&self, window: &mut Window, cx: &mut Context<Self>) -> PageHeader {
        PageHeader::new("Sharing").actions(self.machines.read(cx).has_remotes().then(|| {
            self.render_machine_picker(
                "sharing-machine",
                "Each machine lets in its own devices.",
                window,
                cx,
            )
        }))
    }

    pub(super) fn render_sharing(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let machine = self.agents_machine;
        let client = self.agents_client(cx);
        let label = self.machines.read(cx).label(machine, cx);
        let status = client.read(cx).network().cloned();
        let Some(status) = status.filter(|_| client.read(cx).is_online()) else {
            let text = if client.read(cx).is_online() {
                format!("Asking {label} how it's reached…")
            } else {
                format!("{label} isn't connected.")
            };
            return vec![
                div()
                    .debug_selector(|| "sharing-unavailable".into())
                    .child(Label::new(text).color(Color::Muted))
                    .into_any_element(),
            ];
        };
        let mut sections = vec![
            self.render_network_access(&client, &status, cx),
            self.render_who_can_connect(&client, &status, cx),
            self.render_devices(&client, &status, cx),
        ];
        sections.extend(self.render_machines_using(&client, &status, cx));
        sections
    }

    fn render_network_access(
        &self,
        client: &Entity<ServerClient>,
        status: &NetworkStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings = status.settings;
        let addresses = if status.addresses.is_empty() {
            "this network's addresses".to_string()
        } else {
            status.addresses.join(", ")
        };
        let this_network = match (settings.this_network, status.port) {
            (true, Some(port)) => {
                format!("Listening on {addresses}, port {port}, and announced over Bonjour.")
            }
            _ => format!("Listen on {addresses} and announce over Bonjour, so apps here find it."),
        };
        let (tailscale, tailscale_line) = tailscale::tailscale_lines(&status.tailscale, cx);
        let tailscale_running = status.tailscale.state == TailscaleState::Running;
        let browsers_line = tailscale::browsers_line(&status.tailscale, settings.browsers);
        let error = status
            .error
            .clone()
            .or_else(|| self.sharing_page.error.as_ref().map(ToString::to_string))
            .map(|error| (SharedString::from(error), Color::Error));
        let switch = |id: &'static str, on: bool, change: fn(&mut NetworkSettings, bool)| {
            network_switch(&cx.entity().downgrade(), client, settings, id, on, change)
        };
        render_section(
            "Network access",
            vec![
                render_row_with_status(
                    "This network",
                    this_network,
                    error,
                    switch(
                        "sharing-this-network",
                        settings.this_network,
                        |settings, on| settings.this_network = on,
                    ),
                    cx,
                ),
                render_row_with_details(
                    "Tailscale",
                    tailscale,
                    Some(tailscale_line),
                    // Turning it on needs Tailscale running; turning it off never does.
                    if tailscale_running || settings.tailscale {
                        switch("sharing-tailscale", settings.tailscale, |settings, on| {
                            settings.tailscale = on
                        })
                    } else {
                        gpui::Empty.into_any_element()
                    },
                    cx,
                ),
                render_row_with_details(
                    "Browsers",
                    "Let browsers at agent.1lc.uz connect on the routes above.",
                    browsers_line,
                    switch("sharing-browsers", settings.browsers, |settings, on| {
                        settings.browsers = on
                    }),
                    cx,
                ),
                self.render_https_exit_row(client, status, cx),
            ],
            cx,
        )
    }

    fn render_who_can_connect(
        &self,
        client: &Entity<ServerClient>,
        status: &NetworkStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machine = self.agents_machine;
        let listening = status.port.is_some();
        // Whenever Browsers is on, pair with the browser-reachable Tailscale HTTPS name — even
        // while This network is on too — so the agent.1lc.uz link and QR code actually work.
        let browsers = status.settings.browsers;
        let pair_button = Button::new("sharing-pair", "Pair a Device…")
            .style(ButtonStyle::Subtle)
            .label_size(LabelSize::Small)
            .color(Color::Muted)
            .start_icon(
                Icon::new(IconName::Link)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .disabled(!listening)
            .when(!listening, |button| {
                button.tooltip(Tooltip::text("Turn on This network or Browsers first."))
            })
            .on_click(cx.listener({
                let client = client.clone();
                move |this, _, _, cx| this.pair_device(machine, client.clone(), browsers, cx)
            }));
        let paired = self
            .sharing_page
            .paired
            .as_ref()
            .filter(|(paired_on, _)| *paired_on == machine)
            .map(|(_, name)| (SharedString::from(format!("Paired {name}")), Color::Success));
        let mut rows = Vec::new();
        if let Some((_, offer)) = self
            .sharing_page
            .offer
            .as_ref()
            .filter(|(offered_on, _)| *offered_on == machine)
        {
            rows.push(self.render_offer(client, offer, cx));
        }
        rows.push(render_row(
            "Trust my Tailscale account",
            tailscale::trust_description(&status.tailscale),
            network_switch(
                &cx.entity().downgrade(),
                client,
                status.settings,
                "sharing-trust-tailscale",
                status.settings.trust_tailscale,
                |settings, on| settings.trust_tailscale = on,
            ),
            cx,
        ));
        rows.push(render_row_with_status(
            "With a code",
            "Devices pair with a code from Pair a Device or `agentz-server pair`. Apps \
             connected over SSH need none.",
            paired,
            gpui::Empty.into_any_element(),
            cx,
        ));
        render_section_with_actions(
            "Who can connect",
            rows,
            div()
                .debug_selector(|| "sharing-pair".into())
                .child(pair_button)
                .into_any_element(),
            cx,
        )
    }

    /// The code, its link and the QR code of the link, as topic 10 A's mock lays them out.
    fn render_offer(
        &self,
        client: &Entity<ServerClient>,
        offer: &PairingOffer,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let copy = |id: &'static str, text: String, tooltip: &'static str| {
            IconButton::new(id, IconName::Copy)
                .icon_size(IconSize::Small)
                .icon_color(Color::Muted)
                .tooltip(Tooltip::text(tooltip))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                })
        };
        let link = offer.link.clone();
        let offer_id = offer.id;
        let browser_reachable = crate::pairing::check_browser_address(&offer.address).is_ok();
        let helper = if browser_reachable {
            "Enter the address and code at agent.1lc.uz, or scan to pair a phone. Works once, for \
             10 minutes."
        } else {
            "Enter the address and code in agentZ on another device. Turn on Browsers above to \
             pair a browser at agent.1lc.uz. Works once, for 10 minutes."
        };
        h_flex()
            .debug_selector(|| "sharing-offer".into())
            .px_4()
            .py_3()
            .gap_4()
            .when(browser_reachable, |row| {
                row.child(render_qr_code(&offer.link))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Label::new(offer.spaced_code())
                                    .size(LabelSize::Large)
                                    .buffer_font(cx),
                            )
                            .child(copy("sharing-copy-code", offer.code.clone(), "Copy Code")),
                    )
                    .when(browser_reachable, |column| {
                        column.child(
                            h_flex()
                                .gap_1()
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Label::new(offer.link.clone())
                                            .size(LabelSize::Small)
                                            .color(Color::Muted)
                                            .buffer_font(cx)
                                            .truncate(),
                                    ),
                                )
                                .child(copy("sharing-copy-link", offer.link.clone(), "Copy Link"))
                                .child(
                                    div().debug_selector(|| "sharing-open-link".into()).child(
                                        IconButton::new(
                                            "sharing-open-link",
                                            IconName::ArrowUpRight,
                                        )
                                        .icon_size(IconSize::Small)
                                        .icon_color(Color::Muted)
                                        .tooltip(Tooltip::text("Open Link"))
                                        .on_click(move |_, _, cx| cx.open_url(&link)),
                                    ),
                                ),
                        )
                    })
                    .child(
                        Label::new(helper)
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Label::new(offer.address.clone())
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .buffer_font(cx),
                            )
                            .child(copy(
                                "sharing-copy-address",
                                offer.address.clone(),
                                "Copy Address",
                            )),
                    ),
            )
            .child(
                div()
                    .debug_selector(|| "sharing-cancel-offer".into())
                    .child(
                        IconButton::new("sharing-cancel-offer", IconName::Close)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text("Withdraw Code"))
                            .on_click(cx.listener({
                                let client = client.clone();
                                move |this, _, _, cx| {
                                    this.sharing_page.offer = None;
                                    this.sharing_page.waiting = None;
                                    client
                                        .read(cx)
                                        .network_request(
                                            NetworkRequest::CancelPairing(offer_id),
                                            cx,
                                        )
                                        .detach_and_log_err(cx);
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_devices(
        &self,
        client: &Entity<ServerClient>,
        status: &NetworkStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = if status.devices.is_empty() {
            vec![
                h_flex()
                    .px_4()
                    .py_3()
                    .child(
                        Label::new("No devices yet.")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            ]
        } else {
            status
                .devices
                .iter()
                .enumerate()
                .map(|(index, device)| self.render_device(client, index, device, cx))
                .collect()
        };
        render_section("Devices with access", rows, cx)
    }

    fn render_device(
        &self,
        client: &Entity<ServerClient>,
        index: usize,
        device: &Device,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let icon = match device.kind {
            DeviceKind::App => IconName::Laptop,
            DeviceKind::Browser => IconName::Public,
        };
        let id = device.id.clone();
        let page = cx.entity().downgrade();
        let client = client.clone();
        h_flex()
            .debug_selector(move || format!("sharing-device-{index}"))
            .px_4()
            .py(px(9.))
            .gap_6()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                            .child(Label::new(device.name.clone())),
                    )
                    .child(
                        Label::new(device_line(device, crate::clock::now()))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("sharing-revoke-{index}"))
                    .child(
                        Button::new(("sharing-revoke", index), "Revoke")
                            .style(ButtonStyle::Subtle)
                            .label_size(LabelSize::Small)
                            .on_click(move |_, _, cx| {
                                set_network(&page, &client, NetworkRequest::Revoke(id.clone()), cx)
                            }),
                    ),
            )
            .into_any_element()
    }

    /// Pair a Device: a new code, shown until a device uses it, it expires or it's withdrawn.
    fn pair_device(
        &mut self,
        machine: MachineId,
        client: Entity<ServerClient>,
        browsers: bool,
        cx: &mut Context<Self>,
    ) {
        self.sharing_page.paired = None;
        self.sharing_page.error = None;
        let created = client
            .read(cx)
            .network_request(NetworkRequest::CreatePairing { browsers }, cx);
        self.sharing_page.waiting = Some(cx.spawn(async move |this, cx| {
            let offer = match created.await {
                Ok(NetworkResponse::Pairing(offer)) => offer,
                Ok(response) => {
                    log::error!("expected a pairing code, got {response:?}");
                    return;
                }
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.sharing_page.error = Some(format!("{error:#}").into());
                        cx.notify();
                    })
                    .log_err();
                    return;
                }
            };
            let Ok(used) = this.update(cx, |this, cx| {
                this.sharing_page.offer = Some((machine, offer.clone()));
                cx.notify();
                client
                    .read(cx)
                    .network_request(NetworkRequest::WaitForPairing(offer.id), cx)
            }) else {
                return;
            };
            let used = used.await;
            this.update(cx, |this, cx| {
                // A newer code, or none, is the page's now.
                if this
                    .sharing_page
                    .offer
                    .as_ref()
                    .is_none_or(|(_, shown)| shown.id != offer.id)
                {
                    return;
                }
                this.sharing_page.offer = None;
                match used {
                    Ok(NetworkResponse::Paired(device)) => {
                        this.sharing_page.paired = Some((machine, device.name.into()));
                    }
                    Ok(response) => log::error!("expected a device, got {response:?}"),
                    Err(error) => this.sharing_page.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }
}

/// A switch of the machine's network settings, which sends the settings with it changed.
fn network_switch(
    page: &gpui::WeakEntity<SettingsPage>,
    client: &Entity<ServerClient>,
    settings: NetworkSettings,
    id: &'static str,
    on: bool,
    change: fn(&mut NetworkSettings, bool),
) -> AnyElement {
    let client = client.clone();
    let page = page.clone();
    div()
        .debug_selector(move || id.to_string())
        .child(Switch::new(id, on.into()).on_click(move |state, _, cx| {
            let mut settings = settings;
            change(&mut settings, *state == ToggleState::Selected);
            set_network(&page, &client, NetworkRequest::Set(settings), cx);
        }))
        .into_any_element()
}

/// Sends a change, and shows why it failed if it did.
fn set_network(
    page: &gpui::WeakEntity<SettingsPage>,
    client: &Entity<ServerClient>,
    request: NetworkRequest,
    cx: &mut App,
) {
    let response = client.read(cx).network_request(request, cx);
    let page = page.clone();
    cx.spawn(async move |cx| {
        let error = response.await.err();
        page.update(cx, |page, cx| {
            page.sharing_page.error = error.map(|error| format!("{error:#}").into());
            cx.notify();
        })
        .log_err();
    })
    .detach();
}

/// "Browser · Tailscale · 2h ago", or "now" while it's connected; a device given its token
/// over SSH has no route of its own yet.
pub(super) fn device_line(device: &Device, now: SystemTime) -> String {
    let route = device.route.map_or("SSH", |route| route.label());
    let seen = if device.connected {
        "now".to_string()
    } else {
        let last_seen = UNIX_EPOCH + Duration::from_millis(device.last_seen);
        match format_relative_time(last_seen, now).as_str() {
            "now" => "now".to_string(),
            ago => format!("{ago} ago"),
        }
    };
    format!("{} · {route} · {seen}", device.kind.label())
}

/// The link as a QR code, dark on light whatever the theme, so phones read it.
fn render_qr_code(text: &str) -> AnyElement {
    let Some(code) = QrCode::encode_text(text, QrCodeEcc::Medium).log_err() else {
        return gpui::Empty.into_any_element();
    };
    let light: Hsla = gpui::rgb(0xe6e9ee).into();
    let dark: Hsla = gpui::rgb(0x1b1f26).into();
    div()
        .debug_selector(|| "sharing-qr".into())
        .flex_none()
        .size(QR_SIZE)
        .rounded_md()
        .bg(light)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let modules = code.size() + 2 * QR_QUIET_MODULES;
                    let module = bounds.size.width / modules as f32;
                    for y in 0..code.size() {
                        // One quad for each run of dark modules along a row.
                        let mut x = 0;
                        while x < code.size() {
                            if !code.get_module(x, y) {
                                x += 1;
                                continue;
                            }
                            let start = x;
                            while x < code.size() && code.get_module(x, y) {
                                x += 1;
                            }
                            let origin = point(
                                bounds.origin.x + module * (start + QR_QUIET_MODULES) as f32,
                                bounds.origin.y + module * (y + QR_QUIET_MODULES) as f32,
                            );
                            window.paint_quad(fill(
                                gpui::Bounds::new(
                                    origin,
                                    size(module * (x - start) as f32, module),
                                ),
                                dark,
                            ));
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

mod https_exit;
mod machines_using;
mod tailscale;
#[cfg(test)]
mod tests;
