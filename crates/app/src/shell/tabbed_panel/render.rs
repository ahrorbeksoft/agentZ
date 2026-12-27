//! Drawing the side panel: its groups split as panes are, each with its line of tabs
//! (`crate::tab_line`) and its buttons, the dividers between them, its left edge, and what a
//! dragged tab would do. The thread's own tab shows the view the thread has beside the panel,
//! and has what its header had: its tools at the end of the line, its menu on the tab.

use gpui::{
    AnyElement, App, ClickEvent, Context, DragMoveEvent, ElementId, Entity, Hsla, MouseButton,
    Window, anchored, deferred,
};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use web_time::Instant;

use super::super::Shell;
use super::tab_drag::DraggedPanelTab;
use crate::agent_view::RESIZE_EDGE_SIZE;
use crate::file_viewer::file_name;
use crate::machines::ThreadKey;
use crate::panel_layouts::MIN_TABBED_PANEL_WIDTH;
use crate::project_store::ThreadStatus;
use crate::sidebar::status_color;
use crate::subthread_rows::thread_agent_icon;
use crate::subthread_state::SubthreadState;
use crate::tab_line::{LineTab, TabLine};
use crate::tabbed_panel::layout::{Direction, NavDirection, Node};
use crate::tabbed_panel::{PanelTab, PanelTabs, TabDrop};
use crate::{ToggleDiff, ToggleTerminalDrawer};

/// The space between two groups, which drags to share it out.
const DIVIDER_SIZE: Pixels = px(5.);

/// The panel's left edge, being dragged to resize it.
pub(crate) struct DraggedPanelEdge;

/// A divider between two groups, being dragged; by its split's path from the root.
#[derive(Clone)]
struct DraggedPanelDivider {
    path: Vec<bool>,
    direction: Direction,
}

impl Render for DraggedPanelDivider {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

/// What a tab says.
pub(in crate::shell) struct TabLabel {
    pub(in crate::shell) icon: Icon,
    /// A thread's state, or a running terminal's, as the dot at the icon's corner.
    state: Option<Hsla>,
    /// How a subthread stands, whose mark takes the icon's place and says its state.
    subthread: Option<SubthreadState>,
    pub(in crate::shell) title: SharedString,
}

/// How the panel sits.
pub(in crate::shell) struct PanelPlacement {
    /// It fills the thread's area.
    pub(in crate::shell) is_full_screen: bool,
    /// There's room beside the thread, so full screen can be left.
    pub(in crate::shell) fits_beside: bool,
    /// Its width beside the thread.
    pub(in crate::shell) width: Pixels,
    pub(in crate::shell) is_touch: bool,
}

fn path_label(path: &[bool]) -> String {
    path.iter()
        .map(|side| if *side { '1' } else { '0' })
        .collect()
}

impl Shell {
    pub(in crate::shell) fn render_tabbed_panel(
        &self,
        tabs: &PanelTabs,
        placement: PanelPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let body = match tabs.zoomed() {
            Some(id) => self.render_panel_group(id, tabs, &placement, window, cx),
            None => self.render_panel_node(tabs.root(), Vec::new(), tabs, &placement, window, cx),
        };
        div()
            .debug_selector(|| "tabbed-panel".into())
            .track_focus(&self.panel_focus)
            .relative()
            .map(|this| {
                if placement.is_full_screen {
                    this.flex_1().min_w_0()
                } else {
                    // Narrower when the window can't fit it beside the conversation.
                    this.w(placement.width)
                        .min_w(MIN_TABBED_PANEL_WIDTH)
                        .flex_shrink(1.)
                }
            })
            .h_full()
            .border_l_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .child(body)
            // The left edge drags to resize, as Zed's docks do (hidden on touch).
            .when(!placement.is_full_screen && !placement.is_touch, |this| {
                this.child(self.render_panel_edge(cx))
            })
            .children(self.render_panel_place(cx))
            .into_any_element()
    }

    fn render_panel_edge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("tabbed-panel-resize-edge")
            .debug_selector(|| "tabbed-panel-resize-edge".into())
            .absolute()
            .left(-RESIZE_EDGE_SIZE / 2.)
            .top_0()
            .h_full()
            .w(RESIZE_EDGE_SIZE)
            .cursor_col_resize()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // A double-click puts it back to its width.
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.set_panel_width(None, cx);
                    cx.notify();
                }
            }))
            .on_drag(DraggedPanelEdge, |_, _, _, cx| cx.new(|_| gpui::Empty))
    }

    fn render_panel_node(
        &self,
        node: &Node,
        path: Vec<bool>,
        tabs: &PanelTabs,
        placement: &PanelPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (direction, ratio, first, second) = match node {
            Node::Pane(id) => return self.render_panel_group(id.0, tabs, placement, window, cx),
            Node::Split {
                direction,
                ratio,
                first,
                second,
            } => (*direction, *ratio, first, second),
        };
        // Beside the thread, a group with only the thread's own tab leaves its room to the
        // other half.
        for (half, side, other) in [(first, true, second), (second, false, first)] {
            if !tabs.draws_node(half) {
                let mut path = path;
                path.push(side);
                return self.render_panel_node(other, path, tabs, placement, window, cx);
            }
        }
        let is_horizontal = direction == Direction::Horizontal;
        let mut first_path = path.clone();
        first_path.push(false);
        let mut second_path = path.clone();
        second_path.push(true);
        let first = self.render_panel_node(first, first_path, tabs, placement, window, cx);
        let second = self.render_panel_node(second, second_path, tabs, placement, window, cx);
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
        let label = path_label(&path);
        let divider = DraggedPanelDivider {
            path: path.clone(),
            direction,
        };
        div()
            .id(ElementId::Name(format!("panel-split-{label}").into()))
            .size_full()
            .flex()
            .map(|split| {
                if is_horizontal {
                    split.flex_row()
                } else {
                    split.flex_col()
                }
            })
            // Every split hears every divider's drag; only its own moves it.
            .on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<DraggedPanelDivider>, _, cx| {
                    let dragged = event.drag(cx);
                    if dragged.path != path {
                        return;
                    }
                    let bounds = event.bounds;
                    let position = event.event.position;
                    let ratio = match dragged.direction {
                        Direction::Horizontal => (position.x - bounds.origin.x) / bounds.size.width,
                        Direction::Vertical => (position.y - bounds.origin.y) / bounds.size.height,
                    };
                    if ratio.is_finite() {
                        let path = dragged.path.clone();
                        this.update_panel(|tabs| tabs.set_ratio(&path, ratio), cx);
                    }
                },
            ))
            .child(share(first, ratio))
            .child(render_divider(divider, label, cx))
            .child(share(second, 1. - ratio))
            .into_any_element()
    }

    fn render_panel_group(
        &self,
        id: u64,
        tabs: &PanelTabs,
        placement: &PanelPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let shows_focus = tabs.visible_groups().len() > 1;
        let is_focused = tabs.focused() == id;
        let content = match tabs.selected_tab(id) {
            Some(PanelTab::Own) => self
                .active_thread
                .and_then(|key| self.open_threads.get(&key))
                .map(|open_thread| open_thread.view.clone().into_any_element()),
            Some(PanelTab::Changes) => self
                .diff_panel
                .clone()
                .map(|panel| panel.into_any_element()),
            Some(PanelTab::Terminal) => self
                .terminal_drawer(cx)
                .map(|drawer| drawer.into_any_element()),
            Some(tab @ PanelTab::File { .. }) => self
                .panel_file(tab)
                .map(|viewer| viewer.clone().into_any_element()),
            Some(tab) => tab
                .thread_key()
                .and_then(|key| self.panel_views.get(&key))
                .map(|open_thread| open_thread.view.clone().into_any_element()),
            None => None,
        };
        let target = self
            .panel_tab_drag
            .as_ref()
            .and_then(|drag| drag.target)
            .filter(|(group, _)| *group == id)
            .map(|(_, drop)| drop);
        v_flex()
            .id(ElementId::Name(format!("panel-group-{id}").into()))
            .debug_selector(move || format!("panel-group-{id}"))
            .relative()
            .size_full()
            .when(shows_focus, |this| {
                this.border_1().border_color(if is_focused {
                    colors.text_accent
                } else {
                    gpui::transparent_black()
                })
            })
            .capture_any_mouse_down(
                cx.listener(move |this, _, _, cx| this.focus_panel_group(id, cx)),
            )
            .on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<DraggedPanelTab>, _, cx| {
                    this.drag_panel_tab_over_group(id, event, cx)
                },
            ))
            .child(self.render_panel_bar(id, tabs, placement, window, cx))
            .child(
                div()
                    .relative()
                    .when_some(self.panel_group_focus.get(&id), |this, focus| {
                        this.track_focus(focus)
                    })
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .children(content)
                    .children(target.map(|drop| render_tab_target(drop, cx))),
            )
            .into_any_element()
    }

    fn render_panel_bar(
        &self,
        id: u64,
        tabs: &PanelTabs,
        placement: &PanelPlacement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(group) = tabs.group(id) else {
            return div().into_any_element();
        };
        let drag = self.panel_tab_drag.as_ref().filter(|drag| drag.group == id);
        let order: Vec<usize> = match drag {
            Some(drag) if drag.in_bar => drag.slide.order.clone(),
            _ => tabs.drawn_tabs(id),
        };
        let now = Instant::now();
        let mut is_sliding = false;
        let elements: Vec<LineTab> = order
            .iter()
            .filter_map(|index| {
                let tab = group.tabs.get(*index)?;
                let element = self.render_panel_tab(id, *index, tab, tabs, cx);
                Some(match drag {
                    // Its place in the bar, kept while it's held above.
                    Some(drag) if drag.index == *index => element.held(),
                    Some(drag) if drag.in_bar => {
                        let offset = drag.slide.offset(*index, now, cx);
                        is_sliding |= offset != px(0.);
                        element.offset(offset)
                    }
                    _ => element,
                })
            })
            .collect();
        if is_sliding {
            window.request_animation_frame();
        }
        let scroll = self
            .panel_bars
            .get(&id)
            .map(|bar| bar.scroll.clone())
            .unwrap_or_default();
        let raised = drag.and_then(|drag| {
            let tab = group.tabs.get(drag.index)?;
            let origin = drag.origin(scroll.bounds());
            Some(
                deferred(
                    anchored()
                        .position(origin)
                        .child(self.render_raised_panel_tab(
                            tab,
                            drag.slide.length(drag.index),
                            cx,
                        )),
                )
                .with_priority(1),
            )
        });
        let is_bar_target = self
            .panel_tab_drag
            .as_ref()
            .and_then(|drag| drag.target)
            .is_some_and(|(group, drop)| group == id && matches!(drop, TabDrop::Bar(_)));
        div()
            .relative()
            .flex_none()
            .child(
                TabLine::new(
                    ElementId::Name(format!("panel-tabs-{id}").into()),
                    &scroll,
                    elements,
                )
                .end(self.render_bar_buttons(id, tabs, placement, cx)),
            )
            .when(is_bar_target, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(cx.theme().colors().drop_target_background),
                )
            })
            .children(raised)
            .into_any_element()
    }

    /// The tab's icon, its state and its title: Changes, what a terminal runs, a file's name, or
    /// a thread's agent and its title, a subthread's agent in the mark of its state.
    pub(in crate::shell) fn panel_tab_label(&self, tab: &PanelTab, cx: &App) -> TabLabel {
        let plain = |icon: IconName, title: &'static str| TabLabel {
            icon: Icon::new(icon),
            state: None,
            subthread: None,
            title: SharedString::from(title),
        };
        let key = match tab {
            PanelTab::Own => match self.active_thread {
                Some(key) => key,
                None => return plain(IconName::Bot, "Thread"),
            },
            PanelTab::Changes => return plain(IconName::Diff, "Changes"),
            PanelTab::Terminal => {
                let Some(drawer) = self.terminal_drawer(cx) else {
                    return plain(IconName::Terminal, "Terminal");
                };
                let drawer = drawer.read(cx);
                return TabLabel {
                    icon: Icon::new(IconName::Terminal),
                    state: drawer
                        .is_active_running(cx)
                        .then(|| status_color(ThreadStatus::Working).color(cx)),
                    subthread: None,
                    title: drawer.active_name(cx),
                };
            }
            PanelTab::File { path, .. } => {
                let path = std::path::Path::new(path);
                // A picture's tab may show another of the thread's.
                let (icon, title) = match self.panel_file(tab) {
                    Some(viewer) => {
                        let viewer = viewer.read(cx);
                        (viewer.shown_icon(cx), viewer.shown_name())
                    }
                    None => (crate::file_viewer::file_icon(path, cx), file_name(path)),
                };
                return TabLabel {
                    icon,
                    state: None,
                    subthread: None,
                    title,
                };
            }
            PanelTab::Thread { .. } => match tab.thread_key() {
                Some(key) => key,
                None => return plain(IconName::Bot, "Thread"),
            },
        };
        let thread = self.thread(key, cx);
        let subthread = thread.as_ref().and_then(|thread| {
            let store = self.machines.read(cx).projects(key.machine, cx)?;
            SubthreadState::of(store.read(cx), thread)
        });
        TabLabel {
            icon: match &thread {
                Some(thread) if thread.is_subchat() => Icon::new(IconName::MessagesSquare),
                Some(thread) if thread.terminal.is_some() => Icon::new(IconName::Terminal),
                Some(thread) => thread_agent_icon(thread, cx),
                None => Icon::new(IconName::Bot),
            },
            state: self
                .panel_thread_status(key, cx)
                .map(|status| status_color(status).color(cx)),
            subthread,
            title: thread
                .map(|thread| SharedString::from(thread.title))
                .unwrap_or_else(|| "Thread".into()),
        }
    }

    fn panel_thread_status(&self, key: ThreadKey, cx: &App) -> Option<ThreadStatus> {
        self.machines
            .read(cx)
            .projects(key.machine, cx)
            .and_then(|store| store.read(cx).thread_status(key.thread))
    }

    fn render_panel_tab(
        &self,
        group: u64,
        index: usize,
        tab: &PanelTab,
        tabs: &PanelTabs,
        cx: &mut Context<Self>,
    ) -> LineTab {
        let TabLabel {
            icon,
            state,
            subthread,
            title,
        } = self.panel_tab_label(tab, cx);
        let name = match tab {
            PanelTab::Own => "panel-tab-own".to_string(),
            PanelTab::Changes => "panel-tab-changes".to_string(),
            PanelTab::Terminal => "panel-tab-terminal".to_string(),
            PanelTab::Thread { machine, thread } => format!("panel-tab-{machine}-{thread}"),
            PanelTab::File { path, .. } => format!("panel-tab-file-{path}"),
        };
        let is_selected = tabs.selected(group) == Some(index);
        let dragged = DraggedPanelTab { group, index };
        LineTab::new(
            ElementId::Name(format!("panel-tab-{group}-{index}").into()),
            name,
            icon,
            title.clone(),
        )
        .state(state)
        .subthread(subthread)
        .toggle_state(is_selected)
        .tooltip(Tooltip::text(title))
        .on_click(cx.listener(move |this, _, _, cx| this.select_panel_tab(group, index, cx)))
        .when(*tab != PanelTab::Own, |tab| {
            tab.on_close(cx.listener(move |this, _, _, cx| this.close_panel_tab(group, index, cx)))
        })
        .on_drag(dragged, {
            let this = cx.entity().downgrade();
            move |dragged, grab, window, cx| {
                let pointer = window.mouse_position();
                this.update(cx, |this, cx| {
                    this.start_panel_tab_drag(*dragged, grab, pointer, cx)
                })
                .ok();
                cx.new(|_| *dragged)
            }
        })
        .menu(self.panel_tab_menu(group, index, tabs, cx))
    }

    /// A tab's right-click menu, which has what the bar has no buttons for: Split Right and
    /// Split Down (a tab alone in its group has nothing to split from), and Zoom with several
    /// groups. The thread's own tab has its title's menu too, and doesn't close.
    fn panel_tab_menu(
        &self,
        group: u64,
        index: usize,
        tabs: &PanelTabs,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let this = cx.entity().downgrade();
        let is_alone = tabs.drawn_tabs(group).len() < 2;
        let tab = tabs.group(group).and_then(|group| group.tabs.get(index));
        let is_own = tab == Some(&PanelTab::Own);
        let own_view = is_own
            .then(|| self.open_threads.get(&self.active_thread?))
            .flatten()
            .map(|open_thread| open_thread.view.clone());
        let drawer = (tab == Some(&PanelTab::Terminal))
            .then(|| self.terminal_drawer(cx))
            .flatten();
        let zoom = (tabs.group_count() > 1).then(|| {
            if tabs.zoomed() == Some(group) {
                "Zoom Out"
            } else {
                "Zoom In"
            }
        });
        move |window, cx| {
            let act = |action: fn(&mut Self, u64, usize, &mut Context<Self>)| {
                let this = this.clone();
                move |_: &mut Window, cx: &mut App| {
                    this.update(cx, |this, cx| action(this, group, index, cx))
                        .ok();
                }
            };
            let split_right = act(|this, group, index, cx| {
                this.split_panel_tab(group, index, Direction::Horizontal, cx)
            });
            let split_down = act(|this, group, index, cx| {
                this.split_panel_tab(group, index, Direction::Vertical, cx)
            });
            let toggle_zoom = act(|this, group, _, cx| this.toggle_panel_zoom(group, cx));
            let close = act(|this, group, index, cx| this.close_panel_tab(group, index, cx));
            let drawer = drawer.clone();
            let own_view = own_view.clone();
            ContextMenu::build(window, cx, move |menu, _, cx| {
                menu.when_some(own_view, |menu, view| view.add_title_items(menu, cx))
                    .when_some(drawer, |menu, drawer| {
                        let new_terminal = {
                            let drawer = drawer.clone();
                            move |_: &mut Window, cx: &mut App| {
                                drawer.update(cx, |drawer, cx| drawer.new_terminal(cx))
                            }
                        };
                        let close_terminal = move |window: &mut Window, cx: &mut App| {
                            drawer.update(cx, |drawer, cx| drawer.request_close_shown(window, cx))
                        };
                        menu.entry("New Terminal", None, new_terminal)
                            .entry("Close Terminal", None, close_terminal)
                            .separator()
                    })
                    .item(
                        ContextMenuEntry::new("Split Right")
                            .disabled(is_alone)
                            .handler(split_right),
                    )
                    .item(
                        ContextMenuEntry::new("Split Down")
                            .disabled(is_alone)
                            .handler(split_down),
                    )
                    .when_some(zoom, |menu, zoom| menu.entry(zoom, None, toggle_zoom))
                    .when(!is_own, |menu| {
                        menu.separator().entry("Close Tab", None, close)
                    })
            })
        }
    }

    /// A dragged tab, raised above the bar.
    fn render_raised_panel_tab(
        &self,
        tab: &PanelTab,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let TabLabel {
            icon,
            state,
            subthread,
            title,
        } = self.panel_tab_label(tab, cx);
        LineTab::new("raised-panel-tab", "raised-panel-tab", icon, title)
            .state(state)
            .subthread(subthread)
            .raised(width)
    }

    /// A group's buttons: what the thread's header had while its own tab shows there, +, the one
    /// that makes it large, and with several groups Close. Large is the whole panel over the
    /// thread; where it already is, for want of room beside it, one group over the others.
    fn render_bar_buttons(
        &self,
        id: u64,
        tabs: &PanelTabs,
        placement: &PanelPlacement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let has_groups = tabs.group_count() > 1;
        let is_zoomed = has_groups && tabs.zoomed() == Some(id);
        // The thread's own tab alone in it stays.
        let can_close = has_groups
            && tabs
                .group(id)
                .is_some_and(|group| group.tabs.iter().any(|tab| *tab != PanelTab::Own));
        let own_view = self
            .active_thread
            .filter(|_| tabs.selected_tab(id) == Some(&PanelTab::Own))
            .and_then(|key| self.open_threads.get(&key))
            .map(|open_thread| open_thread.view.clone());
        let large = if is_zoomed {
            Some((IconName::Minimize, "Zoom Out"))
        } else if placement.fits_beside && placement.is_full_screen {
            Some((IconName::Minimize, "Exit Full Screen"))
        } else if placement.fits_beside {
            Some((IconName::Maximize, "Full Screen"))
        } else {
            has_groups.then_some((IconName::Maximize, "Zoom In"))
        };
        let fits_beside = placement.fits_beside;
        let element_id = |name: &str| ElementId::Name(format!("panel-{name}-{id}").into());
        h_flex()
            .gap_0p5()
            .children(own_view.map(|view| view.render_tab_tools(cx)))
            .child(self.render_new_tab_menu(id, cx))
            .children(large.map(|(icon, title)| {
                div()
                    .debug_selector(move || format!("panel-full-screen-{id}"))
                    .child(
                        IconButton::new(element_id("full-screen"), icon)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text(title))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if is_zoomed || !fits_beside {
                                    this.toggle_panel_zoom(id, cx)
                                } else {
                                    this.toggle_panel_full_screen(cx)
                                }
                            })),
                    )
            }))
            .when(can_close, |buttons| {
                buttons.child(
                    div()
                        .debug_selector(move || format!("panel-close-{id}"))
                        .child(
                            IconButton::new(element_id("close"), IconName::Close)
                                .icon_size(IconSize::Small)
                                .icon_color(Color::Muted)
                                .tooltip(Tooltip::text("Close Group"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.close_panel_group(id, cx)
                                })),
                        ),
                )
            })
    }

    /// The bar's +: a menu of what opens as a tab.
    fn render_new_tab_menu(&self, id: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let can_subchat = self.can_start_subchat_in_panel(cx);
        // Its strip, with a + of its own, shows only with several shells.
        let can_add_terminal = self.terminal_drawer(cx).is_some();
        let has_changes = self
            .active_thread
            .is_some_and(|key| self.has_changes(key, cx));
        div()
            .debug_selector(move || format!("panel-new-tab-{id}"))
            .child(
                PopoverMenu::new(ElementId::Name(format!("panel-new-tab-menu-{id}").into()))
                    .trigger_with_tooltip(
                        IconButton::new(
                            ElementId::Name(format!("panel-new-tab-button-{id}").into()),
                            IconName::Plus,
                        )
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted),
                        Tooltip::text("Open in Panel"),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .menu(move |window, cx| {
                        let this = this.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, _| {
                            let changes = {
                                let this = this.clone();
                                move |window: &mut Window, cx: &mut App| {
                                    this.update(cx, |this, cx| {
                                        this.focus_panel_group(id, cx);
                                        this.open_in_panel(PanelTab::Changes, window, cx)
                                    })
                                    .ok();
                                }
                            };
                            let terminal = {
                                let this = this.clone();
                                move |window: &mut Window, cx: &mut App| {
                                    this.update(cx, |this, cx| {
                                        this.focus_panel_group(id, cx);
                                        this.open_in_panel(PanelTab::Terminal, window, cx)
                                    })
                                    .ok();
                                }
                            };
                            let new_terminal = {
                                let this = this.clone();
                                move |window: &mut Window, cx: &mut App| {
                                    this.update(cx, |this, cx| {
                                        this.focus_panel_group(id, cx);
                                        this.open_in_panel(PanelTab::Terminal, window, cx);
                                        if let Some(drawer) = this.terminal_drawer(cx) {
                                            drawer.update(cx, |drawer, cx| drawer.new_terminal(cx));
                                        }
                                    })
                                    .ok();
                                }
                            };
                            let subchat = {
                                let this = this.clone();
                                move |_: &mut Window, cx: &mut App| {
                                    this.update(cx, |this, cx| {
                                        this.focus_panel_group(id, cx);
                                        this.new_subchat_in_panel(cx)
                                    })
                                    .ok();
                                }
                            };
                            // A chat has neither changes nor a folder for terminals.
                            menu.when(has_changes, |menu| {
                                menu.entry("Changes", Some(Box::new(ToggleDiff)), changes)
                                    .entry(
                                        "Terminal",
                                        Some(Box::new(ToggleTerminalDrawer)),
                                        terminal,
                                    )
                            })
                            .when(can_add_terminal, |menu| {
                                menu.entry("New Terminal", None, new_terminal)
                            })
                            .when(can_subchat, |menu| menu.entry("New Subchat", None, subchat))
                        }))
                    }),
            )
    }
}

fn render_divider(drag: DraggedPanelDivider, label: String, cx: &App) -> AnyElement {
    let is_horizontal = drag.direction == Direction::Horizontal;
    let colors = cx.theme().colors().clone();
    div()
        .id(ElementId::Name(format!("panel-divider-{label}").into()))
        .debug_selector(move || format!("panel-divider-{label}"))
        .flex_none()
        .flex()
        .justify_center()
        .bg(colors.editor_background)
        .map(|divider| {
            if is_horizontal {
                divider
                    .flex_row()
                    .w(DIVIDER_SIZE)
                    .h_full()
                    .cursor_col_resize()
                    .child(div().w_px().h_full().bg(colors.border))
            } else {
                divider
                    .flex_col()
                    .h(DIVIDER_SIZE)
                    .w_full()
                    .cursor_row_resize()
                    .child(div().h_px().w_full().bg(colors.border))
            }
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
        .into_any_element()
}

/// Where a dragged tab would go in a group: half its area for an edge, all of it for its bar.
fn render_tab_target(drop: TabDrop, cx: &App) -> impl IntoElement {
    let wash = div()
        .debug_selector(|| "panel-tab-target".into())
        .absolute()
        .bg(cx.theme().colors().drop_target_background);
    match drop {
        TabDrop::Bar(_) => wash.inset_0(),
        TabDrop::Edge(NavDirection::Left) => wash.top_0().left_0().h_full().w(relative(0.5)),
        TabDrop::Edge(NavDirection::Right) => wash.top_0().right_0().h_full().w(relative(0.5)),
        TabDrop::Edge(NavDirection::Up) => wash.top_0().left_0().w_full().h(relative(0.5)),
        TabDrop::Edge(NavDirection::Down) => wash.bottom_0().left_0().w_full().h(relative(0.5)),
    }
}
