//! A tab's panes: the split tree with its draggable borders, each pane's header, menu and
//! content (a terminal or a thread, whose view is made when the pane first shows), and what a
//! pane's title and state say.

use std::path::PathBuf;

use agentz_protocol::agents::AgentId;
use agentz_protocol::layout::{Direction, Node, PaneId};
use agentz_protocol::spaces::{
    Pane, PaneContent, PaneTerminal, Space, SpaceFolder, SpaceRequest, Tab,
};
use agentz_protocol::terminal::TerminalKey;
use collections::HashSet;
use gpui::{
    Action, AnyElement, App, Context, DragMoveEvent, ElementId, Entity, MouseButton, Task, Window,
    relative,
};
use projects::ThreadId;
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*, right_click_menu};

use super::pane_drag::{DRAGGED_PANE_OPACITY, DraggedPane, PaneDrop, pane_drop_edge};
use super::{
    ClosePane, DROPPED_TIMEOUT, OpenPane, PaneKey, PaneView, SpacesView, SpacesViewEvent,
    SplitDown, SplitRight, TabKey, ToggleZoom,
};
use crate::agent_icons::agent_logo_or;
use crate::agent_view::{AgentView, AgentViewEvent, TOOLBAR_HEIGHT};
use crate::controls::AgentIcon;
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::project_store::ThreadStatus;
use crate::sidebar::{render_status_dot, thread_agent_icon};
use crate::terminal_element::TerminalMode;
use crate::terminal_entity::Terminal;
use crate::terminal_view::TerminalView;
use crate::thread_entity::AgentThread;

/// The grab area of a split's border. The line drawn in its middle is a pixel wide.
const DIVIDER_SIZE: Pixels = px(5.);

/// A split's ratio while its border is dragged, and once let go until the server has it.
pub(super) struct SplitOverride {
    tab: TabKey,
    path: Vec<bool>,
    ratio: f32,
    /// Once let go: gives up waiting for the server.
    dropped: Option<Task<()>>,
}

#[derive(Clone)]
pub(super) struct DraggedSplit {
    tab: TabKey,
    path: Vec<bool>,
    direction: Direction,
}

impl Render for DraggedSplit {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

impl SpacesView {
    /// Hides the terminal panes not on screen, in other tabs and workspaces or all of them
    /// behind the Threads view, so their terminals stop streaming frames until shown again.
    pub(super) fn sync_hidden_terminals(&mut self, cx: &mut Context<Self>) {
        let shown: HashSet<PaneKey> = match self.visible_tab(cx).filter(|_| self.is_visible) {
            Some((_, space, tab_key)) => space
                .tabs
                .iter()
                .filter(|tab| tab.id == tab_key.tab)
                .flat_map(|tab| &tab.panes)
                .map(|pane| PaneKey {
                    machine: tab_key.machine,
                    pane: pane.id,
                })
                .collect(),
            None => HashSet::default(),
        };
        for (key, open) in &self.panes {
            if let PaneView::Terminal(view) = &open.view {
                let hidden = !shown.contains(key);
                view.update(cx, |view, cx| view.set_hidden(hidden, cx));
            }
        }
    }

    /// The view for a pane's content, made the first time it's needed.
    pub(super) fn ensure_view(
        &mut self,
        key: PaneKey,
        content: &PaneContent,
        cx: &mut Context<Self>,
    ) -> Option<PaneView> {
        if let Some(open) = self.panes.get(&key)
            && open.content == *content
        {
            return Some(open.view.clone());
        }
        let client = self.machines.read(cx).client(key.machine, cx)?;
        let (view, subscriptions) = match content {
            PaneContent::Terminal(_) => {
                // The view draws the terminal's frames; this view draws nothing of it, so
                // it doesn't observe it, or every frame of any pane's terminal, in a tab not
                // shown too, would redraw the window.
                let terminal = Terminal::shared(&client, TerminalKey::Pane(key.pane), cx);
                let view = cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx));
                (PaneView::Terminal(view), Vec::new())
            }
            PaneContent::Thread(thread_id) => {
                let thread_id = *thread_id;
                let store = client.read(cx).projects().clone();
                let thread = store.read(cx).thread(thread_id)?.clone();
                if thread.terminal.is_some() {
                    let terminal = Terminal::shared(&client, TerminalKey::Thread(thread_id), cx);
                    let view =
                        cx.new(|cx| TerminalView::new(terminal, TerminalMode::Scrollable, cx));
                    (PaneView::Terminal(view), Vec::new())
                } else {
                    let agent_id = thread.agent_id.clone().map(AgentId::new);
                    let agent_thread = AgentThread::shared(&client, thread_id, cx);
                    let is_archived = thread.archived_at.is_some();
                    let machine = key.machine;
                    let composer_draft = self.replaced_composer_drafts.remove(&ThreadKey {
                        machine,
                        thread: thread_id,
                    });
                    let view = cx.new(|cx| {
                        let mut view = AgentView::new(
                            thread_id,
                            agent_thread,
                            thread.title.clone().into(),
                            agent_id,
                            cx,
                        );
                        view.set_archived(is_archived, cx);
                        view.show_in_pane(cx);
                        if let Some(draft) = composer_draft {
                            view.set_composer_draft(draft, cx);
                        }
                        view
                    });
                    let subscription = cx.subscribe(&view, move |this, _, event, cx| match event {
                        AgentViewEvent::Unarchive => {
                            store.update(cx, |store, cx| store.unarchive_thread(thread_id, cx))
                        }
                        AgentViewEvent::OpenThread(other) => {
                            cx.emit(SpacesViewEvent::OpenThread(ThreadKey {
                                machine,
                                thread: *other,
                            }))
                        }
                        // A pane has no tabbed panel: its threads open in the Threads view.
                        AgentViewEvent::OpenThreadOn(other)
                        | AgentViewEvent::OpenInPanel(other) => {
                            cx.emit(SpacesViewEvent::OpenThread(*other))
                        }
                        AgentViewEvent::Confirm(request) => {
                            cx.emit(SpacesViewEvent::Confirm(request.clone()))
                        }
                        AgentViewEvent::OpenMcpSignIn(dialog) => {
                            cx.emit(SpacesViewEvent::OpenMcpSignIn(dialog.clone()))
                        }
                        AgentViewEvent::OpenAddSecret(dialog) => {
                            cx.emit(SpacesViewEvent::OpenAddSecret(dialog.clone()))
                        }
                        // A pane shows its own header, without the thread's project.
                        AgentViewEvent::NewThreadInProject(_) => {}
                        // A pane has no details card, no drawer to put in a panel, and no
                        // panel for files: its links open them as before.
                        AgentViewEvent::OpenChangesAgainstBase
                        | AgentViewEvent::OpenChanges
                        | AgentViewEvent::OpenFile { .. }
                        | AgentViewEvent::ToggleTerminalTab
                        | AgentViewEvent::TogglePanel
                        | AgentViewEvent::TerminalTabFullScreen
                        | AgentViewEvent::TerminalTabClosed => {}
                        // A pane holds threads of its own machine only.
                        AgentViewEvent::Replaced { thread, draft } if thread.machine == machine => {
                            this.replaced_composer_drafts.insert(*thread, draft.clone());
                            this.show_thread_in_pane(key, thread.thread, cx);
                        }
                        AgentViewEvent::Replaced { thread, .. } => {
                            cx.emit(SpacesViewEvent::OpenThread(*thread))
                        }
                        AgentViewEvent::OpenAgentModels { agent_id } => {
                            cx.emit(SpacesViewEvent::OpenAgentModels {
                                machine,
                                agent_id: agent_id.clone(),
                            })
                        }
                        AgentViewEvent::OpenSettingsPlace(place) => {
                            cx.emit(SpacesViewEvent::OpenSettingsPlace {
                                machine,
                                place: place.clone(),
                            })
                        }
                        // Only from beside a file, in Full Screen.
                        AgentViewEvent::BackToThread => {}
                    });
                    (PaneView::Agent(view), vec![subscription])
                }
            }
            PaneContent::Unknown(_) => return None,
        };
        self.panes.insert(
            key,
            OpenPane {
                content: content.clone(),
                view: view.clone(),
                _subscriptions: subscriptions,
            },
        );
        Some(view)
    }

    /// A pane's state: its thread's, or its terminal agent's.
    pub(super) fn pane_status(
        &self,
        machine: MachineId,
        pane: &Pane,
        cx: &App,
    ) -> Option<ThreadStatus> {
        match &pane.content {
            PaneContent::Thread(thread_id) => self
                .machines
                .read(cx)
                .projects(machine, cx)?
                .read(cx)
                .thread_status(*thread_id),
            PaneContent::Terminal(_) | PaneContent::Unknown(_) => self
                .machines
                .read(cx)
                .client(machine, cx)?
                .read(cx)
                .pane_agent_status(pane),
        }
    }

    /// A pane's icon in `color` (a thread's maybe on its account's), title, and a detail: where
    /// a terminal is, or a thread's agent.
    pub(super) fn pane_title(
        &self,
        key: PaneKey,
        pane: &Pane,
        color: Color,
        cx: &App,
    ) -> (AgentIcon, SharedString, Option<SharedString>) {
        match &pane.content {
            PaneContent::Terminal(terminal) => {
                // What runs there: its agent, the command it was opened with, or what's in
                // front of the shell.
                let title = pane
                    .agent
                    .as_ref()
                    .map(|agent| agent.name.clone())
                    .or_else(|| terminal.command.clone())
                    .or_else(|| pane.program.clone())
                    .unwrap_or_else(|| "Shell".to_string());
                let folder = pane.folder.as_ref().and_then(|folder| {
                    let (space, _, _) = self.find_pane(key, cx)?;
                    Some(pane_folder_label(&space, folder).into())
                });
                (
                    pane_agent_icon(pane, color, cx).into(),
                    title.into(),
                    folder,
                )
            }
            PaneContent::Thread(thread_id) => {
                let machines = self.machines.read(cx);
                let thread = machines
                    .projects(key.machine, cx)
                    .and_then(|store| store.read(cx).thread(*thread_id).cloned());
                match thread {
                    // Like the thread's toolbar in the Threads view: its title, then its agent.
                    Some(thread) => (
                        thread_agent_icon(key.machine, &thread, color, cx),
                        thread.title.clone().into(),
                        self.panes.get(&key).and_then(|open| match &open.view {
                            PaneView::Agent(view) => Some(view.read(cx).agent_name(cx)),
                            PaneView::Terminal(_) => None,
                        }),
                    ),
                    None => (
                        Icon::new(IconName::Chat).color(color).into(),
                        "Thread".into(),
                        None,
                    ),
                }
            }
            PaneContent::Unknown(_) => (
                Icon::new(IconName::Screen).color(color).into(),
                "Unknown".into(),
                None,
            ),
        }
    }

    /// Letting go of a split's border leaves it where it is, wherever the pointer is.
    pub(super) fn drop_split(&mut self, cx: &mut Context<Self>) {
        let Some(split) = self
            .split_override
            .as_mut()
            .filter(|split| split.dropped.is_none())
        else {
            return;
        };
        split.dropped = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DROPPED_TIMEOUT).await;
            this.update(cx, |this, cx| {
                this.split_override = None;
                cx.notify();
            })
            .ok();
        }));
        let machine = split.tab.machine;
        let request = SpaceRequest::SetSplitRatio {
            tab: split.tab.tab,
            path: split.path.clone(),
            ratio: split.ratio,
        };
        self.send(machine, request, cx);
    }

    /// A dragged border gives way to the server's tree once the server has moved it. Until
    /// then, other news from the server (an agent's state, say) would put it back for a moment.
    pub(super) fn release_split(&mut self, cx: &mut Context<Self>) {
        let Some(split) = &self.split_override else {
            return;
        };
        let is_done = if split.dropped.is_some() {
            self.layouts
                .get(&split.tab)
                .and_then(|layout| layout.ratio_at(&split.path))
                .is_none_or(|ratio| (ratio - split.ratio).abs() < 0.001)
        } else {
            !cx.has_active_drag()
        };
        if is_done {
            self.split_override = None;
        }
    }

    /// The tree as nested rows and columns, split by ratio, as herdr lays it out.
    pub(super) fn render_node(
        &self,
        node: &Node,
        path: Vec<bool>,
        tab_key: TabKey,
        tab: &Tab,
        focused: Option<PaneId>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (direction, ratio, first, second) = match node {
            Node::Pane(id) => {
                return match tab.pane(*id) {
                    Some(pane) => self.render_pane(
                        tab_key,
                        pane,
                        focused == Some(*id),
                        tab.panes.len() > 1,
                        false,
                        cx,
                    ),
                    None => div().into_any_element(),
                };
            }
            Node::Split {
                direction,
                ratio,
                first,
                second,
            } => (*direction, *ratio, first, second),
        };
        let ratio = self
            .split_override
            .as_ref()
            .filter(|split| split.tab == tab_key && split.path == path)
            .map_or(ratio, |split| split.ratio);
        let is_horizontal = direction == Direction::Horizontal;
        let mut first_path = path.clone();
        first_path.push(false);
        let mut second_path = path.clone();
        second_path.push(true);
        let first = self.render_node(first, first_path, tab_key, tab, focused, cx);
        let second = self.render_node(second, second_path, tab_key, tab, focused, cx);
        let share = |element: AnyElement, share: f32| {
            div()
                .flex_basis(relative(share))
                .flex_shrink(1.)
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .map(|cell| {
                    if is_horizontal {
                        cell.h_full()
                    } else {
                        cell.w_full()
                    }
                })
                .child(element)
        };
        let path_label: String = path
            .iter()
            .map(|side| if *side { '1' } else { '0' })
            .collect();
        let drag = DraggedSplit {
            tab: tab_key,
            path: path.clone(),
            direction,
        };

        div()
            .id(ElementId::Name(
                format!(
                    "split-{}-{}-{path_label}",
                    tab_key.machine.slug(),
                    tab_key.tab.0
                )
                .into(),
            ))
            .size_full()
            .flex()
            .map(|split| {
                if is_horizontal {
                    split.flex_row()
                } else {
                    split.flex_col()
                }
            })
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedSplit>, _, cx| {
                    let dragged = event.drag(cx);
                    if dragged.tab != tab_key || dragged.path != path {
                        return;
                    }
                    let bounds = event.bounds;
                    let position = event.event.position;
                    let ratio = match dragged.direction {
                        Direction::Horizontal => (position.x - bounds.origin.x) / bounds.size.width,
                        Direction::Vertical => (position.y - bounds.origin.y) / bounds.size.height,
                    };
                    if !ratio.is_finite() {
                        return;
                    }
                    this.split_override = Some(SplitOverride {
                        tab: tab_key,
                        path: path.clone(),
                        ratio: ratio.clamp(0.1, 0.9),
                        dropped: None,
                    });
                    cx.notify();
                }),
            )
            .child(share(first, ratio))
            .child(render_divider(drag, cx))
            .child(share(second, 1. - ratio))
            .into_any_element()
    }

    pub(super) fn render_pane(
        &self,
        tab_key: TabKey,
        pane: &Pane,
        is_focused: bool,
        shows_focus: bool,
        is_zoomed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = PaneKey {
            machine: tab_key.machine,
            pane: pane.id,
        };
        let colors = cx.theme().colors().clone();
        let icon_color = if is_focused {
            Color::Default
        } else {
            Color::Muted
        };
        let (icon, title, detail) = self.pane_title(key, pane, icon_color, cx);
        let status = self.pane_status(key.machine, pane, cx);
        let is_dragged = self
            .pane_drag
            .as_ref()
            .is_some_and(|drag| drag.tab == tab_key && drag.pane == pane.id);
        let view = self
            .panes
            .get(&key)
            .filter(|open| open.content == pane.content)
            .map(|open| open.view.clone());
        // A button for each way to split, each a menu of what the new pane holds: a shell or
        // a thread. Their icons shade the half the new pane takes.
        let split_menu = |direction: Direction, cx: &mut Context<Self>| {
            let this = cx.entity().downgrade();
            let (id, icon, title, action): (_, _, _, Box<dyn Action>) = match direction {
                Direction::Horizontal => (
                    "pane-split-right",
                    IconName::Split,
                    "Split Right",
                    Box::new(SplitRight),
                ),
                Direction::Vertical => (
                    "pane-split-down",
                    IconName::SplitDown,
                    "Split Down",
                    Box::new(SplitDown),
                ),
            };
            div()
                .debug_selector(|| format!("{id}-{}", key.pane.0))
                .child(
                    PopoverMenu::new(key.element_id(id))
                        .trigger_with_tooltip(
                            IconButton::new(key.element_id(&format!("{id}-button")), icon)
                                .icon_size(IconSize::Small),
                            Tooltip::text(title),
                        )
                        .anchor(gpui::Anchor::TopRight)
                        .menu(move |window, cx| {
                            let shell = this.clone();
                            let thread = this.clone();
                            let action = action.boxed_clone();
                            Some(ContextMenu::build(window, cx, move |menu, _, _| {
                                menu.entry("Shell", Some(action), move |window, cx| {
                                    shell
                                        .update(cx, |this, cx| {
                                            this.split(key, direction, window, cx)
                                        })
                                        .ok();
                                })
                                .entry(
                                    "New Thread…",
                                    None,
                                    move |window, cx| {
                                        thread
                                            .update(cx, |this, cx| {
                                                this.split_with_thread(key, direction, window, cx)
                                            })
                                            .ok();
                                    },
                                )
                            }))
                        }),
                )
        };
        let split_right = split_menu(Direction::Horizontal, cx);
        let split_down = split_menu(Direction::Vertical, cx);
        let agent_options = match &view {
            Some(PaneView::Agent(view)) => Some(view.update(cx, |view, cx| {
                view.render_agent_options(cx).into_any_element()
            })),
            _ => None,
        };
        let header_group =
            SharedString::from(format!("pane-header-{}-{}", key.machine.slug(), key.pane.0));
        let header = h_flex()
            .id(key.element_id("pane-header"))
            .debug_selector(|| format!("pane-header-{}", key.pane.0))
            .group(header_group.clone())
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            .px_2()
            .gap_1p5()
            .border_b_1()
            .border_color(colors.border)
            .bg(if is_focused {
                colors.tab_active_background
            } else {
                colors.tab_inactive_background
            })
            .child(icon.size(IconSize::Small))
            // The title fits first; the detail gives way. In a pane too narrow even for the
            // title and the buttons, the title gives while they show, or their × is cut off.
            .child(
                div()
                    .debug_selector(|| format!("pane-title-{}", key.pane.0))
                    .max_w(relative(0.6))
                    .map(|title| {
                        if is_focused {
                            title.min_w_0()
                        } else {
                            title.flex_none()
                        }
                    })
                    .child(
                        Label::new(title)
                            .size(LabelSize::Small)
                            .color(if is_focused {
                                Color::Default
                            } else {
                                Color::Muted
                            })
                            .truncate(),
                    ),
            )
            .children(detail.map(|detail| {
                div().min_w_0().flex_shrink(1000.).child(
                    Label::new(detail)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
            }))
            .children(status.map(|status| render_status_dot(status, cx)))
            .child(div().flex_1())
            .child(
                // An unfocused pane's buttons wait for the pointer.
                h_flex()
                    .flex_none()
                    .gap_1p5()
                    .when(!is_focused, |buttons| {
                        buttons.visible_on_hover(header_group.clone())
                    })
                    .children(agent_options)
                    .child(split_right)
                    .child(split_down)
                    .when(shows_focus || is_zoomed, |buttons| {
                        buttons.child(
                            IconButton::new(key.element_id("pane-zoom"), IconName::Maximize)
                                .icon_size(IconSize::Small)
                                .toggle_state(is_zoomed)
                                .selected_icon(IconName::Minimize)
                                .tooltip(move |_, cx| {
                                    Tooltip::for_action(
                                        if is_zoomed { "Zoom Out" } else { "Zoom In" },
                                        &ToggleZoom,
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.toggle_zoom_of(key, window, cx)
                                })),
                        )
                    })
                    .child(
                        div()
                            .debug_selector(|| format!("pane-close-{}", key.pane.0))
                            .child(
                                IconButton::new(key.element_id("pane-close"), IconName::Close)
                                    .icon_size(IconSize::Small)
                                    .tooltip(|_, cx| {
                                        Tooltip::for_action("Close Pane", &ClosePane, cx)
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.close_pane(key, window, cx)
                                    })),
                            ),
                    ),
            )
            // Alone in its tab, or zoomed, it has nowhere to go.
            .when(shows_focus && !is_zoomed, |header| {
                let this = cx.entity().downgrade();
                let dragged = DraggedPane {
                    tab: tab_key,
                    pane: pane.id,
                };
                header.on_drag(dragged, move |dragged, _, _, cx| {
                    this.update(cx, |this, cx| this.start_pane_drag(*dragged, cx))
                        .ok();
                    cx.new(|_| *dragged)
                })
            });
        let menu = self.pane_menu(key, pane, is_zoomed, cx);
        let header = right_click_menu(key.element_id("pane-menu"))
            .trigger(move |_, _, _| header)
            .menu(menu);

        let content = match view {
            Some(PaneView::Terminal(view)) => div()
                .size_full()
                .pt_1()
                .bg(colors.terminal_background)
                .child(view)
                .into_any_element(),
            Some(PaneView::Agent(view)) => view.into_any_element(),
            None => v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(match pane.content {
                    PaneContent::Unknown(_) => Label::new("This pane needs a newer agentZ")
                        .color(Color::Muted)
                        .into_any_element(),
                    PaneContent::Terminal(_) | PaneContent::Thread(_) => {
                        crate::quick_loading::shown_once_slow(
                            key.element_id("pane-loading"),
                            "pane-loading",
                            Label::new("Loading…").color(Color::Muted),
                        )
                    }
                })
                .into_any_element(),
        };

        v_flex()
            .id(key.element_id("pane"))
            .debug_selector(|| format!("pane-{}", key.pane.0))
            .relative()
            .size_full()
            .when(shows_focus, |pane| {
                pane.border_1().border_color(if is_focused {
                    colors.text_accent
                } else {
                    gpui::transparent_black()
                })
            })
            .bg(colors.editor_background)
            .capture_any_mouse_down(
                cx.listener(move |this, _, window, cx| this.focus_pane(key, window, cx)),
            )
            .when(is_dragged, |pane| pane.opacity(DRAGGED_PANE_OPACITY))
            // Every pane hears every move, so each one only answers while the pointer is
            // over it. Over the dragged pane, in its new place, nothing changes.
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedPane>, _, cx| {
                    let dragged = *event.drag(cx);
                    let position = event.event.position;
                    if dragged.tab != tab_key || !event.bounds.contains(&position) {
                        return;
                    }
                    if dragged.pane == key.pane {
                        this.move_over_dragged_pane();
                        return;
                    }
                    let hovered = PaneDrop {
                        target: key.pane,
                        edge: pane_drop_edge(event.bounds, position),
                    };
                    this.hover_pane_drop(hovered);
                }),
            )
            .child(header)
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }

    /// The pane's right-click menu. Its actions are for this pane, not the focused one.
    fn pane_menu(
        &self,
        key: PaneKey,
        pane: &Pane,
        is_zoomed: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let this = cx.entity().downgrade();
        let is_shell =
            matches!(&pane.content, PaneContent::Terminal(terminal) if terminal.command.is_none());
        let shown_thread = match &pane.content {
            PaneContent::Thread(thread) => Some(*thread),
            PaneContent::Terminal(_) | PaneContent::Unknown(_) => None,
        };
        move |window, cx| {
            let this = this.clone();
            let machines = Machines::global(cx).read(cx);
            // Threads started in panes too, so a closed pane's thread can be shown again.
            let mut threads = machines.active_threads(cx);
            threads.extend(machines.workspaces_threads(cx));
            threads.retain(|(machine, thread)| *machine == key.machine && thread.task.is_none());
            threads.sort_by_key(|(_, thread)| {
                std::cmp::Reverse(thread.last_activity_at.or(thread.created_at))
            });
            let threads: Vec<(ThreadId, SharedString)> = threads
                .into_iter()
                .take(20)
                .map(|(_, thread)| (thread.id, thread.title.into()))
                .collect();
            ContextMenu::build(window, cx, move |menu, _, _| {
                let on = |action: fn(
                    &mut SpacesView,
                    PaneKey,
                    &mut Window,
                    &mut Context<SpacesView>,
                )| {
                    let this = this.clone();
                    move |window: &mut Window, cx: &mut App| {
                        this.update(cx, |this, cx| action(this, key, window, cx))
                            .ok();
                    }
                };
                let threads = threads.clone();
                let thread_this = this.clone();
                menu.entry(
                    "Split Right",
                    Some(Box::new(SplitRight)),
                    on(|this, key, window, cx| this.split(key, Direction::Horizontal, window, cx)),
                )
                .entry(
                    "Split Down",
                    Some(Box::new(SplitDown)),
                    on(|this, key, window, cx| this.split(key, Direction::Vertical, window, cx)),
                )
                .entry(
                    if is_zoomed { "Zoom Out" } else { "Zoom In" },
                    Some(Box::new(ToggleZoom)),
                    on(|this, key, window, cx| this.toggle_zoom_of(key, window, cx)),
                )
                .separator()
                .when(!is_shell, |menu| {
                    menu.entry(
                        "Show a Shell",
                        None,
                        on(|this, key, _, cx| {
                            this.send(
                                key.machine,
                                SpaceRequest::SetPaneContent {
                                    pane: key.pane,
                                    content: new_shell(),
                                },
                                cx,
                            )
                        }),
                    )
                })
                .entry(
                    "New Thread…",
                    None,
                    on(|this, key, _, cx| this.new_thread_in_pane(key, cx)),
                )
                .when(!threads.is_empty(), |menu| {
                    menu.submenu("Show Thread", move |mut menu, _, _| {
                        for (thread_id, title) in &threads {
                            let thread_id = *thread_id;
                            let this = thread_this.clone();
                            menu = menu.toggleable_entry(
                                title.clone(),
                                shown_thread == Some(thread_id),
                                IconPosition::Start,
                                None,
                                move |_, cx| {
                                    this.update(cx, |this, cx| {
                                        this.show_thread_in_pane(key, thread_id, cx)
                                    })
                                    .ok();
                                },
                            );
                        }
                        menu
                    })
                })
                .when_some(shown_thread, |menu, thread| {
                    let this = this.clone();
                    menu.entry("Open in Threads", None, move |_, cx| {
                        this.update(cx, |_, cx| {
                            cx.emit(SpacesViewEvent::OpenThread(ThreadKey {
                                machine: key.machine,
                                thread,
                            }))
                        })
                        .ok();
                    })
                })
                .separator()
                .entry(
                    "Close Pane",
                    Some(Box::new(ClosePane)),
                    on(|this, key, window, cx| this.close_pane(key, window, cx)),
                )
            })
        }
    }

    /// New Thread… in a pane: a Workspaces thread, working where the pane is.
    fn new_thread_in_pane(&mut self, pane: PaneKey, cx: &mut Context<Self>) {
        if let Some(folder) = self.pane_folder(pane, cx) {
            cx.emit(SpacesViewEvent::NewThreadInPane { pane, folder });
        }
    }

    /// Where the pane is: its shell's current folder, or its thread's, or else the workspace's.
    pub(super) fn pane_folder(&self, pane: PaneKey, cx: &App) -> Option<PathBuf> {
        let (space, _, pane_state) = self.find_pane(pane, cx)?;
        let content_folder = || match &pane_state.content {
            PaneContent::Terminal(terminal) => {
                Some(terminal.folder.clone()).filter(|folder| !folder.as_os_str().is_empty())
            }
            PaneContent::Thread(thread) => self
                .machines
                .read(cx)
                .projects(pane.machine, cx)?
                .read(cx)
                .thread_folder(*thread),
            PaneContent::Unknown(_) => None,
        };
        Some(
            pane_state
                .folder
                .as_ref()
                .map(|folder| folder.path.clone())
                .or_else(content_folder)
                .unwrap_or_else(|| space.current_folder().to_path_buf()),
        )
    }
}

/// A split's border: a line in the middle of a strip that drags.
fn render_divider(drag: DraggedSplit, cx: &App) -> AnyElement {
    let is_horizontal = drag.direction == Direction::Horizontal;
    let path_label: String = drag
        .path
        .iter()
        .map(|side| if *side { '1' } else { '0' })
        .collect();
    div()
        .id(ElementId::Name(
            format!(
                "divider-{}-{}-{path_label}",
                drag.tab.machine.slug(),
                drag.tab.tab.0
            )
            .into(),
        ))
        .debug_selector(move || format!("pane-divider-{path_label}"))
        .flex_none()
        .flex()
        .justify_center()
        .bg(cx.theme().colors().editor_background)
        .map(|divider| {
            if is_horizontal {
                divider
                    .flex_row()
                    .w(DIVIDER_SIZE)
                    .h_full()
                    .cursor_col_resize()
                    .child(div().w_px().h_full().bg(cx.theme().colors().border))
            } else {
                divider
                    .flex_col()
                    .h(DIVIDER_SIZE)
                    .w_full()
                    .cursor_row_resize()
                    .child(div().h_px().w_full().bg(cx.theme().colors().border))
            }
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
        .into_any_element()
}

/// A terminal pane's icon: its agent CLI's logo ([`agent_logo_or`]) in its own color or else
/// `color`, or a terminal.
pub(super) fn pane_agent_icon(pane: &Pane, color: Color, cx: &App) -> Icon {
    match pane
        .agent
        .as_ref()
        .and_then(|agent| agent.registry_agent.clone())
    {
        Some(agent) => agent_logo_or(&AgentId::new(agent), IconName::Terminal, color, cx),
        None => Icon::new(IconName::Terminal).color(color),
    }
}

/// Where a pane is: within its workspace's folder as "storefront/src", elsewhere as its
/// path.
pub(super) fn pane_folder_label(space: &Space, folder: &SpaceFolder) -> String {
    let root = space.current_folder();
    let is_home = space
        .current
        .as_ref()
        .is_some_and(|current| current.display_path == "~");
    if !is_home && let (Ok(rest), Some(name)) = (folder.path.strip_prefix(root), root.file_name()) {
        let name = name.to_string_lossy();
        if rest.as_os_str().is_empty() {
            return name.into_owned();
        }
        return format!("{name}/{}", rest.display());
    }
    folder.display_path.clone()
}

/// A shell in the workspace's folder, which the server fills in.
pub(super) fn new_shell() -> PaneContent {
    PaneContent::Terminal(PaneTerminal {
        folder: PathBuf::new(),
        command: None,
    })
}
