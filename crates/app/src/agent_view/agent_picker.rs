//! A new thread's agent picker: each agent with its accounts and options, and picking an
//! agent or account.

use std::time::SystemTime;

use agentz_protocol::accounts::{AccountChoice, AccountId, LimitWindow};
use agentz_protocol::agents::{AgentId, InstallState};
use agentz_protocol::thread::ConnectionStatus;
use gpui::{Anchor, AnyElement, App, Context, Entity, Pixels, Point, WeakEntity, Window, point};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_icons::agent_icon;
use crate::confirm_dialog::ConfirmRequest;
use crate::server_client::ServerClient;
use crate::settings_page::{
    AccountEntry, account_entries, account_entry, account_selector, render_entry_avatar,
};
use crate::thread_entity::AgentThread;
use crate::usage_limits::shown_window;

use super::composer::{ChipStyle, icon_picker_chip, picker_chip};
use super::new_thread_choices::Starter;
use super::subthreads::{render_working_dot, working_threads, working_tooltip};
use super::usage::usage_left_label;
use super::{AgentView, AgentViewEvent};

impl AgentView {
    /// The agent, in the composer: a menu of the machine's installed agents. A new thread is
    /// made again with the one picked; a sent thread goes on with it. An agent with two or more
    /// accounts has them in a submenu that opens on hover (`design/chats-2`, topics 9 A and
    /// 10 B), where picking one goes on with the agent on it; the agent's row picks as before.
    pub(super) fn render_agent_picker(
        &self,
        picker: PickerFor,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        let registry = self.registry.clone();
        let current_agent = self.agent_id.clone();
        // A Workspaces draft sits in a workspace, beside its shells, and a chat has no folder
        // to open one in.
        let offers_terminal =
            picker == PickerFor::NewThread && !self.in_workspaces(cx) && !self.is_chat(cx);
        let (id, trigger_id, accounts_id, disabled) = match picker {
            PickerFor::NewThread => (
                "new-thread-agent",
                "new-thread-agent-trigger",
                "new-thread-account",
                self.replacing.is_some(),
            ),
            PickerFor::SentThread { can_switch } => (
                "thread-agent",
                "thread-agent-trigger",
                "thread-account",
                !can_switch,
            ),
        };
        // Narrow, only its icon, with its name in the tooltip.
        let is_compact = self.is_composer_compact();
        let agent_name = self.agent_name(cx);
        let store = self.store.clone();
        let client = self.client.clone();
        let thread_account = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.account);
        // With two or more accounts, the tooltip names the thread's (`design/chats-2`, topic
        // 11 A).
        let account_name = self.agent_id.as_ref().and_then(|agent_id| {
            let accounts = self.client.read(cx).accounts(agent_id);
            (account_entries(&accounts).len() >= 2)
                .then(|| account_entry(&accounts, thread_account).name)
        });
        let tooltip: SharedString = match account_name {
            Some(account) => format!("{agent_name} · {account}").into(),
            None if is_compact => agent_name.clone(),
            None => "Change Agent".into(),
        };
        let menu = PopoverMenu::new(id)
            .menu(move |window, cx| {
                let installed: Vec<(AgentId, SharedString)> = {
                    let registry = registry.read(cx);
                    registry
                        .agents()
                        .iter()
                        .filter(|agent| {
                            agent.supports_current_platform()
                                && matches!(
                                    registry.install_state(agent.id()),
                                    InstallState::Installed { .. }
                                )
                        })
                        .map(|agent| (agent.id().clone(), agent.name().clone()))
                        .collect()
                };
                // What's left of the account each would answer on: this thread's for its own
                // agent, the agent's default for another (`design/composer-2`, topic 10 A).
                let which = crate::app_settings::AppSettingsStore::global(cx)
                    .read(cx)
                    .settings()
                    .usage_window;
                let now = SystemTime::now();
                let rows: Vec<AgentPickerRow> = installed
                    .into_iter()
                    .map(|(agent_id, name)| {
                        let accounts = client.read(cx).accounts(&agent_id);
                        let is_current = current_agent.as_ref() == Some(&agent_id);
                        let account = if is_current {
                            thread_account
                        } else {
                            accounts.new_thread_account()
                        };
                        let entry = account_entry(&accounts, account);
                        let limit_window = (!entry.is_logged_out)
                            .then(|| shown_window(&entry.windows, which, now).cloned())
                            .flatten();
                        let store = store.read(cx);
                        let working = working_threads(store, &agent_id, None);
                        let entries = account_entries(&accounts);
                        let accounts = if entries.len() < 2 {
                            Vec::new()
                        } else {
                            entries
                                .into_iter()
                                .map(|entry| {
                                    let working =
                                        working_threads(store, &agent_id, Some(entry.account));
                                    (entry, working)
                                })
                                .collect()
                        };
                        AgentPickerRow {
                            agent_id,
                            name,
                            is_current,
                            working,
                            limit_window,
                            accounts,
                        }
                    })
                    .collect();
                let has_submenus = rows.iter().any(|row| !row.accounts.is_empty());
                let view = view.clone();
                Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                    for row in &rows {
                        let render = {
                            let row = row.clone();
                            let chevron_room = has_submenus && row.accounts.is_empty();
                            move |_: &mut Window, cx: &mut App| {
                                render_agent_picker_row(id, &row, chevron_room, now, cx)
                            }
                        };
                        let pick = {
                            let view = view.clone();
                            let agent_id = row.agent_id.clone();
                            move |_: &mut Window, cx: &mut App| {
                                let agent_id = agent_id.clone();
                                view.update(cx, |view, cx| view.pick_agent(picker, agent_id, cx))
                                    .log_err();
                            }
                        };
                        if row.accounts.is_empty() {
                            menu = menu.custom_entry(render, pick);
                            continue;
                        }
                        let accounts = {
                            let view = view.clone();
                            let row = row.clone();
                            move |mut menu: ContextMenu,
                                  _: &mut Window,
                                  _: &mut Context<ContextMenu>| {
                                for (entry, working) in &row.accounts {
                                    let account = entry.account;
                                    let is_current = row.is_current && account == thread_account;
                                    let entry = entry.clone();
                                    let working = *working;
                                    let view = view.clone();
                                    let agent_id = row.agent_id.clone();
                                    menu = menu.custom_entry(
                                        move |_, cx| {
                                            render_account_row(
                                                accounts_id,
                                                &entry,
                                                working,
                                                is_current,
                                                now,
                                                cx,
                                            )
                                        },
                                        move |_, cx| {
                                            let agent_id = agent_id.clone();
                                            view.update(cx, |view, cx| {
                                                view.pick_account(picker, agent_id, account, cx)
                                            })
                                            .log_err();
                                        },
                                    );
                                }
                                let view = view.clone();
                                let agent_id = row.agent_id.clone();
                                menu.separator().item(
                                    ContextMenuEntry::new("Manage Accounts…")
                                        .icon(IconName::Settings)
                                        .icon_color(Color::Muted)
                                        .handler(move |_, cx| {
                                            view.update(cx, |_, cx| {
                                                cx.emit(AgentViewEvent::OpenAgentAccounts {
                                                    agent_id: agent_id.clone(),
                                                })
                                            })
                                            .log_err();
                                        }),
                                )
                            }
                        };
                        menu = menu.custom_submenu(row.name.clone(), render, pick, accounts);
                    }
                    menu = menu.separator();
                    if offers_terminal {
                        let view = view.clone();
                        menu = menu.item(
                            ContextMenuEntry::new("Terminal")
                                .icon(IconName::Terminal)
                                .icon_color(Color::Muted)
                                .handler(move |_, cx| {
                                    view.update(cx, |view, cx| {
                                        view.change_new_thread_starter(Starter::Terminal, cx)
                                    })
                                    .log_err();
                                }),
                        );
                    }
                    menu.item(
                        ContextMenuEntry::new("Manage Agents…")
                            .icon(IconName::Settings)
                            .icon_color(Color::Muted)
                            .handler(move |_, cx| {
                                view.update(cx, |_, cx| cx.emit(AgentViewEvent::OpenAgentSettings))
                                    .log_err();
                            }),
                    )
                }))
            })
            .trigger_with_tooltip(
                if is_compact {
                    icon_picker_chip(trigger_id, self.thread_agent_icon(cx)).disabled(disabled)
                } else {
                    picker_chip(
                        trigger_id,
                        self.thread_agent_icon(cx),
                        agent_name,
                        ChipStyle::Strip,
                        !disabled,
                        cx,
                    )
                },
                Tooltip::text(tooltip),
            )
            .anchor(picker.menu_anchor())
            .offset(picker.menu_offset());
        div()
            .debug_selector(move || id.into())
            .child(menu)
            .into_any_element()
    }

    /// An agent picked in the agent picker: a draft is made again with it, on its account for
    /// new threads, and a sent thread goes on with it.
    fn pick_agent(&mut self, picker: PickerFor, agent_id: AgentId, cx: &mut Context<Self>) {
        match picker {
            PickerFor::NewThread => self.change_new_thread_starter(Starter::Agent(agent_id), cx),
            PickerFor::SentThread { .. } => {
                if self.agent_id.as_ref() != Some(&agent_id) {
                    self.switch_agent(agent_id, AccountChoice::Default, cx)
                }
            }
        }
    }

    /// An account picked in an agent's submenu, `None` being the External one: the draft is
    /// made again, or the thread goes on, with that agent on it.
    fn pick_account(
        &mut self,
        picker: PickerFor,
        agent_id: AgentId,
        account: Option<AccountId>,
        cx: &mut Context<Self>,
    ) {
        match picker {
            PickerFor::NewThread => self.change_new_thread_account(agent_id, account, cx),
            PickerFor::SentThread { .. } => {
                let current = self
                    .store
                    .read(cx)
                    .thread(self.thread_id)
                    .map(|thread| thread.account);
                if self.agent_id.as_ref() == Some(&agent_id) && current == Some(account) {
                    return;
                }
                self.switch_agent(agent_id, AccountChoice::of(account), cx)
            }
        }
    }
}

/// An account in an agent's submenu in the agent picker (`design/chats-2`, topic 10 B), on one
/// line: its avatar, its name (and while it's working in threads, a dot that says how many),
/// the window the usage setting picks, closest to running out, and a check on the thread's.
fn render_account_row(
    picker: &'static str,
    entry: &AccountEntry,
    working: usize,
    is_current: bool,
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let which = crate::app_settings::AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .usage_window;
    let selector = account_selector(entry.account);
    let working_selector = format!("{picker}-working-{selector}");
    let row_id = SharedString::from(format!("{picker}-row-{selector}"));
    // Unnamed, the External account is already called "External".
    let is_external = entry.account.is_none() && entry.is_named;
    // Logged out, its last read is out of date.
    let end = if entry.is_logged_out {
        Some(
            Label::new("Logged out")
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
    } else {
        shown_window(&entry.windows, which, now).map(|window| usage_left_label(window, now))
    };
    h_flex()
        .id(row_id)
        .debug_selector(move || format!("{picker}-{selector}"))
        .w_full()
        .gap_1p5()
        .child(render_entry_avatar(entry, px(16.), cx))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(Label::new(entry.name.clone()).truncate())
                .when(is_external, |name| {
                    name.child(
                        Label::new("· External")
                            .size(LabelSize::XSmall)
                            .color(Color::Placeholder),
                    )
                })
                .when(working > 0, |name| {
                    name.child(render_working_dot(working_selector, cx).ml_0p5())
                }),
        )
        .children(end.map(|end| div().pl_3().child(end)))
        .child(div().w(IconSize::Small.rems()).when(is_current, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        }))
        .when(working > 0, |row| {
            row.tooltip(Tooltip::text(working_tooltip(working)))
        })
        .into_any_element()
}

/// An agent in the agent picker: its icon, its name (and while it's working in threads, a dot
/// that says how many), what's left of the account it would answer on, and a check on the
/// thread's. `chevron_room` leaves a submenu's chevron's room after it, so the checks line up.
fn render_agent_picker_row(
    picker: &'static str,
    row: &AgentPickerRow,
    chevron_room: bool,
    now: SystemTime,
    cx: &App,
) -> AnyElement {
    let agent = &row.agent_id.0;
    let working = row.working;
    h_flex()
        .id(SharedString::from(format!("{picker}-row-{agent}")))
        .debug_selector(|| format!("{picker}-{agent}"))
        .w_full()
        .gap_1p5()
        .child(
            agent_icon(&row.agent_id, cx)
                .map(Icon::from_svg_markup)
                .unwrap_or_else(|| Icon::new(IconName::Sparkle))
                .size(IconSize::Small)
                .color(Color::Muted),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_1p5()
                .child(Label::new(row.name.clone()).truncate())
                .when(working > 0, |name| {
                    name.child(render_working_dot(format!("{picker}-working-{agent}"), cx))
                }),
        )
        .children(row.limit_window.as_ref().map(|window| {
            div()
                .debug_selector(|| format!("{picker}-left-{agent}"))
                .pl_3()
                .child(usage_left_label(window, now))
        }))
        .child(div().w(IconSize::Small.rems()).when(row.is_current, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        }))
        .when(chevron_room, |row| {
            row.child(div().flex_none().w(IconSize::Small.rems()))
        })
        .when(working > 0, |row| {
            row.tooltip(Tooltip::text(working_tooltip(working)))
        })
        .into_any_element()
}

/// An installed agent in the agent picker.
#[derive(Clone)]
struct AgentPickerRow {
    agent_id: AgentId,
    name: SharedString,
    /// The thread's agent.
    is_current: bool,
    /// How many threads it's working in.
    working: usize,
    /// What's left of the account it would answer on.
    limit_window: Option<LimitWindow>,
    /// With two or more, its accounts, each with how many threads it's working in.
    accounts: Vec<(AccountEntry, usize)>,
}

/// Which composer a picker is in: a new thread's, made again with what's picked, or a sent
/// thread's, which goes on with it once it `can_switch`.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum PickerFor {
    NewThread,
    SentThread { can_switch: bool },
}

impl PickerFor {
    /// A sent thread's strip is at the bottom of the thread, so its menus open upward; the
    /// new thread screen's is in its middle, with room below.
    fn menu_anchor(self) -> Anchor {
        match self {
            PickerFor::NewThread => Anchor::TopLeft,
            PickerFor::SentThread { .. } => Anchor::BottomLeft,
        }
    }

    fn menu_offset(self) -> Point<Pixels> {
        match self {
            PickerFor::NewThread => point(px(0.), px(4.)),
            PickerFor::SentThread { .. } => point(px(0.), px(-4.)),
        }
    }
}

/// Whether a draft can move to `client`'s machine and, when that machine lacks `agent_id`, the
/// agent it takes there, by its id and name: the one that machine's new threads start with.
pub(super) fn agent_on_machine(
    client: Option<&Entity<ServerClient>>,
    agent_id: &AgentId,
    cx: &App,
) -> (Option<SharedString>, Option<(AgentId, SharedString)>) {
    let Some(client) = client
        .map(|client| client.read(cx))
        .filter(|client| client.is_online())
    else {
        return (Some("Offline".into()), None);
    };
    if client.is_installed(agent_id, cx) {
        return (None, None);
    }
    match client.default_agent(cx) {
        Some(other) => {
            let name = client
                .registry()
                .read(cx)
                .agent(&other)
                .map(|agent| agent.name().clone())
                .unwrap_or_else(|| other.0.clone());
            (None, Some((other, name)))
        }
        None => (Some("No agents installed".into()), None),
    }
}

/// The agent's options: Reauthenticate, Log Out… and Reload Agent, as the agent offers them.
pub(super) fn with_agent_options(
    mut menu: ContextMenu,
    thread: &Entity<AgentThread>,
    view: &WeakEntity<AgentView>,
    agent_name: &SharedString,
    cx: &App,
) -> ContextMenu {
    let (has_auth_methods, supports_logout, can_reload) = {
        let thread = thread.read(cx);
        (
            !thread.auth_methods().is_empty(),
            thread.supports_logout() && thread.status() == &ConnectionStatus::Ready,
            !matches!(thread.status(), ConnectionStatus::Connecting),
        )
    };
    if has_auth_methods {
        let thread = thread.clone();
        menu = menu.entry("Reauthenticate", None, move |_, cx| {
            thread.update(cx, |thread, cx| thread.reauthenticate(cx))
        });
    }
    if supports_logout {
        let thread = thread.clone();
        let view = view.clone();
        let agent_name = agent_name.clone();
        // Asks first: logging out affects every thread with the agent.
        menu = menu.entry("Log Out…", None, move |_, cx| {
            let thread = thread.clone();
            let request = ConfirmRequest::logout(&agent_name, move |_, cx| {
                thread.update(cx, |thread, cx| thread.logout(cx))
            });
            view.update(cx, |_, cx| cx.emit(AgentViewEvent::Confirm(request)))
                .log_err();
        });
    }
    if has_auth_methods || supports_logout {
        menu = menu.separator();
    }
    menu.when(can_reload, |menu| {
        let thread = thread.clone();
        menu.entry("Reload Agent", None, move |_, cx| {
            thread.update(cx, |thread, cx| thread.reload(cx))
        })
    })
}
