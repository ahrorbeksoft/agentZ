//! The title bar agentZ draws itself: the traffic lights' room, the Threads and Workspaces
//! tabs, the project switcher, the Artifacts button, Update and each machine's connection.

use gpui::{App, Context, Decorations, MouseButton, Window, WindowControlArea};
use ui::{
    ButtonLike, ContextMenu, PopoverMenu, ToggleButtonGroup, ToggleButtonGroupStyle,
    ToggleButtonSimple, ToggleButtonWithIcon, Tooltip, prelude::*,
};

use super::attention::render_waiting_badge;
use super::{MainView, Shell};
use crate::app_settings::is_sidebar_hidden;
use crate::artifacts_list::{ArtifactsList, ShowInList};
use crate::machines::{Machines, Scope};
use crate::project_info::render_project_icon;
use crate::project_switcher::{ProjectSwitcher, render_machine_icons};
use crate::server_client::MachineStatus;
use crate::window_decorations::{RoundedTopCorners as _, Side};
use crate::{ToggleProjectSwitcher, ToggleSidebar, window_decorations};

pub(super) const TITLE_BAR_HEIGHT: Pixels = px(40.);

/// Leaves room for the macOS traffic lights.
pub(super) const TRAFFIC_LIGHTS_WIDTH: Pixels = px(80.);

/// Under this width the title bar's words give way to icons, names in tooltips, as the
/// composer's controls do (`design/thread-narrow`, topic 3 B).
const COMPACT_TITLE_BAR_WIDTH: Pixels = px(800.);
/// Under this width the Agents | Workspaces switch is two icons and the project switcher drops
/// its name, so everything fits the 360 px minimum window with the window controls.
const ICON_TABS_WIDTH: Pixels = px(480.);

impl Shell {
    /// A card's Show in List: the Artifacts button's list, at the artifact. A chat's artifact,
    /// or another project's, is listed only under All projects.
    pub(super) fn show_artifact_in_list(
        &mut self,
        action: &ShowInList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_listed = self
            .machines
            .read(cx)
            .scoped_artifacts(cx)
            .iter()
            .any(|(machine, artifact)| *machine == action.machine && artifact.id == action.id);
        if !is_listed {
            Machines::set_scope(Scope::All, cx);
        }
        if self.view != MainView::Agents {
            self.set_view(MainView::Agents, window, cx);
        }
        self.artifact_to_select
            .set(Some((action.machine, action.id.clone())));
        // Once the title bar has drawn the button, after the menu that asked has given focus
        // back.
        let handle = self.artifacts_handle.clone();
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, cx| handle.show(window, cx));
        });
    }

    /// The Artifacts button, after the project picker (`design/artifacts-2`, topic 1B): drawn
    /// as the picker is, it opens the list of the picked project's artifacts.
    fn render_artifacts_button(
        &self,
        count: usize,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let artifact_to_select = self.artifact_to_select.clone();
        let shell = cx.entity().downgrade();
        let trigger = ButtonLike::new("artifacts-button").child(
            h_flex()
                .px_1()
                .gap_1p5()
                .child(
                    Icon::new(IconName::Layers)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .when(!compact, |this| {
                    this.child(Label::new("Artifacts").size(LabelSize::Small))
                })
                .child(
                    Label::new(count.to_string())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
        );
        let menu = PopoverMenu::new("artifacts-list")
            .with_handle(self.artifacts_handle.clone())
            .menu(move |window, cx| {
                let selected = artifact_to_select.take();
                let shell = shell.clone();
                let open_thread = move |key, window: &mut Window, cx: &mut App| {
                    shell
                        .update(cx, |shell, cx| shell.open_thread(key, window, cx))
                        .ok();
                };
                Some(cx.new(|cx| ArtifactsList::new(selected, open_thread, window, cx)))
            })
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)));
        let menu = if compact {
            menu.trigger_with_tooltip(trigger, Tooltip::text("Artifacts"))
        } else {
            menu.trigger(trigger)
        };
        // Keeps a press on the button from starting a window drag.
        div()
            .debug_selector(|| "artifacts-button".into())
            .flex_none()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(menu)
    }

    pub(super) fn render_title_bar(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if crate::responsive::has_phone_chrome(window) {
            return self.render_mobile_header(window, cx);
        }
        let width = window.viewport_size().width;
        let compact = width < COMPACT_TITLE_BAR_WIDTH;
        let icon_tabs = width < ICON_TABS_WIDTH;
        let colors = cx.theme().colors();
        let tabs_border = colors.border;
        let machines = self.machines.read(cx);
        let scope = machines.scope(cx);
        let scope_group = match &scope {
            Scope::Group(key) => machines.group(key, cx),
            Scope::All | Scope::Chats => None,
        };
        let scope_machines = scope_group
            .as_ref()
            .and_then(|group| render_machine_icons(group, cx));
        // Shown once anything has been published, anywhere.
        let artifact_count = machines.scoped_artifact_count(cx);
        let (scope_icon, scope_label): (AnyElement, SharedString) = match scope_group
            .as_ref()
            .and_then(|group| Some((group, group.primary()?)))
        {
            Some((group, (machine, project))) => (
                render_project_icon(machine, project, px(14.), cx),
                group.name(),
            ),
            None if scope == Scope::Chats => (
                Icon::new(IconName::Chat)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                "Chats".into(),
            ),
            None => (
                Icon::new(IconName::ListTree)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                "All projects".into(),
            ),
        };
        let shell = cx.entity().downgrade();
        // Zed's ToggleButtonGroup, filled, its selected side tinted with the accent
        // (`design/theme-colors`, topic 3).
        let view_tab = |label: &'static str, view: MainView| {
            let shell = shell.clone();
            ToggleButtonSimple::new(label, move |_, window, cx| {
                shell
                    .update(cx, |shell, cx| shell.set_view(view, window, cx))
                    .ok();
            })
        };
        let selected_index = match self.view {
            MainView::Agents => 0,
            MainView::Workspaces => 1,
        };
        let view_tabs = if icon_tabs {
            let agents_shell = shell.clone();
            let workspaces_shell = shell.clone();
            ToggleButtonGroup::single_row(
                "main-view",
                [
                    ToggleButtonWithIcon::icon_only(
                        "Threads",
                        IconName::Sparkle,
                        move |_, window, cx| {
                            agents_shell
                                .update(cx, |shell, cx| {
                                    shell.set_view(MainView::Agents, window, cx)
                                })
                                .ok();
                        },
                    )
                    .tooltip(Tooltip::text("Threads")),
                    ToggleButtonWithIcon::icon_only(
                        "Workspaces",
                        IconName::Terminal,
                        move |_, window, cx| {
                            workspaces_shell
                                .update(cx, |shell, cx| {
                                    shell.set_view(MainView::Workspaces, window, cx)
                                })
                                .ok();
                        },
                    )
                    .tooltip(Tooltip::text("Workspaces")),
                ],
            )
            .style(ToggleButtonGroupStyle::Filled)
            .auto_width()
            .label_size(LabelSize::Small)
            .selected_index(selected_index)
            .into_any_element()
        } else {
            ToggleButtonGroup::single_row(
                "main-view",
                [
                    view_tab("Threads", MainView::Agents),
                    view_tab("Workspaces", MainView::Workspaces),
                ],
            )
            .style(ToggleButtonGroupStyle::Filled)
            .auto_width()
            .label_size(LabelSize::Small)
            .selected_index(selected_index)
            .into_any_element()
        };
        let shows_switcher = self.view == MainView::Agents;
        // The other view's agents waiting on the user, counted beside its side of the switch.
        let badge = match self.view {
            MainView::Agents => {
                let (count, status) = self.spaces_view.read(cx).waiting(cx);
                status.map(|status| (false, count, status))
            }
            MainView::Workspaces => {
                let (count, status) = self.waiting_threads(cx);
                status.map(|status| (true, count, status))
            }
        };
        let (badge_before, badge_after) = match badge {
            Some((true, count, status)) => (Some(render_waiting_badge(count, status, cx)), None),
            Some((false, count, status)) => (None, Some(render_waiting_badge(count, status, cx))),
            None => (None, None),
        };
        let view_tabs = h_flex()
            .gap_1p5()
            .children(badge_before)
            .child(view_tabs)
            .children(badge_after);

        let decorations = window_decorations::frame(window);
        let supported_controls = window.window_controls();
        #[cfg(windows)]
        let right_controls = (!window.is_fullscreen())
            .then(|| crate::windows_window_controls::window_controls(TITLE_BAR_HEIGHT, window, cx));
        #[cfg(not(windows))]
        let right_controls = (!window.is_fullscreen())
            .then(|| window_decorations::window_controls(Side::Right, window, cx))
            .flatten();
        let is_touch = crate::responsive::is_touch_layout(window);
        let right_controls = if is_touch { None } else { right_controls };
        let title_bar_background = if cfg!(target_os = "macos")
            || (window.is_window_active() && !self.should_move_window)
        {
            colors.title_bar_background
        } else {
            colors.title_bar_inactive_background
        };
        let sidebar_is_open = if self.view == MainView::Agents
            && crate::responsive::sidebar_is_drawer(window)
        {
            self.tablet_drawer_open
        } else if self.view == MainView::Workspaces && crate::responsive::is_narrow_desktop(window)
        {
            self.spaces_view.read(cx).is_sidebar_drawer_open()
        } else {
            !is_sidebar_hidden(cx)
        };

        let sidebar_toggle = div()
            .debug_selector(|| "toggle-sidebar".into())
            .flex_none()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                IconButton::new(
                    "toggle-sidebar",
                    if sidebar_is_open {
                        IconName::ThreadsSidebarLeftOpen
                    } else {
                        IconName::ThreadsSidebarLeftClosed
                    },
                )
                .icon_size(IconSize::Small)
                .tooltip(|_, cx| Tooltip::for_action("Toggle Sidebar", &ToggleSidebar, cx))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_sidebar(&ToggleSidebar, window, cx)
                })),
            );

        let project_switcher = shows_switcher.then(|| {
            // Keeps a press on the switcher from starting a window drag.
            div()
                .debug_selector(|| "project-switcher".into())
                .min_w_0()
                .flex_shrink(1.)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    PopoverMenu::new("project-switcher")
                        .with_handle(self.switcher_handle.clone())
                        .menu(move |window, cx| {
                            let shell = shell.clone();
                            let open_project_settings =
                                move |project_id, window: &mut Window, cx: &mut App| {
                                    shell
                                        .update(cx, |shell, cx| {
                                            shell.open_project_settings(project_id, window, cx)
                                        })
                                        .ok();
                                };
                            Some(
                                cx.new(|cx| {
                                    ProjectSwitcher::new(open_project_settings, window, cx)
                                }),
                            )
                        })
                        .trigger_with_tooltip(
                            ButtonLike::new("project-switcher-trigger").child(
                                h_flex()
                                    .min_w_0()
                                    .px_1()
                                    .gap_1p5()
                                    .child(scope_icon)
                                    .when(!icon_tabs, |this| {
                                        this.child(
                                            div()
                                                .max_w((width * 0.2).clamp(px(72.), px(240.)))
                                                .min_w_0()
                                                .overflow_hidden()
                                                .child(
                                                    Label::new(scope_label)
                                                        .size(LabelSize::Small)
                                                        .truncate(),
                                                ),
                                        )
                                    })
                                    .children(scope_machines)
                                    .child(
                                        Icon::new(IconName::ChevronDown)
                                            .size(IconSize::XSmall)
                                            .color(Color::Muted),
                                    ),
                            ),
                            |_, cx| {
                                Tooltip::for_action("Switch Project", &ToggleProjectSwitcher, cx)
                            },
                        )
                        .anchor(gpui::Anchor::TopLeft)
                        .offset(gpui::point(px(0.), px(4.))),
                )
        });

        let left_group = h_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap_2()
            .child(sidebar_toggle)
            .children(project_switcher)
            .when_some(artifact_count.filter(|_| shows_switcher), |group, count| {
                group.child(self.render_artifacts_button(count, compact, cx))
            });

        h_flex()
            .id("title-bar")
            .debug_selector(|| "title-bar".into())
            .window_control_area(WindowControlArea::Drag)
            .h(TITLE_BAR_HEIGHT)
            .flex_none()
            .w_full()
            // Full screen hides the traffic lights, so nothing needs their room (as in Zed).
            // Linux has window controls where the desktop puts them, when agentZ draws them.
            .map(|title_bar| {
                if window.is_fullscreen() {
                    title_bar.pl_2()
                } else if cfg!(target_os = "macos") {
                    title_bar.pl(TRAFFIC_LIGHTS_WIDTH)
                } else if let Some(controls) =
                    window_decorations::window_controls(Side::Left, window, cx)
                {
                    title_bar.child(controls)
                } else {
                    title_bar.pl_2()
                }
            })
            .when(right_controls.is_none(), |title_bar| title_bar.pr_3())
            .gap_2()
            .border_b_1()
            .border_color(tabs_border)
            .bg(title_bar_background)
            .map(|title_bar| match decorations {
                Decorations::Client { tiling } => title_bar.rounded_top_corners(tiling).when(
                    supported_controls.window_menu,
                    |title_bar| {
                        title_bar.on_mouse_down(MouseButton::Right, |event, window, _| {
                            window.show_window_menu(event.position)
                        })
                    },
                ),
                Decorations::Server => title_bar,
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.should_move_window = true),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.should_move_window = false),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.should_move_window = false))
            .on_mouse_move(cx.listener(|this, _, window, _| {
                if this.should_move_window {
                    this.should_move_window = false;
                    window.start_window_move();
                }
            }))
            .on_click(move |event, window, _| {
                if event.click_count() != 2 {
                    return;
                }
                if cfg!(target_os = "macos") {
                    window.titlebar_double_click();
                } else if supported_controls.maximize && window.is_resizable() {
                    window.zoom_window();
                }
            })
            .child(left_group)
            .child(div().flex_none().child(self.update_button.clone()))
            .children(self.render_connection_status(cx))
            .child(
                // Keeps a press on the tabs from starting a window drag. Outlined in the
                // title bar's own border color: Zed's outlined group fades it to near nothing.
                div()
                    .debug_selector(|| "main-view-tabs".into())
                    .flex_none()
                    .rounded_md()
                    .border_1()
                    .border_color(tabs_border)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(view_tabs),
            )
            .child(
                div()
                    .flex_none()
                    .child(self.render_account_button(compact, cx)),
            )
            .children(right_controls)
            .into_any_element()
    }

    /// Two-row mobile header (`design/mobile-view`, topic 3 B) or pushed-thread back header,
    /// with safe-area top padding (topic 15 A) and the slim attention banner for other threads
    /// needing approval or input (topic 11 A).
    fn render_mobile_header(&self, _window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let bg = colors.title_bar_background;
        let border = colors.border;
        let insets = crate::responsive::SafeAreaInsets::current();
        let touch_min = crate::responsive::TOUCH_TARGET_MIN;
        let shell = cx.entity().downgrade();

        let attention_banner = self.other_waiting_thread(cx).map(|(key, text)| {
            let warn = cx.theme().status().warning;
            h_flex()
                .id("mobile-attention-banner")
                .debug_selector(|| "mobile-attention-banner".into())
                .w_full()
                .min_h(px(36.))
                .px_3()
                .py_1()
                .gap_2()
                .items_center()
                .justify_between()
                .bg(warn.opacity(0.14))
                .border_b_1()
                .border_color(warn.opacity(0.35))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_thread(key, window, cx);
                }))
                .child(
                    div().flex_1().min_w_0().overflow_hidden().child(
                        Label::new(text)
                            .size(LabelSize::Small)
                            .color(Color::Warning)
                            .truncate(),
                    ),
                )
                .child(
                    Icon::new(IconName::ChevronRight)
                        .size(IconSize::Small)
                        .color(Color::Warning),
                )
        });

        // Pushed thread header: Back button + thread title + Changes toggle + avatar.
        if self.view == MainView::Agents && self.mobile_showing_thread {
            let title = self
                .active_thread
                .and_then(|key| self.thread(key, cx))
                .map(|t| t.title)
                .unwrap_or_else(|| "Thread".into());
            let has_diff = self.diff_panel.is_some();
            return v_flex()
                .id("mobile-thread-header")
                .debug_selector(|| "mobile-thread-header".into())
                .flex_none()
                .w_full()
                .bg(bg)
                .pt(insets.top)
                .child(
                    h_flex()
                        .w_full()
                        .min_h(touch_min)
                        .px_2()
                        .gap_2()
                        .items_center()
                        .border_b_1()
                        .border_color(border)
                        .child(
                            div()
                                .id("mobile-back-button")
                                .debug_selector(|| "mobile-back-button".into())
                                .min_h(touch_min)
                                .px_2()
                                .flex()
                                .items_center()
                                .gap_1()
                                .rounded_md()
                                .cursor_pointer()
                                .hover(|s| s.bg(colors.element_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.mobile_go_back(window, cx)
                                }))
                                .child(Icon::new(IconName::ChevronLeft).size(IconSize::Small))
                                .child(Label::new("Threads").size(LabelSize::Small)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .child(Label::new(title).truncate()),
                        )
                        .child(
                            div()
                                .id("mobile-diff-toggle")
                                .min_w(touch_min)
                                .min_h(touch_min)
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_md()
                                .cursor_pointer()
                                .when(has_diff, |el| el.bg(colors.element_selected))
                                .hover(|s| s.bg(colors.element_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_diff(&crate::ToggleDiff, window, cx)
                                }))
                                .child(Icon::new(IconName::Diff).size(IconSize::Small).color(
                                    if has_diff {
                                        Color::Accent
                                    } else {
                                        Color::Muted
                                    },
                                )),
                        )
                        .child(self.render_account_button(false, cx)),
                )
                .children(attention_banner)
                .into_any_element();
        }

        // Home / Workspaces two-row header (topic 3 B):
        // Row 1: project switcher + settings + avatar.
        // Row 2: full-width Threads | Workspaces segmented control.
        let machines = self.machines.read(cx);
        let scope = machines.scope(cx);
        let scope_group = match &scope {
            Scope::Group(key) => machines.group(key, cx),
            Scope::All | Scope::Chats => None,
        };
        let (scope_icon, scope_label): (AnyElement, SharedString) = match scope_group
            .as_ref()
            .and_then(|group| Some((group, group.primary()?)))
        {
            Some((group, (machine, project))) => (
                render_project_icon(machine, project, px(16.), cx),
                group.name(),
            ),
            None if scope == Scope::Chats => (
                Icon::new(IconName::Chat)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                "Chats".into(),
            ),
            None => (
                Icon::new(IconName::ListTree)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                "All projects".into(),
            ),
        };

        let switcher_shell = shell.clone();
        let switcher = PopoverMenu::new("mobile-project-switcher")
            .with_handle(self.switcher_handle.clone())
            .menu(move |window, cx| {
                let shell = switcher_shell.clone();
                let open_project_settings = move |project_id, window: &mut Window, cx: &mut App| {
                    shell
                        .update(cx, |shell, cx| {
                            shell.open_project_settings(project_id, window, cx)
                        })
                        .ok();
                };
                Some(cx.new(|cx| ProjectSwitcher::new(open_project_settings, window, cx)))
            })
            .trigger(
                ButtonLike::new("mobile-project-switcher-trigger").child(
                    h_flex()
                        .min_h(touch_min)
                        .px_2()
                        .gap_1p5()
                        .items_center()
                        .child(scope_icon)
                        .child(Label::new(scope_label))
                        .child(
                            Icon::new(IconName::ChevronDown)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        ),
                ),
            )
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)));

        let view_tab = |label: &'static str, view: MainView| {
            let shell = shell.clone();
            ToggleButtonSimple::new(label, move |_, window, cx| {
                shell
                    .update(cx, |shell, cx| shell.set_view(view, window, cx))
                    .ok();
            })
        };
        let segmented = ToggleButtonGroup::single_row(
            "mobile-main-view",
            [
                view_tab("Threads", MainView::Agents),
                view_tab("Workspaces", MainView::Workspaces),
            ],
        )
        .style(ToggleButtonGroupStyle::Filled)
        .selected_index(match self.view {
            MainView::Agents => 0,
            MainView::Workspaces => 1,
        });

        v_flex()
            .id("mobile-two-row-header")
            .debug_selector(|| "mobile-two-row-header".into())
            .flex_none()
            .w_full()
            .bg(bg)
            .pt(insets.top)
            .border_b_1()
            .border_color(border)
            .child(
                h_flex()
                    .w_full()
                    .min_h(touch_min)
                    .px_2()
                    .gap_1()
                    .items_center()
                    .child(switcher)
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("mobile-settings-button")
                            .min_w(touch_min)
                            .min_h(touch_min)
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|s| s.bg(colors.element_hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_settings(&crate::OpenSettings, window, cx)
                            }))
                            .child(
                                Icon::new(IconName::Settings)
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            ),
                    )
                    .child(self.render_account_button(false, cx)),
            )
            .child(
                div().w_full().px_3().pb_2().child(
                    div()
                        .w_full()
                        .rounded_md()
                        .border_1()
                        .border_color(border)
                        .child(segmented),
                ),
            )
            .children(attention_banner)
            .into_any_element()
    }

    /// Title-bar account avatar & menu (`design/user-account`, topic 6 D).
    fn render_account_button(&self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(store) = crate::user_account::UserAccountStore::try_global(cx) else {
            return div().into_any_element();
        };
        let account = store.read(cx);
        let colors = cx.theme().colors();
        let title_bar_bg = colors.title_bar_background;

        if !account.is_signed_in() {
            let tooltip = if matches!(
                account.status(),
                crate::user_account::SyncStatus::SessionExpired(_)
            ) {
                "Session expired — sign in again to sync"
            } else {
                "Sign in to sync machines & settings"
            };
            return div()
                .id("title-bar-account-signin")
                .debug_selector(|| "title-bar-account-signin".into())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    ButtonLike::new("title-bar-account-trigger")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_user_account_modal(
                                crate::user_account_modal::UserAccountModalMode::SignIn,
                                window,
                                cx,
                            )
                        }))
                        .tooltip(Tooltip::text(tooltip))
                        .child(
                            h_flex()
                                .px_1()
                                .gap_1()
                                .items_center()
                                .child(
                                    Icon::new(IconName::Person)
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                )
                                .when(!compact, |this| {
                                    this.child(
                                        Label::new("Sign in")
                                            .size(LabelSize::Small)
                                            .color(Color::Muted),
                                    )
                                }),
                        ),
                )
                .into_any_element();
        }

        let username = account.username().unwrap_or("account").to_string();
        let initial: String = username
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_else(|| "A".into());
        let status = account.status().clone();
        let last_synced = account.last_synced_at();
        let status_label = crate::settings_page::sync_status_short(&status, last_synced);
        let status_colors = cx.theme().status();
        let dot_color = match status {
            crate::user_account::SyncStatus::Error(_)
            | crate::user_account::SyncStatus::NeedsFirstSyncChoice(_) => status_colors.warning,
            crate::user_account::SyncStatus::Syncing => status_colors.info,
            _ => status_colors.created,
        };
        let accent = status_colors.info;
        let shell = cx.entity().downgrade();
        let menu_store = store.clone();
        let tooltip_title: SharedString = format!("@{username}").into();
        let tooltip_detail: SharedString = status_label.clone().into();
        let menu_header: SharedString = format!("@{username} · {status_label}").into();

        div()
            .debug_selector(|| "title-bar-account-menu".into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                PopoverMenu::new("title-bar-account-popover")
                    .menu(move |window, cx| {
                        let sync_store = menu_store.clone();
                        let sign_out_store = menu_store.clone();
                        let settings_shell = shell.clone();
                        let header = menu_header.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, _| {
                            menu.header(header)
                                .entry("Sync Now", None, move |_, cx| {
                                    sync_store.update(cx, |s, cx| s.sync_now(cx));
                                })
                                .entry("Account Settings…", None, move |window, cx| {
                                    let _ = settings_shell.update(cx, |shell, cx| {
                                        shell.open_account_settings(window, cx)
                                    });
                                })
                                .separator()
                                .entry("Sign Out", None, move |_, cx| {
                                    sign_out_store.update(cx, |s, cx| s.sign_out(cx));
                                })
                        }))
                    })
                    .trigger_with_tooltip(
                        ButtonLike::new("title-bar-account-avatar").child(
                            div()
                                .relative()
                                .size(px(22.))
                                .rounded_full()
                                .bg(accent.opacity(0.2))
                                .border_1()
                                .border_color(accent.opacity(0.45))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Label::new(initial)
                                        .size(LabelSize::XSmall)
                                        .color(Color::Accent),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(-1.))
                                        .right(px(-1.))
                                        .size(px(7.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(title_bar_bg)
                                        .bg(dot_color),
                                ),
                        ),
                        move |_, cx| {
                            Tooltip::with_meta(
                                tooltip_title.clone(),
                                None,
                                tooltip_detail.clone(),
                                cx,
                            )
                        },
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .offset(gpui::point(px(0.), px(4.))),
            )
            .into_any_element()
    }

    /// Each machine that can't be reached, by its own icon with a dot for what it needs:
    /// warning for attention, dim while it reconnects. A click opens Settings › Machines. An
    /// outdated server has none: the Update button covers it (`design/updates/` topic 2 C).
    fn render_connection_status(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let colors = cx.theme().colors();
        let title_bar_background = colors.title_bar_background;
        let disabled = colors.icon_disabled;
        let warning = cx.theme().status().warning;
        let machines = self.machines.read(cx);
        let mut icons = Vec::new();
        for client in machines.clients() {
            let client = client.read(cx);
            let label = client.label().clone();
            let (summary, detail, dot, icon_color) = match client.status() {
                MachineStatus::Connecting
                | MachineStatus::Online
                | MachineStatus::NeedsUpdate { .. } => continue,
                MachineStatus::Reconnecting(error) => (
                    "Reconnecting…",
                    format!("Disconnected: {error}"),
                    disabled,
                    Color::Disabled,
                ),
                MachineStatus::Attention { error, .. } => (
                    "Needs attention",
                    format!("Disconnected: {error}"),
                    warning,
                    Color::Muted,
                ),
            };
            let title: SharedString = format!("{label} · {summary}").into();
            let detail: SharedString = detail.into();
            icons.push(
                div()
                    .id(SharedString::from(format!(
                        "machine-status-{}",
                        client.machine().slug()
                    )))
                    .relative()
                    .p_0p5()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .cursor_pointer()
                    .child(
                        Icon::new(machines.machine_icon(client.machine(), cx))
                            .size(IconSize::Small)
                            .color(icon_color),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .right_0()
                            .size(px(7.))
                            .rounded_full()
                            .border_1()
                            .border_color(title_bar_background)
                            .bg(dot),
                    )
                    .tooltip(move |_, cx| {
                        Tooltip::with_meta(title.clone(), None, detail.clone(), cx)
                    })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_machine_settings(window, cx)),
                    )
                    .into_any_element(),
            );
        }
        icons
    }
}
