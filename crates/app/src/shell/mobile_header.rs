//! The phone's headers (`design/mobile-view`, topic 3 B): the two-row header over the Agents
//! list and Workspaces (project switcher, New, avatar; the Threads | Workspaces switch) and the
//! pushed thread's header (Back, the title with where it runs, the thread's menu). Each is
//! padded by the top safe-area inset, so its background runs under the status bar (topic 15 A).
//! The slim attention banner for other threads waiting on the user (topic 11 A) goes under
//! either header.

use gpui::{App, Context, ElementId, Focusable as _, FontWeight, MouseButton, WeakEntity, Window};
use ui::rems_from_px;
use ui::{ButtonLike, ContextMenu, PopoverMenu, prelude::*};

use super::{MainView, Shell};
use crate::machines::ThreadKey;
use crate::project_info::render_project_icon;
use crate::project_switcher::ProjectSwitcher;
use crate::sidebar::status_color;
use crate::{NewThread, responsive};

/// The icon size the mocks draw the phone chrome's icons at (`top-nav-B`, `home-screen-A`).
fn chrome_icon_size() -> ui::IconSize {
    ui::IconSize::Custom(rems_from_px(20_f32))
}

impl Shell {
    /// The banner naming another thread waiting on the user, which opens it. Drawn under both
    /// phone headers, so it's there in the list and inside a thread alike.
    pub(super) fn render_mobile_attention_banner(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (key, text) = self.other_waiting_thread(cx)?;
        let warn = cx.theme().status().warning;
        Some(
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
                .into_any_element(),
        )
    }

    /// Row one of the two-row header (`top-nav-B`): the project switcher, New and the avatar.
    /// Row two is the Threads | Workspaces switch, full width. Settings leaves the row for the
    /// avatar's menu: at phone width every chrome button costs the list's width.
    pub(super) fn render_mobile_two_row_header(&self, cx: &mut Context<Self>) -> AnyElement {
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
                        .h(px(36.))
                        .px_2()
                        .gap_1p5()
                        .items_center()
                        .rounded(px(10.))
                        .child(scope_icon)
                        .child(
                            Label::new(scope_label)
                                .size(LabelSize::Custom(rems_from_px(16_f32)))
                                .weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        )
                        .child(
                            Icon::new(IconName::ChevronDown)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        ),
                ),
            )
            .anchor(gpui::Anchor::TopLeft)
            .offset(gpui::point(px(0.), px(4.)));

        // New: a thread in Agents, a workspace in Workspaces. The hit area is the Apple HIG's
        // 44 px though the mock's touch target reads smaller (topic 16 D).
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
            .on_click(cx.listener(|this, _, window, cx| match this.view {
                MainView::Agents => {
                    window.dispatch_action(Box::new(NewThread), cx);
                }
                MainView::Workspaces => {
                    let focus = this.spaces_view.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                    window.dispatch_action(Box::new(crate::spaces_view::NewWorkspace), cx);
                }
            }))
            .child(
                Icon::new(IconName::Plus)
                    .size(chrome_icon_size())
                    .color(Color::Default),
            );

        let view = self.view;
        let segment = |label: &'static str, segment_view: MainView, selector: &'static str| {
            let shell = shell.clone();
            let selected = view == segment_view;
            // The selected side's fill is the desktop switch's: Zed's ToggleButtonGroup tints
            // it with the accent (`design/theme-colors`, topic 3).
            let fill = cx.theme().status().info_background;
            div()
                .id(ElementId::Name(selector.into()))
                .debug_selector(move || selector.into())
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .when(selected, |segment| segment.bg(fill))
                .child(
                    Label::new(label)
                        .size(LabelSize::Custom(rems_from_px(14_f32)))
                        .weight(if selected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .color(if selected {
                            Color::Accent
                        } else {
                            Color::Muted
                        }),
                )
                .on_click(move |_, window, cx| {
                    shell
                        .update(cx, |shell, cx| shell.set_view(segment_view, window, cx))
                        .ok();
                })
                .into_any_element()
        };
        let segmented = h_flex()
            .w_full()
            .h(px(34.))
            .rounded(px(9.))
            .bg(colors.editor_background)
            .border_1()
            .border_color(border)
            .p(px(2.))
            .child(segment("Threads", MainView::Agents, "mobile-tab-agents"))
            .child(segment(
                "Workspaces",
                MainView::Workspaces,
                "mobile-tab-workspaces",
            ));

        v_flex()
            .id("mobile-two-row-header")
            .debug_selector(|| "mobile-two-row-header".into())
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
                    .child(switcher)
                    .child(div().flex_1().min_w_0())
                    .child(new_button)
                    .child(self.render_mobile_avatar(cx)),
            )
            .child(div().w_full().px_4().pt_1p5().pb_2p5().child(segmented))
            .into_any_element()
    }

    /// The pushed thread's header (`home-screen-A`): Back in the accent colour, the title with
    /// where it runs under it, and the thread's menu. No avatar: the list owns it.
    pub(super) fn render_mobile_thread_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let insets = responsive::SafeAreaInsets::current();
        let key = self.active_thread;
        let title = key
            .and_then(|key| self.thread(key, cx))
            .map(|thread| thread.title)
            .unwrap_or_else(|| "Thread".into());

        let subtitle = key.and_then(|key| self.thread_subtitle(key, cx));
        let status = key.and_then(|key| {
            self.machines
                .read(cx)
                .projects(key.machine, cx)
                .and_then(|store| store.read(cx).thread_status(key.thread))
        });
        let dot = status.map(|status| {
            div()
                .flex_none()
                .size(px(6.))
                .rounded_full()
                .bg(status_color(status).color(cx))
                .into_any_element()
        });

        let shell = cx.entity().downgrade();
        let has_diff = self.diff_panel.is_some();
        let menu = PopoverMenu::new("mobile-thread-menu")
            .menu(move |window, cx| {
                let shell = shell.clone();
                Some(ContextMenu::build(window, cx, move |menu, _, _| {
                    let diff_shell = shell.clone();
                    let archive_shell = shell.clone();
                    menu.entry(
                        if has_diff {
                            "Hide Changes"
                        } else {
                            "Show Changes"
                        },
                        None,
                        move |window, cx| {
                            diff_shell
                                .update(cx, |shell, cx| {
                                    shell.toggle_diff(&crate::ToggleDiff, window, cx)
                                })
                                .ok();
                        },
                    )
                    .separator()
                    .entry("Archive", None, move |_, cx| {
                        archive_shell
                            .update(cx, |shell, cx| {
                                if let Some(key) = shell.active_thread
                                    && let Some(store) =
                                        shell.machines.read(cx).projects(key.machine, cx)
                                {
                                    store.update(cx, |store, cx| {
                                        store.archive_thread(key.thread, cx)
                                    });
                                }
                            })
                            .ok();
                    })
                }))
            })
            .trigger(
                ButtonLike::new("mobile-thread-more").child(
                    div()
                        .debug_selector(|| "mobile-thread-more".into())
                        .size(responsive::TOUCH_TARGET_MIN)
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .child(
                            Icon::new(IconName::Ellipsis)
                                .size(chrome_icon_size())
                                .color(Color::Default),
                        ),
                ),
            )
            .anchor(gpui::Anchor::TopRight)
            .offset(gpui::point(px(0.), px(4.)));

        h_flex()
            .id("mobile-thread-header")
            .debug_selector(|| "mobile-thread-header".into())
            .flex_none()
            .w_full()
            .pt(insets.top)
            .h(insets.top + px(52.))
            .px_2()
            .gap_1()
            .items_center()
            .bg(colors.panel_background)
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .id("mobile-back-button")
                    .debug_selector(|| "mobile-back-button".into())
                    .size(responsive::TOUCH_TARGET_MIN)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|style| style.bg(colors.element_hover))
                    .on_click(cx.listener(|this, _, window, cx| this.mobile_go_back(window, cx)))
                    .child(
                        Icon::new(IconName::ChevronLeft)
                            .size(chrome_icon_size())
                            .color(Color::Accent),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .px_1()
                    .child(
                        div().w_full().overflow_hidden().child(
                            Label::new(title)
                                .size(LabelSize::Custom(rems_from_px(16_f32)))
                                .weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        ),
                    )
                    .when_some(subtitle, |column, subtitle| {
                        column.child(
                            h_flex()
                                .w_full()
                                .overflow_hidden()
                                .items_center()
                                .gap_1p5()
                                .children(dot)
                                .child(
                                    Label::new(subtitle)
                                        .size(LabelSize::Custom(rems_from_px(11_f32)))
                                        .color(Color::Muted)
                                        .truncate(),
                                ),
                        )
                    }),
            )
            .child(menu)
            .into_any_element()
    }

    /// "<agent> · <project> · <machine>" for the thread header's second line, dropping what a
    /// thread doesn't have; a chat's project is Chat. The machine always names itself, as the
    /// sidebar's cards name theirs.
    fn thread_subtitle(&self, key: ThreadKey, cx: &App) -> Option<SharedString> {
        let thread = self.thread(key, cx)?;
        let machines = self.machines.read(cx);
        let mut parts: Vec<String> = Vec::new();
        if let Some(agent_id) = &thread.agent_id {
            let name = machines.client(key.machine, cx).and_then(|client| {
                client
                    .read(cx)
                    .registry()
                    .read(cx)
                    .agent(&agentz_protocol::agents::AgentId::new(agent_id.clone()))
                    .map(|agent| agent.name().to_string())
            });
            if let Some(name) = name {
                parts.push(name);
            }
        }
        if thread.is_chat() {
            parts.push("Chat".to_string());
        } else if let Some(project_id) = machines.thread_project(key.machine, &thread, cx) {
            let label = machines
                .projects(key.machine, cx)
                .and_then(|store| store.read(cx).project(project_id))
                .map(|project| machines.project_label(key.machine, project, cx).to_string());
            if let Some(label) = label {
                parts.push(label);
            }
        }
        parts.push(machines.label(key.machine, cx).to_string());
        Some(parts.join(" · ").into())
    }

    /// The phone avatar (`top-nav-B`): the desktop avatar's initial circle and sync dot at
    /// phone size. Its menu carries what the phone's header has no room for — Settings and
    /// Usage — beside the account's own entries.
    fn render_mobile_avatar(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let panel_background = colors.panel_background;
        let shell = cx.entity().downgrade();

        let trigger_person = || {
            ButtonLike::new("mobile-avatar-trigger").child(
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
        let accent = status_colors.info;
        let menu_store = store.clone();
        let menu_header: SharedString = format!("@{username} · {status_label}").into();

        div()
            .debug_selector(|| "mobile-avatar".into())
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
                            settings_and_usage(menu, &shell).separator().entry(
                                "Sign Out",
                                None,
                                move |_, cx| {
                                    sign_out_store.update(cx, |store, cx| store.sign_out(cx));
                                },
                            )
                        }))
                    })
                    .trigger(
                        ButtonLike::new("mobile-avatar-trigger").child(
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
