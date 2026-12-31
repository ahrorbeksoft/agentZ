//! The one Update, in the sidebar's foot (topic 2 C; there since December 31, 2026, as t3code's
//! is): Zed's UpdateButton, an accent label with its icon,
//! for the app and every outdated server, with t3code's list of what it reaches on hover.
//! Clicking opens the dialog (topic 3 A). A check asked for shows its steps on it, as Zed's
//! does ("Checking for agentZ Updates…", "Downloading agentZ 0.5.1… 42%", then "Up to Date"
//! for a moment); an Update shows "Updating…" with each machine's state in the list; failures
//! turn it red, "devbox1 failed" or "2 failed", with each reason and Retry (topic 10 D).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Anchor, Bounds, Context, EventEmitter, MouseDownEvent, Task, Window, canvas, deferred};
use ui::{CommonAnimationExt as _, prelude::*};

use super::plan::{AppPlan, UpdatePlan};
use super::run::RowState;
use super::{AppUpdate, Updates};
use crate::controls::{ActionButton, ActionStyle};
use crate::machines::Machines;
use crate::server_client::VERSION;
use crate::theme_colors::words_on_tint;

/// Moving from the button to its list crosses a gap; the list waits this long for the mouse.
const CLOSE_DELAY: Duration = Duration::from_millis(150);
const LIST_WIDTH: Pixels = px(300.);

pub(crate) enum UpdateButtonEvent {
    /// Update was clicked: the dialog lists what it reaches.
    OpenDialog,
}

pub(crate) struct UpdateButton {
    list_open: bool,
    /// A press on the button opened the list, which stays until another, on it or elsewhere.
    list_pinned: bool,
    /// Where the button was last drawn.
    button_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The button and its list each report their own hover, in either order as the mouse
    /// crosses from one to the other.
    button_hovered: bool,
    list_hovered: bool,
    close_task: Option<Task<()>>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl EventEmitter<UpdateButtonEvent> for UpdateButton {}

/// What the button says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ButtonState {
    Checking,
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    Installing {
        version: String,
    },
    UpToDate,
    ReloadWeb,
    Update,
    Updating {
        done: usize,
        total: usize,
    },
    Failed {
        label: SharedString,
    },
}

/// One line of the button's list: a name, its state at the right, and a line under it.
struct ListRow {
    label: SharedString,
    state: SharedString,
    state_color: Color,
    sub: Option<SharedString>,
}

impl UpdateButton {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let updates = Updates::global(cx);
        let machines = Machines::global(cx);
        Self {
            list_open: false,
            list_pinned: false,
            button_bounds: Rc::default(),
            button_hovered: false,
            list_hovered: false,
            close_task: None,
            _subscriptions: vec![
                cx.observe(&updates, |_, _, cx| cx.notify()),
                cx.observe(&machines, |_, _, cx| cx.notify()),
            ],
        }
    }

    fn set_hovered(&mut self, on_list: bool, hovered: bool, cx: &mut Context<Self>) {
        if on_list {
            self.list_hovered = hovered;
        } else {
            self.button_hovered = hovered;
        }
        if self.button_hovered || self.list_hovered {
            self.close_task = None;
            if !self.list_open {
                self.list_open = true;
                cx.notify();
            }
        } else {
            self.close_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(CLOSE_DELAY).await;
                this.update(cx, |this, cx| {
                    if !this.button_hovered && !this.list_hovered && !this.list_pinned {
                        this.list_open = false;
                        cx.notify();
                    }
                })
                .ok();
            }));
        }
    }
}

/// What the button says now, or nothing to show.
pub(crate) fn button_state(updates: &Updates, plan: &UpdatePlan) -> Option<ButtonState> {
    if let Some(run) = updates.run()
        && !run.finished
    {
        let total = run.rows.len();
        let done = run
            .rows
            .iter()
            .filter(|row| {
                matches!(
                    row.state,
                    RowState::Done | RowState::Skipped(_) | RowState::Failed(_)
                )
            })
            .count();
        return Some(ButtonState::Updating { done, total });
    }
    if plan.web_reload.is_some() {
        return Some(ButtonState::ReloadWeb);
    }
    let failures = updates.failures();
    match failures.as_slice() {
        [] => {}
        [(label, _)] => {
            return Some(ButtonState::Failed {
                label: format!("{label} failed").into(),
            });
        }
        failures => {
            return Some(ButtonState::Failed {
                label: format!("{} failed", failures.len()).into(),
            });
        }
    }
    if updates.is_manual() {
        if updates.is_checking() {
            return Some(ButtonState::Checking);
        }
        match updates.app() {
            AppUpdate::Downloading { version, percent } => {
                return Some(ButtonState::Downloading {
                    version: version.clone(),
                    percent: *percent,
                });
            }
            AppUpdate::Installing { version } => {
                return Some(ButtonState::Installing {
                    version: version.clone(),
                });
            }
            _ => {}
        }
    }
    if updates.showing_up_to_date() {
        return Some(ButtonState::UpToDate);
    }
    (!plan.is_empty()).then_some(ButtonState::Update)
}

/// The list under the button: what Update reaches before it runs, each machine's state while
/// it runs, and what failed after.
fn list_rows(updates: &Updates, plan: &UpdatePlan) -> Vec<ListRow> {
    let arrow = |from: Option<&str>, to: &str| -> SharedString {
        format!("{} → {to}", from.unwrap_or("?")).into()
    };
    let mut rows = Vec::new();
    if let AppUpdate::Failed { error } = updates.app() {
        rows.push(ListRow {
            label: "This app".into(),
            state: "failed".into(),
            state_color: Color::Error,
            sub: Some(error.clone().into()),
        });
    }
    if let Some(run) = updates.run() {
        if run.restarts_app {
            rows.push(ListRow {
                label: "This app".into(),
                state: if run.finished {
                    "ready, restarts last"
                } else {
                    "restarts last"
                }
                .into(),
                state_color: Color::Muted,
                sub: None,
            });
        }
        rows.extend(run.rows.iter().map(|row| {
            let (state, state_color, sub) = match &row.state {
                RowState::Waiting => ("waiting".into(), Color::Muted, None),
                RowState::Working(step) => (step.clone(), Color::Muted, None),
                RowState::Done => ("done".into(), Color::Success, None),
                RowState::Skipped(reason) => {
                    ("not updated".into(), Color::Muted, Some(reason.clone()))
                }
                RowState::Failed(reason) => ("failed".into(), Color::Error, Some(reason.clone())),
            };
            ListRow {
                label: row.label.clone(),
                state,
                state_color,
                sub,
            }
        }));
        return rows;
    }
    if let Some(target) = &plan.web_reload {
        rows.push(ListRow {
            label: "Web app".into(),
            state: arrow(Some(VERSION), target),
            state_color: Color::Accent,
            sub: Some("Reload before updating machines.".into()),
        });
        return rows;
    }
    for machine in &plan.agents {
        for agent in &machine.agents {
            rows.push(ListRow {
                label: format!("{} · {}", machine.label, agent.name).into(),
                state: arrow(Some(agent.from.as_ref()), agent.to.as_ref()),
                state_color: Color::Muted,
                sub: Some("Agent, updates first".into()),
            });
        }
    }
    match &plan.app {
        Some(AppPlan::Restarts { to }) => rows.push(ListRow {
            label: "This app".into(),
            state: arrow(Some(VERSION), to),
            state_color: Color::Muted,
            sub: None,
        }),
        Some(AppPlan::CantUpdate { to, reason }) => rows.push(ListRow {
            label: "This app".into(),
            state: arrow(Some(VERSION), to),
            state_color: Color::Muted,
            sub: Some(reason.clone().into()),
        }),
        None => {}
    }
    rows.extend(plan.servers.iter().map(|server| ListRow {
        label: server.label.clone(),
        state: arrow(server.from.as_deref(), &server.to),
        state_color: Color::Muted,
        sub: server.with_app.then(|| "Its server, with the app".into()),
    }));
    rows
}

impl Render for UpdateButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = Updates::global(cx);
        let updates = updates.read(cx);
        let plan = UpdatePlan::new(updates, cx);
        let Some(state) = button_state(updates, &plan) else {
            return div().into_any_element();
        };
        let rows = list_rows(updates, &plan);
        let has_failures = matches!(state, ButtonState::Failed { .. });
        let (icon, label, color, spins): (IconName, SharedString, Color, bool) = match &state {
            ButtonState::Checking => (
                IconName::LoadCircle,
                "Checking for agentZ Updates…".into(),
                Color::Muted,
                true,
            ),
            ButtonState::Downloading { version, percent } => (
                IconName::Download,
                match percent {
                    Some(percent) => format!("Downloading agentZ {version}… {percent}%").into(),
                    None => format!("Downloading agentZ {version}…").into(),
                },
                Color::Accent,
                false,
            ),
            ButtonState::Installing { version } => (
                IconName::LoadCircle,
                format!("Installing agentZ {version}…").into(),
                Color::Accent,
                true,
            ),
            ButtonState::UpToDate => (IconName::Check, "Up to Date".into(), Color::Muted, false),
            ButtonState::ReloadWeb => (
                IconName::RotateCw,
                "Reload to Update".into(),
                Color::Accent,
                false,
            ),
            ButtonState::Update => (IconName::Download, "Update".into(), Color::Accent, false),
            ButtonState::Updating { done, total } => (
                IconName::LoadCircle,
                if *total > 1 {
                    format!("Updating {}/{}…", (done + 1).min(*total), total).into()
                } else {
                    "Updating…".into()
                },
                Color::Accent,
                true,
            ),
            ButtonState::Failed { label } => {
                (IconName::StatusFailed, label.clone(), Color::Error, false)
            }
        };
        let reloads_web = matches!(state, ButtonState::ReloadWeb);
        let is_pressable = matches!(state, ButtonState::Update | ButtonState::Failed { .. });
        // Without anything to update, as when the app's own update failed, a press keeps the
        // list open instead: it has the reason and Retry, which a touch reaches no other way.
        let opens_dialog = plan.can_update();
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        const TINT: f32 = 0.16;
        let tint = match color {
            Color::Error => Some(status.error),
            Color::Accent => Some(colors.border_focused),
            _ => None,
        };
        let background = tint.map_or(colors.ghost_element_background, |tint| tint.opacity(TINT));
        let color = tint.map_or(color, |tint| Color::Custom(words_on_tint(tint, TINT, cx)));
        let icon = Icon::new(icon).size(IconSize::XSmall).color(color);
        let icon = if spins {
            icon.with_rotate_animation(2).into_any_element()
        } else {
            icon.into_any_element()
        };
        let shows_list = self.list_open && !rows.is_empty();
        let list = shows_list.then(|| self.render_list(rows, has_failures, window, cx));
        div()
            .debug_selector(|| "update-button".into())
            .relative()
            .min_w_0()
            .child({
                let button_bounds = self.button_bounds.clone();
                canvas(
                    move |bounds, _, _| button_bounds.set(bounds),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
            })
            .child(
                h_flex()
                    .id("update-button")
                    .h(px(24.))
                    .px_2()
                    .gap_1p5()
                    .rounded_md()
                    .bg(background)
                    .when(is_pressable || reloads_web, |button| {
                        button
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if reloads_web {
                                    Updates::global(cx).read(cx).hard_reload_web();
                                } else if opens_dialog {
                                    cx.emit(UpdateButtonEvent::OpenDialog);
                                } else {
                                    this.list_pinned = !this.list_pinned;
                                    this.list_open = this.list_pinned;
                                    cx.notify();
                                }
                            }))
                    })
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.set_hovered(false, *hovered, cx)
                    }))
                    .min_w_0()
                    .child(div().flex_none().child(icon))
                    .child(
                        div().min_w_0().child(
                            Label::new(label)
                                .size(LabelSize::Small)
                                .color(color)
                                .truncate(),
                        ),
                    ),
            )
            .children(list)
            .into_any_element()
    }
}

impl UpdateButton {
    fn render_list(
        &self,
        rows: Vec<ListRow>,
        has_failures: bool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let list = v_flex()
            .id("update-list")
            .debug_selector(|| "update-list".into())
            .occlude()
            .w(LIST_WIDTH)
            .px_3()
            .py_2p5()
            .gap(px(7.))
            .elevation_2(cx)
            .on_hover(
                cx.listener(|this, hovered: &bool, _, cx| this.set_hovered(true, *hovered, cx)),
            )
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                // A press on the button is its own to answer.
                if this.list_pinned && !this.button_bounds.get().contains(&event.position) {
                    this.list_pinned = false;
                    this.list_open = false;
                    cx.notify();
                }
            }))
            .children(rows.into_iter().map(|row| {
                v_flex()
                    .gap_px()
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_4()
                            .child(Label::new(row.label).size(LabelSize::Small).truncate())
                            .child(
                                div().flex_none().child(
                                    Label::new(row.state)
                                        .size(LabelSize::Small)
                                        .color(row.state_color),
                                ),
                            ),
                    )
                    .children(row.sub.map(|sub| {
                        Label::new(sub)
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder)
                    }))
            }))
            .when(has_failures, |list| {
                list.child(
                    h_flex().justify_end().mt_0p5().child(
                        div().debug_selector(|| "update-retry".into()).child(
                            ActionButton::new("update-retry", "Retry")
                                .style(ActionStyle::Outline)
                                .on_click(|_, _, cx| {
                                    Updates::global(cx).update(cx, |updates, cx| updates.retry(cx));
                                }),
                        ),
                    ),
                )
            });
        div()
            .absolute()
            .right_0()
            .bottom_full()
            .child(
                deferred(
                    gpui::anchored()
                        .anchor(Anchor::BottomRight)
                        .offset(gpui::point(px(0.), px(-6.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(list),
                )
                .with_priority(1),
            )
            .into_any_element()
    }
}
