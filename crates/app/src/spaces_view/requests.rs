//! What the view asks the server to change: making workspaces, tabs and splits, and closing
//! panes, tabs and workspaces, asking first while a program still runs in them.

use std::path::PathBuf;

use agentz_protocol::layout::Direction;
use agentz_protocol::spaces::{Pane, PaneContent, Space, SpaceRequest};
use agentz_protocol::{Request, Response};
use gpui::{App, Context, PromptLevel, Window};
use projects::ThreadId;

use super::panes::new_shell;
use super::sidebar::GroupRole;
use super::{PaneKey, SpaceKey, SpacesView, SpacesViewEvent, TabKey};
use crate::machines::{MachineId, project_at};
use crate::new_space_picker::SpaceChoice;

impl SpacesView {
    /// Sends a request, focusing the pane it makes, if any.
    pub(super) fn request(
        &mut self,
        machine: MachineId,
        request: SpaceRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.machines.read(cx).client(machine, cx) else {
            return;
        };
        let response = client.read(cx).request(Request::Spaces(request));
        cx.spawn_in(window, async move |this, cx| match response.await {
            Ok(Response::SpacePane(location)) => {
                this.update_in(cx, |this, window, cx| {
                    this.pending_focus = Some(PaneKey {
                        machine,
                        pane: location.pane,
                    });
                    this.apply_pending_focus(window, cx);
                })
                .ok();
            }
            Ok(_) => {}
            Err(error) => log::error!("the workspace request failed: {error:#}"),
        })
        .detach();
    }

    pub(super) fn send(&self, machine: MachineId, request: SpaceRequest, cx: &App) {
        if let Some(client) = self.machines.read(cx).client(machine, cx) {
            client.read(cx).send(Request::Spaces(request), cx);
        }
    }

    /// Opens a workspace with a shell in the chosen folder, beside any open there.
    pub(super) fn create_space(
        &mut self,
        choice: SpaceChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request(
            choice.machine,
            SpaceRequest::CreateSpace {
                folder: choice.folder,
                project_id: choice.project_id,
                content: new_shell(),
            },
            window,
            cx,
        );
    }

    /// A new workspace with a shell in the folder.
    pub fn open_space_at(
        &mut self,
        machine: MachineId,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project_id = self
            .machines
            .read(cx)
            .projects(machine, cx)
            .and_then(|store| {
                project_at(store.read(cx).projects(), &folder).map(|project| project.id)
            });
        self.request(
            machine,
            SpaceRequest::CreateSpace {
                folder,
                project_id,
                content: new_shell(),
            },
            window,
            cx,
        );
    }

    pub(super) fn new_tab_in(
        &mut self,
        key: SpaceKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request(
            key.machine,
            SpaceRequest::CreateTab {
                space: key.space,
                content: new_shell(),
            },
            window,
            cx,
        );
    }

    pub(super) fn split(
        &mut self,
        pane: PaneKey,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request(
            pane.machine,
            SpaceRequest::SplitPane {
                pane: pane.pane,
                direction,
                content: new_shell(),
            },
            window,
            cx,
        );
    }

    /// Splits with a shell, then starts a thread in the new pane, as New Thread… does, working
    /// where the split pane is.
    pub(super) fn split_with_thread(
        &mut self,
        pane: PaneKey,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.machines.read(cx).client(pane.machine, cx) else {
            return;
        };
        let Some(folder) = self.pane_folder(pane, cx) else {
            return;
        };
        let response = client
            .read(cx)
            .request(Request::Spaces(SpaceRequest::SplitPane {
                pane: pane.pane,
                direction,
                content: new_shell(),
            }));
        cx.spawn_in(window, async move |this, cx| match response.await {
            Ok(Response::SpacePane(location)) => {
                this.update(cx, |_, cx| {
                    cx.emit(SpacesViewEvent::NewThreadInPane {
                        pane: PaneKey {
                            machine: pane.machine,
                            pane: location.pane,
                        },
                        folder,
                    })
                })
                .ok();
            }
            Ok(_) => {}
            Err(error) => log::error!("splitting for a thread failed: {error:#}"),
        })
        .detach();
    }

    pub(super) fn close_pane(&mut self, key: PaneKey, window: &mut Window, cx: &mut Context<Self>) {
        let running = self
            .find_pane(key, cx)
            .and_then(|(_, _, pane)| running_program(&pane));
        let close = move |this: &mut Self, cx: &mut Context<Self>| {
            this.send(key.machine, SpaceRequest::ClosePane(key.pane), cx)
        };
        match running {
            None => close(self, cx),
            Some(program) => self.confirm_close(
                format!("Close “{program}”?"),
                "It's still running, and closing the pane ends it.".to_string(),
                close,
                window,
                cx,
            ),
        }
    }

    pub(super) fn close_tab(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let running = self
            .machines
            .read(cx)
            .client(key.machine, cx)
            .and_then(|client| {
                let (_, tab) = client.read(cx).spaces().tab(key.tab)?;
                Some(running_programs(&tab.panes))
            })
            .unwrap_or_default();
        let close = move |this: &mut Self, cx: &mut Context<Self>| {
            this.send(key.machine, SpaceRequest::CloseTab(key.tab), cx)
        };
        if running.is_empty() {
            close(self, cx);
            return;
        }
        self.confirm_close(
            "Close this tab?".to_string(),
            still_running(&running, "it"),
            close,
            window,
            cx,
        );
    }

    /// Asks before ending what still runs, as terminals such as Ghostty do.
    fn confirm_close(
        &mut self,
        title: String,
        detail: String,
        close: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &["Close", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                this.update(cx, |this, cx| close(this, cx)).ok();
            }
        })
        .detach();
    }

    pub(super) fn toggle_zoom_of(
        &mut self,
        pane: PaneKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, tab, _)) = self.find_pane(pane, cx) else {
            return;
        };
        let tab = TabKey {
            machine: pane.machine,
            tab,
        };
        let is_zoomed = self.zoomed.contains(&tab)
            && self
                .layouts
                .get(&tab)
                .is_some_and(|layout| layout.focused() == pane.pane);
        self.focus_pane(pane, window, cx);
        if is_zoomed {
            self.zoomed.remove(&tab);
        } else if self
            .layouts
            .get(&tab)
            .is_some_and(|layout| layout.pane_count() > 1)
        {
            self.zoomed.insert(tab);
        }
        cx.notify();
    }

    /// Shows a thread in a pane, in place of what it showed.
    pub fn show_thread_in_pane(&mut self, pane: PaneKey, thread: ThreadId, cx: &mut Context<Self>) {
        self.send(
            pane.machine,
            SpaceRequest::SetPaneContent {
                pane: pane.pane,
                content: PaneContent::Thread(thread),
            },
            cx,
        );
    }

    /// Closes a workspace. A group's only parent takes its worktrees' workspaces with it, as
    /// in herdr; their checkouts and branches stay.
    pub(super) fn close_space(
        &mut self,
        key: SpaceKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(space) = self.space(key, cx) else {
            return;
        };
        let worktrees = self.group_children_closing_with(key, &space, cx);
        let panes: Vec<Pane> = std::iter::once(&space)
            .chain(&worktrees)
            .flat_map(|space| space.tabs.iter().flat_map(|tab| tab.panes.iter().cloned()))
            .collect();
        let running = running_programs(&panes);
        let mut closing = vec![key.space];
        closing.extend(worktrees.iter().map(|space| space.id));
        let close = move |this: &mut Self, cx: &mut Context<Self>| {
            for space in &closing {
                this.send(key.machine, SpaceRequest::CloseSpace(*space), cx);
            }
        };
        if running.is_empty() {
            close(self, cx);
            return;
        }
        let (title, detail) = match worktrees.len() {
            0 => (
                format!("Close “{}”?", space.label()),
                format!(
                    "{} Its threads stay in the Threads list.",
                    still_running(&running, "it")
                ),
            ),
            count => (
                format!(
                    "Close “{}” and its {count} {}?",
                    space.label(),
                    if count == 1 { "worktree" } else { "worktrees" }
                ),
                format!(
                    "{} Checkouts, branches and threads stay.",
                    still_running(&running, "them")
                ),
            ),
        };
        self.confirm_close(title, detail, close, window, cx);
    }

    /// The worktrees' workspaces that close with a group's parent: all of them, unless
    /// another workspace on the main checkout stays to hold them.
    fn group_children_closing_with(&self, key: SpaceKey, space: &Space, cx: &App) -> Vec<Space> {
        let Some((main, GroupRole::Parent)) = self.group_membership(key.machine, space, cx) else {
            return Vec::new();
        };
        let members: Vec<(Space, GroupRole)> = self
            .all_spaces(cx)
            .into_iter()
            .filter(|(machine, other)| *machine == key.machine && other.id != space.id)
            .filter_map(|(machine, other)| {
                let (other_main, role) = self.group_membership(machine, &other, cx)?;
                (other_main == main).then_some((other, role))
            })
            .collect();
        if members.iter().any(|(_, role)| *role == GroupRole::Parent) {
            return Vec::new();
        }
        members.into_iter().map(|(space, _)| space).collect()
    }
}

/// What a terminal pane runs in front of its shell, named as its header names it: a server,
/// say, or an agent CLI, even one waiting at its prompt. An idle shell has nothing to lose,
/// and a thread's pane leaves the thread in Threads.
fn running_program(pane: &Pane) -> Option<String> {
    let PaneContent::Terminal(terminal) = &pane.content else {
        return None;
    };
    let program = pane.program.as_ref()?;
    Some(
        pane.agent
            .as_ref()
            .map(|agent| agent.name.clone())
            .or_else(|| terminal.command.clone())
            .unwrap_or_else(|| program.clone()),
    )
}

/// What a pane runs, for a saved layout to run again: the command it was opened with, or what
/// was started in its shell.
pub(super) fn pane_command(pane: &Pane) -> Option<String> {
    let PaneContent::Terminal(terminal) = &pane.content else {
        return None;
    };
    terminal
        .command
        .clone()
        .or_else(|| pane.command_line.clone())
}

/// Each program running in the panes, once.
fn running_programs(panes: &[Pane]) -> Vec<String> {
    let mut programs: Vec<String> = Vec::new();
    for program in panes.iter().filter_map(running_program) {
        if !programs.contains(&program) {
            programs.push(program);
        }
    }
    programs
}

/// "Claude Code and npm are still running in it, and closing it ends them."
pub(super) fn still_running(programs: &[String], place: &str) -> String {
    let names = match programs {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    let (verb, object) = if programs.len() == 1 {
        ("is", "it")
    } else {
        ("are", "them")
    };
    format!("{names} {verb} still running in {place}, and closing {place} ends {object}.")
}
