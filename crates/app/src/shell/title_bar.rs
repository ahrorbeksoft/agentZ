//! The title bar agentZ draws itself: the traffic lights' room, the Agents and Workspaces
//! tabs, the project switcher, the Artifacts button, waiting threads and each machine's
//! connection.

use gpui::{App, Context, Decorations, MouseButton, Window, WindowControlArea};
use ui::{
    ButtonLike, PopoverMenu, ToggleButtonGroup, ToggleButtonGroupStyle, ToggleButtonSimple,
    Tooltip, prelude::*,
};

use super::attention::render_waiting_badge;
use super::{MainView, Shell};
use crate::app_settings::is_sidebar_hidden;
use crate::artifacts_list::{ArtifactsList, ShowInList};
use crate::machines::{Machines, Scope};
use crate::project_info::render_project_icon;
use crate::project_switcher::{ProjectSwitcher, render_machine_icons};
use crate::server_client::MachineStatus;
use crate::waiting_list::{WaitingList, WaitingTrigger};
use crate::window_decorations::{RoundedTopCorners as _, Side};
use crate::{ToggleProjectSwitcher, ToggleSidebar, window_decorations};

pub(super) const TITLE_BAR_HEIGHT: Pixels = px(40.);

/// Leaves room for the macOS traffic lights.
pub(super) const TRAFFIC_LIGHTS_WIDTH: Pixels = px(80.);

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
    fn render_artifacts_button(&self, count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let artifact_to_select = self.artifact_to_select.clone();
        let shell = cx.entity().downgrade();
        // Keeps a press on the button from starting a window drag.
        div()
            .debug_selector(|| "artifacts-button".into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                PopoverMenu::new("artifacts-list")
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
                    .trigger(
                        ButtonLike::new("artifacts-button").child(
                            h_flex()
                                .px_1()
                                .gap_1p5()
                                .child(
                                    Icon::new(IconName::Layers)
                                        .size(IconSize::Small)
                                        .color(Color::Muted),
                                )
                                .child(Label::new("Artifacts").size(LabelSize::Small))
                                .child(
                                    Label::new(count.to_string())
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                        ),
                    )
                    .anchor(gpui::Anchor::TopLeft)
                    .offset(gpui::point(px(0.), px(4.))),
            )
    }

    /// The Waiting button (`design/next-ideas`, topic 3 B): hidden while nothing waits, and
    /// warning-colored as every attention state. Its list opens threads without closing.
    fn render_waiting_button(&self, count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let shell = cx.entity().downgrade();
        // Keeps a press on the button from starting a window drag.
        div()
            .debug_selector(|| "waiting-button".into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                PopoverMenu::new("waiting-list")
                    .menu(move |window, cx| {
                        let shell = shell.clone();
                        let open_thread = move |key, window: &mut Window, cx: &mut App| {
                            shell
                                .update(cx, |shell, cx| {
                                    shell.open_thread(key, window, cx);
                                    shell.active_thread.and_then(|active| {
                                        shell
                                            .open_threads
                                            .get(&active)
                                            .map(|open| open.view.focus_handle(cx))
                                    })
                                })
                                .ok()
                                .flatten()
                        };
                        Some(cx.new(|cx| WaitingList::new(open_thread, window, cx)))
                    })
                    .trigger(
                        WaitingTrigger::new("waiting-list-trigger", count)
                            .tooltip(Tooltip::text("Waiting for you")),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .offset(gpui::point(px(0.), px(4.))),
            )
    }

    pub(super) fn render_title_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
        let waiting_count = machines.waiting_for_user(cx).len();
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
        let view_tabs = ToggleButtonGroup::single_row(
            "main-view",
            [
                view_tab("Agents", MainView::Agents),
                view_tab("Workspaces", MainView::Workspaces),
            ],
        )
        .style(ToggleButtonGroupStyle::Filled)
        .auto_width()
        .label_size(LabelSize::Small)
        .selected_index(match self.view {
            MainView::Agents => 0,
            MainView::Workspaces => 1,
        });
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

        let decorations = window.window_decorations();
        let supported_controls = window.window_controls();
        let right_controls = (!window.is_fullscreen())
            .then(|| window_decorations::window_controls(Side::Right, window, cx))
            .flatten();
        // Zed's: on Linux, an inactive window's title bar, and one being dragged, dims.
        let title_bar_background = if cfg!(target_os = "macos")
            || (window.is_window_active() && !self.should_move_window)
        {
            colors.title_bar_background
        } else {
            colors.title_bar_inactive_background
        };

        h_flex()
            .id("title-bar")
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
            .border_color(colors.border)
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
            .child(
                // Keeps a press on the button from starting a window drag.
                div()
                    .debug_selector(|| "toggle-sidebar".into())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        IconButton::new(
                            "toggle-sidebar",
                            if is_sidebar_hidden(cx) {
                                IconName::ThreadsSidebarLeftClosed
                            } else {
                                IconName::ThreadsSidebarLeftOpen
                            },
                        )
                        .icon_size(IconSize::Small)
                        .tooltip(|_, cx| Tooltip::for_action("Toggle Sidebar", &ToggleSidebar, cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_sidebar(&ToggleSidebar, window, cx)
                        })),
                    ),
            )
            .when(shows_switcher, |title_bar| {
                title_bar.child(
                    // Keeps a press on the switcher from starting a window drag.
                    div()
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
                                                    shell.open_project_settings(
                                                        project_id, window, cx,
                                                    )
                                                })
                                                .ok();
                                        };
                                    Some(cx.new(|cx| {
                                        ProjectSwitcher::new(open_project_settings, window, cx)
                                    }))
                                })
                                .trigger_with_tooltip(
                                    ButtonLike::new("project-switcher-trigger").child(
                                        h_flex()
                                            .px_1()
                                            .gap_1p5()
                                            .child(scope_icon)
                                            .child(Label::new(scope_label).size(LabelSize::Small))
                                            .children(scope_machines)
                                            .child(
                                                Icon::new(IconName::ChevronDown)
                                                    .size(IconSize::XSmall)
                                                    .color(Color::Muted),
                                            ),
                                    ),
                                    |_, cx| {
                                        Tooltip::for_action(
                                            "Switch Project",
                                            &ToggleProjectSwitcher,
                                            cx,
                                        )
                                    },
                                )
                                .anchor(gpui::Anchor::TopLeft)
                                .offset(gpui::point(px(0.), px(4.))),
                        ),
                )
            })
            .when_some(
                artifact_count.filter(|_| shows_switcher),
                |title_bar, count| title_bar.child(self.render_artifacts_button(count, cx)),
            )
            .child(div().flex_1())
            .when(waiting_count > 0, |title_bar| {
                title_bar.child(self.render_waiting_button(waiting_count, cx))
            })
            .children(self.render_connection_status(cx))
            .child(
                // Keeps a press on the tabs from starting a window drag. Outlined in the
                // title bar's own border color: Zed's outlined group fades it to near nothing.
                div()
                    .rounded_md()
                    .border_1()
                    .border_color(tabs_border)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(view_tabs),
            )
            .children(right_controls)
    }

    /// Each machine that can't be reached or runs an older server, by its own icon with a dot
    /// for what it needs: accent for an update, warning for attention, dim while it
    /// reconnects. A click opens Settings › Machines.
    fn render_connection_status(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let colors = cx.theme().colors();
        let title_bar_background = colors.title_bar_background;
        let accent = colors.text_accent;
        let disabled = colors.icon_disabled;
        let warning = cx.theme().status().warning;
        let machines = self.machines.read(cx);
        let mut icons = Vec::new();
        for client in machines.clients() {
            let client = client.read(cx);
            let label = client.label().clone();
            let (summary, detail, dot, icon_color) = match client.status() {
                MachineStatus::Connecting => continue,
                MachineStatus::Online if client.is_outdated() => (
                    "Update available",
                    "Runs an older agentz-server".to_string(),
                    accent,
                    Color::Muted,
                ),
                MachineStatus::Online => continue,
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
                MachineStatus::NeedsUpdate { server_version } => (
                    "Needs an update to connect",
                    format!("Runs agentZ {server_version}, too old for this app"),
                    accent,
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
