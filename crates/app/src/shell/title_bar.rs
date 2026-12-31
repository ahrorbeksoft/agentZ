//! What the window has at its top left, with no title bar over the window (`top_row.rs`): the
//! traffic lights' room, the sidebar's icon, the project picker and Artifacts, over the sidebar
//! or, with that closed, over the header that starts there. And the sidebar's foot: Settings and
//! Usage, the machines that can't be reached, Update and the account (the user's word of
//! December 31, 2026).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, Context, MouseButton, Window, canvas};
use ui::{ButtonLike, PopoverMenu, Tooltip, prelude::*};

use super::Shell;
use super::account_menu::{
    build_account_menu, is_session_expired, render_account_picture, render_signed_out_picture,
    signed_in_account,
};
use crate::app_settings::is_sidebar_hidden;
use crate::artifacts_list::{ArtifactsList, ShowInList};
use crate::machines::{Machines, Scope};
use crate::project_info::render_project_icon;
use crate::project_switcher::{ProjectSwitcher, render_machine_icons};
use crate::server_client::MachineStatus;
use crate::settings_page::sync_status_short;
use crate::sidebar::render_foot_buttons;
use crate::top_row::{TopRow, moves_window};
use crate::user_account::UserAccountStore;
use crate::user_account_modal::UserAccountModalMode;
use crate::window_decorations::Side;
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
        let trigger = ButtonLike::new("artifacts-button").child(
            h_flex()
                .px_1()
                .gap_1p5()
                .child(
                    Icon::new(IconName::Layers)
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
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
        let menu = menu.trigger_with_tooltip(trigger, Tooltip::text("Artifacts"));
        // Keeps a press on the button from starting a window drag.
        div()
            .debug_selector(|| "artifacts-button".into())
            .flex_none()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(menu)
    }

    /// The window's top left. `is_over_sidebar`, it's as wide as the sidebar under it; else it's
    /// as wide as what's in it, over a header that leaves it that room, and the project's name
    /// gives way to the thread's.
    pub(super) fn render_title_bar(
        &self,
        is_over_sidebar: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let icon_switcher = !is_over_sidebar;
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
        // The machine filter, while it leaves any out: "All projects · 2 machines".
        let scope_label: SharedString = if machines.hides_machines(cx) {
            format!("{scope_label} · {}", machines.machine_filter_label(cx)).into()
        } else {
            scope_label
        };
        let shell = cx.entity().downgrade();
        let sidebar_is_open = if crate::responsive::sidebar_is_drawer(window) {
            self.tablet_drawer_open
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

        // Keeps a press on the switcher from starting a window drag.
        let project_switcher = div()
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
                        Some(cx.new(|cx| ProjectSwitcher::new(open_project_settings, window, cx)))
                    })
                    .trigger_with_tooltip(
                        ButtonLike::new("project-switcher-trigger").child(
                            h_flex()
                                .min_w_0()
                                .px_1()
                                .gap_1p5()
                                .child(scope_icon)
                                .when(!icon_switcher, |this| {
                                    this.child(div().min_w_0().overflow_hidden().child(
                                        Label::new(scope_label).size(LabelSize::Small).truncate(),
                                    ))
                                })
                                .children(scope_machines)
                                .child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                        ),
                        |_, cx| Tooltip::for_action("Switch Project", &ToggleProjectSwitcher, cx),
                    )
                    .anchor(gpui::Anchor::TopLeft)
                    .offset(gpui::point(px(0.), px(4.))),
            );

        moves_window(h_flex().id("title-bar"))
            .debug_selector(|| "title-bar".into())
            .h(TITLE_BAR_HEIGHT)
            .flex_none()
            .when(is_over_sidebar, |row| row.w_full())
            // Full screen hides the traffic lights, so nothing needs their room (as in Zed).
            // Linux has window controls where the desktop puts them, when agentZ draws them.
            .map(|row| {
                if window.is_fullscreen() {
                    row.pl_2()
                } else if cfg!(target_os = "macos") {
                    row.pl(TRAFFIC_LIGHTS_WIDTH)
                } else if let Some(controls) =
                    window_decorations::window_controls(Side::Left, window, cx)
                {
                    row.child(controls)
                } else {
                    row.pl_2()
                }
            })
            .pr_1()
            .gap_1()
            .child(sidebar_toggle)
            .child(project_switcher)
            .when_some(artifact_count, |row, count| {
                row.child(self.render_artifacts_button(count, cx))
            })
            .into_any_element()
    }

    /// Tells the headers at the window's top what they leave room for.
    pub(super) fn set_top_row(
        &self,
        has_sidebar: bool,
        is_phone: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (left_corner, right_corner) = window_decorations::top_corners(window);
        let row = if is_phone {
            TopRow::default()
        } else {
            TopRow {
                left: if has_sidebar {
                    px(0.)
                } else {
                    self.top_left_width.get()
                },
                right: self.window_buttons_width.get(),
                left_corner: if has_sidebar { px(0.) } else { left_corner },
                right_corner,
                panel_icon: Some(self.panel_icon(cx)),
            }
        };
        if TopRow::get(cx) != row {
            cx.set_global(row);
            // Headers drawn from what they last drew don't hear of it.
            cx.defer_in(window, |_, window, _| window.refresh());
        }
    }

    /// The window's top left with no sidebar under it, over whichever header starts there.
    pub(super) fn render_top_left(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        div()
            .absolute()
            .top_0()
            .left_0()
            .child(self.measure(&self.top_left_width, cx))
            .child(self.render_title_bar(false, window, cx))
            .into_any_element()
    }

    /// The window's buttons, over whichever header ends the row.
    pub(super) fn render_top_right(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let buttons = self.render_window_buttons(window, cx);
        if buttons.is_none() {
            self.window_buttons_width.set(px(0.));
        }
        Some(
            h_flex()
                .debug_selector(|| "window-buttons".into())
                .absolute()
                .top_0()
                .right_0()
                .h(TITLE_BAR_HEIGHT)
                .child(self.measure(&self.window_buttons_width, cx))
                .child(buttons?)
                .into_any_element(),
        )
    }

    /// Keeps the width of what it's in, and has the headers drawn again as that changes.
    fn measure(&self, width: &Rc<Cell<Pixels>>, cx: &mut Context<Self>) -> impl IntoElement {
        let width = width.clone();
        let shell = cx.weak_entity();
        canvas(
            move |bounds, _, cx| {
                if width.replace(bounds.size.width) != bounds.size.width {
                    cx.defer(move |cx| {
                        shell.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The window's own buttons at its top right, where the system doesn't draw them.
    fn render_window_buttons(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if window.is_fullscreen() || crate::responsive::is_touch_layout(window) {
            return None;
        }
        #[cfg(windows)]
        return Some(
            crate::windows_window_controls::window_controls(TITLE_BAR_HEIGHT, window, cx)
                .into_any_element(),
        );
        #[cfg(not(windows))]
        window_decorations::window_controls(Side::Right, window, cx)
            .map(IntoElement::into_any_element)
    }

    /// Under the sidebar's list: Settings and Usage by their icons, as t3code's foot has them,
    /// then what's wrong with a machine, Update and the account at the end.
    pub(super) fn render_sidebar_foot(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let (border, background) = (colors.border, colors.panel_background);
        h_flex()
            .debug_selector(|| "sidebar-foot".into())
            .flex_none()
            .w_full()
            .h(px(44.))
            .px(px(6.))
            .gap_0p5()
            .border_t_1()
            .border_r_1()
            .border_color(border)
            .bg(background)
            .children(render_foot_buttons(cx))
            .children(self.render_connection_status(cx))
            // Update has the room left, its words giving way.
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .pr_1()
                    .child(self.update_button.clone()),
            )
            .child(div().flex_none().child(self.render_account_button(cx)))
            .into_any_element()
    }

    /// The account's picture and its menu, or Sign In (`design/user-account`, topic 6 D).
    fn render_account_button(&self, cx: &mut Context<Self>) -> AnyElement {
        if UserAccountStore::try_global(cx).is_none() {
            return div().into_any_element();
        }
        let behind = cx.theme().colors().panel_background;
        let Some(account) = signed_in_account(cx) else {
            let tooltip = if is_session_expired(cx) {
                "Session expired — sign in again to sync"
            } else {
                "Sign in to sync machines & settings"
            };
            let person = Icon::new(IconName::Person)
                .size(IconSize::Small)
                .color(Color::Muted)
                .into_any_element();
            return div()
                .id("title-bar-account-signin")
                .debug_selector(|| "title-bar-account-signin".into())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    ButtonLike::new("title-bar-account-trigger")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_user_account_modal(UserAccountModalMode::SignIn, window, cx)
                        }))
                        .tooltip(Tooltip::text(tooltip))
                        .child(render_signed_out_picture(person, behind, cx)),
                )
                .into_any_element();
        };

        let picture = render_account_picture(account.read(cx), px(22.), behind, cx);
        let (name, sync): (SharedString, SharedString) = {
            let account = account.read(cx);
            (
                format!("@{}", account.username().unwrap_or_default()).into(),
                sync_status_short(account.status(), account.last_synced_at()).into(),
            )
        };
        let shell = cx.entity().downgrade();
        div()
            .debug_selector(|| "title-bar-account-menu".into())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                PopoverMenu::new("title-bar-account-popover")
                    .menu(move |window, cx| {
                        Some(build_account_menu(
                            &account,
                            &shell,
                            |menu| menu,
                            window,
                            cx,
                        ))
                    })
                    .trigger_with_tooltip(
                        ButtonLike::new("title-bar-account-avatar").child(picture),
                        move |_, cx| Tooltip::with_meta(name.clone(), None, sync.clone(), cx),
                    )
                    .anchor(gpui::Anchor::BottomRight)
                    .attach(gpui::Anchor::TopRight)
                    .offset(gpui::point(px(0.), px(-4.))),
            )
            .into_any_element()
    }

    /// Each machine that can't be reached, by its own icon with a dot for what it needs:
    /// warning for attention, dim while it reconnects. A click opens Settings › Machines. An
    /// outdated server has none: the Update button covers it (`design/updates/` topic 2 C).
    fn render_connection_status(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let colors = cx.theme().colors();
        let background = colors.panel_background;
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
                            .border_color(background)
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
