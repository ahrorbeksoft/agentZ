//! The “Synced to” row's dropdown (design/account-sync, topic 1 B): a checkbox per other
//! machine, and under each checked one the switch to route the agent's traffic through this
//! machine. It reads the account from its machine's client as it draws, so a change shows as
//! soon as the server has it.
//!
//! The route switch is the synced account's Network exit on that machine (topic 3 C): on, it's
//! set to this machine through the same two steps as the card's Network exit row, after asking
//! to turn this machine's Agent HTTPS exit on if it's off (topic 6 B); off, it's Direct again.
//! While the app has that machine, the switch shows the exit it has there. A new target starts
//! routed when this machine's exit is on already, and direct otherwise, so checking a machine
//! never asks to open the exit.

use agentz_protocol::Request;
use agentz_protocol::account_sync::AccountSyncRequest;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    Subscription, WeakEntity, Window,
};
use ui::{Checkbox, Switch, ToggleState, prelude::*};
use util::ResultExt as _;

use crate::confirm_dialog::ConfirmRequest;
use crate::machines::{MachineId, Machines, network_exits};
use crate::server_client::ServerClient;
use crate::settings_page::network_exit::ExitAccount;
use crate::settings_page::{SettingsPage, SettingsPageEvent};
use crate::times::format_ago;

pub(crate) struct SyncTargetsPicker {
    /// The page, for the dialog that asks to turn the exit on, and what failed.
    page: WeakEntity<SettingsPage>,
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
        page: WeakEntity<SettingsPage>,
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
            // The route switch shows each target's exit as its machine has it.
            let others: Vec<Entity<ServerClient>> = machines
                .read(cx)
                .clients()
                .iter()
                .filter(|client| **client != source)
                .cloned()
                .collect();
            for client in others {
                subscriptions.push(cx.observe(&client, |_, _, cx| cx.notify()));
            }
        }
        Self {
            page,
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
                // Routed when this machine already lets others out through it.
                route_through_source: self.source.read(cx).https_exit(),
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
        let failure = if on {
            format!("Couldn't sync to {}", target.label)
        } else {
            format!("Couldn't stop syncing to {}", target.label)
        };
        let change = self.source.read(cx).request(Request::AccountSync(request));
        let page = self.page.clone();
        // It says so by the account, though the dropdown may have closed by then.
        cx.spawn(async move |_, cx| {
            if let Err(error) = change.await {
                page.update(cx, |page, cx| page.show_account_error(&failure, &error, cx))
                    .log_err();
            }
        })
        .detach();
    }

    /// The route switch: through this machine at once if its exit is on, else after asking.
    fn set_route(&mut self, target: &TargetMachine, on: bool, cx: &mut Context<Self>) {
        let route = Route {
            page: self.page.clone(),
            source: self.source.clone(),
            agent_id: self.agent_id.clone(),
            account: self.account,
            target: target.machine,
        };
        if !on || self.source.read(cx).https_exit() {
            route.set(on, cx);
            return;
        }
        // The dialog outlives the dropdown, which closes as it opens.
        let name = self.source.read(cx).label().to_string();
        let request = ConfirmRequest::turn_on_https_exit(&name, move |_, cx| {
            let route = route.clone();
            let turned_on = network_exits::turn_on_exit(&route.source, cx);
            cx.spawn(async move |cx| match turned_on.await {
                Ok(()) => cx.update(|cx| route.set(true, cx)),
                Err(error) => cx.update(|cx| route.failed(&error, cx)),
            })
            .detach();
        });
        self.page
            .update(cx, |_, cx| cx.emit(SettingsPageEvent::Confirm(request)))
            .log_err();
    }

    /// The synced account on the target, while the app has the target.
    fn synced_there(
        &self,
        target: &TargetMachine,
        cx: &App,
    ) -> Option<agentz_protocol::accounts::Account> {
        synced_account(
            &self.source,
            &self.agent_id,
            self.account,
            target.machine,
            cx,
        )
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
        // Its exit there, while the app has it; else what this machine last asked for.
        let exits_here = self.synced_there(&target, cx).map(|found| {
            found
                .choices
                .network_exit
                .is_some_and(|exit| Some(exit.machine_id) == self.source.read(cx).machine_id())
        });
        let line = match &synced {
            Some(synced) => synced
                .last_synced
                .map(|at| format!("synced {}", format_ago(at, crate::clock::now()))),
            None if !target.online => Some("Not connected".to_string()),
            None => None,
        };
        let route = synced.as_ref().map(|synced| {
            let target = target.clone();
            let on = exits_here.unwrap_or(synced.route_through_source);
            // Its exit is set on that machine, so only while the app has it.
            let route_disabled = !target.online;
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
                        .child(
                            Switch::new(("sync-route", index), on.into())
                                .disabled(route_disabled)
                                .on_click(cx.listener(move |this, state: &ToggleState, _, cx| {
                                    this.set_route(&target, *state == ToggleState::Selected, cx)
                                })),
                        ),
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

/// What the route switch changes, kept apart from the dropdown, which closes when the dialog
/// that asks first opens.
#[derive(Clone)]
struct Route {
    page: WeakEntity<SettingsPage>,
    source: Entity<ServerClient>,
    agent_id: AgentId,
    account: AccountId,
    target: MachineId,
}

impl Route {
    /// The source keeps the switch for the login it sends, then the synced account's exit on
    /// the target is set: through the source, or Direct. Before the target has the account,
    /// the login push that adds it sets the exit ([`Machines::sync_logins`]).
    fn set(self, on: bool, cx: &mut App) {
        let Some(machines) = Machines::try_global(cx) else {
            return;
        };
        let Some(target) = machines.read(cx).client(self.target, cx) else {
            return;
        };
        let Some(machine_id) = target.read(cx).machine_id() else {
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
        cx.spawn(async move |cx| {
            if let Err(error) = request.await {
                cx.update(|cx| self.failed(&error, cx));
                return;
            }
            let set = cx.update(|cx| {
                let found =
                    synced_account(&self.source, &self.agent_id, self.account, self.target, cx);
                let source_id = self.source.read(cx).machine_id();
                if let Some(source_id) = &source_id {
                    machines.update(cx, |machines, cx| {
                        drop(machines.push_login_now(
                            source_id,
                            &self.agent_id,
                            self.account,
                            self.target,
                            cx,
                        ))
                    });
                }
                let found = found?;
                let exits_here = found
                    .choices
                    .network_exit
                    .as_ref()
                    .is_some_and(|exit| Some(&exit.machine_id) == source_id.as_ref());
                Some(match (on, exits_here) {
                    (true, _) => network_exits::exit_through(
                        &self.source,
                        &target,
                        self.agent_id.clone(),
                        found.id,
                        cx,
                    ),
                    (false, true) => {
                        network_exits::exit_direct(&target, self.agent_id.clone(), found.id, cx)
                    }
                    (false, false) => return None,
                })
            });
            if let Some(set) = set
                && let Err(error) = set.await
            {
                cx.update(|cx| self.failed(&error, cx));
            }
        })
        .detach();
    }

    fn failed(&self, error: &anyhow::Error, cx: &mut App) {
        log::info!(
            "routing through {}: {error:#}",
            self.source.read(cx).label()
        );
        let whose = ExitAccount {
            agent_id: self.agent_id.clone(),
            account: self.account,
            target: self.source.clone(),
        };
        self.page
            .update(cx, |page, cx| {
                page.show_network_exit_error(&whose, error, cx)
            })
            .log_err();
    }
}

/// `account` of `source`'s machine as synced to `target`, if that machine has it.
fn synced_account(
    source: &Entity<ServerClient>,
    agent_id: &AgentId,
    account: AccountId,
    target: MachineId,
    cx: &App,
) -> Option<agentz_protocol::accounts::Account> {
    let source_id = source.read(cx).machine_id()?;
    let machines = Machines::try_global(cx)?;
    let target = machines.read(cx).client(target, cx)?;
    target
        .read(cx)
        .agent_accounts(agent_id)?
        .accounts
        .iter()
        .find(|found| {
            found
                .synced_from
                .as_ref()
                .is_some_and(|from| from.machine_id == source_id && from.account == account)
        })
        .cloned()
}
