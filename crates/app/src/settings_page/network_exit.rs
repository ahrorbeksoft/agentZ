//! An account's Network exit (design/account-sync, topics 4 A, 6 B and 11 A): a row on every
//! account's card, a dropdown of Direct (this machine) and each of your other machines, those
//! whose Agent HTTPS exit is off marked "Exit off". Picking one asks that machine's server for
//! a credential for this machine (`NetworkRequest::GrantExit`) and gives it to this
//! machine's server with the account ([`Request::SetNetworkExit`]): servers don't talk to each
//! other, the app talks to both ([`network_exits`]). A machine whose exit is off asks first,
//! and Turn On turns it on there. While the exit can't be reached, the row says so in red. A
//! synced account's row is its source's route switch too: changing it here tells the source.

use agentz_protocol::Request;
use agentz_protocol::account_sync::AccountSyncRequest;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::https_exit::NetworkExit;
use gpui::{AnyElement, Context, Entity, Window};
use ui::{ContextMenu, DropdownMenu, prelude::*};
use util::ResultExt as _;

use super::account_card::card_row;
use super::account_entries::account_selector;
use super::rows::on_page;
use super::rows::{render_row_description, render_row_title};
use super::{SettingsPage, SettingsPageEvent};
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::{MachineId, network_exits};
use crate::server_client::ServerClient;
use crate::settings_page::rows::SettingsSelect as _;

/// A machine the account could exit through, as the menu lists it.
struct ExitChoice {
    machine: MachineId,
    label: SharedString,
    machine_id: Option<String>,
    exit_on: bool,
    online: bool,
}

impl SettingsPage {
    /// The card's Network exit row, under its limits.
    pub(super) fn render_network_exit(
        &self,
        account: AccountId,
        current: Option<&NetworkExit>,
        exit_error: Option<&str>,
        agent_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selector = account_selector(Some(account));
        let here = self.machines.read(cx).label(self.agents_machine, cx);
        let choices = self.exit_choices(cx);
        let current_machine = current.and_then(|exit| {
            choices
                .iter()
                .find(|choice| choice.machine_id.as_deref() == Some(exit.machine_id.as_str()))
        });
        let label: SharedString = match (current, current_machine) {
            (None, _) => format!("Direct ({here})").into(),
            (Some(_), Some(choice)) => choice.label.clone(),
            (Some(exit), None) => exit.machine_name.clone().into(),
        };
        let current_id = current.map(|exit| exit.machine_id.clone());
        let page = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, {
            let selector = selector.clone();
            move |mut menu, _, _| {
                let direct_selector = format!("network-exit-{selector}-direct");
                let direct_name: SharedString = format!("Direct ({here})").into();
                let is_direct = current_id.is_none();
                menu = menu.custom_entry(
                    move |_, _| {
                        let selector = direct_selector.clone();
                        div()
                            .w(px(250.))
                            .debug_selector(move || selector)
                            .child(render_exit_entry(
                                IconName::Public,
                                direct_name.clone(),
                                is_direct,
                                None,
                            ))
                            .into_any_element()
                    },
                    on_page(&page, move |page, _, cx| {
                        if let Some(whose) = page.exit_account(account, cx) {
                            page.set_network_exit(whose, None, cx)
                        }
                    }),
                );
                for choice in choices {
                    let entry_selector =
                        format!("network-exit-{selector}-{}", choice.machine.slug());
                    let checked = choice.machine_id.is_some() && choice.machine_id == current_id;
                    let hint = if !choice.online {
                        Some("Offline")
                    } else if !choice.exit_on {
                        Some("Exit off")
                    } else {
                        None
                    };
                    let usable = choice.online && choice.machine_id.is_some();
                    let machine = choice.machine;
                    let entry = move |_: &mut Window, _: &mut App| {
                        let selector = entry_selector.clone();
                        div()
                            .w(px(250.))
                            .debug_selector(move || selector)
                            .child(render_exit_entry(
                                IconName::Server,
                                choice.label.clone(),
                                checked,
                                hint,
                            ))
                            .into_any_element()
                    };
                    menu = if usable {
                        menu.custom_entry(
                            entry,
                            on_page(&page, move |page, _, cx| {
                                page.pick_network_exit(account, machine, cx)
                            }),
                        )
                    } else {
                        menu.custom_row(entry)
                    };
                }
                menu.separator().custom_row(|_, _| {
                    div()
                        .w(px(250.))
                        .px_1()
                        .child(
                            Label::new("Machines with Agent HTTPS exit on in their Sharing.")
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        )
                        .into_any_element()
                })
            }
        });
        let id = format!("network-exit-{selector}");
        let icon = if current.is_some() {
            IconName::Server
        } else {
            IconName::Public
        };
        let description = format!(
            "Where {agent_name}'s requests leave from. git, npm and the rest always go direct."
        );
        card_row(
            v_flex()
                .gap_0p5()
                .child(render_row_title("Network exit"))
                .child(render_row_description(description))
                .children(exit_error.map(|error| {
                    div()
                        .debug_selector({
                            let selector = selector.clone();
                            move || format!("network-exit-error-{selector}")
                        })
                        .child(
                            Label::new(error.to_string())
                                .size(LabelSize::Small)
                                .color(Color::Error),
                        )
                }))
                .into_any_element(),
            div()
                .debug_selector({
                    let id = id.clone();
                    move || id
                })
                .child(
                    DropdownMenu::new_with_element(
                        SharedString::from(id),
                        h_flex()
                            .gap_1p5()
                            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                            .child(Label::new(label))
                            .into_any_element(),
                        menu,
                    )
                    .settings_select(),
                )
                .into_any_element(),
        )
    }

    /// The exit's machine as the app names it, else as its server did.
    pub(super) fn exit_machine_label(&self, exit: &NetworkExit, cx: &App) -> SharedString {
        self.exit_choices(cx)
            .into_iter()
            .find(|choice| choice.machine_id.as_deref() == Some(exit.machine_id.as_str()))
            .map_or_else(|| exit.machine_name.clone().into(), |choice| choice.label)
    }

    /// Your other machines, in the order they're listed.
    fn exit_choices(&self, cx: &App) -> Vec<ExitChoice> {
        let machines = self.machines.read(cx);
        machines
            .clients()
            .iter()
            .map(|client| client.read(cx))
            .filter(|client| client.machine() != self.agents_machine)
            .map(|client| ExitChoice {
                machine: client.machine(),
                label: client.label().clone(),
                machine_id: client.machine_id(),
                exit_on: client.https_exit(),
                online: client.is_online(),
            })
            .collect()
    }

    /// A machine picked: through it at once if its exit is on, else after asking.
    fn pick_network_exit(
        &mut self,
        account: AccountId,
        machine: MachineId,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.machines.read(cx).client(machine, cx) else {
            return;
        };
        let Some(whose) = self.exit_account(account, cx) else {
            return;
        };
        if source.read(cx).https_exit() {
            self.set_network_exit(whose, Some(source), cx);
            return;
        }
        let name = source.read(cx).label().to_string();
        let page = cx.weak_entity();
        let request = ConfirmRequest::turn_on_https_exit(&name, move |_, cx| {
            let (whose, source) = (whose.clone(), source.clone());
            page.update(cx, |page, cx| page.turn_on_exit_then_set(whose, source, cx))
                .log_err();
        });
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    /// The open agent's account, on the machine the page shows.
    fn exit_account(&self, account: AccountId, cx: &App) -> Option<ExitAccount> {
        Some(ExitAccount {
            agent_id: self.agent_panel()?.agent_id.clone(),
            account,
            target: self.agents_client(cx),
        })
    }

    /// Turn On: the exit's switch on that machine, then the account through it.
    fn turn_on_exit_then_set(
        &mut self,
        whose: ExitAccount,
        source: Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) {
        let turned_on = network_exits::turn_on_exit(&source, cx);
        cx.spawn(async move |this, cx| {
            let turned_on = turned_on.await;
            this.update(cx, |this, cx| match turned_on {
                Ok(()) => this.set_network_exit(whose, Some(source), cx),
                Err(error) => this.show_network_exit_error(&whose, &error, cx),
            })
            .log_err();
        })
        .detach();
    }

    /// Sets the account's exit: Direct with `None`, else through `source`, with the credential
    /// its server grants this machine. A synced account's source learns of it too, for its
    /// picker's route switch: one setting, shown in both places (topic 3 C).
    fn set_network_exit(
        &mut self,
        whose: ExitAccount,
        source: Option<Entity<ServerClient>>,
        cx: &mut Context<Self>,
    ) {
        tell_sync_source(&whose, source.as_ref(), cx);
        let ExitAccount {
            agent_id,
            account,
            target,
        } = whose.clone();
        let set = match &source {
            Some(source) => network_exits::exit_through(source, &target, agent_id, account, cx),
            None => network_exits::exit_direct(&target, agent_id, account, cx),
        };
        cx.spawn(async move |this, cx| {
            if let Err(error) = set.await {
                this.update(cx, |this, cx| {
                    this.show_network_exit_error(&whose, &error, cx)
                })
                .log_err();
            }
        })
        .detach();
    }

    pub(super) fn show_network_exit_error(
        &mut self,
        whose: &ExitAccount,
        error: &anyhow::Error,
        cx: &mut Context<Self>,
    ) {
        let is_open = self.agents_client(cx) == whose.target
            && self
                .agent_panel_mut()
                .is_some_and(|panel| panel.agent_id == whose.agent_id);
        if is_open {
            self.show_account_error("Couldn't change the Network exit", error, cx);
        } else {
            log::error!(
                "couldn't change {}'s Network exit: {error:#}",
                whose.agent_id.0
            );
        }
    }
}

/// The account an exit is set for, as picked: turning another machine's exit on takes a while,
/// and by then the page can show another agent, whose accounts count from 1 too.
#[derive(Clone)]
pub(super) struct ExitAccount {
    pub(super) agent_id: AgentId,
    pub(super) account: AccountId,
    pub(super) target: Entity<ServerClient>,
}

/// A synced account's exit changed here: its source's route switch for this machine follows,
/// while the app has the source.
fn tell_sync_source(whose: &ExitAccount, exit: Option<&Entity<ServerClient>>, cx: &mut App) {
    let target = whose.target.read(cx);
    let from = target
        .accounts(&whose.agent_id)
        .account(whose.account)
        .and_then(|found| found.synced_from.clone())
        .filter(|from| !from.stopped);
    let (Some(from), Some(machine_id)) = (from, target.machine_id()) else {
        return;
    };
    let Some(source) = super::account_sync::connected_client(&from.machine_id, cx) else {
        return;
    };
    let on = exit.is_some_and(|exit| exit.read(cx).machine_id() == Some(from.machine_id));
    let request = source
        .read(cx)
        .request(Request::AccountSync(AccountSyncRequest::SetRoute {
            agent_id: whose.agent_id.clone(),
            account: from.account,
            machine_id,
            on,
        }));
    cx.background_spawn(async move { request.await.log_err() })
        .detach();
}

fn render_exit_entry(
    icon: IconName,
    name: SharedString,
    checked: bool,
    hint: Option<&'static str>,
) -> AnyElement {
    h_flex()
        .w_full()
        .gap_1p5()
        .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(name).color(if hint.is_some() {
                    Color::Muted
                } else {
                    Color::Default
                })),
        )
        .children(hint.map(|hint| {
            Label::new(hint)
                .size(LabelSize::XSmall)
                .color(Color::Placeholder)
        }))
        // As every other menu of the card marks its choice ([`super::account_card`]).
        .when(checked, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        })
        .into_any_element()
}
