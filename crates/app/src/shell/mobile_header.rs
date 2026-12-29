//! The phone's headers (`design/phone`): the one over the list of threads
//! (project switcher, Usage and Settings), padded by the top safe-area inset so its background runs
//! under the status bar (topic 15 A). The pushed thread's header and the attention banner are in
//! `mobile_thread_header.rs`.

use gpui::{App, Context, Div, FontWeight, Stateful, Window};
use ui::rems_from_px;
use ui::{ButtonLike, PopoverMenu, prelude::*};

use super::Shell;
use crate::controls::ActionStyle;
use crate::project_info::render_project_icon;
use crate::project_switcher::ProjectSwitcher;
use crate::{NewThread, responsive};

/// The icon size the mocks draw the phone chrome's icons at (`top-nav-B`, `home-screen-A`).
pub(super) fn chrome_icon_size() -> ui::IconSize {
    ui::IconSize::Custom(rems_from_px(20_f32))
}

impl Shell {
    /// Over the list of threads: the project switcher, Usage and Settings, one tap each.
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
                    .child(
                        header_button("mobile-usage", "Usage", cx)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_usage(&crate::OpenUsage, window, cx)
                            }))
                            .child(
                                Icon::new(IconName::Gauge)
                                    .size(chrome_icon_size())
                                    .color(Color::Muted),
                            ),
                    )
                    .child(self.render_mobile_settings_button(cx)),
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

    /// Settings, whose first card is the account: its initial and how its sync goes while
    /// signed in, as the desktop's title bar has them, else the gear.
    fn render_mobile_settings_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let button = header_button("mobile-avatar", "Settings", cx).on_click(
            cx.listener(|this, _, window, cx| this.open_settings(&crate::OpenSettings, window, cx)),
        );
        let account = crate::user_account::UserAccountStore::try_global(cx)
            .filter(|store| store.read(cx).is_signed_in());
        let Some(account) = account else {
            return button
                .child(
                    Icon::new(IconName::Settings)
                        .size(chrome_icon_size())
                        .color(Color::Muted),
                )
                .into_any_element();
        };
        let account = account.read(cx);
        let username = account.username().unwrap_or("account").to_string();
        let status_colors = cx.theme().status();
        let dot_color = match account.status() {
            crate::user_account::SyncStatus::Error(_)
            | crate::user_account::SyncStatus::NeedsFirstSyncChoice(_) => status_colors.warning,
            crate::user_account::SyncStatus::Syncing => status_colors.info,
            _ => status_colors.created,
        };
        let colors = cx.theme().colors();
        button
            .child(
                div()
                    .relative()
                    .child(crate::controls::avatar(&username, None, px(30.), cx))
                    .child(
                        div()
                            .absolute()
                            .bottom(px(-1.))
                            .right(px(-1.))
                            .size(px(7.))
                            .rounded_full()
                            .border_1()
                            .border_color(colors.panel_background)
                            .bg(dot_color),
                    ),
            )
            .into_any_element()
    }
}

/// A button of the list's header, a finger's size round its icon.
fn header_button(id: &'static str, label: &'static str, cx: &App) -> Stateful<Div> {
    let pressed = cx.theme().colors().element_hover;
    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(gpui::Role::Button)
        .aria_label(label)
        .size(responsive::TOUCH_TARGET_MIN)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .active(move |style| style.bg(pressed))
}
