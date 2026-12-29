//! Settings › Machines' routes and Found (design/network-access, round topics 1 A and 2 A):
//! a machine's line names the route it's connected over and its round trip ("This network
//! 192.168.1.40 · 3 ms"), its routes open under its row ([`list`], `design/connections`), and Found
//! lists the servers seen on this network or the tailnet that aren't added, each with where,
//! its version and Add, which pairs with a code.

use std::time::Duration;

use agentz_client::routes::{Route, RouteKind};
use gpui::{AnyElement, App, Context, Entity};
use ui::prelude::*;

use super::rows::{render_row_description, render_rows, render_section_title};
use super::{SettingsPage, SettingsPageEvent};
use crate::discovery::FoundMachine;
use crate::machines::MachineId;
use crate::server_client::{RouteStatus, ServerClient, route_icon};

/// "3 ms", or "<1 ms" on this machine's own network.
pub(super) fn round_trip_text(round_trip: Duration) -> String {
    let milliseconds = round_trip.as_millis();
    if milliseconds == 0 {
        "<1 ms".to_string()
    } else {
        format!("{milliseconds} ms")
    }
}

/// A route as the mock names it: its icon, its kind, where in the code font, its round trip,
/// and "Not reachable" when it didn't answer.
pub(super) fn render_route(
    route: &Route,
    round_trip: Option<Duration>,
    answers: Option<bool>,
    color: Color,
    cx: &App,
) -> AnyElement {
    let label = match route.kind {
        RouteKind::Local => "Local",
        kind => kind.label(),
    };
    // Its address truncates where the row is narrow, so what follows it stays whole.
    h_flex()
        .min_w_0()
        .gap_1()
        .child(
            Icon::new(route_icon(route.kind))
                .size(IconSize::XSmall)
                .color(color),
        )
        .child(Label::new(label).size(LabelSize::Small).color(color))
        .when(!route.shown.is_empty(), |line| {
            line.child(
                Label::new(route.shown.clone())
                    .size(LabelSize::Small)
                    .color(Color::Placeholder)
                    .buffer_font(cx)
                    .truncate(),
            )
        })
        .when_some(round_trip, |line, round_trip| {
            line.child(
                Label::new(format!("· {}", round_trip_text(round_trip)))
                    .size(LabelSize::Small)
                    .color(color),
            )
        })
        .when(answers == Some(false), |line| {
            line.child(Label::new("·").size(LabelSize::Small).color(color))
                .child(
                    Label::new("Not reachable")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
        })
        .into_any_element()
}

/// The route a machine's line names: the one in use, else (offline) SSH's or the first.
pub(super) fn shown_route(routes: &[RouteStatus]) -> Option<&RouteStatus> {
    routes
        .iter()
        .find(|status| status.in_use)
        .or_else(|| {
            routes
                .iter()
                .find(|status| status.route.kind == RouteKind::Ssh)
        })
        .or_else(|| routes.first())
}

/// The machine's route in its line; every route is listed under the row once "4 routes" is
/// clicked (`design/connections`, topic 1 A).
pub(super) fn render_route_part(
    machine: MachineId,
    client: Option<&Entity<ServerClient>>,
    cx: &App,
) -> Option<AnyElement> {
    let routes = client?.read(cx).routes();
    let shown = shown_route(&routes)?.clone();
    let round_trip = shown
        .round_trip
        .filter(|_| shown.in_use && shown.route.kind != RouteKind::Local);
    let slug = machine.slug();
    Some(
        // It truncates before the status and the routes button after it do.
        div()
            .debug_selector(move || format!("machine-route-{slug}"))
            .min_w_0()
            .overflow_hidden()
            .child(render_route(
                &shown.route,
                round_trip,
                None,
                Color::Muted,
                cx,
            ))
            .into_any_element(),
    )
}

impl SettingsPage {
    /// Pair with the machine's code on a route this Mac has no token for, while it's offline
    /// (`design/connections`, topic 10 B): asks who answers there, then pairs as Found's Add
    /// does.
    fn pair_with_code(&mut self, route: Route, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        {
            let address = route.address.clone();
            let probe = reqwest_client::runtime()
                .spawn(async move { agentz_client::network::probe(&address, None).await });
            cx.spawn(async move |this, cx| {
                let (identity, fingerprint) = probe.await??;
                this.update(cx, |_, cx| {
                    cx.emit(SettingsPageEvent::PairMachine(FoundMachine {
                        identity,
                        fingerprint,
                        routes: vec![route],
                    }))
                })
            })
            .detach_and_log_err(cx);
        }
        // A browser pairs only from Add Machine.
        #[cfg(target_family = "wasm")]
        {
            log::warn!(
                "pairing at {} needs Add Machine in a browser",
                route.address
            );
            cx.notify();
        }
    }

    /// Found: the servers seen that aren't added, with a note under them; nothing while none
    /// are.
    pub(super) fn render_found(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        #[cfg(not(target_family = "wasm"))]
        crate::discovery::Discovery::shown(cx);
        let found = self.machines.read(cx).found().to_vec();
        if found.is_empty() {
            return None;
        }
        let count = found.len();
        let rows = found
            .iter()
            .enumerate()
            .map(|(index, machine)| self.render_found_row(index, machine, cx))
            .collect();
        Some(
            v_flex()
                .debug_selector(|| "machines-found".into())
                .gap_2p5()
                .child(
                    h_flex()
                        .min_h(rems(1.25))
                        .gap_1p5()
                        .child(render_section_title("Found"))
                        .child(
                            div()
                                .px_1p5()
                                .rounded_sm()
                                .bg(cx.theme().colors().element_hover)
                                .child(
                                    Label::new(count.to_string())
                                        .size(LabelSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        ),
                )
                .child(render_rows(rows, cx))
                .child(render_row_description(
                    "Servers on this network, and on your tailnet when Tailscale runs on this \
                     Mac.",
                ))
                .into_any_element(),
        )
    }

    /// A found server: its icon and name, where it was found and its version, and Add.
    fn render_found_row(
        &self,
        index: usize,
        machine: &FoundMachine,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let route = machine
            .routes
            .first()
            .map(|route| render_route(route, None, None, Color::Muted, cx));
        let found = machine.clone();
        h_flex()
            .debug_selector(move || format!("machines-found-{index}"))
            .px_4()
            .py_2p5()
            .gap_3()
            .child(
                div()
                    .size(rems(1.5))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Server)
                            .size(IconSize::Medium)
                            .color(Color::Muted),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(machine.name()).truncate())
                    .child(
                        h_flex().min_w_0().gap_1().children(route).child(
                            Label::new(format!("· agentZ {}", machine.identity.version))
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("machines-found-add-{index}"))
                    .child(
                        Button::new(("machines-found-add", index), "Add")
                            .style(ButtonStyle::Subtle)
                            .label_size(LabelSize::Small)
                            .start_icon(
                                Icon::new(IconName::Plus)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(SettingsPageEvent::PairMachine(found.clone()))
                            })),
                    ),
            )
            .into_any_element()
    }
}

mod list;
mod order;
#[cfg(test)]
mod tests;
