//! Drawing the tabbed panel: its groups split as a Workspaces tab's panes are, each with
//! Workspaces' tab bar (`design/panels`, topic 8 A) and its buttons, the dividers between them,
//! its left edge, what a dragged tab would do, and the "Open beside" wash while a thread's
//! card is held (topic 10 A), over the panel or, closed, its outline at the window's edge.

use agentz_protocol::layout::{Direction, NavDirection, Node};
use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Context, DragMoveEvent, ElementId, MouseButton, Window,
    anchored, deferred,
};
use ui::{ContextMenu, PopoverMenu, Tab as TabItem, TabBar, TabPosition, Tooltip, prelude::*};
use web_time::Instant;

use super::super::{Shell, ThreadView};
use super::tab_drag::DraggedPanelTab;
use crate::agent_view::RESIZE_EDGE_SIZE;
use crate::machines::ThreadKey;
use crate::panel_layouts::MIN_TABBED_PANEL_WIDTH;
use crate::project_store::ThreadStatus;
use crate::sidebar::{DraggedThread, render_status_dot};
use crate::subthread_rows::{render_agent_avatar, thread_agent_icon};
use crate::tabbed_panel::{PanelTab, PanelTabs, TabDrop};
use crate::{ToggleDiff, ToggleTerminalDrawer};

/// The space between two groups, which drags to share it out.
const DIVIDER_SIZE: Pixels = px(5.);
/// The widest a tab's title gets before it's cut short.
const MAX_TAB_TITLE_WIDTH: Pixels = px(180.);
/// The narrowest a tab gets in a bar narrower than it: its icon and ×, and none of its title.
const MIN_TAB_WIDTH: Pixels = px(48.);
/// How wide the closed panel's outline is while a thread's card is held.
const CLOSED_OUTLINE_WIDTH: Pixels = px(240.);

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
struct TabLabel {
    icon: AnyElement,
    /// A thread's state dot. Running, its icon has the dot.
    state: Option<AnyElement>,
    title: SharedString,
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
        let body = match tabs.zoomed.filter(|id| tabs.group(*id).is_some()) {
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
            .when(self.takes_held_thread(cx), |this| {
                this.child(self.render_thread_drop(false, cx))
            })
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

    /// While a thread's card is held: the panel washes accent and says "Open beside", and
    /// letting go there opens the thread as a tab. Over the panel it covers what's under it,
    /// so a tab's composer doesn't also take the thread as a mention.
    pub(in crate::shell) fn render_thread_drop(
        &self,
        is_outline: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        div()
            .id(if is_outline {
                "closed-panel-drop"
            } else {
                "panel-thread-drop"
            })
            .debug_selector(move || {
                if is_outline {
                    "closed-panel-drop".into()
                } else {
                    "panel-thread-drop".into()
                }
            })
            .occlude()
            .absolute()
            .top_0()
            .right_0()
            .h_full()
            .map(|this| {
                if is_outline {
                    this.w(CLOSED_OUTLINE_WIDTH)
                } else {
                    this.w_full()
                }
            })
            .flex()
            .items_center()
            .justify_center()
            .border_2()
            .border_color(colors.text_accent.opacity(0.6))
            .bg(colors.drop_target_background.opacity(0.5))
            .drag_over::<DraggedThread>(|this, _, _, cx| {
                this.bg(cx.theme().colors().drop_target_background)
                    .border_color(cx.theme().colors().text_accent)
            })
            .on_drag_move(DraggedThread::held_over)
            .child(
                h_flex()
                    .gap_1p5()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(colors.elevated_surface_background)
                    .child(Icon::new(IconName::Split).size(IconSize::Small))
                    .child(Label::new("Open beside").size(LabelSize::Small)),
            )
            .on_drop(cx.listener(|this, dragged: &DraggedThread, window, cx| {
                this.drop_thread_in_panel(dragged, window, cx)
            }))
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
        let Some(group) = tabs.group(id) else {
            return div().into_any_element();
        };
        let shows_focus = tabs.visible_groups().len() > 1;
        let is_focused = tabs.focused() == id;
        let content = match group.selected_tab() {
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
                .map(|open_thread| match &open_thread.view {
                    ThreadView::Agent(view) => view.clone().into_any_element(),
                    ThreadView::Terminal(view) => view.clone().into_any_element(),
                }),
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
        let count = group.tabs.len();
        let drag = self.panel_tab_drag.as_ref().filter(|drag| drag.group == id);
        let order: Vec<usize> = match drag {
            Some(drag) if drag.in_bar => drag.slide.order.clone(),
            _ => (0..count).collect(),
        };
        let now = Instant::now();
        let mut is_sliding = false;
        let elements: Vec<AnyElement> = order
            .iter()
            .filter_map(|index| {
                let tab = group.tabs.get(*index)?;
                let element = self.render_panel_tab(id, *index, tab, group.selected, count, cx);
                Some(match drag {
                    // Its place in the bar, kept while it's held above.
                    Some(drag) if drag.index == *index => div()
                        .debug_selector(|| "dragged-panel-tab-place".into())
                        .invisible()
                        .child(element)
                        .into_any_element(),
                    Some(drag) if drag.in_bar => {
                        let offset = drag.slide.offset(*index, now, cx);
                        is_sliding |= offset != px(0.);
                        div()
                            .relative()
                            .left(offset)
                            .child(element)
                            .into_any_element()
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
                TabBar::new(ElementId::Name(format!("panel-tabs-{id}").into()))
                    .track_scroll(&scroll)
                    .children(elements)
                    .end_child(self.render_bar_buttons(id, tabs, placement, cx)),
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

    /// The tab's icon, a thread's state dot and the title: Changes, or a thread's agent and its
    /// title.
    fn panel_tab_label(&self, tab: &PanelTab, cx: &App) -> TabLabel {
        let plain = |icon: IconName, title: &'static str| TabLabel {
            icon: Icon::new(icon)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element(),
            state: None,
            title: SharedString::from(title),
        };
        let key = match tab {
            PanelTab::Changes => return plain(IconName::Diff, "Changes"),
            PanelTab::Terminal => return plain(IconName::Terminal, "Terminal"),
            PanelTab::File { path, .. } => {
                let path = std::path::Path::new(path);
                let icon = match crate::tool_calls::file_icon(path, cx) {
                    Some(icon) => Icon::from_path(icon),
                    None => Icon::new(IconName::File),
                };
                let name = path
                    .file_name()
                    .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy());
                return TabLabel {
                    icon: icon
                        .size(IconSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                    state: None,
                    title: SharedString::from(name.into_owned()),
                };
            }
            PanelTab::Thread { .. } => match tab.thread_key() {
                Some(key) => key,
                None => return plain(IconName::Bot, "Thread"),
            },
        };
        let thread = self.thread(key, cx);
        let status = self.panel_thread_status(key, cx);
        let icon = match &thread {
            Some(thread) if thread.is_subchat() => Icon::new(IconName::MessagesSquare),
            Some(thread) if thread.terminal.is_some() => Icon::new(IconName::Terminal),
            Some(thread) => thread_agent_icon(thread, cx),
            None => Icon::new(IconName::Bot),
        };
        let is_running = status == Some(ThreadStatus::Working);
        TabLabel {
            icon: render_agent_avatar(icon.color(Color::Muted), is_running, IconSize::Small, cx)
                .into_any_element(),
            state: status
                .filter(|status| *status != ThreadStatus::Working)
                .map(|status| render_status_dot(status, cx).into_any_element()),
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
        selected: usize,
        count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let TabLabel { icon, state, title } = self.panel_tab_label(tab, cx);
        let position = if index == 0 {
            TabPosition::First
        } else if index + 1 == count {
            TabPosition::Last
        } else {
            TabPosition::Middle(index.cmp(&selected))
        };
        let is_selected = index == selected;
        let id = format!("panel-tab-{group}-{index}");
        let selector = match tab {
            PanelTab::Changes => "panel-tab-changes".to_string(),
            PanelTab::Terminal => "panel-tab-terminal".to_string(),
            PanelTab::Thread { machine, thread } => format!("panel-tab-{machine}-{thread}"),
            PanelTab::File { path, .. } => format!("panel-tab-file-{path}"),
        };
        let dragged = DraggedPanelTab { group, index };
        let icon_selector = format!("{selector}-icon");
        let close_selector = format!("{selector}-close");
        div()
            .debug_selector(move || selector)
            // No wider than its bar, where its icon or its × would be cut off: the title gives.
            .flex_none()
            .max_w_full()
            .min_w(MIN_TAB_WIDTH)
            .child(
                TabItem::new(ElementId::Name(id.clone().into()))
                    .position(position)
                    .toggle_state(is_selected)
                    .start_slot(div().debug_selector(move || icon_selector).child(icon))
                    .end_slot(
                        div().debug_selector(move || close_selector).child(
                            IconButton::new(
                                ElementId::Name(format!("{id}-close").into()),
                                IconName::Close,
                            )
                            .icon_size(IconSize::XSmall)
                            .when(!is_selected, |button| button.visible_on_hover(""))
                            .tooltip(Tooltip::text("Close Tab"))
                            .on_click(cx.listener(
                                move |this, _, _, cx| this.close_panel_tab(group, index, cx),
                            )),
                        ),
                    )
                    // Beside the icon, not in its slot, which has no room for both and would
                    // cut the icon off.
                    .children(state)
                    .child(
                        div().min_w_0().max_w(MAX_TAB_TITLE_WIDTH).child(
                            Label::new(title.clone())
                                .size(LabelSize::Small)
                                .truncate()
                                .when(!is_selected, |label| label.color(Color::Muted)),
                        ),
                    )
                    .tooltip(Tooltip::text(title))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.select_panel_tab(group, index, cx)),
                    )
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
                    }),
            )
            .into_any_element()
    }

    /// A dragged tab, raised: a lighter background, full-strength text and a shadow.
    fn render_raised_panel_tab(
        &self,
        tab: &PanelTab,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let TabLabel { icon, state, title } = self.panel_tab_label(tab, cx);
        div()
            .debug_selector(|| "raised-panel-tab".into())
            .w(width)
            .h(TabItem::container_height(cx))
            .bg(colors.tab_bar_background)
            .shadow(vec![
                BoxShadow::new(px(0.), px(4.), gpui::black().opacity(0.6)).blur_radius(px(14.)),
            ])
            .child(
                h_flex()
                    .size_full()
                    .px(DynamicSpacing::Base04.px(cx))
                    .gap(DynamicSpacing::Base04.rems(cx))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.ghost_element_selected)
                    .child(icon)
                    .children(state)
                    .child(Label::new(title).size(LabelSize::Small).truncate()),
            )
    }

    /// A group's buttons: + (Changes, New Subchat), Split Right, Split Down, Zoom with several
    /// groups, Full Screen, and Close.
    fn render_bar_buttons(
        &self,
        id: u64,
        tabs: &PanelTabs,
        placement: &PanelPlacement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let can_split = tabs.group(id).is_some_and(|group| group.tabs.len() > 1);
        let is_zoomed = tabs.zoomed == Some(id);
        let is_full_screen = placement.is_full_screen;
        let element_id = |name: &str| ElementId::Name(format!("panel-{name}-{id}").into());
        let split = |name: &str,
                     icon: IconName,
                     title: &'static str,
                     direction: Direction,
                     cx: &mut Context<Self>| {
            div()
                .debug_selector({
                    let name = format!("panel-{name}-{id}");
                    move || name
                })
                .child(
                    IconButton::new(element_id(name), icon)
                        .icon_size(IconSize::Small)
                        .disabled(!can_split)
                        .tooltip(Tooltip::text(title))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.split_panel_group(id, direction, cx)
                        })),
                )
        };
        h_flex()
            .gap_0p5()
            .child(self.render_new_tab_menu(id, cx))
            .child(split(
                "split-right",
                IconName::Split,
                "Split Right",
                Direction::Horizontal,
                cx,
            ))
            .child(split(
                "split-down",
                IconName::SplitDown,
                "Split Down",
                Direction::Vertical,
                cx,
            ))
            .when(tabs.group_count() > 1, |this| {
                this.child(
                    div()
                        .debug_selector(move || format!("panel-zoom-{id}"))
                        .child(
                            IconButton::new(element_id("zoom"), IconName::MaximizeAlt)
                                .icon_size(IconSize::Small)
                                .toggle_state(is_zoomed)
                                .tooltip(Tooltip::text(if is_zoomed {
                                    "Zoom Out"
                                } else {
                                    "Zoom In"
                                }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_panel_zoom(id, cx)
                                })),
                        ),
                )
            })
            .when(placement.fits_beside, |this| {
                this.child(
                    div()
                        .debug_selector(move || format!("panel-full-screen-{id}"))
                        .child(
                            IconButton::new(
                                element_id("full-screen"),
                                if is_full_screen {
                                    IconName::Minimize
                                } else {
                                    IconName::Maximize
                                },
                            )
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text(if is_full_screen {
                                "Exit Full Screen"
                            } else {
                                "Full Screen"
                            }))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.toggle_panel_full_screen(cx)),
                            ),
                        ),
                )
            })
            .child(
                div()
                    .debug_selector(move || format!("panel-close-{id}"))
                    .child(
                        IconButton::new(element_id("close"), IconName::Close)
                            .icon_size(IconSize::Small)
                            .map(|button| {
                                if tabs.group_count() > 1 {
                                    button.tooltip(Tooltip::text("Close Group"))
                                } else {
                                    button.tooltip(|_, cx| {
                                        Tooltip::for_action("Hide Panel", &ToggleDiff, cx)
                                    })
                                }
                            })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.close_panel_group(id, cx)),
                            ),
                    ),
            )
    }

    /// The bar's +: a menu of what opens as a tab.
    fn render_new_tab_menu(&self, id: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let can_subchat = self.can_start_subchat_in_panel(cx);
        let has_changes = self
            .panel_thread()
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
                        .icon_size(IconSize::Small),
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
