//! Workspace mode's status line (`design/small-and-wide`, topics 18 A and 20 A): what the
//! sidebar shows at the left, then where the focused pane's thread works, its branch and its
//! changes; at the right the agents, with how many need the user, what's left of the account's
//! usage, Settings and the agent panel. A pane with no thread has its workspace's machine and
//! branch.

use std::path::PathBuf;

use agentz_protocol::spaces::SpaceGit;
use collections::HashSet;
use gpui::{AnyElement, App, Context, Window};
use ui::{ContextMenu, Divider, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use super::Shell;
use crate::OpenSettings;
use crate::agent_view::ToggleThreadDetails;
use crate::controls::AgentIcon;
use crate::machines::{MachineId, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::sidebar::{listed_subthreads, render_agent_with_state, thread_agent_icon};
use crate::spaces_view::{PaneKey, count_waiting};
use crate::subthread_state::{SubthreadMark, SubthreadState};
use crate::thread_inspector::status_line::{status_icon, status_item, status_label};

pub(super) const STATUS_LINE_HEIGHT: Pixels = px(28.);

/// Where an agent of the line's menu is.
#[derive(Clone, Copy)]
enum AgentPlace {
    Thread(ThreadKey),
    Pane(PaneKey),
}

/// An agent the line counts: a subthread of the thread in focus, or one in a pane.
struct ListedAgent {
    thread: Option<ThreadKey>,
    icon: AgentIcon,
    title: SharedString,
    status: Option<ThreadStatus>,
    /// How a subthread stands, and its words.
    subthread: Option<(SubthreadState, &'static str)>,
    detail: Option<SharedString>,
    place: AgentPlace,
}

impl Shell {
    pub(super) fn render_status_line(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let (background, border) = (colors.status_bar_background, colors.border);
        let shows_sidebar = self.shows_inline_sidebar(window, cx) || self.tablet_drawer_open;
        let shows_files = self.shows_files_face(cx);
        let view = self.focused_agent_view(cx);
        let is_card_open = self.is_agent_card_open;
        let place = match &view {
            Some(view) => view.update(cx, |view, cx| view.render_status_place(is_card_open, cx)),
            None => self.render_plain_place(cx),
        };
        let usage = view
            .as_ref()
            .and_then(|view| view.update(cx, |view, cx| view.render_status_usage(cx)));
        let sidebar_button = |id: &'static str, icon, title: &'static str, is_on: bool| {
            IconButton::new(id, icon)
                .icon_size(IconSize::Small)
                .size(ButtonSize::Compact)
                .icon_color(Color::Muted)
                .toggle_state(is_on)
                .tooltip(move |_, cx| {
                    if id == "status-files" {
                        Tooltip::for_action(title, &crate::BrowseFiles, cx)
                    } else {
                        Tooltip::simple(title, cx)
                    }
                })
        };
        let line = h_flex()
            .debug_selector(|| "status-line".into())
            .flex_none()
            .h(STATUS_LINE_HEIGHT)
            .w_full()
            .px_2()
            .gap_1()
            .border_t_1()
            .border_color(border)
            .bg(background)
            .child(
                div().debug_selector(|| "status-threads".into()).child(
                    sidebar_button(
                        "status-threads",
                        IconName::ListTree,
                        "Threads",
                        shows_sidebar && !shows_files,
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.show_threads_face(window, cx)),
                    ),
                ),
            )
            .child(
                div().debug_selector(|| "status-files".into()).child(
                    sidebar_button(
                        "status-files",
                        IconName::Folder,
                        "Files",
                        shows_sidebar && shows_files,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.show_files_face(window, cx))),
                ),
            )
            .child(
                div()
                    .h(px(14.))
                    .mx_1()
                    .flex_none()
                    .child(Divider::vertical()),
            )
            .child(
                h_flex()
                    .debug_selector(|| "status-place".into())
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .children(place),
            )
            .children(self.render_agents_item(cx))
            .children(usage)
            .child(
                IconButton::new("status-settings", IconName::Settings)
                    .icon_size(IconSize::Small)
                    .size(ButtonSize::Compact)
                    .icon_color(Color::Muted)
                    .tooltip(|_, cx| Tooltip::for_action("Settings", &OpenSettings, cx))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
            )
            .child(
                div().debug_selector(|| "status-agent-panel".into()).child(
                    IconButton::new(
                        "status-agent-panel",
                        if is_card_open {
                            IconName::ThreadsSidebarRightOpen
                        } else {
                            IconName::ThreadsSidebarRightClosed
                        },
                    )
                    .icon_size(IconSize::Small)
                    .size(ButtonSize::Compact)
                    .icon_color(Color::Muted)
                    .toggle_state(is_card_open && view.is_some())
                    .disabled(view.is_none())
                    .tooltip(move |_, cx| {
                        let title = if is_card_open {
                            "Hide Thread Details"
                        } else {
                            "Show Thread Details"
                        };
                        Tooltip::for_action(title, &ToggleThreadDetails, cx)
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_agent_card(&ToggleThreadDetails, window, cx)
                    })),
                ),
            );
        line.into_any_element()
    }

    /// Where the pane in focus is, with no view of its thread: the thread's folder for a file
    /// or changes, else the workspace's.
    fn render_plain_place(&self, cx: &App) -> Vec<AnyElement> {
        let spaces = self.spaces_view.read(cx);
        let thread = spaces.focused_thread(cx);
        let (machine, folder, branch, git): (
            MachineId,
            Option<PathBuf>,
            Option<String>,
            Option<SpaceGit>,
        ) = match thread {
            Some(key) => {
                let Some(store) = self.machines.read(cx).projects(key.machine, cx) else {
                    return Vec::new();
                };
                let store = store.read(cx);
                let is_chat = store
                    .thread(key.thread)
                    .is_none_or(|thread| thread.is_chat());
                let folder = store.thread_folder(key.thread).filter(|_| !is_chat);
                let branch = folder
                    .as_ref()
                    .and_then(|folder| store.git_head(folder))
                    .map(|head| head.branch.clone());
                (key.machine, folder, branch, None)
            }
            None => {
                let Some((machine, space)) = spaces.space_on_screen(cx) else {
                    return Vec::new();
                };
                let branch = space
                    .git
                    .as_ref()
                    .map(|git| git.branch.clone().unwrap_or_else(|| "detached".to_string()));
                (
                    machine,
                    Some(space.current_folder().to_path_buf()),
                    branch,
                    space.git,
                )
            }
        };
        let machines = self.machines.read(cx);
        let mut place = vec![
            status_item("status-machine")
                .child(status_icon(machines.machine_icon(machine, cx)))
                .child(status_label(machines.label(machine, cx)))
                .when_some(folder, |item, folder| {
                    item.tooltip(Tooltip::text(folder.display().to_string()))
                })
                .into_any_element(),
        ];
        place.extend(branch.map(|branch| {
            status_item("status-branch")
                .child(status_icon(IconName::GitBranch))
                .child(status_label(branch.clone()))
                .when_some(git, |item, git| {
                    let (title, detail) = git_glance(&branch, &git);
                    item.tooltip(move |_, cx| {
                        Tooltip::with_meta(title.clone(), None, detail.clone(), cx)
                    })
                })
                .into_any_element()
        }));
        place
    }

    /// The subthreads of the thread in focus, then the agents in panes, each once.
    fn listed_agents(&self, cx: &App) -> (usize, Vec<ListedAgent>) {
        let machines = self.machines.read(cx);
        let spaces = self.spaces_view.read(cx);
        let mut seen = HashSet::default();
        let mut agents = Vec::new();
        if let Some(parent) = spaces.focused_thread(cx)
            && let Some(store) = machines.projects(parent.machine, cx)
        {
            let store = store.read(cx);
            for subthread in listed_subthreads(store, parent.thread) {
                let key = ThreadKey {
                    machine: parent.machine,
                    thread: subthread.id,
                };
                // One delegated to another machine has its state there.
                let at_work = machines.working_thread(key, cx);
                seen.insert(at_work);
                agents.push(ListedAgent {
                    thread: Some(key),
                    icon: thread_agent_icon(key.machine, subthread, Color::Muted, cx),
                    title: subthread.title.clone().into(),
                    status: machines
                        .projects(at_work.machine, cx)
                        .and_then(|store| store.read(cx).thread_status(at_work.thread)),
                    subthread: SubthreadState::at_work(machines, key, cx),
                    detail: None,
                    place: AgentPlace::Thread(at_work),
                });
            }
        }
        let subthreads = agents.len();
        for agent in spaces.pane_agents(cx) {
            if agent.thread.is_some_and(|thread| !seen.insert(thread)) {
                continue;
            }
            agents.push(ListedAgent {
                thread: agent.thread,
                icon: agent.icon,
                title: agent.title,
                status: agent.status,
                subthread: agent
                    .thread
                    .and_then(|thread| SubthreadState::at_work(machines, thread, cx)),
                detail: Some(agent.place),
                place: AgentPlace::Pane(agent.pane),
            });
        }
        (subthreads, agents)
    }

    /// How many subthreads the thread in focus has, and how many agents need the user, whose
    /// menu goes to each.
    fn render_agents_item(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (subthreads, agents) = self.listed_agents(cx);
        if agents.is_empty() {
            return None;
        }
        let waiting = count_waiting(
            self.machines.read(cx),
            agents.iter().map(|agent| (agent.thread, agent.status)),
            cx,
        );
        let shell = cx.entity().downgrade();
        let trigger = ui::ButtonLike::new("status-agents")
            .size(ButtonSize::Compact)
            .child(
                h_flex()
                    .gap_1()
                    .child(status_icon(IconName::Bot))
                    .when(subthreads > 0, |item| {
                        item.child(status_label(subthreads.to_string()))
                    })
                    .when(waiting > 0, |item| {
                        item.child(
                            div()
                                .debug_selector(|| "status-needs-you".into())
                                .child(needs_you_label(waiting)),
                        )
                    }),
            );
        Some(
            div()
                .debug_selector(|| "status-agents".into())
                .flex_none()
                .child(
                    PopoverMenu::new("status-agents-menu")
                        .trigger_with_tooltip(trigger, Tooltip::text("Agents"))
                        .menu(move |window, cx| {
                            let agents = shell
                                .read_with(cx, |shell, cx| shell.listed_agents(cx).1)
                                .log_err()?;
                            let shell = shell.clone();
                            Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                                let mut is_in_panes = false;
                                for (index, agent) in agents.into_iter().enumerate() {
                                    if let AgentPlace::Pane(_) = agent.place
                                        && !std::mem::replace(&mut is_in_panes, true)
                                    {
                                        menu = menu.header("In Panes");
                                    } else if index == 0 {
                                        menu = menu.header("Subthreads");
                                    }
                                    let shell = shell.clone();
                                    let place = agent.place;
                                    menu = menu.custom_entry(
                                        move |_, cx| render_listed_agent(&agent, cx),
                                        move |window, cx| {
                                            shell
                                                .update(cx, |shell, cx| match place {
                                                    AgentPlace::Thread(thread) => {
                                                        shell.open_thread(thread, window, cx)
                                                    }
                                                    AgentPlace::Pane(pane) => {
                                                        shell.spaces_view.update(cx, |view, cx| {
                                                            view.focus_pane(pane, window, cx)
                                                        })
                                                    }
                                                })
                                                .log_err();
                                        },
                                    );
                                }
                                menu
                            }))
                        })
                        .anchor(gpui::Anchor::BottomRight)
                        .offset(gpui::point(px(0.), px(-4.))),
                )
                .into_any_element(),
        )
    }
}

fn needs_you_label(count: usize) -> Label {
    Label::new(if count == 1 {
        "1 needs you".to_string()
    } else {
        format!("{count} need you")
    })
    .size(LabelSize::Small)
    .color(Color::Warning)
}

fn render_listed_agent(agent: &ListedAgent, cx: &App) -> AnyElement {
    let needs_user = agent.status.is_some_and(ThreadStatus::needs_user);
    let background = cx.theme().colors().elevated_surface_background;
    let icon = match agent.subthread {
        Some((state, _)) => {
            SubthreadMark::new(state, agent.icon.clone().into_icon(), background).into_any_element()
        }
        // As wide as the marks, so the titles line up.
        None => h_flex()
            .size(rems_from_px(22_f32))
            .flex_none()
            .justify_center()
            .child(render_agent_with_state(
                agent.icon.clone(),
                agent.status,
                background,
                cx,
            ))
            .into_any_element(),
    };
    // Where a pane's agent is says more than that nothing is wrong with it.
    let word = agent
        .subthread
        .filter(|_| needs_user || agent.detail.is_none())
        .map(|(state, words)| state.row_word(words, None).render());
    h_flex()
        .w(px(300.))
        .h(px(28.))
        .gap_2()
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(agent.title.clone()).truncate()),
        )
        .children(if word.is_some() {
            word
        } else if needs_user {
            Some(
                Label::new("Needs you")
                    .size(LabelSize::Small)
                    .color(Color::Warning),
            )
        } else {
            agent.detail.clone().map(|detail| {
                Label::new(detail)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .truncate()
            })
        })
        .into_any_element()
}

/// herdr's workspace line, for the branch's tooltip: its upstream, and how far the checkout is
/// from it and what it changed.
fn git_glance(branch: &str, git: &SpaceGit) -> (SharedString, SharedString) {
    let title = match &git.upstream {
        Some(upstream) => format!("{branch} → {upstream}"),
        None => branch.to_string(),
    };
    let mut parts = Vec::new();
    if git.ahead > 0 {
        parts.push(format!("↑{}", git.ahead));
    }
    if git.behind > 0 {
        parts.push(format!("↓{}", git.behind));
    }
    let changes = &git.changes;
    parts.push(match changes.files {
        0 => "Nothing uncommitted".to_string(),
        1 => format!("1 file changed +{} −{}", changes.added, changes.removed),
        files => format!(
            "{files} files changed +{} −{}",
            changes.added, changes.removed
        ),
    });
    (title.into(), parts.join(" · ").into())
}
