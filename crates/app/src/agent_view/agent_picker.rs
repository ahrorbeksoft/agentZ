//! Who can answer, for the who-answers menu: each agent with its accounts and options, and
//! picking an agent or account.

use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::accounts::{AccountChoice, AccountId, LimitWindow};
use agentz_protocol::agents::{AgentId, InstallState};
use agentz_protocol::thread::ConnectionStatus;
use gpui::{Anchor, AnyElement, App, Context, Entity, Pixels, Point, WeakEntity, point};
use ui::{ContextMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_icons::agent_logo_or;
use crate::confirm_dialog::ConfirmRequest;
use crate::model_picker::{AgentChoice, AgentChoices, ChoiceItem};
use crate::project_store::ProjectStore;
use crate::registry_store::AgentRegistryStore;
use crate::server_client::ServerClient;
use crate::settings_page::{
    AccountEntry, account_entries, account_entry, account_selector, render_entry_avatar,
};
use crate::thread_entity::AgentThread;
use crate::usage_limits::shown_window;

use super::new_thread_choices::Starter;
use super::subthreads::{render_working_dot, working_threads, working_tooltip};
use super::usage::usage_left_label;
use super::{AgentView, AgentViewEvent};

impl AgentView {
    /// Who can answer, for the top of the who-answers menu (`design/composer-subthreads`,
    /// topic 1 A): the machine's installed agents, read as the menu opens. A new thread is made
    /// again with the one picked; a sent thread goes on with it between turns. An agent with
    /// two or more accounts has them beside its row
    /// (`design/chats-2`, topics 9 A and 10 B), where picking one goes on with the agent on
    /// it; the agent's row picks as before.
    pub(super) fn agent_choices_source(
        &self,
        picker: PickerFor,
        cx: &Context<Self>,
    ) -> AgentChoicesSource {
        // A Workspaces draft sits in a workspace, beside its shells, and a chat has no folder
        // to open one in.
        let offers_terminal =
            picker == PickerFor::NewThread && !self.in_workspaces(cx) && !self.is_chat(cx);
        let (agent_id, account) = self.shown_agent(cx).unzip();
        AgentChoicesSource {
            view: cx.weak_entity(),
            picker,
            registry: self.registry.clone(),
            client: self.client.clone(),
            store: self.store.clone(),
            thread: self.thread.clone(),
            can_switch: picker == PickerFor::NewThread || self.can_switch_agents(cx),
            current_agent: agent_id,
            current_account: account.flatten(),
            offers_terminal,
        }
    }

    /// The agent and account the composer shows.
    pub(super) fn shown_agent(&self, cx: &App) -> Option<(AgentId, Option<AccountId>)> {
        let thread = self.store.read(cx).thread(self.thread_id);
        let agent_id = self.agent_id.clone()?;
        Some((agent_id, thread.and_then(|thread| thread.account)))
    }

    /// An agent picked in the agent picker: a draft is made again with it, on its account for
    /// new threads, and a sent thread goes on with it.
    pub(super) fn pick_agent(
        &mut self,
        picker: PickerFor,
        agent_id: AgentId,
        cx: &mut Context<Self>,
    ) {
        match picker {
            PickerFor::NewThread => self.change_new_thread_starter(Starter::Agent(agent_id), cx),
            PickerFor::SentThread => {
                let shown = self.shown_agent(cx).map(|(agent_id, _)| agent_id);
                if shown.as_ref() != Some(&agent_id) {
                    self.switch_agent(agent_id, AccountChoice::Default, cx)
                }
            }
        }
    }

    /// An account picked in an agent's submenu, `None` being the External one: the draft is
    /// made again, or the thread goes on, with that agent on it.
    pub(super) fn pick_account(
        &mut self,
        picker: PickerFor,
        agent_id: AgentId,
        account: Option<AccountId>,
        cx: &mut Context<Self>,
    ) {
        match picker {
            PickerFor::NewThread => self.change_new_thread_account(agent_id, account, cx),
            PickerFor::SentThread => {
                if self.shown_agent(cx) == Some((agent_id.clone(), account)) {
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
/// thread's.
fn render_agent_picker_row(
    picker: &'static str,
    row: &AgentPickerRow,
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
            agent_logo_or(&row.agent_id, IconName::Sparkle, Color::Muted, cx).size(IconSize::Small),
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
        .when(working > 0, |row| {
            row.tooltip(Tooltip::text(working_tooltip(working)))
        })
        .into_any_element()
}

/// An installed agent in the agent picker.
struct AgentPickerRow {
    agent_id: AgentId,
    name: SharedString,
    /// The thread's agent.
    is_current: bool,
    /// How many threads it's working in.
    working: usize,
    /// What's left of the account it would answer on.
    limit_window: Option<LimitWindow>,
}

/// Which composer a picker is in: a new thread's, made again with what's picked, or a sent
/// thread's, which goes on with it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum PickerFor {
    NewThread,
    SentThread,
}

impl PickerFor {
    /// A sent thread's composer is at the bottom of the thread, so its menus open upward; the
    /// new thread screen's is in its middle, with room below.
    pub(super) fn menu_anchor(self) -> Anchor {
        match self {
            PickerFor::NewThread => Anchor::TopLeft,
            PickerFor::SentThread => Anchor::BottomLeft,
        }
    }

    pub(super) fn menu_offset(self) -> Point<Pixels> {
        match self {
            PickerFor::NewThread => point(px(0.), px(4.)),
            PickerFor::SentThread => point(px(0.), px(-4.)),
        }
    }
}

/// What the who-answers menu's agents are read from as it opens.
#[derive(Clone)]
pub(super) struct AgentChoicesSource {
    view: WeakEntity<AgentView>,
    picker: PickerFor,
    registry: Entity<AgentRegistryStore>,
    client: Entity<ServerClient>,
    store: Entity<ProjectStore>,
    /// Read as the menu opens: the turn may have started or ended since the composer's render.
    thread: Entity<AgentThread>,
    /// Whether this thread may switch agents when idle.
    can_switch: bool,
    /// The agent and account answering now.
    current_agent: Option<AgentId>,
    current_account: Option<AccountId>,
    offers_terminal: bool,
}

impl AgentChoicesSource {
    pub(super) fn build(&self, cx: &App) -> Option<AgentChoices> {
        let installed: Vec<(AgentId, SharedString)> = {
            let registry = self.registry.read(cx);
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
        // What's left of the account each would answer on: this thread's for its own agent,
        // the agent's default for another (`design/composer-2`, topic 10 A).
        let which = crate::app_settings::AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .usage_window;
        let now = SystemTime::now();
        let (picker, view) = (self.picker, self.view.clone());
        let (row_id, accounts_id) = match picker {
            PickerFor::NewThread => ("new-thread-agent", "new-thread-account"),
            PickerFor::SentThread => ("thread-agent", "thread-account"),
        };
        let store = self.store.read(cx);
        let offers_agents = self.can_switch
            && (self.picker == PickerFor::NewThread || !self.thread.read(cx).is_working());
        if !offers_agents {
            return None;
        }
        let agents = installed
            .into_iter()
            .map(|(agent_id, name)| {
                let accounts = self.client.read(cx).accounts(&agent_id);
                let is_current = self.current_agent.as_ref() == Some(&agent_id);
                let account = if is_current {
                    self.current_account
                } else {
                    accounts.new_thread_account()
                };
                let entry = account_entry(&accounts, account);
                let limit_window = (!entry.is_logged_out)
                    .then(|| shown_window(&entry.windows, which, now).cloned())
                    .flatten();
                let entries = account_entries(&accounts);
                let account_rows = if entries.len() < 2 {
                    Vec::new()
                } else {
                    let mut rows: Vec<ChoiceItem> = entries
                        .into_iter()
                        .map(|entry| {
                            let working = working_threads(store, &agent_id, Some(entry.account));
                            let account = entry.account;
                            let is_current = is_current && account == self.current_account;
                            let view = view.clone();
                            let agent_id = agent_id.clone();
                            ChoiceItem {
                                selector: format!(
                                    "{accounts_id}-{}",
                                    account_selector(entry.account)
                                )
                                .into(),
                                render: Rc::new(move |_, cx| {
                                    render_account_row(
                                        accounts_id,
                                        &entry,
                                        working,
                                        is_current,
                                        now,
                                        cx,
                                    )
                                }),
                                pick: Rc::new(move |_, cx| {
                                    let agent_id = agent_id.clone();
                                    view.update(cx, |view, cx| {
                                        view.pick_account(picker, agent_id, account, cx)
                                    })
                                    .log_err();
                                }),
                            }
                        })
                        .collect();
                    let view = view.clone();
                    let agent_id = agent_id.clone();
                    rows.push(menu_item(
                        format!("{accounts_id}-manage").into(),
                        IconName::Settings,
                        "Manage Accounts…",
                        move |cx| {
                            let agent_id = agent_id.clone();
                            view.update(cx, |_, cx| {
                                cx.emit(AgentViewEvent::OpenAgentAccounts { agent_id })
                            })
                            .log_err();
                        },
                    ));
                    rows
                };
                let row = AgentPickerRow {
                    agent_id: agent_id.clone(),
                    name,
                    is_current,
                    working: working_threads(store, &agent_id, None),
                    limit_window,
                };
                let view = view.clone();
                AgentChoice {
                    row: ChoiceItem {
                        selector: format!("{row_id}-{}", agent_id.0).into(),
                        render: Rc::new(move |_, cx| {
                            render_agent_picker_row(row_id, &row, now, cx)
                        }),
                        pick: Rc::new(move |_, cx| {
                            let agent_id = agent_id.clone();
                            view.update(cx, |view, cx| view.pick_agent(picker, agent_id, cx))
                                .log_err();
                        }),
                    },
                    is_current,
                    accounts: account_rows,
                }
            })
            .collect();
        let mut items = Vec::new();
        if self.offers_terminal {
            let view = view.clone();
            items.push(menu_item(
                "new-thread-terminal".into(),
                IconName::Terminal,
                "Terminal",
                move |cx| {
                    view.update(cx, |view, cx| {
                        view.change_new_thread_starter(Starter::Terminal, cx)
                    })
                    .log_err();
                },
            ));
        }
        items.push(menu_item(
            "manage-agents".into(),
            IconName::Settings,
            "Manage Agents…",
            move |cx| {
                view.update(cx, |_, cx| cx.emit(AgentViewEvent::OpenAgentSettings))
                    .log_err();
            },
        ));
        Some(AgentChoices { agents, items })
    }
}

/// An item of the menu with an icon, as the context menu's were.
fn menu_item(
    selector: SharedString,
    icon: IconName,
    label: &'static str,
    pick: impl Fn(&mut App) + 'static,
) -> ChoiceItem {
    ChoiceItem {
        selector,
        render: Rc::new(move |_, _| {
            h_flex()
                .gap_1p5()
                .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                .child(Label::new(label))
                .into_any_element()
        }),
        pick: Rc::new(move |_, cx| pick(cx)),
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
