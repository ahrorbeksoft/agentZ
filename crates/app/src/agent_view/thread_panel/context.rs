//! The thread panel's Context row (t3code's context bar), at the foot over the usage: how
//! much of the agent's context the thread fills, "Context ─── 170k / 1M", in the accent,
//! amber from 80% and red from 90%, and "Compacting…" while the agent compacts it. Hovering it
//! says the percentage, and what the thread has cost where the agent reports that. With the
//! agent's own compact command, a click opens a menu that compacts (compacting on the click
//! itself was too easy to do by accident).

use agent_client_protocol::v1::schema as acp;
use gpui::{Anchor, AnyElement, AnyView, App, Context, Pixels, Window, relative};
use ui::{ButtonLike, ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use super::AgentView;
use super::blocks::BlockInputs;
use crate::agent_view::format::humanize_token_count;
use crate::thread_inspector::{
    METER_LABEL_WIDTH, METER_ROW_HEIGHT, USAGE_VALUE_WIDTH, context_color, context_ratio,
    foot_column_width, rows, shortens_values,
};

/// What's used of the context, "170k / 1M", or "170k/1M" where the values shorten.
fn context_value(used: u64, size: u64, short: bool) -> String {
    let separator = if short { "/" } else { " / " };
    format!(
        "{}{separator}{}",
        humanize_token_count(used),
        humanize_token_count(size)
    )
}

/// What the thread has cost, "1.25 USD", as Zed's context ring said it: under a cent with the
/// digits that keep it from reading as nothing.
fn cost_value(cost: &acp::Cost) -> String {
    let precision = if cost.amount > 0. && cost.amount < 0.01 {
        4
    } else {
        2
    };
    format!("{:.precision$} {}", cost.amount, cost.currency)
}

/// "Context: 42% used", over Zed's Cost section for an agent that reports what it spends.
fn context_tooltip(
    ratio: f32,
    cost: Option<&acp::Cost>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    let used = SharedString::from(format!("Context: {}% used", (ratio * 100.).round() as u32));
    let cost = cost.map(|cost| SharedString::from(cost_value(cost)));
    Tooltip::element(move |_, cx| {
        v_flex()
            .child(Label::new(used.clone()))
            .when_some(cost.clone(), |this, cost| {
                let selector = cost.clone();
                this.child(
                    v_flex()
                        .debug_selector(move || format!("inspector-context-cost-{selector}"))
                        .mt_1p5()
                        .pt_1p5()
                        .gap_0p5()
                        .border_t_1()
                        .border_color(cx.theme().colors().border)
                        .child(
                            Label::new("Cost")
                                .color(Color::Muted)
                                .size(LabelSize::Small),
                        )
                        .child(Label::new(cost)),
                )
            })
            .into_any_element()
    })
}

impl AgentView {
    pub(super) fn render_context_block(
        &self,
        inputs: &BlockInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if inputs.is_new_thread {
            return None;
        }
        self.render_panel_context(window.rem_size(), cx)
    }

    fn render_panel_context(&self, rem_size: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let usage = thread.context_usage()?;
        let is_compacting = thread.is_compacting();
        let can_compact = thread
            .available_commands()
            .iter()
            .any(|command| command.name == "compact");
        let ratio = context_ratio(usage.used, usage.size);
        let label = context_value(usage.used, usage.size, shortens_values(rem_size));
        let tooltip = context_tooltip(ratio, thread.cost());
        let cell = || h_flex().h(METER_ROW_HEIGHT).flex_none();

        let bar = div()
            .debug_selector(|| "inspector-context-track".into())
            .w_full()
            .h(rows::BAR_HEIGHT)
            .rounded_full()
            .bg(rows::bar_track(cx))
            .when(ratio > 0., |track| {
                track.child(
                    div()
                        .debug_selector(|| "inspector-context-fill".into())
                        .h_full()
                        .min_w(px(6.))
                        .rounded_full()
                        .bg(context_color(ratio, cx))
                        .w(relative(ratio.min(1.))),
                )
            });
        let value = if is_compacting {
            div()
                .debug_selector(|| "inspector-context-compacting".into())
                .child(
                    Label::new("Compacting…")
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .single_line(),
                )
        } else {
            div().child(
                Label::new(label.clone())
                    .size(LabelSize::Small)
                    .color(Color::Custom(rows::row_text(cx)))
                    .single_line(),
            )
        };
        let columns = h_flex()
            // Inset as the row's button pads it, so the bar lines up with the usage's.
            .px(DynamicSpacing::Base04.rems(cx))
            .gap_3()
            .child(
                cell()
                    .min_w(foot_column_width(METER_LABEL_WIDTH, rem_size))
                    .child(
                        Label::new("Context")
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .single_line(),
                    ),
            )
            .child(cell().flex_1().min_w_0().child(bar))
            .child(
                cell()
                    .debug_selector(|| "inspector-context-value".into())
                    .min_w(foot_column_width(USAGE_VALUE_WIDTH, rem_size))
                    .justify_end()
                    .child(value),
            );

        // Under the columns, which take no mouse, so hovering anywhere in the row lights it.
        let hover = if can_compact {
            let view = cx.weak_entity();
            let header = format!("{label} used");
            PopoverMenu::new("inspector-context-menu")
                .full_width(true)
                .trigger_with_tooltip(
                    ButtonLike::new("inspector-context-button")
                        .style(ButtonStyle::Subtle)
                        .height(METER_ROW_HEIGHT.into())
                        .full_width(),
                    tooltip,
                )
                .menu(move |window, cx| {
                    let view = view.clone();
                    let header = header.clone();
                    Some(ContextMenu::build(window, cx, move |menu, _, _| {
                        menu.header(header).item(
                            ContextMenuEntry::new("Compact Context")
                                .icon(IconName::Compact)
                                .icon_color(Color::Muted)
                                .handler(move |_, cx| {
                                    view.update(cx, |view, cx| view.compact_context(cx))
                                        .log_err();
                                }),
                        )
                    }))
                })
                .anchor(Anchor::BottomRight)
                .offset(gpui::point(px(0.), px(-4.)))
                .into_any_element()
        } else {
            div()
                .id("inspector-context-button")
                .h(METER_ROW_HEIGHT)
                .w_full()
                .rounded_lg()
                .hover(|style| style.bg(rows::row_hover(cx)))
                .tooltip(tooltip)
                .into_any_element()
        };
        Some(
            div()
                .debug_selector(|| "inspector-context".into())
                .relative()
                .child(div().absolute().inset_0().child(hover))
                .child(columns)
                .into_any_element(),
        )
    }
}
