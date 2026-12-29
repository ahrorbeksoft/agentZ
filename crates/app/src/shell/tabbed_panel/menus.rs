//! The menus of the side panel's tabs (`design/december-29`, topic 8 A): a tab's own, the + with
//! what opens as one, and the list of a group's tabs. That one neither Zed's bar nor t3code's
//! has, as a browser does: a bar that scrolls hides some of its tabs.

use gpui::{AnyElement, App, Context, Entity, Window};
use ui::{ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};

use super::super::Shell;
use super::render::TabLabel;
use crate::file_viewer::shown_folder;
use crate::followed_tab::FollowedTab;
use crate::tab_line::{LIST_BUTTON_WIDTH, render_tab_icon};
use crate::tabbed_panel::layout::Direction;
use crate::tabbed_panel::{PanelTab, PanelTabs};
use crate::{BrowseFiles, CloseTab, ToggleDiff};

/// The most a row of the list takes in the menu, whose least width is every menu's.
const MAX_LIST_ROW_WIDTH: f32 = 340.;

impl Shell {
    /// A tab's right-click menu, which has what the bar has no buttons for: Split Right and
    /// Split Down (a tab alone in its group has nothing to split from), Zoom with several
    /// groups, and closing it, its group's others or all of them. The thread's own tab has its
    /// title's menu too, and doesn't close.
    pub(super) fn panel_tab_menu(
        &self,
        group: u64,
        index: usize,
        tabs: &PanelTabs,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let this = cx.entity().downgrade();
        let is_alone = tabs.drawn_tabs(group).len() < 2;
        let has_others = tabs.has_others(group, index);
        let panel_focus = self.panel_focus.clone();
        let tab = tabs.group(group).and_then(|group| group.tabs.get(index));
        let is_own = tab == Some(&PanelTab::Own);
        let own_view = is_own
            .then(|| self.open_threads.get(&self.active_thread?))
            .flatten()
            .map(|open_thread| open_thread.view.clone());
        let zoom = (tabs.group_count() > 1).then(|| {
            if tabs.zoomed() == Some(group) {
                ("Zoom Out", IconName::Minimize)
            } else {
                ("Zoom In", IconName::Maximize)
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
            let close_others =
                act(|this, group, index, cx| this.close_other_panel_tabs(group, index, cx));
            let close_all = act(|this, group, _, cx| this.close_panel_group(group, cx));
            let own_view = own_view.clone();
            // In a terminal the keys are others.
            let focus = window
                .focused(cx)
                .filter(|_| panel_focus.contains_focused(window, cx))
                .unwrap_or_else(|| panel_focus.clone());
            // Its title's items have icons, which these would otherwise start short of.
            let entry = |label: &'static str, icon: IconName| {
                let entry = ContextMenuEntry::new(label);
                if is_own {
                    entry.icon(icon).icon_color(Color::Muted)
                } else {
                    entry
                }
            };
            let split_right = entry("Split Right", IconName::SquareSplitHorizontal)
                .disabled(is_alone)
                .handler(split_right);
            let split_down = entry("Split Down", IconName::SquareSplitVertical)
                .disabled(is_alone)
                .handler(split_down);
            let zoom = zoom.map(|(label, icon)| entry(label, icon).handler(toggle_zoom));
            let close_others = entry("Close Others", IconName::Close)
                .disabled(!has_others)
                .handler(close_others);
            ContextMenu::build(window, cx, move |menu, _, cx| {
                menu.when_some(own_view, |menu, view| view.add_title_items(menu, cx))
                    .item(split_right)
                    .item(split_down)
                    .when_some(zoom, |menu, zoom| menu.item(zoom))
                    .separator()
                    .map(|menu| {
                        if is_own {
                            return menu.item(close_others);
                        }
                        menu.context(focus)
                            .entry("Close Tab", Some(Box::new(CloseTab)), close)
                            .item(close_others)
                            .entry("Close All", None, close_all)
                    })
            })
        }
    }

    /// The bar's +: a menu of what opens as a tab.
    pub(super) fn render_new_tab_menu(&self, id: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let can_subchat = self.can_start_subchat_in_panel(cx);
        let host = self.active_thread;
        let has_changes = host.is_some_and(|key| self.has_changes(key, cx));
        let has_files = self
            .active_agent_view()
            .is_some_and(|view| view.read(cx).has_files(cx));
        let can_add_terminal = host.is_some_and(|key| self.can_have_terminals(key, cx));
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
                                        this.go_to_panel_group(id, cx);
                                        this.open_in_panel(PanelTab::Changes, window, cx)
                                    })
                                    .ok();
                                }
                            };
                            let files = {
                                let this = this.clone();
                                move |window: &mut Window, cx: &mut App| {
                                    this.update(cx, |this, cx| {
                                        this.focus_panel_group(id, cx);
                                        this.browse_files(&BrowseFiles, window, cx)
                                    })
                                    .ok();
                                }
                            };
                            let new_terminal = {
                                let this = this.clone();
                                move |_: &mut Window, cx: &mut App| {
                                    this.update(cx, |this, cx| {
                                        this.go_to_panel_group(id, cx);
                                        if let Some(host) = host {
                                            this.open_terminal(host, None, cx);
                                        }
                                    })
                                    .ok();
                                }
                            };
                            let subchat = {
                                let this = this.clone();
                                move |_: &mut Window, cx: &mut App| {
                                    this.update(cx, |this, cx| {
                                        this.go_to_panel_group(id, cx);
                                        this.new_subchat_in_panel(cx)
                                    })
                                    .ok();
                                }
                            };
                            // A chat has neither changes nor a folder for terminals.
                            menu.when(has_changes, |menu| {
                                menu.entry("Changes", Some(Box::new(ToggleDiff)), changes)
                            })
                            .when(has_files, |menu| {
                                menu.entry("File…", Some(Box::new(BrowseFiles)), files)
                            })
                            .when(can_add_terminal, |menu| {
                                menu.entry("New Terminal", None, new_terminal)
                            })
                            .when(can_subchat, |menu| menu.entry("New Subchat", None, subchat))
                        }))
                    }),
            )
    }

    /// The button that lists a group's tabs, for a bar that doesn't show them all.
    pub(super) fn render_tab_list(
        &self,
        id: u64,
        tabs: &PanelTabs,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity().downgrade();
        let selected = tabs.selected(id);
        let listed: Vec<(usize, PanelTab)> = tabs
            .group(id)
            .map(|group| {
                tabs.drawn_tabs(id)
                    .into_iter()
                    .filter_map(|index| Some((index, group.tabs.get(index)?.clone())))
                    .collect()
            })
            .unwrap_or_default();
        div()
            .debug_selector(move || format!("panel-tab-list-{id}"))
            .flex_none()
            .child(
                PopoverMenu::new(ElementId::Name(format!("panel-tab-list-menu-{id}").into()))
                    .trigger_with_tooltip(
                        IconButton::new(
                            ElementId::Name(format!("panel-tab-list-button-{id}").into()),
                            IconName::ChevronDown,
                        )
                        .width(rems_from_px(LIST_BUTTON_WIDTH))
                        .icon_size(IconSize::Small)
                        .icon_color(Color::Muted),
                        Tooltip::text("All Tabs"),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .menu(move |window, cx| {
                        let this = this.clone();
                        let listed = listed.clone();
                        Some(ContextMenu::build(
                            window,
                            cx,
                            move |mut menu, window, cx| {
                                let place = listed
                                    .iter()
                                    .position(|(index, _)| Some(*index) == selected);
                                for (index, tab) in listed {
                                    let shell = this.clone();
                                    let is_selected = Some(index) == selected;
                                    let row = move |_: &mut Window, cx: &mut App| {
                                        let Some(shell) = shell.upgrade() else {
                                            return gpui::Empty.into_any_element();
                                        };
                                        let shell = shell.read(cx);
                                        let label = shell.panel_tab_label(&tab, cx);
                                        let folder = shell.panel_tab_folder(&tab, cx);
                                        render_list_row(label, folder, is_selected, index, cx)
                                    };
                                    let this = this.clone();
                                    menu = menu.custom_entry(row, move |_, cx| {
                                        this.update(cx, |this, cx| {
                                            this.show_panel_tab(id, index, cx)
                                        })
                                        .ok();
                                    });
                                }
                                // It opens at the tab that shows.
                                menu.select_first(&menu::SelectFirst, window, cx);
                                for _ in 0..place.unwrap_or_default() {
                                    menu.select_next(&menu::SelectNext, window, cx);
                                }
                                menu
                            },
                        ))
                    }),
            )
            .into_any_element()
    }

    /// A tab picked in the list, which comes into view though it's the selected one, scrolled
    /// away.
    fn show_panel_tab(&mut self, group: u64, index: usize, cx: &mut Context<Self>) {
        if let Some(bar) = self.panel_bars.get_mut(&group) {
            bar.selected = FollowedTab::default();
        }
        self.select_panel_tab(group, index, cx);
        cx.notify();
    }

    /// The folder of a file's tab, from the project's root.
    fn panel_tab_folder(&self, tab: &PanelTab, cx: &App) -> Option<SharedString> {
        if let Some(viewer) = self.panel_file(tab) {
            return viewer.read(cx).shown_folder(cx);
        }
        let (machine, path) = tab.file_place()?;
        let thread = self
            .active_thread
            .filter(|thread| thread.machine == machine)
            .map(|thread| thread.thread);
        let store = self.machines.read(cx).projects(machine, cx)?;
        shown_folder(&path, thread, store.read(cx))
    }
}

/// A tab in the list: its icon, its whole name, a file's folder, and a check on the one that
/// shows.
fn render_list_row(
    label: TabLabel,
    folder: Option<SharedString>,
    is_selected: bool,
    index: usize,
    cx: &App,
) -> AnyElement {
    let background = cx.theme().colors().elevated_surface_background;
    h_flex()
        .debug_selector(move || format!("panel-tab-list-row-{index}"))
        .w_full()
        .max_w(rems_from_px(MAX_LIST_ROW_WIDTH))
        .h(rems_from_px(24_f32))
        .gap(rems_from_px(10_f32))
        .child(render_tab_icon(
            label.icon,
            label.state,
            label.subthread,
            background,
            "panel-tab-list",
        ))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(rems_from_px(6_f32))
                .child(
                    div()
                        .min_w_0()
                        .child(Label::new(label.title).size(LabelSize::Small).truncate()),
                )
                // It gives way before the name does.
                .children(folder.map(|folder| {
                    let mut folder = div().min_w_0().child(
                        Label::new(folder)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    );
                    folder.style().flex_shrink = Some(1000.);
                    folder
                })),
        )
        .when(is_selected, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        })
        .into_any_element()
}
