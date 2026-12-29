//! Settings › Machines' Route order (`design/connections`, topic 4 B): the kinds of route
//! in the order every machine tries them, dragged to change. A machine follows it until its
//! own routes are reordered or one is held; then its list says Own order, with Reset.

use agentz_client::routes::{RouteKind, complete_order};
use gpui::{AnyElement, Context};
use ui::prelude::*;

use super::list::{DraggedRouteKind, DraggedRouteKindView, moved_before};
use crate::server_client::route_icon;
use crate::settings_page::SettingsPage;
use crate::settings_page::rows::{render_section, render_stacked_row};

impl SettingsPage {
    /// "For every machine": the Route order row.
    pub(in crate::settings_page) fn render_route_order(
        &self,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let order = complete_order(&self.app_settings.read(cx).settings().route_order);
        let count = order.len();
        let chips = h_flex()
            .debug_selector(|| "route-order".into())
            .flex_wrap()
            .gap_1()
            .children(order.iter().enumerate().map(|(index, kind)| {
                let kind = *kind;
                h_flex()
                    .gap_1()
                    .child(self.render_order_chip(index, kind, cx))
                    .when(index + 1 < count, |chip| {
                        chip.child(
                            Icon::new(IconName::ChevronRight)
                                .size(IconSize::XSmall)
                                .color(Color::Placeholder),
                        )
                    })
            }));
        render_section(
            "For every machine",
            vec![render_stacked_row(
                "Route order",
                "Tried left first. A machine's own order wins.",
                "",
                chips.into_any_element(),
                None,
                cx,
            )],
            cx,
        )
    }

    fn render_order_chip(
        &self,
        index: usize,
        kind: RouteKind,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .id(("route-order-chip", index))
            .debug_selector(move || format!("route-order-{index}"))
            .gap_1()
            .h(rems(1.375))
            .px_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().colors().border)
            .cursor_grab()
            .child(
                Icon::new(IconName::GripVertical)
                    .size(IconSize::XSmall)
                    .color(Color::Placeholder),
            )
            .child(
                Icon::new(route_icon(kind))
                    .size(IconSize::XSmall)
                    .color(Color::Muted),
            )
            .child(
                Label::new(kind.label())
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .on_drag(
                DraggedRouteKind {
                    machine: None,
                    kind,
                },
                |dragged, _, _, cx| cx.new(|_| DraggedRouteKindView { kind: dragged.kind }),
            )
            .drag_over::<DraggedRouteKind>(move |style, dragged, _, cx| {
                if dragged.machine.is_none() && dragged.kind != kind {
                    style.bg(cx.theme().colors().drop_target_background)
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedRouteKind, _, cx| {
                if dragged.machine.is_none() {
                    let dragged = dragged.kind;
                    this.app_settings.update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                settings.route_order =
                                    moved_before(&settings.route_order, dragged, kind)
                            },
                            cx,
                        )
                    });
                }
            }))
            .into_any_element()
    }
}
