//! The main area: the shown workspace's tab bar with its tabs and + menu, the tab below it,
//! or, with no workspace, the keys to get going.

use web_time::Instant;

use agentz_protocol::layout::TileLayout;
use agentz_protocol::spaces::{Space, Tab, TabId};
use gpui::{
    AnyElement, App, Axis, BoxShadow, ClickEvent, Context, DragMoveEvent, ElementId, ScrollEvent,
    ScrollSource, Window, anchored, deferred,
};
use ui::{
    ContextMenu, PopoverMenu, Tab as TabItem, TabBar, TabPosition, Tooltip, prelude::*,
    right_click_menu,
};

use super::agents::rolled_up;
use super::pane_drag::{CARRIED_PANE_SIZE, DraggedPane, tree_after_drop};
use super::tab_drag::DraggedTab;
use super::{
    ActivateTab, NewTab, NewWorkspace, PaneKey, RenameTarget, SpaceKey, SpacesView, TabKey,
};
use crate::app_settings::AppSettingsStore;
use crate::sidebar::render_status_dot;
use crate::touch_pan::PanStep;
use crate::welcome::{Section, SectionButton, render_welcome};
use crate::{GoTo, ShowShortcuts, ToggleCommandPalette};

impl SpacesView {
    pub(super) fn render_main(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((space_key, space, tab_key)) = self.visible_tab(cx) else {
            return self.render_empty_state(cx).into_any_element();
        };
        let Some(tab) = space.tabs.iter().find(|tab| tab.id == tab_key.tab).cloned() else {
            return self.render_empty_state(cx).into_any_element();
        };
        for pane in &tab.panes {
            let key = PaneKey {
                machine: tab_key.machine,
                pane: pane.id,
            };
            self.ensure_view(key, &pane.content, cx);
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
        let is_phone = crate::responsive::is_phone(window);
        let phone_chrome = crate::responsive::has_phone_chrome(window);
        let focused = self.layouts.get(&tab_key).map(TileLayout::focused);
        // On phones, show one pane at a time (`design/mobile-view`, topic 14 E): the web app's
        // phone chrome has dots and a swipe, a narrow desktop window keeps its pill switcher.
        let zoomed_pane = focused
            .filter(|_| (is_phone || self.zoomed.contains(&tab_key)) && tab.panes.len() > 1)
            .and_then(|pane| tab.pane(pane))
            .or_else(|| {
                (is_phone && tab.panes.len() > 1)
                    .then(|| tab.panes.first())
                    .flatten()
            });
        let mobile_pane_switcher = (is_phone && !phone_chrome && tab.panes.len() > 1).then(|| {
            let active_id = zoomed_pane.map(|p| p.id);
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
                .children(tab.panes.iter().enumerate().map(|(ix, pane)| {
                    let pane_key = PaneKey {
                        machine: tab_key.machine,
                        pane: pane.id,
                    };
                    let is_active = Some(pane.id) == active_id;
                    let label: SharedString = pane
                        .program
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map(|s| SharedString::from(s.to_string()))
                        .unwrap_or_else(|| format!("Pane {}", ix + 1).into());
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
        let mobile_pane_dots = (phone_chrome && tab.panes.len() > 1).then(|| {
            let active_id = zoomed_pane.map(|pane| pane.id);
            let colors = cx.theme().colors();
            h_flex()
                .debug_selector(|| "mobile-pane-dots".into())
                .w_full()
                .h(px(16.))
                .flex_none()
                .items_center()
                .justify_center()
                .gap_1p5()
                .children(tab.panes.iter().map(|pane| {
                    if Some(pane.id) == active_id {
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
        let pane_drag = self.pane_drag.as_ref().filter(|drag| drag.tab == tab_key);
        let root = match (pane_drag, &self.dropped_pane_tree) {
            (Some(drag), _) => tree_after_drop(&tab.root, drag.pane, drag.shown),
            (None, Some(dropped)) if dropped.tab == tab_key => Some(dropped.root.clone()),
            _ => None,
        }
        .unwrap_or_else(|| tab.root.clone());
        let body = match zoomed_pane {
            Some(pane) => self.render_pane(tab_key, pane, true, false, true, cx),
            None => self.render_node(&root, Vec::new(), tab_key, &tab, focused, cx),
        };
        let carried_pane = pane_drag.and_then(|drag| tab.pane(drag.pane)).map(|pane| {
            let key = PaneKey {
                machine: tab_key.machine,
                pane: pane.id,
            };
            let middle = gpui::point(CARRIED_PANE_SIZE.width / 2., CARRIED_PANE_SIZE.height / 2.);
            deferred(
                anchored()
                    .position(window.mouse_position() - middle)
                    .snap_to_window()
                    .child(self.render_carried_pane(key, pane, cx)),
            )
            .with_priority(1)
        });

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.render_tab_bar(space_key, &space, tab_key.tab, window, cx))
            .children(mobile_pane_switcher)
            .children(mobile_pane_dots)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .on_scroll({
                        let panes = tab.panes.iter().map(|pane| pane.id).collect::<Vec<_>>();
                        cx.listener(move |this, event: &ScrollEvent, window, cx| {
                            this.phone_pane_pan(event, &panes, tab_key, window, cx);
                        })
                    })
                    .on_drag_move(cx.listener(
                        move |this, event: &DragMoveEvent<DraggedPane>, _, cx| {
                            if event.drag(cx).tab != tab_key {
                                return;
                            }
                            let position = event.event.position;
                            if event.bounds.contains(&position) {
                                this.wait_for_pane_drag_to_rest(position, cx);
                            } else {
                                this.leave_pane_drop(cx);
                            }
                        },
                    ))
                    .child(body)
                    .when(pane_drag.is_some(), |body| {
                        // Over the panes, it takes the drop, so a terminal under the pointer
                        // doesn't take the mouse's release as its own.
                        body.child(div().absolute().inset_0().on_drop(cx.listener(
                            |this, dragged: &DraggedPane, _, cx| this.drop_pane(*dragged, cx),
                        )))
                    })
                    .children(carried_pane),
            )
            .into_any_element()
    }

    /// The phone workspace's pane swipe: sideways travel past the threshold shows the next or
    /// previous pane in the tab's order, without wrapping.
    fn phone_pane_pan(
        &mut self,
        event: &ScrollEvent,
        panes: &[agentz_protocol::layout::PaneId],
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
        let Some(shown) = self.layouts.get(&tab_key) else {
            return;
        };
        let current = panes
            .iter()
            .position(|pane| *pane == shown.focused())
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

    /// Zed's Welcome page Get Started, for this view: the keys that open a workspace or go to
    /// one.
    fn render_empty_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = &self.focus_handle;
        let get_started = Section::new("Get Started")
            .button(
                SectionButton::new(
                    "New Workspace…",
                    IconName::Plus,
                    cx.listener(|this, _, window, cx| this.new_space_handle.show(window, cx)),
                )
                .key_binding(ui::KeyBinding::for_action_in(
                    &NewWorkspace,
                    focus,
                    cx,
                )),
            )
            .button(SectionButton::for_action(
                "Go To…",
                IconName::MagnifyingGlass,
                &GoTo,
                focus,
                cx,
            ))
            .button(SectionButton::for_action(
                "Command Palette",
                IconName::Command,
                &ToggleCommandPalette,
                focus,
                cx,
            ))
            .button(SectionButton::for_action(
                "Shortcuts",
                IconName::Keyboard,
                &ShowShortcuts,
                focus,
                cx,
            ));
        render_welcome("workspaces-welcome", "No workspaces", [get_started])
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
        let selected = shown
            .iter()
            .position(|tab| tab.id == active_tab)
            .unwrap_or_default();
        let count = shown.len();
        let drag = self
            .tab_drag
            .as_ref()
            .filter(|drag| drag.space == space_key);
        let now = Instant::now();
        let mut is_sliding = false;
        let tabs: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let element = self.render_tab(space_key, index, tab, selected, count, cx);
                match drag {
                    // Its place in the bar, kept while it's held above.
                    Some(drag) if drag.slide.item == tab.id => div()
                        .debug_selector(|| "dragged-tab-place".into())
                        .invisible()
                        .child(element)
                        .into_any_element(),
                    Some(drag) => {
                        let offset = drag.slide.offset(tab.id, now, cx);
                        is_sliding |= offset != px(0.);
                        div()
                            .relative()
                            .left(offset)
                            .child(element)
                            .into_any_element()
                    }
                    None => element,
                }
            })
            .collect();
        if is_sliding {
            window.request_animation_frame();
        }
        // Raised above the bar, in it however far up or down the pointer goes.
        let raised_tab = drag.and_then(|drag| {
            let index = shown.iter().position(|tab| tab.id == drag.slide.item)?;
            let bar = self.tab_scroll.bounds();
            Some(
                deferred(
                    anchored()
                        .position(gpui::point(drag.left(bar), bar.top()))
                        .child(self.render_raised_tab(
                            space_key,
                            index,
                            shown[index],
                            drag.slide.length(drag.slide.item),
                            cx,
                        )),
                )
                .with_priority(1),
            )
        });
        let bar = TabBar::new("workspace-tabs")
            .track_scroll(&self.tab_scroll)
            .children(tabs);
        let new_tab =
            IconButton::new("new-workspace-tab", IconName::Plus).icon_size(IconSize::Small);
        let has_layouts = !AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .saved_layouts
            .is_empty();
        let bar = if has_layouts {
            bar.end_child(self.render_new_tab_menu(space_key, new_tab, cx))
        } else {
            bar.end_child(
                new_tab
                    .tooltip(|_, cx| Tooltip::for_action("New Tab", &NewTab, cx))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.new_tab_in(space_key, window, cx)
                    })),
            )
        };
        div()
            .flex_none()
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                    if event.drag(cx).space == space_key {
                        this.drag_tab(event.event.position.x, cx);
                    }
                }),
            )
            .child(bar)
            .children(raised_tab)
    }

    /// A dragged tab, raised: a lighter background, full-strength text and a shadow.
    fn render_raised_tab(
        &self,
        space_key: SpaceKey,
        index: usize,
        tab: &Tab,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors().clone();
        let status = rolled_up(
            tab.panes
                .iter()
                .filter_map(|pane| self.pane_status(space_key.machine, pane, cx)),
        );
        div()
            .debug_selector(|| "raised-tab".into())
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
                    .child(
                        h_flex()
                            .flex_none()
                            .size(px(12.))
                            .justify_center()
                            .children(status.map(|status| render_status_dot(status, cx))),
                    )
                    .child(Label::new(tab_label(tab, index)).size(LabelSize::Small)),
            )
    }

    /// The tab bar's +, once there are saved layouts: a menu of New Tab and each layout.
    fn render_new_tab_menu(
        &self,
        space_key: SpaceKey,
        new_tab: IconButton,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let this = cx.entity().downgrade();
        div().debug_selector(|| "new-tab-menu".into()).child(
            PopoverMenu::new("new-workspace-tab-menu")
                .trigger_with_tooltip(new_tab, Tooltip::text("New Tab or Layout"))
                .anchor(gpui::Anchor::TopRight)
                .menu(move |window, cx| {
                    let this = this.clone();
                    // Rebuilt after a layout is deleted, so it leaves the menu at once.
                    Some(ContextMenu::build_persistent(
                        window,
                        cx,
                        move |menu, _, cx| {
                            let new_tab = {
                                let this = this.clone();
                                move |window: &mut Window, cx: &mut App| {
                                    this.update(cx, |this, cx| {
                                        this.new_tab_in(space_key, window, cx)
                                    })
                                    .ok();
                                }
                            };
                            let mut menu = menu
                                .keep_open_on_confirm(false)
                                .end_slot_action(Box::new(menu::SecondaryConfirm))
                                .entry("New Tab", Some(Box::new(NewTab)), new_tab)
                                .separator();
                            let layouts = AppSettingsStore::global(cx)
                                .read(cx)
                                .settings()
                                .saved_layouts
                                .clone();
                            for saved in layouts {
                                let open = {
                                    let this = this.clone();
                                    let layout = saved.layout.clone();
                                    move |window: &mut Window, cx: &mut App| {
                                        let layout = layout.clone();
                                        this.update(cx, |this, cx| {
                                            this.open_layout(space_key, layout, window, cx)
                                        })
                                        .ok();
                                    }
                                };
                                let name = saved.name.clone();
                                menu = menu.entry_with_end_slot_on_hover(
                                    saved.name,
                                    None,
                                    open,
                                    IconName::Trash,
                                    "Delete Layout".into(),
                                    move |_, cx| Self::delete_layout(&name, cx),
                                );
                            }
                            menu
                        },
                    ))
                }),
        )
    }

    fn render_tab(
        &self,
        space_key: SpaceKey,
        index: usize,
        tab: &Tab,
        selected: usize,
        count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let machine = space_key.machine;
        let tab_key = TabKey {
            machine,
            tab: tab.id,
        };
        let label: SharedString = tab_label(tab, index).into();
        let is_automatic = tab.name.is_none();
        let status = rolled_up(
            tab.panes
                .iter()
                .filter_map(|pane| self.pane_status(machine, pane, cx)),
        );
        let position = if index == 0 {
            TabPosition::First
        } else if index + 1 == count {
            TabPosition::Last
        } else {
            TabPosition::Middle(index.cmp(&selected))
        };
        let is_renaming = self.renaming == Some(RenameTarget::Tab(tab_key));
        let id = format!("workspace-tab-{}-{}", machine.slug(), tab.id.0);
        let dragged_tab = DraggedTab {
            space: space_key,
            tab: tab.id,
        };

        let item = TabItem::new(ElementId::Name(id.clone().into()))
            .position(position)
            .toggle_state(index == selected)
            .start_slot::<AnyElement>(
                status.map(|status| render_status_dot(status, cx).into_any_element()),
            )
            .end_slot(
                IconButton::new(
                    ElementId::Name(format!("{id}-close").into()),
                    IconName::Close,
                )
                .icon_size(IconSize::XSmall)
                .visible_on_hover("")
                .tooltip(Tooltip::text("Close Tab"))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.close_tab(tab_key, window, cx)),
                ),
            )
            .child(if is_renaming {
                div()
                    .w(px(120.))
                    .child(self.render_rename_input(cx))
                    .into_any_element()
            } else {
                Label::new(label.clone())
                    .size(LabelSize::Small)
                    .when(is_automatic, |label| label.color(Color::Muted))
                    .into_any_element()
            })
            .when(index < 9, |item| {
                let label = label.clone();
                item.tooltip(move |_, cx| {
                    Tooltip::for_action(label.clone(), &ActivateTab(index + 1), cx)
                })
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 {
                    let name = this
                        .space(space_key, cx)
                        .and_then(|space| {
                            let index = space.tabs.iter().position(|tab| tab.id == tab_key.tab)?;
                            Some(tab_label(&space.tabs[index], index).into())
                        })
                        .unwrap_or_default();
                    this.start_renaming(RenameTarget::Tab(tab_key), name, window, cx);
                } else {
                    this.activate_tab(tab_key, window, cx);
                }
            }))
            .on_drag(dragged_tab, {
                let this = cx.entity().downgrade();
                move |dragged, grab, window, cx| {
                    let pointer = window.mouse_position().x;
                    this.update(cx, |this, cx| {
                        this.start_tab_drag(*dragged, grab.x, pointer, cx)
                    })
                    .ok();
                    cx.new(|_| *dragged)
                }
            });

        let this = cx.entity().downgrade();
        right_click_menu(ElementId::Name(format!("{id}-menu").into()))
            .trigger(move |_, _, _| item)
            .menu(move |window, cx| {
                let this = this.clone();
                let label = label.clone();
                ContextMenu::build(window, cx, move |menu, _, _| {
                    let rename = {
                        let this = this.clone();
                        let label = label.clone();
                        move |window: &mut Window, cx: &mut App| {
                            this.update(cx, |this, cx| {
                                this.start_renaming(
                                    RenameTarget::Tab(tab_key),
                                    label.clone(),
                                    window,
                                    cx,
                                )
                            })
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
                    let save_layout = {
                        let this = this.clone();
                        move |_: &mut Window, cx: &mut App| {
                            this.update(cx, |this, cx| this.save_layout_of(tab_key, cx))
                                .ok();
                        }
                    };
                    let close = {
                        let this = this.clone();
                        move |window: &mut Window, cx: &mut App| {
                            this.update(cx, |this, cx| this.close_tab(tab_key, window, cx))
                                .ok();
                        }
                    };
                    menu.entry("Rename", None, rename)
                        .entry("New Tab", Some(Box::new(NewTab)), new_tab)
                        .entry("Save Layout…", None, save_layout)
                        .separator()
                        .entry("Close Tab", None, close)
                })
            })
            .into_any_element()
    }
}

/// A name the user gave, or else the tab's position, so moving it renumbers it.
pub(crate) fn tab_label(tab: &Tab, index: usize) -> String {
    tab.name
        .clone()
        .unwrap_or_else(|| format!("Tab {}", index + 1))
}
