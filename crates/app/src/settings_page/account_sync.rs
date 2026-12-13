//! Account sync on an account's card (design/account-sync): on a local account, the “Synced
//! to” row with its picker (topic 1 B, in `targets_picker`) and Claude's long-lived login while
//! agentZ makes it (topic 2); on a synced one, its “Synced from” tag and row with Sync Now, and
//! Remove from <machine>… (topic 3 C). Settings › Sharing lists the machines using this one
//! (`network_access::machines_using`).

mod targets_picker;

use agentz_protocol::Request;
use agentz_protocol::account_sync::{AccountSyncRequest, LongLivedLogin, SyncedFrom};
use agentz_protocol::accounts::{Account, AccountId, AccountSupport, AgentAccounts};
use agentz_protocol::agents::AgentId;
use agentz_protocol::network::NetworkRequest;
use agentz_protocol::terminal::TerminalKey;
use gpui::{AnyElement, App, AppContext as _, Context, Entity, Window};
use ui::{PopoverMenu, prelude::*};

use super::account_entries::{account_selector, account_tag};
use super::{AVATAR_SIZE, SettingsPage};
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::{ActionButton, ActionStyle};
use crate::machines::Machines;
use crate::server_client::ServerClient;
use crate::sidebar::format_relative_time;
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use targets_picker::SyncTargetsPicker;

/// The long-lived login's terminal, as a terminal login's.
const LONG_LIVED_TERMINAL_HEIGHT: Pixels = px(150.);

/// The name a machine goes by in the app, from its server's id; else the name it was synced
/// under.
pub(super) fn machine_label(machine_id: &str, fallback: &str, cx: &App) -> SharedString {
    Machines::try_global(cx)
        .and_then(|machines| {
            machines
                .read(cx)
                .clients()
                .iter()
                .map(|client| client.read(cx))
                .find(|client| client.machine_id().as_deref() == Some(machine_id))
                .map(|client| client.label().clone())
        })
        .unwrap_or_else(|| fallback.to_string().into())
}

/// The machine's client in the app while it's connected, by its server's id.
pub(super) fn connected_client(machine_id: &str, cx: &App) -> Option<Entity<ServerClient>> {
    let machines = Machines::try_global(cx)?;
    machines
        .read(cx)
        .clients()
        .iter()
        .find(|client| {
            let client = client.read(cx);
            client.is_online() && client.machine_id().as_deref() == Some(machine_id)
        })
        .cloned()
}

/// Whether the account's login can go to other machines: never Antigravity's, a key
/// account's only for agents whose other logins stay put, and never one synced here itself.
pub(super) fn can_sync(account: &Account, support: &AccountSupport) -> bool {
    account.synced_from.is_none() && support.login_sync.syncs(account.logs_in_with_key)
}

/// The tags beside a synced account's name: “Synced from This Mac”. (“via This Mac IP” is the
/// network exit's.)
pub(super) fn synced_tags(account: Option<&Account>, cx: &App) -> Vec<AnyElement> {
    let Some(from) = account.and_then(|account| account.synced_from.as_ref()) else {
        return Vec::new();
    };
    let selector = format!(
        "account-tag-synced-{}",
        account_selector(account.map(|account| account.id))
    );
    let source = machine_label(&from.machine_id, &from.machine_name, cx);
    vec![
        account_tag(format!("Synced from {source}"), Color::Muted, cx)
            .debug_selector(move || selector)
            .into_any_element(),
    ]
}

/// A source account's line: a small tag per machine it's synced to.
pub(super) fn target_tags(account: Option<&Account>, cx: &App) -> Vec<AnyElement> {
    let Some(account) = account else {
        return Vec::new();
    };
    account
        .sync_targets
        .iter()
        .map(|target| {
            let label = machine_label(&target.machine_id, &target.machine_name, cx);
            let selector = format!("account-tag-target-{}-{label}", account.id);
            account_tag(label, Color::Muted, cx)
                .debug_selector(move || selector)
                .into_any_element()
        })
        .collect()
}

impl SettingsPage {
    /// The card's sync rows, over “When a limit is reached”.
    pub(super) fn render_account_sync_rows(
        &self,
        account: Option<AccountId>,
        accounts: &AgentAccounts,
        support: &AccountSupport,
        agent_name: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(found) = account.and_then(|id| accounts.account(id)) else {
            return Vec::new();
        };
        if let Some(from) = &found.synced_from {
            return vec![self.render_synced_from(found.id, from, cx)];
        }
        if !can_sync(found, support) {
            return Vec::new();
        }
        let mut rows = vec![self.render_synced_to(found, agent_name, cx)];
        rows.extend(self.render_long_lived_login(found, agent_name, window, cx));
        rows
    }

    /// “Synced to”, with a button naming the machines, which drops down the picker.
    fn render_synced_to(
        &self,
        account: &Account,
        agent_name: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let names: Vec<String> = account
            .sync_targets
            .iter()
            .map(|target| machine_label(&target.machine_id, &target.machine_name, cx).into())
            .collect();
        let label = if names.is_empty() {
            "Not synced".to_string()
        } else {
            names.join(", ")
        };
        let source = self.agents_client(cx);
        let (agent_id, agent_name, id) = (
            self.agent_panel()
                .map(|panel| panel.agent_id.clone())
                .unwrap_or_else(|| agentz_protocol::agents::AgentId::new("")),
            agent_name.clone(),
            account.id,
        );
        let selector = format!("synced-to-{}", account.id);
        let page = cx.weak_entity();
        card_row(
            Label::new("Synced to")
                .size(LabelSize::Small)
                .into_any_element(),
            div()
                .debug_selector({
                    let selector = selector.clone();
                    move || selector
                })
                .child(
                    PopoverMenu::new(SharedString::from(selector.clone()))
                        .menu(move |window, cx| {
                            let (source, agent_id, agent_name) =
                                (source.clone(), agent_id.clone(), agent_name.clone());
                            let page = page.clone();
                            Some(cx.new(|cx| {
                                SyncTargetsPicker::new(
                                    page, source, agent_id, agent_name, id, window, cx,
                                )
                            }))
                        })
                        .trigger(
                            Button::new(SharedString::from(format!("{selector}-button")), label)
                                .style(ButtonStyle::Outlined)
                                .label_size(LabelSize::Small)
                                .end_icon(
                                    Icon::new(IconName::ChevronDown)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        )
                        .anchor(gpui::Anchor::TopRight)
                        .offset(gpui::point(px(0.), px(4.))),
                )
                .into_any_element(),
        )
    }

    /// Claude's long-lived login while agentZ makes it, in a terminal under the row as a
    /// terminal login runs, or why it couldn't.
    fn render_long_lived_login(
        &self,
        account: &Account,
        agent_name: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = account.id;
        match &account.long_lived_login {
            LongLivedLogin::Idle => None,
            LongLivedLogin::Running => {
                let client = self.agents_client(cx);
                let agent_id = self.agent_panel()?.agent_id.clone();
                let key = TerminalKey::LongLivedLogin {
                    agent_id,
                    account: id,
                };
                let view = window.use_keyed_state(
                    SharedString::from(format!("long-lived-login-{id}")),
                    cx,
                    move |_, cx| {
                        let terminal = Terminal::shared(&client, key, cx);
                        cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx))
                    },
                );
                let view = view.read(cx).clone();
                Some(
                    v_flex()
                        .debug_selector(move || format!("long-lived-login-{id}"))
                        .pl(px(16.) + AVATAR_SIZE + px(12.))
                        .pr_4()
                        .py_2()
                        .gap_2()
                        .child(
                            div()
                                .w_full()
                                .h(LONG_LIVED_TERMINAL_HEIGHT)
                                .rounded(px(6.))
                                .border_1()
                                .border_color(cx.theme().colors().border)
                                .overflow_hidden()
                                .child(view),
                        )
                        .child(
                            Label::new(format!(
                                "Approve {agent_name}'s long-lived login in your browser. \
                                 agentZ keeps it for the machines this account syncs to."
                            ))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                        )
                        .into_any_element(),
                )
            }
            LongLivedLogin::Failed(reason) => Some(card_row(
                Label::new(format!("Couldn't make the long-lived login: {reason}"))
                    .size(LabelSize::Small)
                    .color(Color::Error)
                    .into_any_element(),
                div()
                    .debug_selector(move || format!("long-lived-login-retry-{id}"))
                    .child(
                        ActionButton::new(
                            SharedString::from(format!("long-lived-login-retry-{id}")),
                            "Try Again",
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.make_long_lived_login(id, cx)),
                        ),
                    )
                    .into_any_element(),
            )),
        }
    }

    fn make_long_lived_login(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let request = Request::AccountSync(AccountSyncRequest::MakeLongLivedLogin {
            agent_id: panel.agent_id.clone(),
            account,
        });
        self.send_account_request(request, "Couldn't start the long-lived login", cx);
    }

    /// “Synced from This Mac”, when it last did or why it couldn't, and Sync Now.
    fn render_synced_from(
        &self,
        account: AccountId,
        from: &SyncedFrom,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let source = machine_label(&from.machine_id, &from.machine_name, cx);
        let now = crate::clock::now();
        let ago = |at| match format_relative_time(at, now).as_str() {
            "now" => "just now".to_string(),
            ago => format!("{ago} ago"),
        };
        let (state, color) = if from.stopped {
            (
                from.error
                    .clone()
                    .unwrap_or_else(|| format!("{source} stopped syncing this account.")),
                Color::Error,
            )
        } else if let Some(error) = &from.error {
            let last = from
                .last_synced
                .map(|at| format!(" · last synced {}", ago(at)))
                .unwrap_or_default();
            (format!("Couldn't sync: {error}{last}"), Color::Error)
        } else {
            (from.last_synced.map(ago).unwrap_or_default(), Color::Muted)
        };
        let selector = format!("synced-from-{account}");
        card_row(
            v_flex()
                .gap_px()
                .child(Label::new(format!("Synced from {source}")).size(LabelSize::Small))
                .when(!state.is_empty(), |column| {
                    column.child(
                        div()
                            .debug_selector(move || format!("synced-state-{account}"))
                            .child(Label::new(state).size(LabelSize::Small).color(color)),
                    )
                })
                .into_any_element(),
            div()
                .debug_selector(move || format!("sync-now-{account}"))
                .when(!from.stopped, |button| {
                    button.child(
                        ActionButton::new(SharedString::from(selector), "Sync Now")
                            .style(ActionStyle::Outline)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.sync_now(account, cx)),
                            ),
                    )
                })
                .into_any_element(),
        )
    }

    /// Sync Now: the app sends the login again while it has the source, else this machine's
    /// server asks the source for it.
    fn sync_now(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let agent_id = panel.agent_id.clone();
        let client = self.agents_client(cx);
        let from = client
            .read(cx)
            .accounts(&agent_id)
            .account(account)
            .and_then(|found| found.synced_from.clone());
        let Some(from) = from else {
            return;
        };
        let machine = self.agents_machine;
        let pushed = Machines::try_global(cx).is_some_and(|machines| {
            machines.update(cx, |machines, cx| {
                machines.push_login_now(&from.machine_id, &agent_id, from.account, machine, cx)
            })
        });
        if !pushed {
            let request = Request::AccountSync(AccountSyncRequest::Pull { agent_id, account });
            self.send_account_request(request, "Couldn't sync", cx);
        }
    }

    /// Remove from <machine>…: deletes the synced login here, and the account with its
    /// sessions; the source keeps its own.
    pub(super) fn confirm_remove_synced(
        &mut self,
        account: AccountId,
        name: SharedString,
        cx: &mut Context<Self>,
    ) {
        let machine = self.machines.read(cx).label(self.agents_machine, cx);
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let agent_id = panel.agent_id.clone();
        let from = self
            .agents_client(cx)
            .read(cx)
            .accounts(&agent_id)
            .account(account)
            .and_then(|found| found.synced_from.clone());
        let source = from
            .as_ref()
            .map(|from| machine_label(&from.machine_id, &from.machine_name, cx))
            .unwrap_or_else(|| "Its machine".into());
        let page = cx.weak_entity();
        let request =
            ConfirmRequest::remove_synced_account(&name, &machine, &source, move |_, cx| {
                // The source stops at once while the app has it, else when this machine's
                // server tells it, and so does its exit for this machine when nothing else
                // here goes out through it.
                if let Some(from) = &from
                    && let Some(client) = connected_client(&from.machine_id, cx)
                    && let Some(here) = page.upgrade().map(|page| page.read(cx).agents_client(cx))
                    && let Some(target) = here.read(cx).machine_id()
                {
                    client.read(cx).send(
                        Request::AccountSync(AccountSyncRequest::RemoveTarget {
                            agent_id: agent_id.clone(),
                            account: from.account,
                            machine_id: target.clone(),
                        }),
                        cx,
                    );
                    if only_one_through(here.read(cx), &agent_id, account, &from.machine_id) {
                        client
                            .read(cx)
                            .network_request(NetworkRequest::RevokeExit(target), cx)
                            .detach_and_log_err(cx);
                    }
                }
                page.update(cx, |page, cx| page.remove_account(account, cx))
                    .ok();
            });
        cx.emit(super::SettingsPageEvent::Confirm(request));
    }
}

/// Whether the account is the only one on `client`'s machine going out through
/// `machine_id`'s exit.
fn only_one_through(
    client: &ServerClient,
    agent_id: &AgentId,
    account: AccountId,
    machine_id: &str,
) -> bool {
    let mut through = client
        .all_accounts()
        .iter()
        .flat_map(|(found_agent, accounts)| {
            accounts
                .accounts
                .iter()
                .filter(|found| {
                    found
                        .choices
                        .network_exit
                        .as_ref()
                        .is_some_and(|exit| exit.machine_id == machine_id)
                })
                .map(move |found| (found_agent, found.id))
        });
    through.next() == Some((agent_id, account)) && through.next().is_none()
}

/// A row of the card's settings, past the avatar: what it is, and its control.
fn card_row(title: AnyElement, control: AnyElement) -> AnyElement {
    h_flex()
        .pl(px(16.) + AVATAR_SIZE + px(12.))
        .pr_4()
        .py(px(4.))
        .gap_6()
        .justify_between()
        .child(div().flex_1().min_w_0().child(title))
        .child(div().flex_none().child(control))
        .into_any_element()
}
