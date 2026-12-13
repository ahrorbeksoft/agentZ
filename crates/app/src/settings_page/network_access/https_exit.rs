//! Sharing's Agent HTTPS exit (design/account-sync, topics 5 A and 9 A): a fourth switch under
//! Network access, off by default and greyed while This network and Tailscale are both off,
//! saying where it listens, with the vendors' hosts on hover; and "Your machines using <this
//! machine>", each machine given a credential for it with the accounts that went through it
//! and when, with Revoke.
//!
//! The account sync round adds the accounts synced to each machine to the same list, and its
//! Revoke stops those too; this builds the exit's part.

use std::time::{Duration, UNIX_EPOCH};

use agentz_protocol::https_exit::{EXIT_HOSTS, ExitMachine, ExitStatus};
use agentz_protocol::network::{DeviceRoute, NetworkRequest, NetworkStatus};
use gpui::{AnyElement, Context, Entity};
use ui::{Tooltip, prelude::*};

use super::{network_switch, set_network};
use crate::server_client::ServerClient;
use crate::settings_page::SettingsPage;
use crate::settings_page::rows::{render_row_with_details, render_section};
use crate::sidebar::format_relative_time;

impl SettingsPage {
    /// The Agent HTTPS exit's switch, for Network access's section.
    pub(super) fn render_https_exit_row(
        &self,
        client: &Entity<ServerClient>,
        status: &NetworkStatus,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings = status.settings;
        let label = self.machines.read(cx).label(self.agents_machine, cx);
        let can_listen = settings.this_network || settings.tailscale;
        let description = format!(
            "Let my other machines’ agents reach Claude, Codex, Devin and Antigravity through \
             {label}."
        );
        let line = if !can_listen {
            Some((
                "Turn on This network or Tailscale first.".to_string(),
                Color::Muted,
            ))
        } else if let Some(error) = &status.exit.error {
            Some((error.clone(), Color::Error))
        } else if settings.https_exit {
            Some((listening_line(&status.exit), Color::Muted))
        } else {
            None
        };
        let details = line.map(|(text, color)| {
            div()
                .id("sharing-exit-line")
                .debug_selector(|| "sharing-exit-line".into())
                .child(Label::new(text).size(LabelSize::Small).color(color))
                .tooltip(Tooltip::element(|_, _| render_hosts()))
                .into_any_element()
        });
        // Turning it off never needs the others; turning it on does.
        let control = if can_listen || settings.https_exit {
            network_switch(
                &cx.entity().downgrade(),
                client,
                settings,
                "sharing-https-exit",
                settings.https_exit,
                |settings, on| settings.https_exit = on,
            )
        } else {
            div()
                .debug_selector(|| "sharing-https-exit".into())
                .child(
                    ui::Switch::new("sharing-https-exit", ui::ToggleState::Unselected)
                        .disabled(true),
                )
                .into_any_element()
        };
        render_row_with_details("Agent HTTPS exit", description, details, control, cx)
    }

    /// The machines given a credential for the exit, with Revoke; nothing while there are none
    /// and it's off.
    pub(super) fn render_exit_machines(
        &self,
        client: &Entity<ServerClient>,
        status: &NetworkStatus,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let machines = &status.exit.machines;
        if machines.is_empty() && !status.settings.https_exit {
            return None;
        }
        let label = self.machines.read(cx).label(self.agents_machine, cx);
        let rows = if machines.is_empty() {
            vec![
                h_flex()
                    .px_4()
                    .py_3()
                    .child(
                        Label::new("No machines yet. Pick this one as an account’s Network exit.")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            ]
        } else {
            machines
                .iter()
                .enumerate()
                .map(|(index, machine)| render_exit_machine(client, index, machine, cx))
                .collect()
        };
        Some(render_section(
            format!("Your machines using {label}"),
            rows,
            cx,
        ))
    }
}

/// "On 100.88.0.4:7401 (Tailscale) and 192.168.1.20:7401 (this network)".
fn listening_line(exit: &ExitStatus) -> String {
    if exit.listening.is_empty() {
        return "Starting…".into();
    }
    let addresses: Vec<String> = exit
        .listening
        .iter()
        .map(|address| {
            let route = match address.route {
                DeviceRoute::Tailscale => "Tailscale",
                DeviceRoute::ThisNetwork | DeviceRoute::ThisMachine => "this network",
            };
            format!("{} ({route})", address.address)
        })
        .collect();
    let joined = match addresses.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => addresses.join(""),
    };
    format!("On {joined}")
}

/// The hosts the exit lets through, per agent (topic 9 A).
fn render_hosts() -> AnyElement {
    v_flex()
        .w(px(360.))
        .gap_1p5()
        .child(
            Label::new("Only these hosts, on port 443:")
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .children(EXIT_HOSTS.iter().map(|(agent, hosts)| {
            v_flex()
                .child(Label::new(*agent).size(LabelSize::Small))
                .child(
                    Label::new(hosts.join(", "))
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
        }))
        .into_any_element()
}

fn render_exit_machine(
    client: &Entity<ServerClient>,
    index: usize,
    machine: &ExitMachine,
    cx: &mut Context<SettingsPage>,
) -> AnyElement {
    let machine_id = machine.machine_id.clone();
    let page = cx.entity().downgrade();
    let client = client.clone();
    h_flex()
        .debug_selector(move || format!("sharing-exit-machine-{index}"))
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
                        .child(
                            Icon::new(IconName::Server)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(Label::new(machine.name.clone())),
                )
                .child(
                    Label::new(exit_machine_line(machine, crate::clock::now()))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
        )
        .child(
            div()
                .debug_selector(move || format!("sharing-exit-revoke-{index}"))
                .child(
                    Button::new(("sharing-exit-revoke", index), "Revoke")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .on_click(move |_, _, cx| {
                            set_network(
                                &page,
                                &client,
                                NetworkRequest::RevokeExit(machine_id.clone()),
                                cx,
                            )
                        }),
                ),
        )
        .into_any_element()
}

/// "Claude Agent · Work (exits here) · used 2m ago", or "Not used yet".
pub(super) fn exit_machine_line(machine: &ExitMachine, now: std::time::SystemTime) -> String {
    let accounts: Vec<String> = machine
        .accounts
        .iter()
        .map(|account| format!("{} (exits here)", account.label))
        .collect();
    let used = match machine.last_used {
        Some(last_used) => {
            let last_used = UNIX_EPOCH + Duration::from_millis(last_used);
            match format_relative_time(last_used, now).as_str() {
                "now" => "used now".to_string(),
                ago => format!("used {ago} ago"),
            }
        }
        None => "Not used yet".to_string(),
    };
    if accounts.is_empty() {
        used
    } else {
        format!("{} · {used}", accounts.join(" · "))
    }
}
