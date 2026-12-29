//! The Update dialog (topic 3 A, t3code's UpdateEverythingDialog): "Update 4 machines?", the
//! app marked "restarts last" and each server with its versions, the machines skipped with
//! why, and what t3code can't say: nothing stops, unless a server restarts.

use std::collections::HashSet;

use gpui::{
    App, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, KeyBinding, Subscription,
    Window,
};
use ui::{Tooltip, prelude::*};

use super::Updates;
use super::plan::{AppPlan, UpdatePlan};
use crate::controls::fold_arrow;
use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_footer, dialog_line, dialog_surface, dialog_title,
    footer_button, footer_note,
};
use crate::machines::{MachineId, Machines};
use crate::server_client::VERSION;

const KEY_CONTEXT: &str = "UpdateDialog";
const VERSION_COLUMN: Pixels = px(130.);
/// As wide as the longest note, "agent, updates first".
const NOTE_COLUMN: Pixels = px(136.);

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
    /// The machines it lists something of, those away for now too.
    listed: HashSet<MachineId>,
    shows_skipped: bool,
    _subscriptions: [Subscription; 2],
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
        let subscriptions = [
            cx.observe(&updates, |this, _, cx| this.follow_plan(cx)),
            cx.observe(&Machines::global(cx), |this, _, cx| this.follow_plan(cx)),
        ];
        Self {
            focus_handle,
            listed: plan.machines().collect(),
            plan,
            shows_skipped: false,
            _subscriptions: subscriptions,
        }
    }

    /// Lists what's left to update, and goes once that's nothing: updated elsewhere meanwhile.
    /// A machine whose connection drops for a moment is waited for.
    fn follow_plan(&mut self, cx: &mut Context<Self>) {
        self.plan = UpdatePlan::new(Updates::global(cx).read(cx), cx);
        self.listed.extend(self.plan.machines());
        let machines = Machines::global(cx).read(cx);
        self.listed.retain(|machine| {
            !machines.is_online(*machine, cx)
                || self.plan.machines().any(|listed| listed == *machine)
        });
        if !self.plan.can_update() && self.plan.web_reload.is_none() && self.listed.is_empty() {
            cx.emit(DismissEvent);
        }
        cx.notify();
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if self.plan.web_reload.is_some() {
            Updates::global(cx).read(cx).hard_reload_web();
            cx.emit(DismissEvent);
            return;
        }
        if !self.plan.can_update() {
            return;
        }
        let plan = self.plan.clone();
        Updates::global(cx).update(cx, |updates, cx| updates.start_update(plan, cx));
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
                div().flex_1().child(
                    Label::new("Machine")
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                ),
            )
            .child(
                div().w(VERSION_COLUMN + NOTE_COLUMN).child(
                    Label::new(if self.plan.agents.is_empty() {
                        "agentZ"
                    } else {
                        "Version"
                    })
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
                            .id(SharedString::from(format!("update-row-{}", row.label)))
                            .flex_1()
                            .min_w_0()
                            .pr_2()
                            .tooltip(Tooltip::text(row.label.clone()))
                            .child(Label::new(row.label).size(LabelSize::Small).truncate()),
                    )
                    .child(div().w(VERSION_COLUMN).flex_none().child(render_versions(
                        row.from.as_deref(),
                        &row.to,
                        cx,
                    )))
                    .child(h_flex().w(NOTE_COLUMN).flex_none().justify_end().children(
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
                        .child(fold_arrow(self.shows_skipped))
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
        dialog_surface(DialogFrame::Card, px(520.), window, cx)
            .debug_selector(|| "update-dialog".into())
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .child(
                dialog_body(window)
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(dialog_title(self.title(), window, cx))
                            .child(
                                dialog_line(format!("agentZ {}", self.plan.version))
                                    .buffer_font(cx),
                            ),
                    )
                    .child(v_flex().child(header).children(rows))
                    .children(skipped),
            )
            .child(dialog_footer(
                Some(footer_note(self.footer())),
                vec![
                    footer_button(
                        "update-dialog-cancel",
                        "Cancel",
                        FooterRole::Cancel,
                        false,
                        cx.listener(|this, _, window, cx| this.cancel(&menu::Cancel, window, cx)),
                        window,
                    ),
                    footer_button(
                        "update-dialog-update",
                        if is_reload { "Reload" } else { "Update" },
                        FooterRole::Primary,
                        !can_update && !is_reload,
                        cx.listener(|this, _, window, cx| this.confirm(&menu::Confirm, window, cx)),
                        window,
                    ),
                ],
                window,
                cx,
            ))
    }
}
