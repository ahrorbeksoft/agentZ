//! A tab's panes: the split tree with its draggable borders, and each pane's header, menu and
//! content (`design/small-and-wide`, topic 3 A). What a pane shows is in `pane_views.rs`, and
//! its own tabs in `pane_tabs.rs`.

use agentz_protocol::layout::{Direction, NavDirection, Node, PaneId};
use agentz_protocol::spaces::{Pane, PaneContent, SpaceRequest, Tab};
use gpui::{
    AnyElement, App, Context, DragMoveEvent, ElementId, Entity, MouseButton, Task, Window, relative,
};
use projects::ThreadId;
use ui::{ContextMenu, Tooltip, prelude::*, right_click_menu};

use super::items::PaneItem;
use super::pane_views::PaneView;
use super::places::DraggedPane;
use super::{
    ClosePane, DROPPED_TIMEOUT, PaneKey, SpacesView, SpacesViewEvent, SplitDown, SplitRight,
    TabKey, ToggleZoom,
};
use crate::agent_view::TOOLBAR_HEIGHT;
use crate::machines::{Machines, ThreadKey};
use crate::panel_layouts::PanelLayouts;
use crate::sidebar::render_status_dot;
use crate::subthread_state::SubthreadMark;

/// The grab area of a split's border. The line drawn in its middle is a pixel wide.
const DIVIDER_SIZE: Pixels = px(5.);

/// A split's ratio while its border is dragged, and once let go until the server has it.
pub(super) struct SplitOverride {
    tab: TabKey,
    path: Vec<bool>,
    ratio: f32,
    /// Once let go: gives up waiting for the server.
    pub(super) dropped: Option<Task<()>>,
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
        focused: PaneId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (direction, ratio, first, second) = match node {
            Node::Pane(place) => {
                return self.render_place(tab_key, tab, *place, focused == *place, false, cx);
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

    /// A place in the tree with the pane shown there.
    pub(super) fn render_place(
        &self,
        tab_key: TabKey,
        tab: &Tab,
        place: PaneId,
        is_focused: bool,
        is_zoomed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = self.shown_in(tab_key.machine, tab, place);
        let Some(pane) = tab.pane(shown) else {
            return div().into_any_element();
        };
        let key = PaneKey {
            machine: tab_key.machine,
            pane: pane.id,
        };
        let colors = cx.theme().colors().clone();
        let has_others = tab.root.pane_ids().len() > 1;
        let shows_focus = has_others && !is_zoomed && !self.is_phone;
        let view = self
            .panes
            .get(&key)
            .filter(|open| open.content == pane.content)
            .map(|open| open.view.clone());
        // A pane several share shows its tabs wherever it's drawn, a phone too.
        let has_tabs = self.has_own_tabs(tab, place, cx);
        let (header, tabs) = if has_tabs {
            let (header, tabs) =
                self.render_pane_tabs(tab_key, tab, place, key, &view, is_zoomed, cx);
            (header, Some(tabs))
        } else {
            let header =
                self.render_pane_header(key, pane, &view, is_focused, has_others, is_zoomed, cx);
            (header, None)
        };
        if let Some(PaneView::File(view)) = &view {
            // Its buttons are in the header, or on a line of its own under the pane's tabs.
            view.update(cx, |view, cx| view.set_in_place(!has_tabs, cx));
        }
        let content = self.render_pane_content(key, pane, view, cx);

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
            .child(self.measure_pane(place, pane.id, tabs))
            .child(header)
            .child(div().flex_1().min_h_0().child(content))
            .children(self.render_target(pane.id, cx))
            .into_any_element()
    }

    fn render_pane_content(
        &self,
        key: PaneKey,
        pane: &Pane,
        view: Option<PaneView>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        match view {
            Some(PaneView::Terminal(view)) => div()
                .size_full()
                .pt_1()
                .bg(colors.terminal_background)
                .child(view)
                .into_any_element(),
            Some(PaneView::Agent(view)) => view.into_any_element(),
            Some(PaneView::File(view)) => view.into_any_element(),
            Some(PaneView::Changes(view)) => view.into_any_element(),
            Some(PaneView::Empty(focus_handle)) => self.render_empty_pane(key, focus_handle, cx),
            None => self.render_missing(key, pane, cx),
        }
    }

    /// A pane whose thread, file or changes this window can't show.
    fn render_missing(&self, key: PaneKey, pane: &Pane, cx: &mut Context<Self>) -> AnyElement {
        let machines = self.machines.read(cx);
        let item = machines.pane_item(key.machine, &pane.content, cx);
        let message = match (&pane.content, &item) {
            (PaneContent::Unknown(_), _) => "This pane needs a newer agentZ",
            (_, None) => "This is on a machine that isn't here",
            (_, Some(item)) => {
                let is_gone = item.thread().is_some_and(|thread| {
                    machines
                        .projects(thread.machine, cx)
                        .is_some_and(|store| store.read(cx).has_snapshot())
                });
                if !is_gone {
                    return v_flex()
                        .size_full()
                        .items_center()
                        .justify_center()
                        .child(crate::quick_loading::shown_once_slow(
                            key.element_id("pane-loading"),
                            "pane-loading",
                            Label::new("Loading…").color(Color::Muted),
                        ))
                        .into_any_element();
                }
                "This thread was deleted"
            }
        };
        v_flex()
            .debug_selector(|| format!("pane-missing-{}", key.pane.0))
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(Label::new(message).color(Color::Muted))
            .child(
                Button::new(key.element_id("pane-missing-close"), "Close Pane")
                    .style(ButtonStyle::Outlined)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.close_pane(key, window, cx)),
                    ),
            )
            .into_any_element()
    }

    /// A pane's line: what's in it, and its buttons, in the pane in focus and on hover in the
    /// others.
    #[allow(clippy::too_many_arguments)]
    fn render_pane_header(
        &self,
        key: PaneKey,
        pane: &Pane,
        view: &Option<PaneView>,
        is_focused: bool,
        has_others: bool,
        is_zoomed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors().clone();
        let color = if is_focused {
            Color::Default
        } else {
            Color::Muted
        };
        let title = self.pane_title(key, pane, color, cx);
        // A subthread's mark says its state, in the icon's place.
        let status = self
            .pane_status(key.machine, pane, cx)
            .filter(|_| title.subthread.is_none());
        let background = if is_focused {
            colors.tab_active_background
        } else {
            colors.tab_inactive_background
        };
        let tools = self.render_pane_tools(view, true, cx);
        let split = |edge: NavDirection, cx: &mut Context<Self>| {
            let (id, icon, label) = match edge {
                NavDirection::Down => ("pane-split-down", IconName::SplitDown, "Split Down"),
                _ => ("pane-split-right", IconName::Split, "Split Right"),
            };
            div()
                .debug_selector(|| format!("{id}-{}", key.pane.0))
                .child(
                    IconButton::new(key.element_id(id), icon)
                        .icon_size(IconSize::Small)
                        .tooltip(move |_, cx| match edge {
                            NavDirection::Down => Tooltip::for_action(label, &SplitDown, cx),
                            _ => Tooltip::for_action(label, &SplitRight, cx),
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.split(key, edge, window, cx)
                        })),
                )
        };
        let split_right = split(NavDirection::Right, cx);
        let split_down = split(NavDirection::Down, cx);
        let group =
            SharedString::from(format!("pane-header-{}-{}", key.machine.slug(), key.pane.0));
        let header = h_flex()
            .id(key.element_id("pane-header"))
            .debug_selector(|| format!("pane-header-{}", key.pane.0))
            .group(group.clone())
            .h(TOOLBAR_HEIGHT)
            .flex_none()
            .px_2()
            .gap_1p5()
            .border_b_1()
            .border_color(colors.border)
            .bg(background)
            .child(match title.subthread {
                Some(state) => {
                    SubthreadMark::new(state, title.icon.into_icon(), background).into_any_element()
                }
                None => title.icon.size(IconSize::Small).into_any_element(),
            })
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
                        Label::new(title.title)
                            .size(LabelSize::Small)
                            .color(color)
                            .truncate(),
                    ),
            )
            .children(title.detail.map(|detail| {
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
                        buttons.visible_on_hover(group.clone())
                    })
                    .children(tools)
                    .child(split_right)
                    .child(split_down)
                    .when(has_others, |buttons| {
                        buttons.child(self.render_zoom_button(key, is_zoomed, cx))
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
            .when(has_others && !is_zoomed, |header| {
                header.on_drag(DraggedPane(key), |dragged, _, _, cx| cx.new(|_| *dragged))
            });
        let menu = self.pane_menu(key, pane, is_zoomed, cx);
        right_click_menu(key.element_id("pane-menu"))
            .trigger(move |_, _, _| header)
            .menu(menu)
            .into_any_element()
    }

    /// A thread's options, or with `with_file` a file's buttons, which a file under its pane's
    /// tabs has on its own line.
    pub(super) fn render_pane_tools(
        &self,
        view: &Option<PaneView>,
        with_file: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match view {
            Some(PaneView::Agent(view)) => {
                Some(view.update(cx, |view, cx| view.render_agent_options(cx)))
            }
            Some(PaneView::File(view)) if with_file => {
                Some(view.update(cx, |view, cx| view.render_tools(false, cx)))
            }
            _ => None,
        }
    }

    pub(super) fn render_zoom_button(
        &self,
        key: PaneKey,
        is_zoomed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .debug_selector(|| format!("pane-zoom-{}", key.pane.0))
            .child(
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
                    .on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.toggle_zoom_of(key, window, cx)
                        }),
                    ),
            )
            .into_any_element()
    }

    /// The pane's right-click menu. Its actions are for this pane, not the focused one.
    pub(super) fn pane_menu(
        &self,
        key: PaneKey,
        pane: &Pane,
        is_zoomed: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let this = cx.entity().downgrade();
        let is_shell =
            matches!(&pane.content, PaneContent::Terminal(terminal) if terminal.command.is_none());
        let shown_thread = match self.item_of(key.machine, pane, cx) {
            Some(PaneItem::Thread(thread)) => Some(thread),
            _ => None,
        };
        let is_tab = self
            .find_pane(key, cx)
            .and_then(|(space, tab, _)| {
                let tab = space.tabs.iter().find(|other| other.id == tab)?;
                Some(self.has_own_tabs(tab, pane.place(), cx))
            })
            .unwrap_or_default();
        let threads_mode = PanelLayouts::threads_mode(cx);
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
                    on(|this, key, window, cx| this.split(key, NavDirection::Right, window, cx)),
                )
                .entry(
                    "Split Down",
                    Some(Box::new(SplitDown)),
                    on(|this, key, window, cx| this.split(key, NavDirection::Down, window, cx)),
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
                        on(|this, key, window, cx| {
                            this.show_item_in_pane(key, &PaneItem::Terminal, window, cx)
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
                                shown_thread
                                    == Some(ThreadKey {
                                        machine: key.machine,
                                        thread: thread_id,
                                    }),
                                IconPosition::Start,
                                None,
                                move |window, cx| {
                                    let thread = PaneItem::Thread(ThreadKey {
                                        machine: key.machine,
                                        thread: thread_id,
                                    });
                                    this.update(cx, |this, cx| {
                                        this.show_item_in_pane(key, &thread, window, cx)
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
                    menu.entry(
                        format!("Open in {}", threads_mode.label()),
                        None,
                        move |_, cx| {
                            this.update(cx, |_, cx| {
                                cx.emit(SpacesViewEvent::ShowInThreadsMode(thread))
                            })
                            .ok();
                        },
                    )
                })
                // A tab in a pane is renamed here, as one at the top is in its own menu.
                .when(is_tab, |menu| {
                    let this = this.clone();
                    menu.entry("Rename", None, move |window, cx| {
                        this.update(cx, |this, cx| this.rename_pane(key, window, cx))
                            .ok();
                    })
                })
                .separator()
                .entry(
                    if is_tab { "Close Tab" } else { "Close Pane" },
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
