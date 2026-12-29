//! Sharing's Agent HTTPS exit (design/account-sync, topics 5 A and 9 A): a switch under
//! Connect to this machine, off by default, saying where it listens, with the vendors' hosts on hover. The machines given a credential
//! for it are in Sharing's one list of machines using this one (`machines_using`).

use agentz_protocol::https_exit::{EXIT_HOSTS, ExitStatus};
use agentz_protocol::network::{DeviceRoute, NetworkStatus};
use gpui::{AnyElement, Context, Entity};
use ui::{Tooltip, prelude::*};

use super::{SharingPart, network_switch};
use crate::server_client::ServerClient;
use crate::settings_page::SettingsPage;
use crate::settings_page::rows::render_row_with_details;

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
        let description = format!(
            "Let my other machines' agents reach Claude, Codex, Devin and Antigravity through \
             {label}."
        );
        let line = if let Some(error) = self.sharing_page.error_in(SharingPart::HttpsExit) {
            Some((error.to_string(), Color::Error))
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
        let control = network_switch(
            &cx.entity().downgrade(),
            client,
            settings,
            SharingPart::HttpsExit,
            "sharing-https-exit",
            settings.https_exit,
            |settings, on| settings.https_exit = on,
        );
        render_row_with_details("Agent HTTPS exit", description, details, control, cx)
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
                DeviceRoute::Relay => "Relay",
                DeviceRoute::ThisNetwork | DeviceRoute::ThisMachine => "this network",
            };
            format!("{} ({route})", address.address)
        })
        .collect();
    format!("On {}", crate::names::join_names(&addresses))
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
