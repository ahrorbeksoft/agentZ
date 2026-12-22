//! The main area: the shown workspace's tab bar (`design/small-and-wide`, topics 4 B and
//! 23 B) with the workspaces' menu, its tabs and +, and the shown tab's panes below it. With
//! tabs in panes there's no bar at the top, and a phone shows one pane at a time.

use web_time::Instant;

use agentz_protocol::layout::PaneId;
use agentz_protocol::spaces::{Pane, PaneContent, Space, Tab, TabId};
use gpui::{
    AnyElement, App, Axis, ClickEvent, Context, DragMoveEvent, ElementId, Hsla, ScrollEvent,
    ScrollSource, Window, anchored, canvas, deferred,
};
use ui::{ContextMenu, Tooltip, prelude::*};

use super::agents::rolled_up;
use super::items::PaneItem;
use super::places::PaneTarget;
use super::tab_drag::DraggedTab;
use super::{ActivateTab, NewTab, PaneKey, RenameTarget, SpaceKey, SpacesView, TabKey};
use crate::machines::MachineId;
use crate::project_store::ThreadStatus;
use crate::sidebar::status_color;
use crate::subthread_state::SubthreadState;
use crate::tab_line::{LineTab, TabLine};
use crate::touch_pan::PanStep;

/// What a tab says: what's in its first thread's pane, or else its first pane's, and how many
/// other panes it has. A name the user gave it wins.
struct TabName {
    icon: Icon,
    title: SharedString,
    others: usize,
    /// The color of its panes' most urgent state.
    state: Option<Hsla>,
    /// How the subthread it's named after stands, whose mark says it in place of `state`.
    subthread: Option<SubthreadState>,
}

impl SpacesView {
    pub(super) fn render_main(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = self
            .visible_tab(cx)
            .and_then(|(space_key, space, tab_key)| {
                let tab = space.tabs.iter().find(|tab| tab.id == tab_key.tab)?.clone();
                Some((space_key, space, tab_key, tab))
            });
        let Some((space_key, space, tab_key, tab)) = shown else {
            return self.render_no_space(cx);
        };
        let drawn = self.drawn_panes(cx);
        // Those drawn again keep where they were: what's held is over them as they were last.
        let drawn_places: Vec<PaneId> =
            drawn.iter().filter_map(|key| tab.place(key.pane)).collect();
        self.pane_bounds
            .borrow_mut()
            .retain(|place, _| drawn_places.contains(place));
        for key in drawn {
            if let Some(pane) = tab.pane(key.pane) {
                self.ensure_view(key, &pane.content, window, cx);
            }
        }
        // A dragged tab slides over the bar as it is.
        if self.tab_drag.is_none()
            && let Some(index) = self
                .shown_tabs(space_key, &space)
                .iter()
                .position(|tab| tab.id == tab_key.tab)
        {
            self.followed_tab.follow(&self.tab_scroll, tab_key, index);
        }
        self.follow_pane_tabs(tab_key, &tab);
        let is_phone = self.is_phone;
        let phone_chrome = crate::responsive::has_phone_chrome(window);
        let places = tab.root.pane_ids();
        let focused = self
            .layouts
            .get(&tab_key)
            .map_or(tab.root.first_pane(), |layout| layout.focused());
        // On phones, show one pane at a time (`design/mobile-view`, topic 14 E): the web app's
        // phone chrome has dots and a swipe, a narrow desktop window keeps its pill switcher.
        let is_alone = (is_phone || self.zoomed.contains(&tab_key)) && places.len() > 1;
        let mobile_pane_switcher = (is_phone && !phone_chrome && places.len() > 1).then(|| {
            let border = cx.theme().colors().border;
            let surface = cx.theme().colors().surface_background;
            h_flex()
                .id("mobile-pane-switcher")
                .debug_selector(|| "mobile-pane-switcher".into())
                .w_full()
                .px_2()
                .py_1()
                .gap_1p5()
                .overflow_x_scroll()
                .border_b_1()
                .border_color(border)
                .bg(surface)
                .children(places.iter().enumerate().map(|(ix, place)| {
                    let pane_key = PaneKey {
                        machine: tab_key.machine,
                        pane: self.shown_in(tab_key.machine, &tab, *place),
                    };
                    let is_active = *place == focused;
                    let label = tab.pane(pane_key.pane).map_or_else(
                        || "Pane".into(),
                        |pane| self.pane_title(pane_key, pane, Color::Muted, cx).title,
                    );
                    Button::new(SharedString::from(format!("mobile-pane-pill-{ix}")), label)
                        .style(if is_active {
                            ButtonStyle::Filled
                        } else {
                            ButtonStyle::Subtle
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.focus_pane(pane_key, window, cx);
                        }))
                }))
        });
        let mobile_pane_dots = (phone_chrome && places.len() > 1).then(|| {
            let colors = cx.theme().colors();
            h_flex()
                .debug_selector(|| "mobile-pane-dots".into())
                .w_full()
                .h(px(16.))
                .flex_none()
                .items_center()
                .justify_center()
                .gap_1p5()
                .children(places.iter().map(|place| {
                    if *place == focused {
                        div()
                            .w(px(14.))
                            .h(px(5.))
                            .rounded_full()
                            .bg(colors.text_accent)
                            .into_any_element()
                    } else {
                        div()
                            .size(px(5.))
                            .rounded_full()
                            .bg(colors.text_placeholder.opacity(0.6))
                            .into_any_element()
                    }
                }))
        });
        // With tabs in panes there's no bar at the top, once the workspace's tabs are in them.
        // Known before the panes are drawn: then their bars have the workspaces' menu.
        let has_bar = is_phone
            || !self.tabs_in_panes(cx)
            || space.tabs.len() > 1 && !self.machines.read(cx).is_online(space_key.machine, cx);
        if !has_bar {
            self.bar_bounds.set(None);
        }
        let body = if is_alone {
            self.render_place(tab_key, &tab, focused, true, !is_phone, cx)
        } else {
            self.render_node(&tab.root, Vec::new(), tab_key, &tab, focused, cx)
        };

        v_flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .when(has_bar, |main| {
                main.child(self.render_tab_bar(space_key, &space, tab_key.tab, window, cx))
            })
            .children(mobile_pane_switcher)
            .children(mobile_pane_dots)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .on_scroll({
                        let panes = places
                            .iter()
                            .map(|place| self.shown_in(tab_key.machine, &tab, *place))
                            .collect::<Vec<_>>();
                        cx.listener(move |this, event: &ScrollEvent, window, cx| {
                            this.phone_pane_pan(event, &panes, tab_key, window, cx);
                        })
                    })
                    .child(body),
            )
            .into_any_element()
    }

    /// Whether the workspaces' menu is in the panes: at the left of the first one's tabs, when
    /// there's no bar at the top for it.
    pub(super) fn has_menu_in_panes(&self) -> bool {
        self.bar_bounds.get().is_none()
    }

    /// The phone workspace's pane swipe: sideways travel past the threshold shows the next or
    /// previous pane in the tab's order, without wrapping.
    fn phone_pane_pan(
        &mut self,
        event: &ScrollEvent,
        panes: &[PaneId],
        tab_key: TabKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.source != ScrollSource::Touch || !crate::responsive::has_phone_chrome(window) {
            return;
        }
        let Some(step) = self.pane_pan.step(event) else {
            return;
        };
        if self.pane_pan.axis() != Some(Axis::Horizontal) {
            return;
        }
        cx.stop_propagation();
        let PanStep::Released { .. } = step else {
            return;
        };
        let travel = self.pane_pan.travel().x;
        let Some(focused) = self
            .focused_pane(cx)
            .filter(|pane| pane.machine == tab_key.machine)
        else {
            return;
        };
        let current = panes
            .iter()
            .position(|pane| *pane == focused.pane)
            .unwrap_or(0);
        let next = if travel < px(-60.) {
            current.checked_add(1).filter(|index| *index < panes.len())
        } else if travel > px(60.) {
            current.checked_sub(1)
        } else {
            None
        };
        if let Some(index) = next {
            self.focus_pane(
                PaneKey {
                    machine: tab_key.machine,
                    pane: panes[index],
                },
                window,
                cx,
            );
        }
    }

    /// What a tab is called, wherever tabs are listed.
    pub(crate) fn tab_title(&self, machine: MachineId, tab: &Tab, cx: &App) -> SharedString {
        self.tab_name(machine, tab, cx).title
    }

    fn tab_name(&self, machine: MachineId, tab: &Tab, cx: &App) -> TabName {
        let panes: Vec<&Pane> = tab
            .root
            .pane_ids()
            .into_iter()
            .flat_map(|place| tab.sharing(place))
            .collect();
        let is_thread =
            |pane: &&&Pane| matches!(self.item_of(machine, pane, cx), Some(PaneItem::Thread(_)));
        let naming = panes
            .iter()
            .find(is_thread)
            .or_else(|| panes.iter().find(|pane| pane.content != PaneContent::Empty))
            .or(panes.first());
        let named = naming.map(|pane| {
            let key = PaneKey {
                machine,
                pane: pane.id,
            };
            self.pane_title(key, pane, Color::Muted, cx)
        });
        // A pane beside the subthread that needs the user says so before how the subthread
        // stands.
        let subthread = named
            .as_ref()
            .and_then(|named| named.subthread)
            .filter(|_| {
                !panes.iter().any(|pane| {
                    naming.is_some_and(|naming| naming.id != pane.id)
                        && self
                            .pane_status(machine, pane, cx)
                            .is_some_and(ThreadStatus::needs_user)
                })
            });
        let title = tab
            .name
            .clone()
            .map(SharedString::from)
            .or_else(|| named.as_ref().map(|named| named.title.clone()))
            .unwrap_or_default();
        TabName {
            icon: named.map_or_else(|| Icon::new(IconName::Plus), |named| named.icon.into_icon()),
            title,
            others: panes.len().saturating_sub(1),
            state: rolled_up(
                panes
                    .iter()
                    .filter_map(|pane| self.pane_status(machine, pane, cx)),
            )
            .map(|status| status_color(status).color(cx)),
            subthread,
        }
    }

    fn render_tab_bar(
        &self,
        space_key: SpaceKey,
        space: &Space,
        active_tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let shown = self.shown_tabs(space_key, space);
        let drag = self
            .tab_drag
            .as_ref()
            .filter(|drag| drag.space == space_key);
        let now = Instant::now();
        let mut is_sliding = false;
        let tabs = shown
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let element = self.render_tab(space_key, index, tab, tab.id == active_tab, cx);
                match drag {
                    Some(drag) if drag.slide.item == tab.id => element.held(),
                    Some(drag) => {
                        let offset = drag.slide.offset(tab.id, now, cx);
                        is_sliding |= offset != px(0.);
                        element.offset(offset)
                    }
                    None => element,
                }
            })
            .collect();
        if is_sliding {
            window.request_animation_frame();
        }
        // Raised above the bar, in it however far up or down the pointer goes. Held over the
        // panes, it's a label at the pointer instead.
        let raised_tab = drag.filter(|_| self.held_pane.is_none()).and_then(|drag| {
            let tab = shown.iter().find(|tab| tab.id == drag.slide.item)?;
            let bar = self.tab_scroll.bounds();
            let name = self.tab_name(space_key.machine, tab, cx);
            let raised = LineTab::new("raised-tab", "raised-tab", name.icon, name.title)
                .others(name.others)
                .state(name.state)
                .subthread(name.subthread)
                .raised(drag.slide.length(tab.id));
            Some(
                deferred(
                    anchored()
                        .position(gpui::point(drag.left(bar), bar.top()))
                        .child(raised),
                )
                .with_priority(1),
            )
        });
        let start = self.render_workspace_menu(space_key, space, cx);
        let new_tab = div().debug_selector(|| "new-workspace-tab".into()).child(
            IconButton::new("new-workspace-tab", IconName::Plus)
                .icon_size(IconSize::Small)
                .tooltip(|_, cx| Tooltip::for_action("New Tab", &NewTab, cx))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.new_tab_in(space_key, window, cx)),
                ),
        );
        let insertion = match self.target {
            Some(PaneTarget::Bar(index)) => Some(render_insertion_line(
                &self.tab_scroll,
                self.bar_bounds.get(),
                index,
                cx,
            )),
            _ => None,
        };
        let bounds = self.bar_bounds.clone();
        div()
            .relative()
            .flex_none()
            .child(
                canvas(move |bar, _, _| bounds.set(Some(bar)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                    if event.drag(cx).space == space_key {
                        this.drag_tab(event.event.position, cx);
                    }
                }),
            )
            .child(
                TabLine::new("workspace-tabs", &self.tab_scroll, tabs)
                    .start(Some(start))
                    .end(new_tab),
            )
            .children(insertion)
            .children(raised_tab)
    }

    fn render_tab(
        &self,
        space_key: SpaceKey,
        index: usize,
        tab: &Tab,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> LineTab {
        let machine = space_key.machine;
        let tab_key = TabKey {
            machine,
            tab: tab.id,
        };
        let name = self.tab_name(machine, tab, cx);
        let title = name.title.clone();
        let rename = (self.renaming == Some(RenameTarget::Tab(tab_key)))
            .then(|| self.render_rename_input(cx));
        let id = format!("workspace-tab-{}-{}", machine.slug(), tab.id.0);
        let dragged_tab = DraggedTab {
            space: space_key,
            tab: tab.id,
        };
        let this = cx.entity().downgrade();
        LineTab::new(
            ElementId::Name(id.clone().into()),
            id,
            name.icon,
            name.title,
        )
        .others(name.others)
        .state(name.state)
        .subthread(name.subthread)
        .rename(rename)
        .toggle_state(is_selected)
        .on_close(cx.listener(move |this, _, window, cx| this.close_tab(tab_key, window, cx)))
        .map(|item| {
            if index < 9 {
                item.tooltip(move |_, cx| {
                    Tooltip::for_action(title.clone(), &ActivateTab(index + 1), cx)
                })
            } else {
                item.tooltip(Tooltip::text(title))
            }
        })
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            if event.click_count() == 2 {
                this.rename_tab(tab_key, window, cx);
            } else {
                this.activate_tab(tab_key, window, cx);
            }
        }))
        .on_drag(dragged_tab, {
            let this = this.clone();
            move |dragged, grab, window, cx| {
                let pointer = window.mouse_position().x;
                this.update(cx, |this, cx| {
                    this.start_tab_drag(*dragged, grab.x, pointer, cx)
                })
                .ok();
                cx.new(|_| *dragged)
            }
        })
        .menu(move |window, cx| {
            let this = this.clone();
            ContextMenu::build(window, cx, move |menu, _, _| {
                let on = |act: fn(&mut Self, &mut Window, &mut Context<Self>, TabKey)| {
                    let this = this.clone();
                    move |window: &mut Window, cx: &mut App| {
                        this.update(cx, |this, cx| act(this, window, cx, tab_key))
                            .ok();
                    }
                };
                let new_tab = {
                    let this = this.clone();
                    move |window: &mut Window, cx: &mut App| {
                        this.update(cx, |this, cx| this.new_tab_in(space_key, window, cx))
                            .ok();
                    }
                };
                menu.entry(
                    "Rename",
                    None,
                    on(|this, window, cx, tab| this.rename_tab(tab, window, cx)),
                )
                .entry("New Tab", Some(Box::new(NewTab)), new_tab)
                .entry(
                    "Save Layout…",
                    None,
                    on(|this, _, cx, tab| this.save_layout_of(tab, cx)),
                )
                .separator()
                .entry(
                    "Close Tab",
                    None,
                    on(|this, window, cx, tab| this.close_tab(tab, window, cx)),
                )
            })
        })
    }
}

/// Where a held tab would go in among a bar's tabs.
pub(super) fn render_insertion_line(
    tabs: &gpui::ScrollHandle,
    bar: Option<gpui::Bounds<Pixels>>,
    index: usize,
    cx: &App,
) -> AnyElement {
    let offset = tabs.offset().x;
    let edge = tabs
        .bounds_for_item(index)
        .map(|tab| tab.left() + offset)
        .or_else(|| {
            let last = tabs.bounds_for_item(index.checked_sub(1)?)?;
            Some(last.right() + offset)
        })
        .unwrap_or_else(|| tabs.bounds().left());
    let left = bar.map_or(px(0.), |bar| edge - bar.left() - px(1.));
    div()
        .debug_selector(|| "tab-insertion".into())
        .absolute()
        .top_0()
        .bottom_0()
        .left(left.max(px(0.)))
        .w(px(2.))
        .bg(cx.theme().colors().text_accent)
        .into_any_element()
}
