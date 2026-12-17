//! The Update dialog (topic 3 A, t3code's UpdateEverythingDialog): "Update 4 machines?", the
//! app marked "restarts last" and each server with its versions, the machines skipped with
//! why, and what t3code can't say: nothing stops, unless a server restarts.

use gpui::{
    App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding,
    Subscription, Window,
};
use ui::prelude::*;

use super::Updates;
use super::plan::{AppPlan, UpdatePlan};
use crate::controls::{ActionButton, ActionStyle};
use crate::dialog_layout::{DialogFrame, dialog_surface};
use crate::server_client::VERSION;
use crate::theme_colors::dialog_footer_fill;

const KEY_CONTEXT: &str = "UpdateDialog";
const MACHINE_COLUMN: Pixels = px(130.);
const VERSION_COLUMN: Pixels = px(130.);

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

/// A row of the dialog's table.
struct Row {
    label: SharedString,
    from: Option<String>,
    to: String,
    note: Option<String>,
}

pub(crate) struct UpdateDialog {
    focus_handle: FocusHandle,
    plan: UpdatePlan,
    shows_skipped: bool,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for UpdateDialog {}

impl Focusable for UpdateDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl UpdateDialog {
    /// Lists what Update reaches now.
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let updates = Updates::global(cx);
        updates.update(cx, |updates, cx| updates.check_web(cx));
        let plan = UpdatePlan::new(updates.read(cx), cx);
        let subscription = cx.observe(&updates, |this, updates, cx| {
            this.plan = UpdatePlan::new(updates.read(cx), cx);
            cx.notify();
        });
        Self {
            focus_handle,
            plan,
            shows_skipped: false,
            _subscription: subscription,
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if self.plan.web_reload.is_some() {
            Updates::global(cx).read(cx).hard_reload_web();
            cx.emit(DismissEvent);
            return;
        }
        if !self.plan.can_update() {
            return;
        }
        let plan = self.plan.clone();
        let handle = window.window_handle();
        Updates::global(cx).update(cx, |updates, cx| updates.start_update(plan, handle, cx));
        cx.emit(DismissEvent);
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        if let Some(target) = &self.plan.web_reload {
            rows.push(Row {
                label: "Web app".into(),
                from: Some(VERSION.to_string()),
                to: target.clone(),
                note: Some("reload first".into()),
            });
            return rows;
        }
        for machine in &self.plan.agents {
            for agent in &machine.agents {
                rows.push(Row {
                    label: format!("{} · {}", machine.label, agent.name).into(),
                    from: Some(agent.from.to_string()),
                    to: agent.to.to_string(),
                    note: Some("agent, updates first".into()),
                });
            }
        }
        if let Some(AppPlan::Restarts { to }) = &self.plan.app {
            rows.push(Row {
                label: "This app".into(),
                from: Some(VERSION.to_string()),
                to: to.clone(),
                note: Some("restarts last".into()),
            });
        }
        rows.extend(self.plan.servers.iter().map(|server| Row {
            label: server.label.clone(),
            from: server.from.clone(),
            to: server.to.clone(),
            note: server.note.clone(),
        }));
        rows
    }

    /// What stops: nothing, as running turns and terminals carry over, but on a server that
    /// restarts. A server that downloads its update installs its machine's app with it.
    pub(crate) fn footer(&self) -> String {
        if self.plan.web_reload.is_some() {
            return "A newer web app is live. Reload first before updating servers or agents."
                .to_string();
        }
        let has_agents = !self.plan.agents.is_empty();
        let has_servers = !self.plan.servers.is_empty() || self.plan.restarts_app();
        if has_agents && !has_servers {
            return "Nothing stops: running turns finish on their current agent and switch when \
                    idle."
                .to_string();
        }
        let stops = if self.plan.servers.iter().any(|server| server.restarts) {
            "Running turns and terminals carry over, except on servers that restart: their \
             turns continue after."
        } else {
            "Nothing stops: running turns and terminals carry over to the new servers."
        };
        let mut text = if self
            .plan
            .servers
            .iter()
            .any(|server| server.how == super::plan::How::Download)
        {
            format!("{stops} Apps installed there update too.")
        } else {
            stops.to_string()
        };
        if has_agents {
            text.push_str(" Agents switch once their running turns end.");
        }
        text
    }

    fn title(&self) -> String {
        if self.plan.web_reload.is_some() {
            return "Reload web app?".to_string();
        }
        let machines = self.plan.row_count();
        let agents = self.plan.agent_count();
        let noun = |count: usize, singular: &str, plural: &str| {
            if count == 1 {
                format!("1 {singular}")
            } else {
                format!("{count} {plural}")
            }
        };
        match (machines, agents) {
            (0, a) if a > 0 => format!("Update {}?", noun(a, "agent", "agents")),
            (m, 0) => format!("Update {}?", noun(m, "machine", "machines")),
            (m, a) => format!(
                "Update {} and {}?",
                noun(m, "machine", "machines"),
                noun(a, "agent", "agents")
            ),
        }
    }
}

fn render_versions(from: Option<&str>, to: &str, cx: &App) -> impl IntoElement {
    h_flex()
        .gap_1()
        .child(
            Label::new(from.unwrap_or("?").to_string())
                .size(LabelSize::Small)
                .buffer_font(cx),
        )
        .child(
            Label::new("→")
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
        .child(
            Label::new(to.to_string())
                .size(LabelSize::Small)
                .buffer_font(cx),
        )
}

impl Render for UpdateDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let border = colors.border;
        let header = h_flex()
            .pb_1p5()
            .border_b_1()
            .border_color(border)
            .child(
                div().w(MACHINE_COLUMN).child(
                    Label::new("Machine")
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                ),
            )
            .child(
                div().w(VERSION_COLUMN).child(
                    Label::new("agentZ")
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                ),
            );
        let rows =
            self.rows().into_iter().map(|row| {
                h_flex()
                    .py_1p5()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .w(MACHINE_COLUMN)
                            .child(Label::new(row.label).size(LabelSize::Small).truncate()),
                    )
                    .child(div().w(VERSION_COLUMN).child(render_versions(
                        row.from.as_deref(),
                        &row.to,
                        cx,
                    )))
                    .child(h_flex().flex_1().justify_end().children(
                        row.note.map(|note| {
                            Label::new(note).size(LabelSize::Small).color(Color::Muted)
                        }),
                    ))
            });
        let skipped_count = self.plan.skipped.len();
        let skipped = (skipped_count > 0).then(|| {
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .id("update-dialog-skipped")
                        .debug_selector(|| "update-dialog-skipped".into())
                        .gap_1()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.shows_skipped = !this.shows_skipped;
                            cx.notify();
                        }))
                        .child(
                            Icon::new(if self.shows_skipped {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                        )
                        .child(
                            Label::new(format!("{skipped_count} skipped"))
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                )
                .when(self.shows_skipped, |list| {
                    list.children(self.plan.skipped.iter().map(|skipped| {
                        h_flex()
                            .pl_4()
                            .gap_3()
                            .child(
                                Label::new(skipped.label.clone())
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            )
                            .child(
                                Label::new(skipped.reason.clone())
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            )
                    }))
                })
        });
        let is_reload = self.plan.web_reload.is_some();
        let can_update = self.plan.can_update();
        let sheet = crate::dialog_layout::in_sheet(window);
        dialog_surface(DialogFrame::Card, px(520.), window, cx)
            .debug_selector(|| "update-dialog".into())
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(
                v_flex()
                    .p_5()
                    .gap_3()
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.title()))
                            .child(
                                Label::new(format!("agentZ {}", self.plan.version))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .buffer_font(cx),
                            ),
                    )
                    .child(v_flex().child(header).children(rows))
                    .children(skipped),
            )
            .child(
                h_flex()
                    .gap_2()
                    .px_5()
                    .py_3()
                    .border_t_1()
                    .border_color(border)
                    .bg(dialog_footer_fill(cx))
                    .child(
                        div().flex_1().min_w_0().child(
                            Label::new(self.footer())
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                    .child(
                        div().when(sheet, |cell| cell.flex_1()).child(
                            ActionButton::new("update-dialog-cancel", "Cancel")
                                .style(ActionStyle::Ghost)
                                .when(sheet, |button| {
                                    button
                                        .style(crate::controls::ActionStyle::Outline)
                                        .size(crate::controls::ActionSize::Sheet)
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cancel(&menu::Cancel, window, cx)
                                })),
                        ),
                    )
                    .child(
                        div()
                            .debug_selector(|| "update-dialog-update".into())
                            .when(sheet, |cell| cell.flex_1())
                            .child(
                                ActionButton::new(
                                    "update-dialog-update",
                                    if is_reload { "Reload" } else { "Update" },
                                )
                                .style(ActionStyle::Primary)
                                .disabled(!can_update && !is_reload)
                                .when(sheet, |button| {
                                    button.size(crate::controls::ActionSize::Sheet)
                                })
                                .on_click(cx.listener(
                                    |this, _, window, cx| this.confirm(&menu::Confirm, window, cx),
                                )),
                            ),
                    ),
            )
    }
}
