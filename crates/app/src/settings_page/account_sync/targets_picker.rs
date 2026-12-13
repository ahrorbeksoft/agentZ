//! The “Synced to” row's dropdown (design/account-sync, topic 1 B): a checkbox per other
//! machine, and under each checked one the switch to route the agent's traffic through this
//! machine. It reads the account from its machine's client as it draws, so a change shows as
//! soon as the server has it.

use agentz_protocol::Request;
use agentz_protocol::account_sync::AccountSyncRequest;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    Subscription, Window,
};
use ui::{Checkbox, Switch, ToggleState, prelude::*};

use crate::machines::{MachineId, Machines};
use crate::server_client::ServerClient;
use crate::sidebar::format_relative_time;

pub(crate) struct SyncTargetsPicker {
    /// The account's machine.
    source: Entity<ServerClient>,
    agent_id: AgentId,
    agent_name: SharedString,
    account: AccountId,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

/// Another machine, as the picker offers it.
#[derive(Clone)]
struct TargetMachine {
    machine: MachineId,
    label: SharedString,
    icon: IconName,
    /// `None` until the app has reached its server once.
    machine_id: Option<String>,
    online: bool,
}

impl SyncTargetsPicker {
    pub(crate) fn new(
        source: Entity<ServerClient>,
        agent_id: AgentId,
        agent_name: SharedString,
        account: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let mut subscriptions = vec![cx.observe(&source, |_, _, cx| cx.notify())];
        if let Some(machines) = Machines::try_global(cx) {
            subscriptions.push(cx.observe(&machines, |_, _, cx| cx.notify()));
        }
        Self {
            source,
            agent_id,
            agent_name,
            account,
            focus_handle,
            _subscriptions: subscriptions,
        }
    }

    fn targets(&self, cx: &App) -> Vec<TargetMachine> {
        let Some(machines) = Machines::try_global(cx) else {
            return Vec::new();
        };
        let machines = machines.read(cx);
        let source = self.source.read(cx).machine();
        machines
            .clients()
            .iter()
            .map(|client| client.read(cx))
            .filter(|client| client.machine() != source)
            .map(|client| TargetMachine {
                machine: client.machine(),
                label: client.label().clone(),
                icon: machines.machine_icon(client.machine(), cx),
                machine_id: client.machine_id(),
                online: client.is_online(),
            })
            .collect()
    }

    fn set_target(&mut self, target: &TargetMachine, on: bool, cx: &mut Context<Self>) {
        let Some(machine_id) = target.machine_id.clone() else {
            return;
        };
        let request = if on {
            AccountSyncRequest::AddTarget {
                agent_id: self.agent_id.clone(),
                account: self.account,
                machine_id,
                machine_name: target.label.to_string(),
                // Direct until it's asked for: routing needs the source's exit.
                route_through_source: false,
            }
        } else {
            // Its login there goes now while it's connected, else at its next pull.
            if let (Some(source_id), Some(machines)) =
                (self.source.read(cx).machine_id(), Machines::try_global(cx))
                && let Some(client) = machines.read(cx).client(target.machine, cx)
            {
                client.read(cx).send(
                    Request::AccountSync(AccountSyncRequest::SourceStopped {
                        machine_id: source_id,
                        agent_id: Some(self.agent_id.clone()),
                        account: Some(self.account),
                    }),
                    cx,
                );
            }
            AccountSyncRequest::RemoveTarget {
                agent_id: self.agent_id.clone(),
                account: self.account,
                machine_id,
            }
        };
        self.source.read(cx).send(Request::AccountSync(request), cx);
    }

    fn set_route(&mut self, target: &TargetMachine, on: bool, cx: &mut Context<Self>) {
        let Some(machine_id) = target.machine_id.clone() else {
            return;
        };
        let request =
            self.source
                .read(cx)
                .request(Request::AccountSync(AccountSyncRequest::SetRoute {
                    agent_id: self.agent_id.clone(),
                    account: self.account,
                    machine_id,
                    on,
                }));
        // The machine learns of it with the login, which goes again at once while the app
        // has both.
        let (agent_id, account, machine) = (self.agent_id.clone(), self.account, target.machine);
        cx.spawn(async move |this, cx| {
            if util::ResultExt::log_err(request.await).is_none() {
                return;
            }
            this.update(cx, |this, cx| {
                let Some(source_id) = this.source.read(cx).machine_id() else {
                    return;
                };
                if let Some(machines) = Machines::try_global(cx) {
                    machines.update(cx, |machines, cx| {
                        machines.push_login_now(&source_id, &agent_id, account, machine, cx)
                    });
                }
            })
            .ok();
        })
        .detach();
    }

    fn render_target(
        &self,
        index: usize,
        target: TargetMachine,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let source_label = self.source.read(cx).label().clone();
        let accounts = self.source.read(cx).accounts(&self.agent_id);
        let synced = target.machine_id.as_ref().and_then(|machine_id| {
            accounts
                .account(self.account)?
                .sync_targets
                .iter()
                .find(|synced| synced.machine_id == *machine_id)
                .cloned()
        });
        let checked = synced.is_some();
        // A machine that isn't connected can still be unchecked.
        let disabled = target.machine_id.is_none() || (!target.online && !checked);
        let line = match &synced {
            Some(synced) => synced.last_synced.map(|at| {
                match format_relative_time(at, crate::clock::now()).as_str() {
                    "now" => "synced just now".to_string(),
                    ago => format!("synced {ago} ago"),
                }
            }),
            None if !target.online => Some("Not connected".to_string()),
            None => None,
        };
        let route = synced.as_ref().map(|synced| {
            let target = target.clone();
            let on = synced.route_through_source;
            h_flex()
                .pl(px(46.))
                .pt_1()
                .gap(px(10.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_px()
                        .child(
                            Label::new(format!("Route AI traffic through {source_label}"))
                                .size(LabelSize::Small),
                        )
                        .child(
                            Label::new(format!(
                                "{}'s requests leave from {source_label}'s internet \
                                 connection; git, npm and the rest go direct.",
                                self.agent_name
                            ))
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
                        ),
                )
                .child(
                    div()
                        .debug_selector(move || format!("sync-route-{index}"))
                        .child(Switch::new(("sync-route", index), on.into()).on_click(
                            cx.listener(move |this, state: &ToggleState, _, cx| {
                                this.set_route(&target, *state == ToggleState::Selected, cx)
                            }),
                        )),
                )
        });
        let toggled = target.clone();
        v_flex()
            .px_3()
            .py_2()
            .when(disabled, |row| row.opacity(0.5))
            .child(
                h_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .debug_selector(move || format!("sync-target-{index}"))
                            .child(
                                Checkbox::new(("sync-target", index), checked.into())
                                    .disabled(disabled)
                                    .on_click(cx.listener(
                                        move |this, state: &ToggleState, _, cx| {
                                            this.set_target(
                                                &toggled,
                                                *state == ToggleState::Selected,
                                                cx,
                                            )
                                        },
                                    )),
                            ),
                    )
                    .child(
                        Icon::new(target.icon)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Label::new(target.label).truncate()),
                    )
                    .children(line.map(|line| {
                        Label::new(line)
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder)
                    })),
            )
            .children(route)
            .into_any_element()
    }
}

impl EventEmitter<DismissEvent> for SyncTargetsPicker {}

impl Focusable for SyncTargetsPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SyncTargetsPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let targets = self.targets(cx);
        let colors = cx.theme().colors().clone();
        let rows: Vec<AnyElement> = if targets.is_empty() {
            vec![
                div()
                    .px_3()
                    .py_2()
                    .child(
                        Label::new("Add another machine in Settings › Machines to sync to it.")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            ]
        } else {
            targets
                .into_iter()
                .enumerate()
                .map(|(index, target)| self.render_target(index, target, cx))
                .collect()
        };
        let count = rows.len();
        v_flex()
            .debug_selector(|| "sync-targets-picker".into())
            .key_context("SyncTargetsPicker")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .w(px(340.))
            .py_1()
            .elevation_2(cx)
            .children(rows.into_iter().enumerate().map(|(index, row)| {
                div()
                    .when(index + 1 < count, |row| {
                        row.border_b_1().border_color(colors.border)
                    })
                    .child(row)
            }))
    }
}
