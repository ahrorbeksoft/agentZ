//! A pane with nothing in it (`design/small-and-wide`, topic 2 A): links to what it could
//! show, with their keys, then the project's recent threads, or with no project picked in the
//! title bar, the projects. A window with no workspace shows the same page.

use std::path::PathBuf;
use std::time::SystemTime;

use agentz_protocol::spaces::{PaneContent, PaneTerminal, SpaceRequest};
use gpui::{Action, AnyElement, App, ClickEvent, Context, FocusHandle, Window, canvas};
use projects::Thread;
use ui::{KeyBinding, prelude::*};

use super::items::PaneItem;
use super::{EMPTY_PANE_KEY_CONTEXT, NewWorkspace, PaneKey, SpacesView};
use crate::machines::{MachineId, Machines, Scope, ThreadKey};
use crate::project_info::render_project_icon;
use crate::project_switcher::compact_path;
use crate::sidebar::{format_relative_time, render_agent_with_state, thread_agent_icon};
use crate::{BrowseFiles, NewChat, NewThread, OpenFolder, ToggleDiff, ToggleTerminalDrawer};

const PAGE_WIDTH: Pixels = px(286.);
const ROW_HEIGHT: Pixels = px(32.);
const RECENT_THREADS: usize = 5;

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

impl SpacesView {
    pub(super) fn render_empty_pane(
        &self,
        pane: PaneKey,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.render_links(Some(pane), focus_handle, cx)
    }

    /// The whole area with no workspace: what's picked there makes one.
    pub(super) fn render_no_space(&self, cx: &mut Context<Self>) -> AnyElement {
        let bounds = self.bar_bounds.clone();
        div()
            .debug_selector(|| "no-workspace".into())
            .relative()
            .size_full()
            // Something held can be let go anywhere in it.
            .child(
                canvas(move |area, _, _| bounds.set(Some(area)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .child(self.render_new_workspace_anchor(cx)),
            )
            .child(self.render_links(None, self.no_space_focus.clone(), cx))
            .into_any_element()
    }

    fn render_links(
        &self,
        pane: Option<PaneKey>,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machines = self.machines.read(cx);
        let picked = match machines.scope(cx) {
            Scope::Group(key) => machines.group(&key, cx),
            Scope::All | Scope::Chats => None,
        };
        let id = pane.map_or_else(
            || "no-workspace".into(),
            |pane| format!("empty-pane-{}", pane.pane.0),
        );
        let changed = self.latest_changed_thread(cx);
        let focus = &focus_handle;
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(group) = &picked {
            if let Some((machine, project)) = group.primary() {
                rows.push(
                    h_flex()
                        .h(ROW_HEIGHT)
                        .gap_2()
                        .child(render_project_icon(machine, project, px(16.), cx))
                        .child(Label::new(group.name()).truncate())
                        .into_any_element(),
                );
            }
            rows.push(link(
                &id,
                "New Thread",
                IconName::Chat,
                &NewThread,
                focus,
                cx,
            ));
            rows.push(link(
                &id,
                "Browse Files",
                IconName::Folder,
                &BrowseFiles,
                focus,
                cx,
            ));
            rows.push(link(
                &id,
                "New Terminal",
                IconName::Terminal,
                &ToggleTerminalDrawer,
                focus,
                cx,
            ));
            if changed.is_some() {
                rows.push(link(&id, "Changes", IconName::Diff, &ToggleDiff, focus, cx));
            }
            let mut recent = self.threads_by_time(cx);
            recent.truncate(RECENT_THREADS);
            if !recent.is_empty() {
                rows.push(heading("Recent threads"));
                for (machine, thread) in recent {
                    rows.push(self.render_recent_thread(&id, machine, &thread, cx));
                }
            }
        } else {
            rows.push(heading("Projects"));
            for group in machines.project_groups(cx) {
                let Some((machine, project)) = group.primary() else {
                    continue;
                };
                // Where it is: the folder it's in here, or the machines it's on.
                let place = machines.group_machines_label(&group, cx).or_else(|| {
                    let parent = project.path.parent()?;
                    Some(compact_path(parent).into())
                });
                let key = group.key.clone();
                rows.push(row(
                    format!("{id}-project-{}", group.name()),
                    render_project_icon(machine, project, px(16.), cx),
                    group.name(),
                    place.map(detail),
                    Box::new(move |_, _, cx| Machines::set_scope(Scope::Group(key.clone()), cx)),
                    cx,
                ));
            }
            rows.push(link(
                &id,
                "Add Project",
                IconName::Plus,
                &OpenFolder,
                focus,
                cx,
            ));
            rows.push(heading("Without a project"));
            if Machines::chats_enabled(cx) {
                rows.push(link(&id, "New Chat", IconName::Chat, &NewChat, focus, cx));
            }
            rows.push(link(
                &id,
                "New Terminal",
                IconName::Terminal,
                &ToggleTerminalDrawer,
                focus,
                cx,
            ));
        }
        if pane.is_none() {
            rows.push(link(
                &id,
                "New Workspace…",
                IconName::LayoutWorkspace,
                &NewWorkspace,
                focus,
                cx,
            ));
        }

        div()
            .id(SharedString::from(format!("{id}-links")))
            .debug_selector({
                let id = id.clone();
                move || id
            })
            .key_context(EMPTY_PANE_KEY_CONTEXT)
            .track_focus(&focus_handle)
            .on_action(
                cx.listener(move |this, _: &ToggleTerminalDrawer, window, cx| {
                    this.open_shell_here(pane, window, cx)
                }),
            )
            .when_some(changed, |page, thread| {
                page.on_action(cx.listener(move |this, _: &ToggleDiff, window, cx| {
                    this.open_item(PaneItem::Changes(thread), window, cx)
                }))
            })
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .items_center()
            .child(
                // Centered while it fits; in a short pane it starts at the top and scrolls.
                v_flex().my_auto().w_full().max_w(PAGE_WIDTH).children(rows),
            )
            .into_any_element()
    }

    /// The picked project's threads, the latest first.
    fn threads_by_time(&self, cx: &App) -> Vec<(MachineId, Thread)> {
        let mut threads = self.machines.read(cx).active_threads(cx);
        // Those are under their threads in the sidebar.
        threads.retain(|(_, thread)| !thread.is_subchat());
        threads.sort_by_key(|(_, thread)| {
            std::cmp::Reverse(thread.last_activity_at.or(thread.created_at))
        });
        threads
    }

    /// Whose changes Changes shows: a thread's are in the folder it works in, so the picked
    /// project's are those of the thread at work there last.
    fn latest_changed_thread(&self, cx: &App) -> Option<ThreadKey> {
        if !matches!(self.machines.read(cx).scope(cx), Scope::Group(_)) {
            return None;
        }
        self.threads_by_time(cx)
            .into_iter()
            .find(|(_, thread)| thread.terminal.is_none())
            .map(|(machine, thread)| ThreadKey {
                machine,
                thread: thread.id,
            })
    }

    fn render_recent_thread(
        &self,
        id: &str,
        machine: MachineId,
        thread: &Thread,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = ThreadKey {
            machine,
            thread: thread.id,
        };
        let status = self
            .machines
            .read(cx)
            .projects(machine, cx)
            .and_then(|store| store.read(cx).thread_status(thread.id));
        let time = thread
            .last_activity_at
            .or(thread.created_at)
            .map(|time| detail(format_relative_time(time, SystemTime::now()).into()));
        let icon = render_agent_with_state(
            thread_agent_icon(machine, thread, Color::Muted, cx),
            status,
            cx.theme().colors().editor_background,
            cx,
        );
        row(
            format!("{id}-thread-{}", key.thread.0),
            icon,
            thread.title.clone().into(),
            time,
            Box::new(cx.listener(move |this, _, window, cx| {
                this.open_item(PaneItem::Thread(key), window, cx)
            })),
            cx,
        )
    }

    /// A shell in the picked project's folder where the workspace is, else in the workspace's.
    fn open_shell_here(
        &mut self,
        pane: Option<PaneKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let machines = self.machines.read(cx);
        let picked = match machines.scope(cx) {
            Scope::Group(key) => machines.group(&key, cx),
            Scope::All | Scope::Chats => None,
        };
        let machine = pane.map(|pane| pane.machine);
        let member = picked.and_then(|group| {
            group
                .members
                .iter()
                .find(|(on, _)| machine.is_none_or(|machine| machine == *on))
                .map(|(on, project)| (*on, project.id, project.path.clone()))
        });
        let shell = |folder: PathBuf| {
            PaneContent::Terminal(PaneTerminal {
                folder,
                command: None,
            })
        };
        match pane {
            Some(pane) => {
                // The server fills in the workspace's.
                let folder = member.map(|(_, _, folder)| folder).unwrap_or_default();
                self.set_content(pane, shell(folder), window, cx);
            }
            None => {
                let (machine, project_id, folder) = match member {
                    Some((machine, project, folder)) => (machine, Some(project), folder),
                    None => (MachineId::Local, None, PathBuf::from("~")),
                };
                let request = SpaceRequest::CreateSpace {
                    folder,
                    project_id,
                    content: shell(PathBuf::new()),
                };
                self.request(machine, request, window, cx);
            }
        }
    }
}

fn detail(text: SharedString) -> AnyElement {
    Label::new(text)
        .size(LabelSize::Small)
        .color(Color::Placeholder)
        .into_any_element()
}

fn heading(label: &'static str) -> AnyElement {
    h_flex()
        .h(ROW_HEIGHT)
        .pt_2()
        .child(
            Label::new(label)
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
        .into_any_element()
}

/// A line that runs `action`, with its key.
fn link(
    id: &str,
    label: &'static str,
    icon: IconName,
    action: &dyn Action,
    focus: &FocusHandle,
    cx: &App,
) -> AnyElement {
    let key = KeyBinding::for_action_in(action, focus, cx).size(rems_from_px(12_f32));
    let (action, focus) = (action.boxed_clone(), focus.clone());
    row(
        format!("{id}-{label}"),
        Icon::new(icon)
            .size(IconSize::Small)
            .color(Color::Muted)
            .into_any_element(),
        label.into(),
        Some(key.into_any_element()),
        Box::new(move |_, window, cx| focus.dispatch_action(action.as_ref(), window, cx)),
        cx,
    )
}

fn row(
    id: String,
    icon: AnyElement,
    label: SharedString,
    end: Option<AnyElement>,
    on_click: OnClick,
    cx: &App,
) -> AnyElement {
    let hover = cx.theme().colors().ghost_element_hover;
    let selector = id.clone();
    // The highlight goes past the text, which stays in line with the headings.
    h_flex()
        .id(SharedString::from(id))
        .debug_selector(move || selector)
        .h(ROW_HEIGHT)
        .mx(px(-8.))
        .px_2()
        .gap_2()
        .rounded_md()
        .cursor_pointer()
        .hover(move |row| row.bg(hover))
        .child(
            h_flex()
                .flex_none()
                .size(px(16.))
                .justify_center()
                .child(icon),
        )
        .child(
            div().flex_1().min_w_0().child(
                Label::new(label)
                    .size(LabelSize::Custom(rems_from_px(13_f32)))
                    .truncate(),
            ),
        )
        .children(end.map(|end| div().flex_none().child(end)))
        .on_click(on_click)
        .into_any_element()
}
