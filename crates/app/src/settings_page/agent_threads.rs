//! An agent's Threads tab: the agent's sessions in a project, a page at a time, to import as
//! threads or open the threads they already are.

use std::collections::HashMap;
use std::time::SystemTime;

use agentz_protocol::CAPABILITY_IMPORT_SESSIONS;
use agentz_protocol::agents::{AgentSession, AgentSessions};
use gpui::{AnyElement, Context, Window};
use projects::{Project, ProjectId, ProjectStore, ThreadId};
use ui::{ContextMenu, DropdownMenu, IconPosition, prelude::*};
use util::ResultExt as _;

use super::agent_panel::AgentPanel;
use super::agent_panel::SessionList;
use super::rows::{
    render_empty_row, render_loading_row, render_rows, render_section_title, render_status_row,
};
use super::{SESSIONS_INITIAL_COUNT, SESSIONS_PAGE_COUNT, SettingsPage, SettingsPageEvent};
use crate::machines::ThreadKey;
use crate::quick_loading::ask_again_button;
use crate::settings_page::rows::SettingsSelect as _;
use crate::settings_page::rows::row_button;
use crate::show_more::show_more_parts;
use crate::status_marks::render_failed_icon;
use crate::times::format_ago;

impl SettingsPage {
    pub(super) fn list_agent_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let agent_id = panel.agent_id.clone();
        let client = panel.client(cx);
        let account = panel.settings_account(&client.read(cx).accounts(&agent_id));
        // While disconnected, the request fails and says so.
        let is_outdated = client.read(cx).connection().is_some()
            && !client.read(cx).has_capability(CAPABILITY_IMPORT_SESSIONS);
        if is_outdated {
            if let Some(panel) = self.agent_panel_mut() {
                panel.sessions_account = account;
                panel.sessions = Some(SessionList::Failed(
                    "This machine's agentz-server can't list threads. Update it to import them."
                        .into(),
                ));
            }
            cx.notify();
            return;
        }
        let listing =
            client
                .read(cx)
                .projects()
                .read(cx)
                .list_agent_sessions(agent_id.clone(), account, cx);
        let task = cx.spawn(async move |this, cx| {
            let listing = listing.await;
            this.update(cx, |this, cx| {
                let Some(panel) = this.agent_panel_mut().filter(|panel| {
                    panel.agent_id == agent_id && panel.sessions_account == account
                }) else {
                    return;
                };
                panel.sessions = Some(match listing {
                    Ok(sessions) => SessionList::Listed(sessions),
                    Err(error) => SessionList::Failed(format!("{error:#}").into()),
                });
                panel.sessions_shown = SESSIONS_INITIAL_COUNT;
                cx.notify();
            })
            .log_err();
        });
        if let Some(panel) = self.agent_panel_mut() {
            panel.sessions_account = account;
            panel.sessions = Some(SessionList::Listing { _task: task });
            panel.import_error = None;
        }
        cx.notify();
    }

    /// Adds an archived thread for each of the sessions.
    fn import_agent_sessions(&mut self, sessions: Vec<AgentSession>, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel_mut() else {
            return;
        };
        let agent_id = panel.agent_id.clone();
        let account = panel.sessions_account;
        let session_ids: Vec<String> = sessions
            .iter()
            .map(|session| session.session_id.clone())
            .collect();
        panel.importing.extend(session_ids.iter().cloned());
        panel.import_error = None;
        let import = panel
            .client(cx)
            .read(cx)
            .projects()
            .read(cx)
            .import_agent_sessions(agent_id.clone(), account, sessions, cx);
        cx.spawn(async move |this, cx| {
            let imported = import.await;
            this.update(cx, |this, cx| {
                let Some(panel) = this
                    .agent_panel_mut()
                    .filter(|panel| panel.agent_id == agent_id)
                else {
                    return;
                };
                for session_id in &session_ids {
                    panel.importing.remove(session_id);
                }
                if let Err(error) = imported {
                    panel.import_error = Some(format!("Couldn't import: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    /// Import All: the project's sessions agentZ hasn't, newest first.
    fn import_project(&mut self, project: ProjectId, cx: &mut Context<Self>) {
        let Some(panel) = self.agent_panel() else {
            return;
        };
        let Some(SessionList::Listed(AgentSessions::Listed(sessions))) = &panel.sessions else {
            return;
        };
        let client = panel.client(cx);
        let store = client.read(cx).projects().read(cx);
        let imported = imported_sessions(store, panel);
        let mut to_import: Vec<AgentSession> = sessions
            .iter()
            .filter(|session| {
                session.project_id == Some(project)
                    && !imported.contains_key(session.session_id.as_str())
                    && !panel.importing.contains(&session.session_id)
            })
            .cloned()
            .collect();
        to_import.sort_by_key(|session| std::cmp::Reverse(session.updated_at));
        self.import_agent_sessions(to_import, cx);
    }

    /// The agent's sessions on the Threads tab: those in the chosen project, newest first,
    /// each with Import, or Open once agentZ has it.
    pub(super) fn render_agent_threads(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(panel) = self.agent_panel() else {
            return div().into_any_element();
        };
        let connection = panel.external.connection.read(cx);
        let agent_name = connection.agent_name().clone();
        let client = connection.client().clone();
        let machine = self.machines.read(cx).label(self.agents_machine, cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut toolbar = None;
        let mut notes: Vec<(SharedString, Color)> = Vec::new();
        match &panel.sessions {
            None | Some(SessionList::Listing { .. }) => rows.push(render_loading_row(format!(
                "Listing {agent_name}'s threads…"
            ))),
            Some(SessionList::Failed(error)) => rows.push(render_status_row(
                render_failed_icon().into_any_element(),
                format!("Couldn't list {agent_name}'s threads").into(),
                Some((error.clone(), Color::Error)),
                vec![
                    row_button("sessions-retry", "Retry")
                        .on_click(cx.listener(|this, _, _, cx| this.list_agent_sessions(cx)))
                        .into_any_element(),
                ],
            )),
            Some(SessionList::Listed(AgentSessions::LoggedOut)) => rows.push(render_empty_row(
                format!("Log in to {agent_name} to see its threads here."),
            )),
            Some(SessionList::Listed(AgentSessions::Unsupported | AgentSessions::Unknown(_))) => {
                rows.push(render_empty_row(format!(
                    "{agent_name} doesn't list its threads, so they can't be imported."
                )))
            }
            Some(SessionList::Listed(AgentSessions::Listed(sessions))) => {
                let store = client.read(cx).projects().read(cx);
                let projects = store.projects().to_vec();
                let project = panel
                    .sessions_project
                    .and_then(|id| projects.iter().find(|project| project.id == id))
                    .or_else(|| {
                        projects.iter().find(|project| {
                            sessions
                                .iter()
                                .any(|session| session.project_id == Some(project.id))
                        })
                    })
                    .or(projects.first());
                let outside_projects = sessions
                    .iter()
                    .filter(|session| {
                        session
                            .project_id
                            .is_none_or(|id| projects.iter().all(|project| project.id != id))
                    })
                    .count();
                match project {
                    None => rows.push(render_empty_row(format!(
                        "Add a project on {machine} to import threads into it."
                    ))),
                    Some(project) => {
                        let mut in_project: Vec<&AgentSession> = sessions
                            .iter()
                            .filter(|session| session.project_id == Some(project.id))
                            .collect();
                        in_project.sort_by_key(|session| std::cmp::Reverse(session.updated_at));
                        let imported = imported_sessions(store, panel);
                        let threads: Vec<Option<ThreadId>> = in_project
                            .iter()
                            .map(|session| imported.get(session.session_id.as_str()).copied())
                            .collect();
                        let in_agentz = threads.iter().flatten().count();
                        let to_import = in_project
                            .iter()
                            .zip(&threads)
                            .filter(|(session, thread)| {
                                thread.is_none() && !panel.importing.contains(&session.session_id)
                            })
                            .count();
                        toolbar = Some(self.render_sessions_toolbar(
                            project,
                            in_project.len(),
                            in_agentz,
                            to_import,
                            window,
                            cx,
                        ));
                        if in_project.is_empty() {
                            rows.push(render_empty_row(format!(
                                "No threads with {agent_name} in {}.",
                                project.name()
                            )));
                        }
                        let now = crate::clock::now();
                        let shown = in_project.iter().zip(threads).take(panel.sessions_shown);
                        for (session, thread) in shown {
                            rows.push(self.render_session_row(
                                session,
                                project,
                                thread,
                                panel.importing.contains(&session.session_id),
                                now,
                                cx,
                            ));
                        }
                        let hidden = in_project.len().saturating_sub(panel.sessions_shown);
                        if hidden > 0 {
                            rows.push(render_show_more_sessions(hidden, cx));
                        }
                    }
                }
                if outside_projects > 0 {
                    notes.push((
                        match outside_projects {
                            1 => {
                                format!("1 more is in a folder that isn't a project on {machine}.")
                            }
                            count => format!(
                                "{count} more are in folders that aren't projects on \
                                     {machine}."
                            ),
                        }
                        .into(),
                        Color::Muted,
                    ));
                }
            }
        }
        if let Some(error) = &panel.import_error {
            notes.push((error.clone(), Color::Error));
        }

        v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_0p5()
                    .child(render_section_title(format!(
                        "Threads {agent_name} keeps on {machine}"
                    )))
                    .child(
                        Label::new(
                            "Started in agentZ or anywhere else. Imported threads go to \
                             Archived, and open where they left off.",
                        )
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    ),
            )
            .children(toolbar)
            .child(render_rows(rows, cx))
            .children(
                notes
                    .into_iter()
                    .map(|(note, color)| Label::new(note).size(LabelSize::Small).color(color)),
            )
            .into_any_element()
    }

    /// The project picker, how many of the project's threads agentZ has, and Import All.
    fn render_sessions_toolbar(
        &self,
        project: &Project,
        count: usize,
        in_agentz: usize,
        to_import: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let projects: Vec<(ProjectId, SharedString)> = self
            .machines
            .read(cx)
            .projects(self.agents_machine, cx)
            .map(|store| {
                store
                    .read(cx)
                    .projects()
                    .iter()
                    .map(|project| (project.id, project.name()))
                    .collect()
            })
            .unwrap_or_default();
        let current = project.id;
        let page = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            for (id, name) in projects {
                let page = page.clone();
                menu = menu.toggleable_entry(
                    name,
                    id == current,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        page.update(cx, |page, cx| {
                            if let Some(panel) = page.agent_panel_mut() {
                                panel.sessions_project = Some(id);
                                panel.sessions_shown = SESSIONS_INITIAL_COUNT;
                            }
                            cx.notify();
                        })
                        .log_err();
                    },
                );
            }
            menu
        });
        let summary = match (count, in_agentz) {
            (1, 0) => "1 thread".to_string(),
            (count, 0) => format!("{count} threads"),
            (count, in_agentz) => format!("{count} threads, {in_agentz} in agentZ"),
        };
        let is_importing = self
            .agent_panel()
            .is_some_and(|panel| !panel.importing.is_empty());
        h_flex()
            .gap_3()
            .child(
                DropdownMenu::new("sessions-project", project.name(), menu)
                    .settings_select()
                    .attach(gpui::Anchor::BottomLeft),
            )
            .child(
                Label::new(summary)
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .child(div().flex_1())
            .child(
                // Listing again shows its own line in the list's place.
                ask_again_button(
                    "sessions-refresh",
                    "Refresh",
                    false,
                    cx.listener(|this, _, _, cx| this.list_agent_sessions(cx)),
                ),
            )
            .when(to_import > 1, |toolbar| {
                toolbar.child(
                    row_button("sessions-import-all", format!("Import All {to_import}"))
                        .disabled(is_importing)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.import_project(current, cx)),
                        ),
                )
            })
            .into_any_element()
    }

    /// A session's title, where it ran and when, and Import, or Open once agentZ has it.
    fn render_session_row(
        &self,
        session: &AgentSession,
        project: &Project,
        thread: Option<ThreadId>,
        is_importing: bool,
        now: SystemTime,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title: SharedString = session
            .title
            .clone()
            .unwrap_or_else(|| session.session_id.clone())
            .into();
        let checkout = session.workspace.as_ref().map(|path| {
            let workspace = project
                .workspaces
                .iter()
                .find(|workspace| workspace.path == *path);
            let name = workspace
                .and_then(|workspace| workspace.branch.clone())
                .or_else(|| {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| path.display().to_string());
            let kind = workspace.map_or("Worktree", |workspace| workspace.kind.label());
            format!("{name} · {kind}")
        });
        let age = session.updated_at.map(|time| format_ago(time, now));
        let details = checkout
            .into_iter()
            .chain(age)
            .collect::<Vec<_>>()
            .join(" · ");
        let session_id = session.session_id.clone();
        let action_selector = match thread {
            Some(_) => format!("session-in-agentz-{session_id}"),
            None if is_importing => format!("session-importing-{session_id}"),
            None => format!("session-import-{session_id}"),
        };
        let action = match thread {
            Some(thread) => {
                let machine = self.agents_machine;
                let open_selector = format!("session-open-{session_id}");
                h_flex()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Check)
                            .size(IconSize::XSmall)
                            .color(Color::Success),
                    )
                    .child(
                        Label::new("In agentZ")
                            .size(LabelSize::Small)
                            .color(Color::Success),
                    )
                    .child(
                        div().debug_selector(move || open_selector).child(
                            row_button(
                                SharedString::from(format!("session-open-{session_id}")),
                                "Open",
                            )
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.emit(SettingsPageEvent::OpenThread(ThreadKey {
                                        machine,
                                        thread,
                                    }))
                                },
                            )),
                        ),
                    )
                    .into_any_element()
            }
            None if is_importing => Label::new("Importing…")
                .size(LabelSize::Small)
                .color(Color::Muted)
                .into_any_element(),
            None => {
                let session = session.clone();
                row_button(
                    SharedString::from(format!("session-import-{session_id}")),
                    "Import",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.import_agent_sessions(vec![session.clone()], cx)
                }))
                .into_any_element()
            }
        };
        let selector = format!("agent-session-{session_id}");
        h_flex()
            .debug_selector(move || selector)
            .px_4()
            .py_2()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(Label::new(title).truncate())
                    .when(!details.is_empty(), |column| {
                        column.child(
                            h_flex()
                                .min_w_0()
                                .gap_1()
                                .when(session.workspace.is_some(), |line| {
                                    line.child(
                                        Icon::new(IconName::GitBranch)
                                            .size(IconSize::XSmall)
                                            .color(Color::Muted),
                                    )
                                })
                                .child(
                                    Label::new(details)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .debug_selector(move || action_selector)
                    .child(action),
            )
            .into_any_element()
    }
}

/// The threads that are sessions of the panel's agent and account, by session: read once for the
/// whole list, as asking the store for each went through every thread for every session.
fn imported_sessions<'a>(
    store: &'a ProjectStore,
    panel: &AgentPanel,
) -> HashMap<&'a str, ThreadId> {
    let mut threads = HashMap::new();
    for thread in store.threads() {
        if thread.agent_id.as_deref() == Some(&*panel.agent_id.0)
            && thread.account == panel.sessions_account
            && let Some(session) = thread.session_id.as_deref()
        {
            threads.entry(session).or_insert(thread.id);
        }
    }
    threads
}

/// The Threads tab's last row while sessions are hidden, as the sidebar's archived threads
/// show more.
fn render_show_more_sessions(hidden: usize, cx: &mut Context<SettingsPage>) -> AnyElement {
    h_flex()
        .id("sessions-show-more")
        .debug_selector(|| "sessions-show-more".to_string())
        .px_4()
        .py_2()
        .gap_2()
        .cursor_pointer()
        .hover(|row| row.bg(cx.theme().colors().ghost_element_hover))
        .children(show_more_parts(
            hidden,
            SESSIONS_PAGE_COUNT,
            IconSize::Small,
            LabelSize::Default,
        ))
        .on_click(cx.listener(|this, _, _, cx| {
            if let Some(panel) = this.agent_panel_mut() {
                panel.sessions_shown += SESSIONS_PAGE_COUNT;
            }
            cx.notify();
        }))
        .into_any_element()
}
