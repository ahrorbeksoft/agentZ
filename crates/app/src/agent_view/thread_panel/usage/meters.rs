//! The Usage section's window rows (`design/usage-panel-2`, topics 2 A, 3 A, 5 D, 6 C and
//! 7 A), in the columns Machine load's rows use, so their bars start together: the label, the
//! bar (`usage_limits::meter`) and what's left, green until it warns in amber or red. A
//! used-up window fades, its reset in red where the value goes; one past its reset says
//! "Resetting" across its bar. Hovering a row draws its projection on the bar, with a short
//! tooltip beside the panel; a click opens the account's windows there too.

use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::accounts::{AccountId, LimitWindow};
use agentz_protocol::agents::AgentId;
use gpui::{Anchor, AnyElement, App, Context, Pixels, deferred, relative};
use ui::{ButtonLike, PopoverMenu, prelude::*, utils::capitalize};
use util::ResultExt as _;

use crate::thread_inspector::{
    METER_LABEL_WIDTH, METER_ROW_HEIGHT, USAGE_VALUE_WIDTH, foot_column_width, rows,
};
use crate::times::format_moment;
use crate::usage_limits::meter::{MeterState, meter_state, render_meter_bar, reset_lane};
use crate::usage_limits::model_limits::usage_tone;
use crate::usage_limits::refresh::ReadStart;
use crate::usage_limits::{UsagePopover, format_resets_in, pace, pace_note, pace_projection};

use super::super::super::AgentView;

/// From a row's left edge to 8 px clear of the panel's: the section's 10 px gutter and the
/// panel's border, so the tooltip and the popover sit beside the panel, not over its rows.
const BESIDE_PANEL: Pixels = px(19.);
/// A used-up row fades to half, as OpenUsage's `isFaded`.
const FADED: f32 = 0.5;

impl AgentView {
    /// The windows as the machine's load draws its rows, their bars starting where the load's
    /// do: a column of labels, of bars and of values just wide enough for "100%", under a row
    /// per window that draws its projection and its tooltip on hover and opens the account's
    /// windows.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_meters(
        &self,
        windows: &[LimitWindow],
        agent_id: &AgentId,
        account: Option<AccountId>,
        initial_pool: usize,
        now: SystemTime,
        rem_size: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hovered = self.panel_usage.hovered;
        let cell = || h_flex().h(METER_ROW_HEIGHT).flex_none();
        let ids: Vec<String> = (0..windows.len())
            .map(|index| format!("panel-usage-{index}"))
            .collect();
        let states: Vec<MeterState> = windows
            .iter()
            .map(|window| meter_state(window, now))
            .collect();
        let labels = v_flex()
            .min_w(foot_column_width(METER_LABEL_WIDTH, rem_size))
            .flex_none()
            .children(
                windows
                    .iter()
                    .zip(&ids)
                    .zip(&states)
                    .map(|((window, id), state)| {
                        let selector = format!("{id}-label");
                        cell().child(
                            div().debug_selector(move || selector).child(
                                Label::new(window.label.clone())
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .single_line()
                                    .when(*state == MeterState::UsedUp, |label| label.alpha(FADED)),
                            ),
                        )
                    }),
            );
        let bars = v_flex().flex_1().min_w_0().children(
            windows.iter().zip(&ids).zip(&states).enumerate().map(
                |(index, ((window, id), state))| {
                    let row = cell().w_full();
                    match state {
                        // The last read's figure is out of date, so the row says so instead.
                        MeterState::Resetting => {
                            let selector = format!("{id}-resetting");
                            row.child(
                                div().debug_selector(move || selector).child(
                                    Label::new("Resetting")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .single_line(),
                                ),
                            )
                        }
                        MeterState::UsedUp => {
                            row.child(render_meter_bar(id, window, now, false, cx).opacity(FADED))
                        }
                        MeterState::Left(_) => row.child(render_meter_bar(
                            id,
                            window,
                            now,
                            hovered == Some(index),
                            cx,
                        )),
                    }
                },
            ),
        );
        let values = v_flex()
            .flex_none()
            .min_w(foot_column_width(USAGE_VALUE_WIDTH, rem_size))
            .items_end()
            .children(
                windows
                    .iter()
                    .zip(&ids)
                    .zip(&states)
                    .map(|((window, id), state)| {
                        let selector = format!("{id}-value");
                        let value = match state {
                            MeterState::Left(left) => Some(
                                Label::new(format!("{left}%"))
                                    .color(usage_tone(window, now).text_color()),
                            ),
                            // When it frees up, in red, as OpenUsage's reset lane.
                            MeterState::UsedUp => Some(
                                Label::new(
                                    reset_lane(window, now).unwrap_or_else(|| "Used up".into()),
                                )
                                .color(Color::Error),
                            ),
                            MeterState::Resetting => None,
                        };
                        cell()
                            .debug_selector(move || selector)
                            .children(value.map(|value| value.size(LabelSize::Small).single_line()))
                    }),
            );
        // Under the columns, which take no mouse, so hovering anywhere in a row lights it,
        // draws its projection with its tooltip beside the panel, and opens the account's
        // windows.
        let usage_page = self
            .registry
            .read(cx)
            .agent(agent_id)
            .and_then(|agent| agent.accounts.as_ref())
            .and_then(|support| support.usage_page.clone());
        let limit_reset = self.limit_reset_action(agent_id.clone(), account, cx);
        let client = self.client.clone();
        // The popover's Refresh turns the heading's spinner, the rows kept as they are.
        let refresh: Rc<dyn Fn(ReadStart, &mut App)> = Rc::new({
            let view = cx.weak_entity();
            let agent_id = agent_id.clone();
            move |start, cx| {
                view.update(cx, |view, cx| {
                    view.await_panel_usage(agent_id.clone(), account, start, cx)
                })
                .log_err();
            }
        });
        let row_fill = rows::row_hover(cx);
        let hover_rows =
            v_flex()
                .absolute()
                .inset_0()
                .children(
                    windows
                        .iter()
                        .zip(&ids)
                        .enumerate()
                        .map(|(index, (window, id))| {
                            let tooltip =
                                (hovered == Some(index)).then(|| window_tooltip(window, now));
                            let (client, agent_id, usage_page, limit_reset, refresh) = (
                                client.clone(),
                                agent_id.clone(),
                                usage_page.clone(),
                                limit_reset.clone(),
                                refresh.clone(),
                            );
                            let selector = id.clone();
                            div()
                                .id(SharedString::from(format!("{id}-hover")))
                                .debug_selector(move || selector)
                                .relative()
                                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    let usage = &mut this.panel_usage;
                                    if *hovered {
                                        usage.hovered = Some(index);
                                    } else if usage.hovered == Some(index) {
                                        usage.hovered = None;
                                    }
                                    cx.notify();
                                }))
                                // A click opens the popover in the tooltip's place, as a tooltip goes.
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.panel_usage.hovered = None;
                                        cx.notify();
                                    }),
                                )
                                .child(
                                    PopoverMenu::new(SharedString::from(format!("{id}-menu")))
                                        .full_width(true)
                                        .trigger(
                                            ButtonLike::new(SharedString::from(id.clone()))
                                                .row(row_fill)
                                                .height(METER_ROW_HEIGHT.into())
                                                .full_width(),
                                        )
                                        .menu(move |window, cx| {
                                            Some(cx.new(|cx| {
                                                UsagePopover::new(
                                                    client.clone(),
                                                    agent_id.clone(),
                                                    account,
                                                    usage_page.clone(),
                                                    limit_reset.clone(),
                                                    initial_pool,
                                                    window,
                                                    cx,
                                                )
                                                .on_refresh(refresh.clone())
                                            }))
                                        })
                                        // Beside the panel, its foot at the row's: the rows stay in sight.
                                        .attach(Anchor::BottomLeft)
                                        .anchor(Anchor::BottomRight)
                                        // PopoverMenu doubles its offset.
                                        .offset(gpui::point(-BESIDE_PANEL / 2., px(0.))),
                                )
                                .children(tooltip.map(|lines| render_beside_tooltip(lines, cx)))
                        }),
                );
        div()
            .relative()
            .child(hover_rows)
            .child(
                h_flex()
                    // Inset as the row's button pads it, so the bars line up with the load's.
                    .px(DynamicSpacing::Base04.rems(cx))
                    .gap_3()
                    .child(labels)
                    .child(bars)
                    .child(values),
            )
            .into_any_element()
    }
}

/// The hovered row's short tooltip, beside the panel at the row's middle, as t3code's row
/// tooltip sits beside its card (GPUI's own follow the pointer, over the rows under it).
fn render_beside_tooltip(lines: Vec<SharedString>, cx: &App) -> AnyElement {
    div()
        .absolute()
        .left_0()
        .top(relative(0.5))
        .child(
            deferred(
                gpui::anchored()
                    .anchor(Anchor::RightCenter)
                    .offset(gpui::point(-BESIDE_PANEL, px(0.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        v_flex()
                            .debug_selector(|| "panel-usage-tooltip".into())
                            .elevation_2(cx)
                            .py_1()
                            .px_2()
                            .gap_0p5()
                            .children(lines.into_iter().enumerate().map(|(index, line)| {
                                Label::new(line)
                                    .size(LabelSize::Small)
                                    .single_line()
                                    .when(index > 0, |label| label.color(Color::Muted))
                            })),
                    ),
            )
            .with_priority(1),
        )
        .into_any_element()
}

/// A row's short tooltip: where its pace lands (or what's left with no pace to go on), and
/// when it resets.
fn window_tooltip(window: &LimitWindow, now: SystemTime) -> Vec<SharedString> {
    let state = meter_state(window, now);
    let first = match state {
        MeterState::Resetting => "Resetting".to_string(),
        MeterState::UsedUp => "Used up".to_string(),
        MeterState::Left(left) => match pace(window, now) {
            Some(pace) => capitalize(&pace_note(pace).unwrap_or_else(|| pace_projection(pace))),
            None => format!("{left}% left"),
        },
    };
    let mut lines: Vec<SharedString> = vec![first.into()];
    if let Some(resets_at) = window.resets_at.filter(|_| state != MeterState::Resetting) {
        let mut text = match format_resets_in(window, now) {
            Some(resets_in) => capitalize(&resets_in),
            None => "Resets".to_string(),
        };
        text.push_str(&format!(" · {}", format_moment(resets_at, now)));
        lines.push(text.into());
    }
    lines
}
