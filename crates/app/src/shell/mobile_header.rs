//! The phone's headers (`design/mobile-view`, topic 3 B): the one over the list of threads
//! (project switcher, New, avatar), padded by the top safe-area inset so its background runs
//! under the status bar (topic 15 A). The pushed thread's header and the attention banner are in
//! `mobile_thread_header.rs`.

use gpui::{App, Context, Entity, FontWeight, MouseButton, WeakEntity, Window};
use ui::rems_from_px;
use ui::{ButtonLike, ContextMenu, PopoverMenu, prelude::*};

use super::Shell;
use super::account_menu::{
    build_account_menu, is_session_expired, render_account_picture, render_signed_out_picture,
    signed_in_account,
};
use crate::project_info::render_project_icon;
use crate::project_switcher::ProjectSwitcher;
use crate::user_account::UserAccountStore;
use crate::user_account_modal::UserAccountModalMode;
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

        // The hit area is the Apple HIG's 44 px though the mock's touch target reads smaller
        // (topic 16 D).
        let new_button = div()
            .id("mobile-new-button")
            .debug_selector(|| "mobile-new-button".into())
            .size(responsive::TOUCH_TARGET_MIN)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|style| style.bg(colors.element_hover))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(NewThread), cx))
            .child(
                Icon::new(IconName::Plus)
                    .size(chrome_icon_size())
                    .color(Color::Muted),
            );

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
                    .child(new_button)
                    .child(self.render_mobile_avatar(cx)),
            )
            .into_any_element()
    }

    /// The phone avatar (`top-nav-B`): the desktop avatar's initial circle and sync dot at
    /// phone size. Its menu carries what the phone's header has no room for — Settings and
    /// Usage — beside the account's own entries.
    fn render_mobile_avatar(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let behind = colors.panel_background;
        let shell = cx.entity().downgrade();
        let account = signed_in_account(cx);
        let picture = match &account {
            Some(account) => render_account_picture(account.read(cx), px(30.), behind, cx),
            None => {
                let person = div()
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
                    )
                    .into_any_element();
                render_signed_out_picture(person, behind, cx)
            }
        };
        div()
            .debug_selector(|| "mobile-avatar".into())
            .flex_none()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                PopoverMenu::new("mobile-avatar-popover")
                    .menu(move |window, cx| {
                        let own_entries = {
                            let shell = shell.clone();
                            move |menu| settings_and_usage(menu, &shell)
                        };
                        Some(match &account {
                            Some(account) => build_account_menu(
                                account,
                                &shell,
                                move |menu| own_entries(menu).separator(),
                                window,
                                cx,
                            ),
                            None => build_signed_out_menu(&shell, own_entries, window, cx),
                        })
                    })
                    .trigger(avatar_button().child(picture))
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

/// Sign In and the phone's own entries. A phone shows no tooltips, so an expired session is
/// said here.
fn build_signed_out_menu(
    shell: &WeakEntity<Shell>,
    own_entries: impl FnOnce(ContextMenu) -> ContextMenu + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    let has_account = UserAccountStore::try_global(cx).is_some();
    let expired = is_session_expired(cx);
    let shell = shell.clone();
    ContextMenu::build(window, cx, move |menu, _, _| {
        let menu = menu
            .when(expired, |menu| menu.header("Session expired"))
            .when(has_account, |menu| {
                menu.entry("Sign In…", None, move |window, cx| {
                    shell
                        .update(cx, |shell, cx| {
                            shell.open_user_account_modal(UserAccountModalMode::SignIn, window, cx)
                        })
                        .ok();
                })
                .separator()
            });
        own_entries(menu)
    })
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
