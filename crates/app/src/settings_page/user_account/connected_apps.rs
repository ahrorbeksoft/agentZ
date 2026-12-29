//! Settings › Account › Connected apps: the address apps are given, and the apps the user let
//! use agentZ through the account, each with what it may do and Remove. Shown once the
//! account's server lets apps in.

use gpui::{AnyElement, ClipboardItem, Context, Entity};
use ui::{Tooltip, prelude::*};

use super::super::rows::{
    render_row_description, render_row_title, render_section, render_section_with_actions,
    row_button,
};
use super::super::{SettingsPage, SettingsPageEvent};
use super::unix_seconds_ago;
use crate::controls::{error_line, icon_tile};
use crate::user_account::{ConnectedApp, UserAccountStore};

/// What agentZ calls an app on the user's own computer in place of a website.
const ON_A_COMPUTER: &str = "localhost";

/// What the address's words keep beside it before it goes under them.
const ADDRESS_WORDS_WIDTH: Pixels = px(180.);

impl SettingsPage {
    pub(super) fn render_connected_apps(
        &self,
        store: &Entity<UserAccountStore>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let account = store.read(cx);
        let error = account.connected_apps_error().map(str::to_string);
        let Some(connected) = account.connected_apps() else {
            let error = error?;
            return Some(render_section(
                "Connected apps",
                vec![
                    error_line(error)
                        .debug_selector(|| "connected-apps-error".into())
                        .px_4()
                        .py_3()
                        .into_any_element(),
                ],
                cx,
            ));
        };
        let address = connected.address.clone();
        let apps = connected.apps.clone();
        let copied = address.clone();
        // On a phone the address goes under its words, which it would squeeze beside them.
        let mut rows = vec![
            h_flex()
                .px_4()
                .py_3()
                .gap_x_4()
                .gap_y_1()
                .flex_wrap()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(ADDRESS_WORDS_WIDTH)
                        .child(render_row_title("Address"))
                        .child(render_row_description(
                            "The same for every app and all your machines.",
                        )),
                )
                .child(
                    h_flex()
                        .max_w_full()
                        .min_w_0()
                        .gap_1()
                        .child(
                            Label::new(address)
                                .size(LabelSize::Small)
                                .buffer_font(cx)
                                .truncate(),
                        )
                        .child(
                            div().debug_selector(|| "connected-apps-copy".into()).child(
                                IconButton::new("connected-apps-copy", IconName::Copy)
                                    .icon_size(IconSize::Small)
                                    .tooltip(Tooltip::text("Copy Address"))
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copied.clone(),
                                        ))
                                    }),
                            ),
                        ),
                )
                .into_any_element(),
        ];
        if apps.is_empty() {
            rows.push(
                div()
                    .debug_selector(|| "connected-apps-empty".into())
                    .px_4()
                    .py_3()
                    .child(render_row_description(
                        "No apps connected. Claude Code, Codex, claude.ai and ChatGPT can use your \
                         threads.",
                    ))
                    .into_any_element(),
            );
        }
        rows.extend(
            apps.into_iter()
                .enumerate()
                .map(|(index, app)| render_app(store, index, app, cx)),
        );
        let section = render_section_with_actions(
            "Connected apps",
            rows,
            div()
                .debug_selector(|| "connect-an-app".into())
                .child(
                    Button::new("connect-an-app", "Connect an App…")
                        .style(ButtonStyle::Subtle)
                        .label_size(LabelSize::Small)
                        .color(Color::Muted)
                        .start_icon(
                            Icon::new(IconName::Plus)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .on_click(
                            cx.listener(|_, _, _, cx| cx.emit(SettingsPageEvent::ConnectApp)),
                        ),
                )
                .into_any_element(),
            cx,
        );
        Some(
            v_flex()
                .gap_2()
                .child(section)
                .children(error.map(|error| {
                    error_line(error).debug_selector(|| "connected-apps-error".into())
                }))
                .into_any_element(),
        )
    }
}

fn render_app(
    store: &Entity<UserAccountStore>,
    index: usize,
    app: ConnectedApp,
    cx: &App,
) -> AnyElement {
    let (icon, place) = match app.goes_to.as_str() {
        ON_A_COMPUTER => (IconName::Terminal, "on a computer".to_string()),
        host => (IconName::Cloud, host.to_string()),
    };
    let details = app_details(&app);
    let store = store.clone();
    h_flex()
        .debug_selector(move || format!("connected-app-{index}"))
        .px_4()
        .py_3()
        .gap_3()
        .child(icon_tile(
            Icon::new(icon).size(IconSize::Small).color(Color::Muted),
            px(28.),
            cx,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    h_flex()
                        .min_w_0()
                        .gap_x_1()
                        .flex_wrap()
                        .child(
                            div()
                                .min_w_0()
                                .max_w_full()
                                .child(render_row_title(app.name).truncate()),
                        )
                        .child(
                            div().flex_none().child(
                                Label::new(format!("· {place}"))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                            ),
                        ),
                )
                .child(render_row_description(details)),
        )
        .child(
            div()
                .flex_none()
                .debug_selector(move || format!("remove-connected-app-{index}"))
                .child(
                    row_button(("remove-connected-app", index), "Remove").on_click(
                        move |_, _, cx| {
                            store.update(cx, |store, cx| {
                                store.remove_connected_app(app.id.clone(), cx)
                            });
                        },
                    ),
                ),
        )
        .into_any_element()
}

/// What the app may do, when and where it was allowed, and when it last used which machine.
pub(super) fn app_details(app: &ConnectedApp) -> String {
    let used = match (app.last_used_at, &app.last_machine) {
        (Some(at), Some(machine)) => format!("Used {} on {machine}", unix_seconds_ago(at)),
        (Some(at), None) => format!("Used {}", unix_seconds_ago(at)),
        (None, _) => "Not used yet".to_string(),
    };
    format!(
        "{} · Allowed {} from {} · {used}",
        app.access,
        unix_seconds_ago(app.created_at),
        app.allowed_on
    )
}
