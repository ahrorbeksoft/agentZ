//! The phone's headers (`design/mobile-view`, topic 3 B): the one over the list of threads
//! (project switcher, New, avatar), padded by the top safe-area inset so its background runs
//! under the status bar (topic 15 A). The pushed thread's header and the attention banner are in
//! `mobile_thread_header.rs`.

use gpui::{App, Context, FontWeight, MouseButton, WeakEntity, Window};
use ui::rems_from_px;
use ui::{ButtonLike, ContextMenu, PopoverMenu, prelude::*};

use util::ResultExt as _;

use super::Shell;
use crate::controls::ActionStyle;
use crate::project_info::render_project_icon;
use crate::project_switcher::ProjectSwitcher;
use crate::theme_colors::words_on_tint;
use crate::{NewThread, responsive};

/// The icon size the mocks draw the phone chrome's icons at (`top-nav-B`, `home-screen-A`).
pub(super) fn chrome_icon_size() -> ui::IconSize {
    ui::IconSize::Custom(rems_from_px(20_f32))
}

impl Shell {
    /// Over the list of threads (`top-nav-B`): the project switcher, New and the avatar.
    /// Settings is in the avatar's menu: at phone width every chrome button costs the list's
    /// width.
    pub(super) fn render_mobile_home_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let border = colors.border;
        let insets = responsive::SafeAreaInsets::current();
        let shell = cx.entity().downgrade();

        let machines = self.machines.read(cx);
        let scope = machines.scope(cx);
        let scope_group = match &scope {
            crate::machines::Scope::Group(key) => machines.group(key, cx),
            crate::machines::Scope::All | crate::machines::Scope::Chats => None,
        };
        let (scope_icon, scope_label): (AnyElement, SharedString) = match scope_group
            .as_ref()
            .and_then(|group| Some((group, group.primary()?)))
        {
            Some((group, (machine, project))) => (
                render_project_icon(machine, project, px(20.), cx),
                group.name(),
            ),
            None if scope == crate::machines::Scope::Chats => (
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

        // Its name gives way, so New and the avatar, the only way to Settings, stay in the window.
        let switcher = PopoverMenu::new("mobile-project-switcher")
            .shrinkable_trigger()
            .with_handle(self.switcher_handle.clone())
            .menu(move |window, cx| {
                let shell = shell.clone();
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
                ButtonLike::new("mobile-project-switcher-trigger")
                    .height(responsive::TOUCH_TARGET_MIN.into())
                    .flex_shrink()
                    .child(
                        h_flex()
                            .min_w_0()
                            .px_2()
                            .gap_1p5()
                            .items_center()
                            .child(div().flex_none().child(scope_icon))
                            .child(
                                div().min_w_0().child(
                                    Label::new(scope_label)
                                        .size(LabelSize::Custom(rems_from_px(16_f32)))
                                        .weight(FontWeight::SEMIBOLD)
                                        .truncate(),
                                ),
                            )
                            .child(
                                div().flex_none().child(
                                    Icon::new(IconName::ChevronDown)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                ),
                            ),
                    ),
            )
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)));

        v_flex()
            .id("mobile-home-header")
            .debug_selector(|| "mobile-home-header".into())
            .flex_none()
            .w_full()
            .bg(colors.panel_background)
            .pt(insets.top)
            .child(
                h_flex()
                    .w_full()
                    .h(px(52.))
                    .px_2()
                    .gap_1()
                    .items_center()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .debug_selector(|| "mobile-project-switcher".into())
                            .min_w_0()
                            .flex_shrink_1()
                            .child(switcher),
                    )
                    .child(div().flex_1())
                    .child(self.render_mobile_avatar(cx)),
            )
            .into_any_element()
    }

    /// New Thread, over the end of the list where the thumb that scrolls it is.
    pub(super) fn render_mobile_new_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let look = ActionStyle::Primary.look(cx);
        let insets = responsive::SafeAreaInsets::current();
        div()
            .id("mobile-new-button")
            .debug_selector(|| "mobile-new-button".into())
            .role(gpui::Role::Button)
            .aria_label("New Thread")
            // A tap on it isn't one on the row under it.
            .occlude()
            .absolute()
            .right(px(16.))
            .bottom(px(16.) + insets.bottom)
            .size(px(56.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(look.background)
            .shadow_lg()
            .cursor_pointer()
            .active(move |style| style.bg(look.pressed))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(NewThread), cx))
            .child(
                Icon::new(IconName::Plus)
                    .size(ui::IconSize::Custom(rems_from_px(24_f32)))
                    .color(Color::Custom(look.text)),
            )
            .into_any_element()
    }

    /// The phone avatar (`top-nav-B`): the desktop avatar's initial circle and sync dot at
    /// phone size. Its menu carries what the phone's header has no room for — Settings and
    /// Usage — beside the account's own entries.
    fn render_mobile_avatar(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let panel_background = colors.panel_background;
        let shell = cx.entity().downgrade();

        let trigger_person = || {
            avatar_button().child(
                div()
                    .size(px(30.))
                    .rounded_full()
                    .border_1()
                    .border_color(colors.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Person)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    ),
            )
        };

        let account = crate::user_account::UserAccountStore::try_global(cx)
            .map(|store| (store.clone(), store.read(cx).is_signed_in()));

        let (store, signed_in) = match account {
            Some((store, signed_in)) => (Some(store), signed_in),
            None => (None, false),
        };

        if !signed_in {
            let has_account = store.is_some();
            return div()
                .debug_selector(|| "mobile-avatar".into())
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    PopoverMenu::new("mobile-avatar-popover")
                        .menu(move |window, cx| {
                            let shell = shell.clone();
                            Some(ContextMenu::build(window, cx, move |menu, _, _| {
                                let sign_in_shell = shell.clone();
                                let menu = if has_account {
                                    menu.entry("Sign In…", None, move |window, cx| {
                                        sign_in_shell
                                            .update(cx, |shell, cx| {
                                                shell.open_user_account_modal(
                                                    crate::user_account_modal::UserAccountModalMode::SignIn,
                                                    window,
                                                    cx,
                                                )
                                            })
                                            .ok();
                                    })
                                    .separator()
                                } else {
                                    menu
                                };
                                settings_and_usage(menu, &shell)
                            }))
                        })
                        .trigger(trigger_person())
                        .anchor(gpui::Anchor::TopRight)
                        .offset(gpui::point(px(0.), px(4.))),
                )
                .into_any_element();
        }

        let Some(store) = store else {
            return div().into_any_element();
        };
        let account = store.read(cx);
        let username = account.username().unwrap_or("account").to_string();
        let initial: String = username
            .chars()
            .next()
            .map(|character| character.to_ascii_uppercase().to_string())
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
        let accent = cx.theme().colors().border_focused;
        let initial_color = Color::Custom(words_on_tint(accent, 0.2, cx));
        let menu_store = store.clone();
        let menu_header: SharedString = format!("@{username} · {status_label}").into();

        div()
            .debug_selector(|| "mobile-avatar".into())
            .flex_none()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                PopoverMenu::new("mobile-avatar-popover")
                    .menu(move |window, cx| {
                        let sync_store = menu_store.clone();
                        let sign_out_store = menu_store.clone();
                        let shell = shell.clone();
                        let header = menu_header.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, _| {
                            let account_shell = shell.clone();
                            let menu = menu
                                .header(header)
                                .entry("Sync Now", None, move |_, cx| {
                                    sync_store.update(cx, |store, cx| store.sync_now(cx));
                                })
                                .entry("Account Settings…", None, move |window, cx| {
                                    account_shell
                                        .update(cx, |shell, cx| {
                                            shell.open_account_settings(window, cx)
                                        })
                                        .ok();
                                })
                                .separator();
                            settings_and_usage(menu, &shell)
                                .separator()
                                .entry("Sign Out", None, {
                                    let shell = shell.clone();
                                    move |window, cx| {
                                        if let Some(request) =
                                            crate::user_account::sign_out_or_confirm(
                                                &sign_out_store,
                                                cx,
                                            )
                                        {
                                            shell
                                                .update(cx, |shell, cx| {
                                                    shell.open_confirm_dialog(request, window, cx)
                                                })
                                                .log_err();
                                        }
                                    }
                                })
                        }))
                    })
                    .trigger(
                        avatar_button().child(
                            div()
                                .relative()
                                .size(px(30.))
                                .rounded_full()
                                .bg(accent.opacity(0.2))
                                .border_1()
                                .border_color(accent.opacity(0.45))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Label::new(initial)
                                        .size(LabelSize::Custom(rems_from_px(13_f32)))
                                        .weight(FontWeight::SEMIBOLD)
                                        .color(initial_color),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .bottom(px(-1.))
                                        .right(px(-1.))
                                        .size(px(7.))
                                        .rounded_full()
                                        .border_1()
                                        .border_color(panel_background)
                                        .bg(dot_color),
                                ),
                        ),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .offset(gpui::point(px(0.), px(4.))),
            )
            .into_any_element()
    }
}

/// The avatar's trigger, a finger's size round its smaller circle.
fn avatar_button() -> ButtonLike {
    ButtonLike::new("mobile-avatar-trigger")
        .style(ButtonStyle::Transparent)
        .width(responsive::TOUCH_TARGET_MIN)
        .height(responsive::TOUCH_TARGET_MIN.into())
}

/// Settings and Usage, the entries the phone's header has no room for, in the avatar's menu.
fn settings_and_usage(menu: ContextMenu, shell: &WeakEntity<Shell>) -> ContextMenu {
    let settings_shell = shell.clone();
    let usage_shell = shell.clone();
    menu.entry("Settings", None, move |window, cx| {
        settings_shell
            .update(cx, |shell, cx| {
                shell.open_settings(&crate::OpenSettings, window, cx)
            })
            .ok();
    })
    .entry("Usage", None, move |window, cx| {
        usage_shell
            .update(cx, |shell, cx| {
                shell.open_usage(&crate::OpenUsage, window, cx)
            })
            .ok();
    })
}
