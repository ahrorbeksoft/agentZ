//! Sharing's Tailscale parts (round topics 6 A and 3 C): the Tailscale switch with who it runs
//! as here, the address `tailscale serve` gives browsers, and Trust my Tailscale account. Where
//! Tailscale isn't installed, signed in or running, or the tailnet lacks MagicDNS or HTTPS
//! certificates, the rows say so with a link to fix it.

use agentz_protocol::network::{
    TAILSCALE_DNS_ADMIN_URL as DNS_ADMIN_URL, TAILSCALE_INSTALL_URL as INSTALL_URL,
};
use agentz_protocol::network::{TailscaleState, TailscaleStatus};
use gpui::{AnyElement, App, ClipboardItem};
use ui::{Tooltip, prelude::*};

/// The Tailscale row's description, and the line under it.
pub(super) fn tailscale_lines(status: &TailscaleStatus, cx: &App) -> (String, AnyElement) {
    match status.state {
        TailscaleState::Running => {
            let copy_address = status.dns_name.clone().or_else(|| status.address.clone());
            let name = copy_address.clone().unwrap_or_else(|| "the tailnet".into());
            let signed_in = match &status.login {
                Some(login) => format!("Signed in as {login} · {name}"),
                None => name,
            };
            let line = h_flex()
                .debug_selector(|| "sharing-tailscale-signed-in".into())
                .gap_1p5()
                .child(
                    div()
                        .size(px(7.))
                        .flex_none()
                        .rounded_full()
                        .bg(cx.theme().status().success),
                )
                .child(
                    Label::new(signed_in)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .when_some(copy_address, |row, address| {
                    row.child(copy_button(
                        "sharing-copy-tailscale-address",
                        address,
                        "Copy Tailscale Address",
                    ))
                })
                .into_any_element();
            (String::new(), line)
        }
        TailscaleState::Stopped => (
            "Tailscale is installed here but isn't running. Start it to listen on your \
             tailnet."
                .into(),
            gpui::Empty.into_any_element(),
        ),
        TailscaleState::SignedOut => (
            "Tailscale isn't signed in here. Sign in to listen on your tailnet.".into(),
            link("sharing-tailscale-install", "Get Tailscale", INSTALL_URL),
        ),
        TailscaleState::NotInstalled => (
            "Tailscale isn't installed here. Install it to reach this machine from anywhere."
                .into(),
            link("sharing-tailscale-install", "Get Tailscale", INSTALL_URL),
        ),
    }
}

/// The line under Browsers once they're on: the address `tailscale serve` gives them, or why
/// it can't.
pub(super) fn browsers_line(status: &TailscaleStatus, browsers: bool) -> Option<AnyElement> {
    if !browsers {
        return None;
    }
    if let Some(error) = &status.serve_error {
        return Some(
            Label::new(format!("`tailscale serve` failed: {error}"))
                .size(LabelSize::Small)
                .color(Color::Error)
                .into_any_element(),
        );
    }
    if let Some(url) = &status.serve_url {
        let host = url.trim_start_matches("https://").to_string();
        return Some(
            h_flex()
                .debug_selector(|| "sharing-serve-url".into())
                .gap_1p5()
                .child(
                    Icon::new(IconName::Lock)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(format!("{url}, served by `tailscale serve`"))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(copy_button(
                    "sharing-copy-serve-url",
                    host,
                    "Copy Tailscale Address",
                ))
                .into_any_element(),
        );
    }
    match status.state {
        TailscaleState::Running if !status.magic_dns || !status.https => Some(
            v_flex()
                .debug_selector(|| "sharing-serve-needs-https".into())
                .items_start()
                .gap_1()
                .child(
                    Label::new(
                        "Browsers need MagicDNS and HTTPS certificates on in your tailnet's \
                         DNS settings.",
                    )
                    .size(LabelSize::Small)
                    .color(Color::Warning),
                )
                .child(link("sharing-tailscale-dns", "DNS Settings", DNS_ADMIN_URL))
                .into_any_element(),
        ),
        TailscaleState::Running => None,
        _ => Some(
            v_flex()
                .items_start()
                .gap_1()
                .child(
                    Label::new(
                        "Browsers reach agentZ through Tailscale, which isn't running here.",
                    )
                    .size(LabelSize::Small)
                    .color(Color::Muted),
                )
                .child(link(
                    "sharing-browsers-install",
                    "Get Tailscale",
                    INSTALL_URL,
                ))
                .into_any_element(),
        ),
    }
}

/// Trust my Tailscale account's description.
pub(super) fn trust_description(status: &TailscaleStatus) -> String {
    match &status.login {
        Some(login) => {
            format!("Devices signed in to Tailscale as {login} connect without a code.")
        }
        None => {
            "Devices signed in to Tailscale as this machine's user connect without a code.".into()
        }
    }
}

fn copy_button(id: &'static str, text: String, tooltip: &'static str) -> AnyElement {
    div()
        .debug_selector(move || id.to_string())
        .child(
            IconButton::new(id, IconName::Copy)
                .icon_size(IconSize::XSmall)
                .icon_color(Color::Muted)
                .tooltip(Tooltip::text(tooltip))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                }),
        )
        .into_any_element()
}

fn link(id: &'static str, label: &'static str, url: &'static str) -> AnyElement {
    div()
        .debug_selector(move || id.to_string())
        .child(
            Button::new(id, label)
                .style(ButtonStyle::Subtle)
                .label_size(LabelSize::Small)
                .end_icon(
                    Icon::new(IconName::ArrowUpRight)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                )
                .on_click(move |_, _, cx| cx.open_url(url)),
        )
        .into_any_element()
}
