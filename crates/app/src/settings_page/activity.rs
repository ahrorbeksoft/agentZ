//! Settings › Activity: what agents changed through agentZ's tools on every machine, and what
//! connected apps did there, newest first (`design/agent-control-everything` topic 14, without
//! undo): each change with its thread, agent, machine and time, whether the user allowed it in
//! a card, and a link to the setting it changed. It reads each server's log as it opens and again when one changes.
//! Under it, the changes that ask first, each with Always Allow: on, agents make it without
//! asking, on every machine (a card's Always Allow turns it on for its machine).

use std::time::SystemTime;

use agentz_protocol::agents::AgentId;
use agentz_protocol::setup::{
    ASKING_TOOLS, Activity, STARTED_A_THREAD, SettingsPlace, catalog_wording,
};
use agentz_protocol::{Request, Response};
use gpui::{AnyElement, App, Context, Subscription, Task, Window};
use ui::{Switch, prelude::*};

use super::rows::{render_row, render_section, render_section_with_note};
use super::{Section, SettingsPage, SettingsPageEvent};
use crate::controls::ActionButton;
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::quick_loading::loading_line;
use crate::server_client::ServerClientEvent;
use crate::times::format_ago;

#[derive(Default)]
pub(super) struct ActivityPage {
    /// Each machine's log as last read, with the machine's name.
    entries: Vec<(MachineId, SharedString, Activity)>,
    /// A machine whose log couldn't be read, and why.
    errors: Vec<(SharedString, SharedString)>,
    loading: bool,
    _read: Option<Task<()>>,
    /// Every machine's server, while the page is open, for its log's changes.
    _subscriptions: Vec<Subscription>,
}

/// The agent's name as the log machine's registry knows it, or the id the log has.
fn activity_agent_name(
    machines: &Machines,
    machine: MachineId,
    activity: &Activity,
    cx: &App,
) -> String {
    machines
        .client(machine, cx)
        .and_then(|client| {
            client
                .read(cx)
                .registry()
                .read(cx)
                .agent(&AgentId::new(activity.agent.clone()))
                .map(|agent| agent.name().to_string())
        })
        .unwrap_or_else(|| activity.agent.clone())
}

/// The changed machine's label. The log names it by its own hostname for a local change and
/// by a peer's name for a remote one; an empty name is the log machine itself.
fn activity_machine_label(
    machines: &Machines,
    activity: &Activity,
    log_label: &str,
    cx: &App,
) -> String {
    if activity.machine.is_empty() {
        return log_label.to_string();
    }
    machines
        .clients()
        .iter()
        .find_map(|client| {
            let client = client.read(cx);
            (client.hostname() == Some(activity.machine.as_str())
                || client.label().as_ref() == activity.machine)
                .then(|| client.label().to_string())
        })
        .unwrap_or_else(|| activity.machine.clone())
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
    [
        Some(activity.thread_title.clone()),
        Some(match &activity.app {
            Some(app) => app.clone(),
            None => activity_agent_name(machines, machine, activity, cx),
        }),
        Some(activity_machine_label(machines, activity, log_label, cx)),
        Some(format_ago(activity.at, now)),
        activity.allowed.then(|| "you allowed it".to_string()),
    ]
    .into_iter()
    .flatten()
    .filter(|detail| !detail.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

impl SettingsPage {
    /// Reads every machine's log, and follows their changes while the page is open.
    pub(super) fn open_activity(&mut self, cx: &mut Context<Self>) {
        let clients = self.machines.read(cx).clients().to_vec();
        self.activity._subscriptions = clients
            .iter()
            .map(|client| {
                cx.subscribe(client, |this, _, event, cx| {
                    if matches!(event, ServerClientEvent::ActivityChanged)
                        && this.section == Section::Activity
                    {
                        this.read_activity(cx);
                    }
                })
            })
            .collect();
        self.read_activity(cx);
    }

    pub(super) fn close_activity(&mut self) {
        self.activity._subscriptions.clear();
        self.activity._read = None;
    }

    fn read_activity(&mut self, cx: &mut Context<Self>) {
        let reads: Vec<_> = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .filter(|client| client.read(cx).is_online())
            .map(|client| {
                let client = client.read(cx);
                (
                    client.machine(),
                    client.label().clone(),
                    client.request(Request::Activity { since: None }),
                )
            })
            .collect();
        self.activity.loading = true;
        self.activity._read = Some(cx.spawn(async move |this, cx| {
            let mut entries = Vec::new();
            let mut errors = Vec::new();
            for (machine, label, read) in reads {
                match read.await {
                    Ok(Response::Activity(activities)) => entries.extend(
                        activities
                            .into_iter()
                            .map(|activity| (machine, label.clone(), activity)),
                    ),
                    Ok(_) => errors.push((label, "The server answered something else.".into())),
                    Err(error) => errors.push((label, format!("{error:#}").into())),
                }
            }
            entries.sort_by_key(|(_, _, activity)| std::cmp::Reverse(activity.at));
            this.update(cx, |this, cx| {
                this.activity.entries = entries;
                this.activity.errors = errors;
                this.activity.loading = false;
                cx.notify();
            })
            .ok();
        }));
    }

    pub(super) fn render_activity(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let now = crate::clock::now();
        let mut rows: Vec<AnyElement> = self
            .activity
            .entries
            .iter()
            .map(|(machine, label, activity)| {
                self.render_activity_row(*machine, label, activity, now, cx)
            })
            .collect();
        if rows.is_empty() {
            rows.push(
                div()
                    .debug_selector(|| "activity-empty".to_string())
                    .px_4()
                    .py_3()
                    .child(if self.activity.loading {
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
        rows.extend(self.activity.errors.iter().map(|(machine, error)| {
            div()
                .px_4()
                .py_2()
                .child(
                    Label::new(format!("Couldn't read {machine}'s: {error}"))
                        .size(LabelSize::Small)
                        .color(Color::Error),
                )
                .into_any_element()
        }));
        vec![
            render_section("What agents and apps did", rows, cx),
            self.render_always_allowed(cx),
        ]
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
                let title = catalog_wording(tool).map_or(*tool, |wording| wording.base);
                let clients = clients.clone();
                render_row(
                    title,
                    *tool,
                    div()
                        .debug_selector(move || format!("always-allow-{tool}"))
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
            "Agents ask in a card before these changes. On, they make them without asking, \
             on every machine; they still show above. A change sent to another machine always \
             asks.",
            cx,
        )
    }

    fn render_activity_row(
        &self,
        machine: MachineId,
        label: &SharedString,
        activity: &Activity,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = activity.id;
        let slug = machine.slug();
        let machines = self.machines.read(cx);
        let details = activity_details(machines, machine, activity, label, now, cx);
        // A connected app has no thread of its own: the one named is what it did it to.
        let is_app = activity.app.is_some();
        let app_thread = activity.thread_id.filter(|_| is_app).and_then(|thread_id| {
            let store = machines.client(machine, cx)?.read(cx).projects().clone();
            let title = store.read(cx).thread(thread_id)?.title.clone();
            Some((
                ThreadKey {
                    machine,
                    thread: thread_id,
                },
                title,
            ))
        });
        let summary = match &app_thread {
            // The server leaves the title out, which can be what the app typed.
            Some((_, title)) if activity.summary == STARTED_A_THREAD => {
                format!("Started “{title}”")
            }
            _ => activity.summary.clone(),
        };
        h_flex()
            .debug_selector(move || format!("activity-{slug}-{id}"))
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
                    .child(Label::new(summary).truncate())
                    .child(
                        Label::new(details)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .children(app_thread.map(|(thread, _)| {
                let slug = machine.slug();
                div()
                    .flex_none()
                    .debug_selector(move || format!("activity-thread-{slug}-{id}"))
                    .child(
                        ActionButton::new(("activity-thread", id as usize), "Open").on_click(
                            cx.listener(move |_, _, _, cx| {
                                cx.emit(SettingsPageEvent::OpenThread(thread))
                            }),
                        ),
                    )
            }))
            .children(activity.place.clone().map(|place| {
                let slug = machine.slug();
                div()
                    .flex_none()
                    .debug_selector(move || format!("activity-open-{slug}-{id}"))
                    .child(
                        Button::new(("activity-open", id as usize), place.label())
                            .label_size(LabelSize::Small)
                            .color(Color::Accent)
                            .end_icon(
                                Icon::new(IconName::ArrowUpRight)
                                    .size(IconSize::XSmall)
                                    .color(Color::Accent),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.show_place(machine, &place, window, cx)
                            })),
                    )
            }))
            .into_any_element()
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
        self.select(section, window, cx);
        self.set_agents_machine(machine, cx);
        self.lists_shared = false;
        self.storage_shared = false;
        self.sync_storage_watch(cx);
        cx.notify();
    }
}
