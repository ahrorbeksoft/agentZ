//! Settings › Sharing (design/network-access, topic 4 B): a machine's network access, set
//! through requests to that machine's server, so a headless one is set from this Mac. Under
//! the machine picker, as Skills and Storage have it: how the machine is reached (This network and
//! Tailscale, which are always on, and Cloud Relay), Who can connect with Show Code (the
//! code, the link and its QR code, topic 10 A), and the devices let in, each with Revoke. The Tailscale parts are in `tailscale`, and the Agent HTTPS
//! exit's switch and the machines using it in `https_exit`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentz_protocol::network::{
    Device, DeviceId, DeviceKind, NetworkRequest, NetworkResponse, NetworkSettings, NetworkStatus,
    PairingOffer,
};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, Hsla, Window, canvas, fill, point, size,
};
use qrcodegen::{QrCode, QrCodeEcc};
use ui::{Switch, ToggleState, Tooltip, prelude::*};
use util::ResultExt as _;

use super::header::PageHeader;
use super::rows::{render_empty_row, render_row_with_details, render_row_with_status};
use super::search::{always_kept, is_only_matching, wrap_section};
use super::skills::render_error;
use super::{SettingsPage, SettingsPageEvent, account_tag, render_section};
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::code_boxes;
use crate::machines::MachineId;
use crate::quick_loading::loading_line;
use crate::server_client::ServerClient;
use crate::settings_page::rows::row_button;
use crate::times::format_ago;
use crate::user_account::UserAccountStore;

/// The QR code's side, with its quiet zone.
const QR_SIZE: Pixels = px(112.);
/// The quiet zone around it, in modules.
const QR_QUIET_MODULES: i32 = 2;

/// What Settings › Sharing remembers while it's open.
#[derive(Default)]
pub(super) struct SharingPage {
    /// The machine whose server was told the page shows it.
    pub(super) watched: Option<MachineId>,
    /// Show Code's open code, on the machine it's for.
    offer: Option<(MachineId, PairingOffer)>,
    /// Waits for a device to use it.
    waiting: Option<gpui::Task<()>>,
    /// The device that used the last code.
    paired: Option<(MachineId, SharedString)>,
    /// Which of the machine's devices this one is, and the devices it had as that was read.
    own_device: Option<DeviceId>,
    own_device_among: Option<(MachineId, Vec<DeviceId>)>,
    _reading_own_device: Option<gpui::Task<()>>,
    /// Why the last change failed, and which part of the page it was made in, which says so.
    error: Option<(SharingPart, SharedString)>,
}

/// The parts of the page a change is made in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SharingPart {
    CloudRelay,
    HttpsExit,
    ConnectedApps,
    Pairing,
    Devices,
    Machines,
}

impl SharingPage {
    pub(super) fn clear_error(&mut self) {
        self.error = None;
    }

    /// Notes how a change in `part` went.
    fn finished(&mut self, part: SharingPart, error: Option<anyhow::Error>) {
        self.error = error.map(|error| (part, format!("{error:#}").into()));
    }

    fn error_in(&self, part: SharingPart) -> Option<SharedString> {
        self.error
            .as_ref()
            .filter(|(failed, _)| *failed == part)
            .map(|(_, error)| error.clone())
    }
}

impl SettingsPage {
    /// Has the machine the page shows send its status, and no other: as the page opens,
    /// switches machines and closes. A code shown for another machine is withdrawn.
    pub(super) fn sync_network_watch(&mut self, cx: &mut Context<Self>) {
        let shown = (self.section == super::Section::Sharing).then_some(self.agents_machine);
        self.sync_own_device(shown, cx);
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
        // Whether there's a switch for connected apps, which the account's server says.
        if shown.is_some()
            && let Some(account) = UserAccountStore::try_global(cx)
        {
            account.update(cx, |account, cx| account.learn_connected_apps(cx));
        }
        if let Some(client) = shown.and_then(|machine| self.machines.read(cx).client(machine, cx)) {
            client.update(cx, |client, cx| client.watch_network(true, cx));
        }
    }

    /// Finds this device among those of the machine shown, again whenever they change: it may
    /// have just been let in.
    fn sync_own_device(&mut self, shown: Option<MachineId>, cx: &mut Context<Self>) {
        let client = shown.and_then(|machine| self.machines.read(cx).client(machine, cx));
        let among = shown.zip(client.as_ref()).map(|(machine, client)| {
            let devices = client.read(cx).network().map(|status| &status.devices);
            let ids = devices
                .into_iter()
                .flatten()
                .map(|device| device.id.clone());
            (machine, ids.collect::<Vec<_>>())
        });
        if among == self.sharing_page.own_device_among {
            return;
        }
        self.sharing_page.own_device = None;
        self.sharing_page.own_device_among = among;
        self.sharing_page._reading_own_device = client.map(|client| {
            let own_device = client.read(cx).own_device(cx);
            cx.spawn(async move |this, cx| {
                let own_device = own_device.await;
                this.update(cx, |this, cx| {
                    this.sharing_page.own_device = own_device;
                    cx.notify();
                })
                .ok();
            })
        });
    }

    pub(super) fn unwatch_network(&self, machine: Option<MachineId>, cx: &mut App) {
        if let Some(client) = machine.and_then(|machine| self.machines.read(cx).client(machine, cx))
        {
            client.update(cx, |client, cx| client.watch_network(false, cx));
        }
    }

    pub(super) fn sharing_header(&self, window: &mut Window, cx: &mut Context<Self>) -> PageHeader {
        PageHeader::new("Sharing").actions(self.has_multiple_machines(cx).then(|| {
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
        let status = status.filter(|_| client.read(cx).is_online()).or_else(|| {
            // It's asked for only while the page shows; its settings are there to be found.
            is_only_matching(cx).then(NetworkStatus::default)
        });
        let Some(status) = status else {
            let line = if client.read(cx).is_online() {
                loading_line(format!("Asking {label} how it's reached…"))
                    .label_size(LabelSize::Default)
                    .into_any_element()
            } else {
                Label::new(format!("{label} isn't connected."))
                    .color(Color::Muted)
                    .into_any_element()
            };
            return vec![always_kept(
                div()
                    .debug_selector(|| "sharing-unavailable".into())
                    .child(line)
                    .into_any_element(),
                cx,
            )];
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
        let addresses = if status.addresses.is_empty() {
            "this network's addresses".to_string()
        } else {
            status.addresses.join(", ")
        };
        let this_network = match status.port {
            Some(port) => {
                format!("Listening on {addresses}, port {port}, and announced over Bonjour.")
            }
            None => format!("Starting listener on {addresses}…"),
        };
        let (tailscale, tailscale_line) = tailscale::tailscale_lines(&status.tailscale, cx);
        let browsers_line = tailscale::browsers_line(&status.tailscale);
        let tailscale_details = if let Some(browsers_line) = browsers_line {
            v_flex()
                .gap_1p5()
                .child(tailscale_line)
                .child(browsers_line)
                .into_any_element()
        } else {
            tailscale_line
        };
        let error = status
            .error
            .clone()
            .map(|error| (SharedString::from(error), Color::Error));
        render_section(
            "Connect to this machine",
            [
                Some(render_row_with_status(
                    "This network",
                    this_network,
                    error,
                    gpui::Empty.into_any_element(),
                    cx,
                )),
                Some(render_row_with_details(
                    "Tailscale",
                    tailscale,
                    Some(tailscale_details),
                    gpui::Empty.into_any_element(),
                    cx,
                )),
                Some(self.render_cloud_relay_row(client, status, cx)),
                self.render_connected_apps_row(client, status, cx),
                Some(self.render_https_exit_row(client, status, cx)),
            ]
            .into_iter()
            .flatten()
            .collect(),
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
        // At `tailscale serve`'s address, the agent.1lc.uz link and QR code work in both apps
        // and browsers. Cloud Relay takes no codes, only the account's own devices.
        let browsers = status.tailscale.serve_url.is_some();
        let show_code = row_button("sharing-pair", "Show Code")
            .disabled(!listening)
            .when(!listening, |button| {
                button.tooltip(Tooltip::text("Waiting for the server to start listening."))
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
        let failed = self
            .sharing_page
            .error_in(SharingPart::Pairing)
            .map(|error| (error, Color::Error));
        let mut rows = vec![render_row_with_status(
            "Pair with a code",
            "Shows a code and a link for a phone, browser or another computer. Devices on your \
             Tailscale account or SSH connect by themselves.",
            failed.or(paired),
            div()
                .debug_selector(|| "sharing-pair".into())
                .child(show_code)
                .into_any_element(),
            cx,
        )];
        if let Some((_, offer)) = self
            .sharing_page
            .offer
            .as_ref()
            .filter(|(offered_on, _)| *offered_on == machine)
        {
            rows.push(self.render_offer(client, offer, cx));
        }
        render_section("Pair a device", rows, cx)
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
            "Enter the address and code in agentZ on another device. Enable Tailscale HTTPS to \
             also pair a browser at agent.1lc.uz. Works once, for 10 minutes."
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
                            .gap(px(10.))
                            .child(code_boxes(&offer.spaced_code(), cx))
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
            vec![render_empty_row("No devices yet.")]
        } else {
            status
                .devices
                .iter()
                .enumerate()
                .map(|(index, device)| self.render_device(client, index, device, cx))
                .collect()
        };
        self.with_error(
            SharingPart::Devices,
            render_section("Devices with access", rows, cx),
        )
    }

    /// A list of the page's, with why a change in it failed under it.
    fn with_error(&self, part: SharingPart, section: AnyElement) -> AnyElement {
        let Some(error) = self.sharing_page.error_in(part) else {
            return section;
        };
        wrap_section(section, |section| {
            v_flex()
                .gap_2()
                .child(section)
                .child(render_error(error, "sharing-error"))
                .into_any_element()
        })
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
        let is_this_device = self.sharing_page.own_device.as_ref() == Some(&id);
        let this_device = is_this_device.then(|| {
            account_tag("This device", Color::Accent, cx)
                .debug_selector(move || format!("sharing-this-device-{index}"))
        });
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
                            .min_w_0()
                            .gap_1p5()
                            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                            .child(
                                div()
                                    .min_w_0()
                                    .child(Label::new(device.name.clone()).truncate()),
                            )
                            .children(this_device),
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
                        row_button(("sharing-revoke", index), "Revoke").on_click(cx.listener(
                            move |_, _, _, cx| {
                                let page = cx.entity().downgrade();
                                let (client, id) = (client.clone(), id.clone());
                                let label = client.read(cx).label().clone();
                                let revoke = move |cx: &mut App| {
                                    set_network(
                                        &page,
                                        &client,
                                        SharingPart::Devices,
                                        NetworkRequest::Revoke(id.clone()),
                                        cx,
                                    )
                                };
                                if is_this_device {
                                    cx.emit(SettingsPageEvent::Confirm(
                                        ConfirmRequest::revoke_this_device(&label, move |_, cx| {
                                            revoke(cx)
                                        }),
                                    ));
                                } else {
                                    revoke(cx);
                                }
                            },
                        )),
                    ),
            )
            .into_any_element()
    }

    /// Show Code: a new code, shown until a device uses it, it expires or it's withdrawn.
    fn pair_device(
        &mut self,
        machine: MachineId,
        client: Entity<ServerClient>,
        browsers: bool,
        cx: &mut Context<Self>,
    ) {
        self.sharing_page.paired = None;
        self.sharing_page.error = None;
        let created = client.read(cx).network_request(
            NetworkRequest::CreatePairing {
                browsers,
                tailscale: false,
            },
            cx,
        );
        self.sharing_page.waiting = Some(cx.spawn(async move |this, cx| {
            let offer = match created.await {
                Ok(NetworkResponse::Pairing(offer)) => offer,
                Ok(response) => {
                    log::error!("expected a pairing code, got {response:?}");
                    return;
                }
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.sharing_page
                            .finished(SharingPart::Pairing, Some(error));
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
                    Err(error) => this
                        .sharing_page
                        .finished(SharingPart::Pairing, Some(error)),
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
    part: SharingPart,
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
            set_network(&page, &client, part, NetworkRequest::Set(settings), cx);
        }))
        .into_any_element()
}

/// Sends a change made in `part`, which shows why it failed if it did.
fn set_network(
    page: &gpui::WeakEntity<SettingsPage>,
    client: &Entity<ServerClient>,
    part: SharingPart,
    request: NetworkRequest,
    cx: &mut App,
) {
    let response = client.read(cx).network_request(request, cx);
    let page = page.clone();
    cx.spawn(async move |cx| {
        let error = response.await.err();
        page.update(cx, |page, cx| {
            page.sharing_page.finished(part, error);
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
        format_ago(last_seen, now)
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

mod connected_apps;
mod https_exit;
mod machines_using;
mod relay;
mod tailscale;
#[cfg(test)]
mod tests;
