//! Settings › Activity: what agents changed through agentZ's tools on every machine, and what
//! connected apps did there, newest first (`design/agent-control-everything` topic 14, without
//! undo): each change with its thread, agent, machine and time, whether the user allowed it in
//! a card, and a link to the setting it changed. It reads each server's log as it opens or
//! connects, and what's new in one when it changes.
//! Under it, the changes that ask first, each with Always Allow: on, agents make it without
//! asking, on every machine (a card's Always Allow turns it on for its machine).

use std::collections::HashMap;
use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use agentz_protocol::setup::{A_THREAD, ASKING_TOOLS, Activity, SettingsPlace, catalog_wording};
use agentz_protocol::{Request, Response};
use gpui::{AnyElement, App, Context, Entity, EntityId, Subscription, Task, WeakEntity, Window};
use ui::{Switch, Tooltip, prelude::*};

use super::rows::{
    ContentRow, on_page, render_row, render_section_title, render_section_with_note, row_button,
};
use super::search::{searched_section, section_rows};
use super::sharing::MachineScope;
use super::{Section, SettingsPage, SettingsPageEvent};
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::names::join_names;
use crate::quick_loading::loading_line;
use crate::server_client::{ServerClient, ServerClientEvent};
use crate::times::format_ago;

const CHANGES_TITLE: &str = "What agents and apps did";
/// The space between a section's title and its card, as `render_section`'s.
const TITLE_SPACING: Rems = rems(0.625);

/// What the page holds while it's open.
#[derive(Default)]
pub(super) struct ActivityPage {
    /// Every machine's changes as read, newest first.
    changes: Vec<Rc<MachineChange>>,
    pub(super) logs: HashMap<MachineId, MachineLog>,
}

/// A change in a machine's log.
struct MachineChange {
    machine: MachineId,
    activity: Activity,
}

/// How far a machine's log is read.
pub(super) struct MachineLog {
    /// The client it's read from: a machine removed and added again has another.
    client: EntityId,
    /// The connection it was last asked over; `None` until the machine connects.
    pub(super) connection: Option<u64>,
    /// The newest change read over that connection.
    last_id: Option<u64>,
    is_reading: bool,
    /// Why the last read failed.
    error: Option<SharedString>,
    _read: Option<Task<()>>,
    _changes: Subscription,
}

impl MachineLog {
    /// What to ask over `connection`: what's new, or the whole log when it was last read over
    /// another, whose server may have been a different one that numbered its changes itself.
    fn since(&mut self, connection: u64) -> Option<u64> {
        if self.connection != Some(connection) {
            self.connection = Some(connection);
            self.last_id = None;
        }
        self.last_id
    }
}

/// The agent's name as the machine's registry knows it, or its id.
fn agent_name(machines: &Machines, machine: MachineId, agent_id: &AgentId, cx: &App) -> String {
    machines
        .client(machine, cx)
        .and_then(|client| {
            client
                .read(cx)
                .registry()
                .read(cx)
                .agent(agent_id)
                .map(|agent| agent.name().to_string())
        })
        .unwrap_or_else(|| agent_id.to_string())
}

/// The machine the change was made on. The log names its own by its hostname, and another,
/// which a change was sent to, by the name it has in the app; an empty name is the log's too.
/// `None` when that machine isn't connected any more.
fn changed_client(
    machines: &Machines,
    log_machine: MachineId,
    activity: &Activity,
    cx: &App,
) -> Option<Entity<ServerClient>> {
    let name = activity.machine.as_str();
    let goes_by = |client: &Entity<ServerClient>| client.read(cx).hostname() == Some(name);
    let log_client = machines.client(log_machine, cx);
    if name.is_empty() || log_client.as_ref().is_some_and(goes_by) {
        return log_client;
    }
    let clients = machines.clients();
    clients
        .iter()
        .find(|client| goes_by(client))
        .or_else(|| {
            clients
                .iter()
                .find(|client| client.read(cx).label().as_ref() == name)
        })
        .cloned()
}

/// The row's details line: thread, agent, machine, when and how it was allowed.
pub(super) fn activity_details(
    machines: &Machines,
    machine: MachineId,
    activity: &Activity,
    log_label: &str,
    now: SystemTime,
    cx: &App,
) -> String {
    let changed = match changed_client(machines, machine, activity, cx) {
        Some(client) => client.read(cx).label().to_string(),
        None if activity.machine.is_empty() => log_label.to_string(),
        None => activity.machine.clone(),
    };
    let agent = AgentId::new(activity.agent.clone());
    [
        Some(activity.thread_title.clone()),
        Some(match &activity.app {
            Some(app) => app.clone(),
            None => agent_name(machines, machine, &agent, cx),
        }),
        Some(changed),
        Some(format_ago(activity.at, now)),
        activity.allowed.then(|| "you allowed it".to_string()),
    ]
    .into_iter()
    .flatten()
    .filter(|detail| !detail.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

/// What a switch under Always allowed allows. A tool's own wording names the thing its card
/// shows ("Remove the account"); here there is none yet.
fn allowed_title(tool: &str) -> &str {
    match tool {
        "agentz_agent_uninstall" => "Uninstall an agent",
        "agentz_custom_agent_remove" => "Remove a custom agent",
        "agentz_account_use_limit_reset" => "Use a limit reset",
        "agentz_account_log_out" => "Log out an account",
        "agentz_account_remove" => "Remove an account",
        "agentz_skill_delete" => "Delete a skill",
        "agentz_mcp_server_delete" => "Delete an MCP server",
        "agentz_account_sync" => "Sync an account",
        "agentz_account_sync_remove" => "Stop syncing an account",
        "agentz_account_sync_route" => "Change how an account syncs",
        "agentz_account_sync_now" => "Sync an account now",
        "agentz_account_long_lived_login" => "Ask for a long-lived login",
        "agentz_account_exit" => "Change an account's network exit",
        "agentz_network_set" => "Change who can connect over the network",
        "agentz_device_revoke" => "Remove a paired device",
        "agentz_machine_revoke" => "Remove a paired machine",
        "agentz_machine_add" => "Add a machine",
        "agentz_machine_edit" => "Edit a machine",
        "agentz_machine_remove" => "Remove a machine",
        "agentz_machine_keep_running" => "Change Keep running",
        "agentz_machine_restart" => "Restart a machine's server",
        "agentz_storage_clear" => "Clear stored data",
        "agentz_workspace_remove" => "Remove a worktree or pasture",
        "agentz_thread_restore" => "Restore a checkpoint",
        "agentz_artifact_delete" => "Delete an artifact",
        tool => catalog_wording(tool).map_or(tool, |wording| wording.base),
    }
}

impl SettingsPage {
    /// While the page is open, follows every machine's log and reads that of each machine that
    /// connected since. The machines change often, so one read over its connection isn't again.
    pub(super) fn follow_activity(&mut self, cx: &mut Context<Self>) {
        if self.section != Section::Activity {
            return;
        }
        let clients = self.machines.read(cx).clients().to_vec();
        let ActivityPage { changes, logs } = &mut self.activity;
        let followed = logs.len();
        logs.retain(|_, log| {
            clients
                .iter()
                .any(|client| client.entity_id() == log.client)
        });
        if logs.len() < followed {
            changes.retain(|change| logs.contains_key(&change.machine));
        }
        for client in clients {
            let state = client.read(cx);
            let (machine, connection) = (state.machine(), state.connection_number());
            let is_online = state.is_online();
            let log = self
                .activity
                .logs
                .entry(machine)
                .or_insert_with(|| MachineLog {
                    client: client.entity_id(),
                    connection: None,
                    last_id: None,
                    is_reading: false,
                    error: None,
                    _read: None,
                    _changes: cx.subscribe(&client, |this, client, event, cx| {
                        if matches!(event, ServerClientEvent::ActivityChanged) {
                            this.read_activity(&client, cx);
                        }
                    }),
                });
            if is_online && log.connection != Some(connection) {
                self.read_activity(&client, cx);
            }
        }
    }

    pub(super) fn close_activity(&mut self) {
        self.activity = ActivityPage::default();
    }

    /// Asks a machine for what its log has that wasn't read yet.
    fn read_activity(&mut self, client: &Entity<ServerClient>, cx: &mut Context<Self>) {
        let state = client.read(cx);
        let machine = state.machine();
        let Some(log) = self.activity.logs.get_mut(&machine) else {
            return;
        };
        let since = log.since(state.connection_number());
        let read = state.request(Request::Activity { since });
        log.is_reading = true;
        // A read still on its way is dropped: this one asks for what it did, too.
        log._read = Some(cx.spawn(async move |this, cx| {
            let read = match read.await {
                Ok(Response::Activity(activities)) => Ok(activities),
                Ok(_) => Err("The server answered something else.".into()),
                Err(error) => Err(format!("{error:#}").into()),
            };
            this.update(cx, |this, cx| {
                this.activity.take_read(machine, since, read);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(super) fn render_activity(&self, cx: &mut Context<Self>) -> Vec<ContentRow> {
        let now = crate::clock::now();
        let page = cx.weak_entity();
        let mut rows: Vec<AnyElement> = self
            .activity
            .changes
            .iter()
            .map(|change| {
                ActivityRow {
                    change: change.clone(),
                    now,
                    page: page.clone(),
                }
                .into_any_element()
            })
            .collect();
        if rows.is_empty() {
            let is_reading = self.activity.logs.values().any(|log| log.is_reading);
            rows.push(
                div()
                    .debug_selector(|| "activity-empty".to_string())
                    .px_4()
                    .py_3()
                    .child(if is_reading {
                        crate::quick_loading::shown_once_slow(
                            "activity-loading",
                            "activity-loading",
                            loading_line("Reading…"),
                        )
                    } else {
                        Label::new(
                            "Nothing yet. What agents change through agentZ, and what connected apps do, shows here.",
                        )
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element()
                    })
                    .into_any_element(),
            );
        }
        rows.extend(self.render_unread_logs(cx));
        let count = rows.len();
        let mut content = Vec::new();
        if let Some(rows) = section_rows(CHANGES_TITLE, rows, cx) {
            let title = h_flex()
                .min_h(rems(1.25))
                .child(render_section_title(CHANGES_TITLE))
                .into_any_element();
            content.push(ContentRow::section(searched_section(Some(title), cx)));
            // The log can have thousands of changes, so each is a row of the page's list,
            // drawn as part of one card.
            content.extend(rows.into_iter().enumerate().map(|(index, row)| {
                let row = render_card_row(row, index == 0, index + 1 == count, cx);
                let space_above = if index == 0 { TITLE_SPACING } else { rems(0.) };
                ContentRow::new(searched_section(Some(row), cx), space_above)
            }));
        }
        content.push(ContentRow::section(self.render_always_allowed(cx)));
        content
    }

    /// The machines whose changes are missing above: those whose log couldn't be read, and why,
    /// and those not connected.
    fn render_unread_logs(&self, cx: &App) -> Vec<AnyElement> {
        let mut lines = Vec::new();
        let mut away = Vec::new();
        for client in self.machines.read(cx).clients() {
            let client = client.read(cx);
            if client.shows_offline() {
                away.push(client.label().clone());
                continue;
            }
            let log = self.activity.logs.get(&client.machine());
            // One moving to another route fails its reads too, and is asked again once it's back.
            let error = log
                .filter(|_| client.is_online())
                .and_then(|log| log.error.as_ref());
            if let Some(error) = error {
                lines.push(
                    div().px_4().py_2().child(
                        Label::new(format!("Couldn't read {}'s: {error}", client.label()))
                            .size(LabelSize::Small)
                            .color(Color::Error),
                    ),
                );
            }
        }
        if !away.is_empty() {
            let verb = if away.len() == 1 { "isn't" } else { "aren't" };
            lines.push(
                div()
                    .debug_selector(|| "activity-not-connected".to_string())
                    .px_4()
                    .py_2()
                    .child(
                        Label::new(format!("{} {verb} connected.", join_names(&away)))
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
            );
        }
        lines
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect()
    }

    /// The changes agents ask before making, each with Always Allow: on when a machine lets
    /// agents make it without asking; switching it sets every connected machine.
    fn render_always_allowed(&self, cx: &mut Context<Self>) -> AnyElement {
        let clients: Vec<_> = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .filter(|client| client.read(cx).is_online())
            .cloned()
            .collect();
        let rows = ASKING_TOOLS
            .iter()
            .map(|tool| {
                let allowed = clients.iter().any(|client| {
                    client
                        .read(cx)
                        .always_allowed_tools()
                        .iter()
                        .any(|t| t == tool)
                });
                let title = allowed_title(tool);
                let clients = clients.clone();
                render_row(
                    title,
                    "",
                    div()
                        .id(SharedString::from(format!("always-allow-{tool}-name")))
                        .debug_selector(move || format!("always-allow-{tool}"))
                        .tooltip(Tooltip::text(*tool))
                        .child(
                            Switch::new(
                                SharedString::from(format!("always-allow-{tool}")),
                                allowed.into(),
                            )
                            .on_click(move |_, _, cx| {
                                for client in &clients {
                                    client.update(cx, |client, cx| {
                                        client.choose_always_allowed(tool, !allowed, cx)
                                    });
                                }
                            }),
                        )
                        .into_any_element(),
                    cx,
                )
            })
            .collect();
        render_section_with_note(
            "Always allowed",
            rows,
            "Agents ask before these. On, they don't, on every machine. A change sent to another \
             machine always asks.",
            cx,
        )
    }

    /// The page a change shows on: an agent's own page for its accounts and settings, and a
    /// machine's own lists (not Shared's) for what it changed there.
    pub fn show_place(
        &mut self,
        machine: MachineId,
        place: &SettingsPlace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let section = match place {
            SettingsPlace::Agent(agent_id) => {
                self.show_agent_accounts(machine, agent_id, window, cx);
                return;
            }
            SettingsPlace::General => Section::General,
            SettingsPlace::Appearance => Section::Appearance,
            SettingsPlace::Notifications => Section::Notifications,
            SettingsPlace::Threads => Section::Threads,
            SettingsPlace::Subthreads => Section::Subthreads,
            SettingsPlace::ThreadTitles => Section::ThreadTitles,
            SettingsPlace::Artifacts => Section::Artifacts,
            SettingsPlace::Agents => Section::Agents,
            SettingsPlace::Skills => Section::Skills,
            SettingsPlace::McpServers => Section::McpServers,
            SettingsPlace::Machines => Section::Machines,
            SettingsPlace::Sharing => Section::Sharing,
            SettingsPlace::Storage => Section::Storage,
        };
        self.show_section(section, window, cx);
        self.show_scope(MachineScope::Machine(machine), cx);
        self.sync_storage_watch(cx);
        cx.notify();
    }
}

impl ActivityPage {
    /// Puts what a machine answered in by time: its whole log, asked with no `since`, in place
    /// of what it had.
    fn take_read(
        &mut self,
        machine: MachineId,
        since: Option<u64>,
        read: Result<Vec<Activity>, SharedString>,
    ) {
        let Some(log) = self.logs.get_mut(&machine) else {
            return;
        };
        log.is_reading = false;
        let activities = match read {
            Ok(activities) => activities,
            Err(error) => {
                log.error = Some(error);
                return;
            }
        };
        log.error = None;
        log.last_id = activities.last().map(|activity| activity.id).or(since);
        if since.is_none() {
            self.changes.retain(|change| change.machine != machine);
        }
        self.changes.extend(
            activities
                .into_iter()
                .map(|activity| Rc::new(MachineChange { machine, activity })),
        );
        self.changes
            .sort_by_key(|change| std::cmp::Reverse(change.activity.at));
    }
}

/// A row of a card whose rows are each laid out on their own, framed as `render_rows` frames
/// them together.
fn render_card_row(row: AnyElement, is_first: bool, is_last: bool, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    div()
        .border_x_1()
        .border_b_1()
        .border_color(colors.border)
        .bg(colors.panel_background)
        .when(is_first, |row| row.border_t_1().rounded_t_lg())
        .when(is_last, |row| row.rounded_b_lg())
        .child(row)
        .into_any_element()
}

/// A change's row. It's built as it's laid out, so the many out of view cost next to nothing.
#[derive(IntoElement)]
struct ActivityRow {
    change: Rc<MachineChange>,
    now: SystemTime,
    page: WeakEntity<SettingsPage>,
}

impl RenderOnce for ActivityRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let MachineChange { machine, activity } = &*self.change;
        let machine = *machine;
        let key = format!("{}-{}", machine.slug(), activity.id);
        let machines = Machines::global(cx);
        let machines = machines.read(cx);
        let label = machines.label(machine, cx);
        let details = activity_details(machines, machine, activity, &label, self.now, cx);
        // A connected app has no thread of its own: the one named is what it did it to.
        let is_app = activity.app.is_some();
        let app_thread = activity.thread_id.filter(|_| is_app).and_then(|thread| {
            let store = machines.client(machine, cx)?.read(cx).projects().clone();
            let title = store.read(cx).thread(thread)?.title.clone();
            Some((ThreadKey { machine, thread }, title))
        });
        let summary = match &app_thread {
            Some((_, title)) => activity
                .summary
                .replacen(A_THREAD, &format!("“{title}”"), 1),
            None => activity.summary.clone(),
        };
        let open_thread = app_thread.map(|(thread, _)| {
            let selector = format!("activity-thread-{key}");
            let open = on_page(&self.page, move |_, _, cx| {
                cx.emit(SettingsPageEvent::OpenThread(thread))
            });
            div()
                .flex_none()
                .debug_selector({
                    let selector = selector.clone();
                    move || selector
                })
                .child(
                    row_button(SharedString::from(selector), "Open")
                        .on_click(move |_, window, cx| open(window, cx)),
                )
        });
        // The setting is the changed machine's, which may not be the one that logged it.
        let changed = changed_client(machines, machine, activity, cx)
            .map_or(machine, |client| client.read(cx).machine());
        let open = activity.place.clone().map(|place| {
            let selector = format!("activity-open-{key}");
            let label = place.label(|agent_id| agent_name(machines, changed, agent_id, cx));
            let show = on_page(&self.page, move |page, window, cx| {
                page.show_place(changed, &place, window, cx)
            });
            div()
                .flex_none()
                .debug_selector({
                    let selector = selector.clone();
                    move || selector
                })
                .child(
                    Button::new(SharedString::from(selector), label)
                        .label_size(LabelSize::Small)
                        .color(Color::Accent)
                        .end_icon(
                            Icon::new(IconName::ArrowUpRight)
                                .size(IconSize::XSmall)
                                .color(Color::Accent),
                        )
                        .on_click(move |_, window, cx| show(window, cx)),
                )
        });
        let row = format!("activity-{key}");
        h_flex()
            .debug_selector(|| row.clone())
            .px_4()
            .py_2p5()
            .gap_3()
            .when(is_app, |row| {
                row.child(
                    Icon::new(IconName::Plug)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(crate::privacy::blur_emails_in_text(
                        &row,
                        summary,
                        |part| Label::new(part).truncate(),
                        cx,
                    ))
                    .child(
                        Label::new(details)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .children(open_thread)
            .children(open)
    }
}
