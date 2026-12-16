//! A machine's routes under its row in Settings › Machines (`design/connections`): opened
//! from "4 routes" in its line (topic 1 A), one line each in the order they're tried, with
//! In use, the round trip or why it didn't answer and when it was tried (2 A). A grip drags a
//! route's kind to reorder (3 C and 4 B), Use Only This holds the connection on one route
//! (3 C), a switch turns one off (8 B), and Pair fixes one this Mac has no token for (10 B).
//! Under them: Check Now, Reconnect, and the last route changes (10 A, E and D).

use std::time::Duration;

use agentz_client::routes::{Route, RouteKind};
use gpui::{AnyElement, App, ClickEvent, Context, Entity, Render, Window};
use ui::{Switch, Tooltip, prelude::*};
use web_time::SystemTime;

use super::{render_route, round_trip_text};
use crate::app_settings::SavedRoute;
use crate::machines::MachineId;
use crate::server_client::{RouteSource, RouteStatus, ServerClient, route_icon};
use crate::settings_page::SettingsPage;

/// A route's kind while it's dragged to a new place in an order; `machine` is `None` for the
/// order every machine follows.
#[derive(Clone)]
pub(in crate::settings_page) struct DraggedRouteKind {
    pub(in crate::settings_page) machine: Option<u64>,
    pub(in crate::settings_page) kind: RouteKind,
}

/// What follows the pointer while a route's kind is dragged.
pub(in crate::settings_page) struct DraggedRouteKindView {
    pub(in crate::settings_page) kind: RouteKind,
}

impl Render for DraggedRouteKindView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_1p5()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().colors().border)
            .bg(cx.theme().colors().elevated_surface_background)
            .shadow_md()
            .child(
                Icon::new(IconName::GripVertical)
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(Icon::new(route_icon(self.kind)).size(IconSize::XSmall))
            .child(Label::new(self.kind.label()).size(LabelSize::Small))
    }
}

/// "12s ago", "3m ago", for when a route was tried.
fn tried_ago(tried_at: SystemTime) -> String {
    let seconds = tried_at.elapsed().unwrap_or(Duration::ZERO).as_secs();
    match seconds {
        0..5 => "just now".to_string(),
        5..60 => format!("{seconds}s ago"),
        60..3600 => format!("{}m ago", seconds / 60),
        _ => format!("{}h ago", seconds / 3600),
    }
}

/// "14:02", the local time of a route change.
fn clock_time(at: SystemTime) -> String {
    let since_epoch = at
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    chrono::DateTime::from_timestamp(since_epoch.as_secs() as i64, 0)
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// What a route's line says at its right: its round trip, or one word for why not.
fn route_state(status: &RouteStatus) -> (String, Color) {
    if status.is_off {
        return ("Off".into(), Color::Placeholder);
    }
    if status.needs_pairing {
        return ("Not paired".into(), Color::Warning);
    }
    match status.answers {
        None => ("Not tried".into(), Color::Placeholder),
        Some(false) => ("Not reachable".into(), Color::Placeholder),
        Some(true) => (
            status
                .round_trip
                .map(round_trip_text)
                .unwrap_or_else(|| "Answers".into()),
            Color::Muted,
        ),
    }
}

impl SettingsPage {
    /// "4 routes" at the end of a machine's line, which opens its routes under the row.
    pub(in crate::settings_page) fn render_routes_button(
        &self,
        machine: MachineId,
        count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.open_routes.contains(&machine);
        let label = if count == 1 {
            "1 route".to_string()
        } else {
            format!("{count} routes")
        };
        let slug = machine.slug();
        let selector = format!("machine-routes-button-{slug}");
        let button = Button::new(SharedString::from(format!("machine-routes-{slug}")), label)
            .style(ButtonStyle::Subtle)
            .label_size(LabelSize::Small)
            .color(Color::Muted)
            .toggle_state(open)
            .end_icon(
                Icon::new(if open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .size(IconSize::XSmall)
                .color(Color::Muted),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.open_routes.remove(&machine) {
                    this.open_routes.insert(machine);
                }
                cx.notify();
            }));
        div()
            .debug_selector(move || selector)
            .flex_none()
            .child(button)
            .into_any_element()
    }

    /// The machine's routes, under its row while open.
    pub(in crate::settings_page) fn render_routes_list(
        &self,
        id: u64,
        client: &Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machine = MachineId::Remote(id);
        let (routes, has_own_order, changes, is_online) = {
            let client = client.read(cx);
            (
                client.routes(),
                client.has_own_route_order(),
                client.route_changes(),
                client.is_online(),
            )
        };
        let any_pinned = routes.iter().any(|status| status.is_pinned);
        let head = has_own_order.then(|| {
            h_flex()
                .px_2()
                .pb_1()
                .gap_1()
                .child(
                    div()
                        .px_1p5()
                        .rounded_sm()
                        .bg(cx.theme().colors().element_selected)
                        .child(
                            Label::new("Own order")
                                .size(LabelSize::XSmall)
                                .color(Color::Accent),
                        ),
                )
                .child(div().flex_1())
                .child(
                    Button::new(("machine-routes-reset", id as usize), "Reset")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::XSmall)
                        .color(Color::Muted)
                        .tooltip(Tooltip::text("Follow the order every machine follows"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.update_machine(
                                id,
                                |profile| {
                                    profile.route_order = None;
                                    profile.pinned_route = None;
                                },
                                cx,
                            )
                        })),
                )
        });
        let rows: Vec<AnyElement> = routes
            .iter()
            .enumerate()
            .map(|(index, status)| {
                self.render_route_line(id, index, status, any_pinned, client, cx)
            })
            .collect();
        let show_log = self.open_route_logs.contains(&machine);
        let foot = h_flex()
            .px_2()
            .pt_1()
            .gap_1()
            .debug_selector(move || format!("machine-routes-foot-{id}"))
            .child(
                Button::new(("machine-routes-check", id as usize), "Check Now")
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .start_icon(Icon::new(IconName::RotateCw).size(IconSize::XSmall))
                    .tooltip(Tooltip::text("Try every route now"))
                    .on_click({
                        let client = client.clone();
                        move |_, _, cx| client.update(cx, |client, _| client.check_routes())
                    }),
            )
            .child(
                Button::new(("machine-routes-reconnect", id as usize), "Reconnect")
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .start_icon(Icon::new(IconName::ArrowCircle).size(IconSize::XSmall))
                    .tooltip(Tooltip::text(if is_online {
                        "Close the connection and connect again from the top of the order"
                    } else {
                        "Connect again now"
                    }))
                    .on_click({
                        let client = client.clone();
                        move |_, _, cx| client.update(cx, |client, cx| client.reconnect(cx))
                    }),
            )
            .child(div().flex_1())
            .child(
                Button::new(("machine-routes-log", id as usize), "Route Changes")
                    .style(ButtonStyle::Subtle)
                    .label_size(LabelSize::Small)
                    .color(Color::Muted)
                    .toggle_state(show_log)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.open_route_logs.remove(&machine) {
                            this.open_route_logs.insert(machine);
                        }
                        cx.notify();
                    })),
            );
        let log = show_log.then(|| {
            v_flex()
                .debug_selector(move || format!("machine-route-changes-{id}"))
                .px_2()
                .pt_1()
                .gap_0p5()
                .when(changes.is_empty(), |log| {
                    log.child(
                        Label::new("No route changes since agentZ started.")
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                })
                .children(changes.into_iter().map(|change| {
                    h_flex()
                        .gap_3()
                        .child(
                            Label::new(clock_time(change.at))
                                .size(LabelSize::XSmall)
                                .color(Color::Placeholder)
                                .buffer_font(cx),
                        )
                        .child(Label::new(change.text).size(LabelSize::Small))
                }))
        });
        v_flex()
            .debug_selector(move || format!("machine-routes-list-{id}"))
            .ml(rems(2.5))
            .mt_2()
            .pt_1p5()
            .gap_px()
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .children(head)
            .children(rows)
            .child(foot)
            .children(log)
            .into_any_element()
    }

    /// One route: its grip, icon, kind, where and where it came from, In use or Only, why it
    /// didn't answer and when it was tried, then its state, Pair, its pin and its switch.
    fn render_route_line(
        &self,
        id: u64,
        index: usize,
        status: &RouteStatus,
        any_pinned: bool,
        client: &Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let route = status.route.clone();
        let kind = route.kind;
        let element = |name: &str| SharedString::from(format!("machine-{id}-route-{index}-{name}"));
        let in_use = status.in_use;
        let dimmed = status.is_off || (any_pinned && !status.is_pinned);
        let color = if in_use { Color::Default } else { Color::Muted };
        let source = match status.source {
            RouteSource::Found => Some("found automatically"),
            RouteSource::Learned => Some("learned"),
            RouteSource::Paired => Some("paired"),
            RouteSource::Typed | RouteSource::Local => None,
        };
        let tag = |text: &'static str, color: Color, cx: &App| {
            div()
                .flex_none()
                .px_1p5()
                .rounded_sm()
                .bg(cx.theme().colors().element_selected)
                .child(Label::new(text).size(LabelSize::XSmall).color(color))
        };
        // Offline, pairing takes the machine's code over the server's own certificate, which
        // a WebSocket route (a Cloud Relay, a `tailscale serve` name) doesn't reach.
        let can_pair =
            status.needs_pairing && (client.read(cx).is_online() || !route.is_websocket());
        let detail = status
            .reason
            .clone()
            .filter(|_| status.answers == Some(false) && !status.is_off)
            .map(|reason| {
                let when = status.tried_at.map(tried_ago).unwrap_or_default();
                let fix = if can_pair {
                    " Pair lets this Mac in."
                } else {
                    ""
                };
                format!("{reason} · {when}.{fix}")
            });
        let (state, state_color) = route_state(status);
        let pair = can_pair.then(|| {
            let client = client.clone();
            let route = route.clone();
            Button::new(element("pair"), "Pair")
                .style(ButtonStyle::Subtle)
                .label_size(LabelSize::Small)
                .start_icon(Icon::new(IconName::Lock).size(IconSize::XSmall))
                .tooltip(Tooltip::text("Let this Mac in on this route"))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.pair_route(client.clone(), route.clone(), window, cx)
                }))
        });
        let saved = SavedRoute::of(&route);
        let pin = (kind != RouteKind::Local).then(|| {
            let saved = saved.clone();
            let pinned = status.is_pinned;
            IconButton::new(element("pin"), IconName::Pin)
                .icon_size(IconSize::Small)
                .icon_color(if pinned { Color::Accent } else { Color::Muted })
                .toggle_state(pinned)
                .tooltip(Tooltip::text(if pinned {
                    "Stop Using Only This"
                } else {
                    "Use Only This"
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let saved = saved.clone();
                    this.update_machine(
                        id,
                        |profile| {
                            profile.pinned_route = (!pinned).then_some(saved);
                        },
                        cx,
                    )
                }))
        });
        let switch = {
            div()
                .id(element("switch-tooltip"))
                .tooltip(Tooltip::text(if status.is_off {
                    "Turn On"
                } else {
                    "Turn Off: never tried"
                }))
                .child(
                    Switch::new(element("switch"), (!status.is_off).into()).on_click(cx.listener(
                        move |this, state: &ToggleState, _, cx| {
                            let on = *state == ToggleState::Selected;
                            let saved = saved.clone();
                            this.update_machine(
                                id,
                                |profile| {
                                    profile.routes_off.retain(|off| *off != saved);
                                    if !on {
                                        if profile.pinned_route.as_ref() == Some(&saved) {
                                            profile.pinned_route = None;
                                        }
                                        profile.routes_off.push(saved);
                                    }
                                },
                                cx,
                            )
                        },
                    )),
                )
        };
        let grip = div()
            .id(element("grip"))
            .flex_none()
            .cursor_grab()
            .child(
                Icon::new(IconName::GripVertical)
                    .size(IconSize::XSmall)
                    .color(Color::Placeholder),
            )
            .on_drag(
                DraggedRouteKind {
                    machine: Some(id),
                    kind,
                },
                |dragged, _, _, cx| cx.new(|_| DraggedRouteKindView { kind: dragged.kind }),
            );
        h_flex()
            .id(element("row"))
            .debug_selector(move || format!("machine-{id}-route-{index}"))
            .gap_2()
            .px_2()
            .py_1()
            .min_h(rems(1.75))
            .rounded_md()
            .when(dimmed, |row| row.opacity(0.55))
            .drag_over::<DraggedRouteKind>(move |style, dragged, _, cx| {
                if dragged.machine == Some(id) && dragged.kind != kind {
                    style.bg(cx.theme().colors().drop_target_background)
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedRouteKind, _, cx| {
                if dragged.machine == Some(id) {
                    this.move_machine_route_kind(id, dragged.kind, kind, cx)
                }
            }))
            .child(grip)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_px()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .min_w_0()
                            .overflow_hidden()
                            .child(render_route(&route, None, None, color, cx))
                            .children(source.map(|source| {
                                div().flex_none().child(
                                    Label::new(format!("· {source}"))
                                        .size(LabelSize::XSmall)
                                        .color(Color::Placeholder),
                                )
                            }))
                            .when(in_use, |line| {
                                line.child(tag("In use", Color::Success, cx).debug_selector(
                                    move || format!("machine-{id}-route-{index}-in-use"),
                                ))
                            })
                            .when(status.is_pinned, |line| {
                                line.child(tag("Only", Color::Accent, cx))
                            }),
                    )
                    .children(detail.map(|detail| {
                        Label::new(detail)
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder)
                    })),
            )
            .child(
                div()
                    .debug_selector(move || format!("machine-{id}-route-{index}-state"))
                    .flex_none()
                    .child(Label::new(state).size(LabelSize::Small).color(state_color)),
            )
            .children(pair.map(|pair| {
                div()
                    .debug_selector(move || format!("machine-{id}-route-{index}-pair"))
                    .child(pair)
            }))
            .children(pin.map(|pin| {
                div()
                    .debug_selector(move || format!("machine-{id}-route-{index}-pin"))
                    .child(pin)
            }))
            .child(
                div()
                    .debug_selector(move || format!("machine-{id}-route-{index}-switch"))
                    .child(switch),
            )
            .into_any_element()
    }

    /// Moves `dragged` before `target` in the machine's own order, which it gets now.
    fn move_machine_route_kind(
        &mut self,
        id: u64,
        dragged: RouteKind,
        target: RouteKind,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.machines.read(cx).client(MachineId::Remote(id), cx) else {
            return;
        };
        let order = moved_before(client.read(cx).route_order(), dragged, target);
        self.update_machine(id, |profile| profile.route_order = Some(order), cx);
    }

    /// Pair on a route this Mac has no token for: over the connection there is, with no code;
    /// offline, with the machine's code, as Add Machine › Pair does.
    fn pair_route(
        &mut self,
        client: Entity<ServerClient>,
        route: Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if client.read(cx).is_online() {
            let paired = client.update(cx, |client, cx| client.pair_over_connection(cx));
            cx.spawn_in(window, async move |_, _| paired.await)
                .detach_and_log_err(cx);
            return;
        }
        self.pair_with_code(route, cx);
    }
}

/// The order with `dragged` moved to just before `target`.
pub(in crate::settings_page) fn moved_before(
    order: &[RouteKind],
    dragged: RouteKind,
    target: RouteKind,
) -> Vec<RouteKind> {
    let mut order = agentz_client::routes::complete_order(order);
    let Some(from) = order.iter().position(|kind| *kind == dragged) else {
        return order;
    };
    let Some(to) = order.iter().position(|kind| *kind == target) else {
        return order;
    };
    order.remove(from);
    // Dragged down, it lands after the target; up, before it.
    let to = if from < to { to } else { to.min(order.len()) };
    order.insert(to.min(order.len()), dragged);
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_kind_lands_where_it_was_dropped() {
        use RouteKind::*;
        let order = [ThisNetwork, Tailscale, Relay, Ssh];
        assert_eq!(
            moved_before(&order, Ssh, Tailscale),
            [ThisNetwork, Ssh, Tailscale, Relay]
        );
        assert_eq!(
            moved_before(&order, ThisNetwork, Relay),
            [Tailscale, Relay, ThisNetwork, Ssh]
        );
        assert_eq!(moved_before(&order, Relay, Relay), order);
    }
}
