//! A paused account in Settings (design/upstream-features topic 10, from OpenUsage's Enabled
//! switch): its card's Enabled row, the Paused tag on its card and line, and what stands where
//! its limits were. Its usage isn't read while it's paused, so its last numbers aren't shown.

use agentz_protocol::accounts::{AccountChange, AccountId};
use gpui::{AnyElement, App, Context};
use ui::{Switch, ToggleState, prelude::*};
use util::ResultExt as _;

use super::account_entries::account_selector;
use super::accounts_tab::usage_cells;
use super::{AVATAR_SIZE, SettingsPage};

/// How faint a paused account's avatar and name are.
pub(super) const PAUSED_OPACITY: f32 = 0.55;

impl SettingsPage {
    /// The card's Enabled row: off pauses the account, on reads its usage again.
    pub(super) fn render_enabled(
        &self,
        account: AccountId,
        paused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = format!("account-enabled-{}", account_selector(Some(account)));
        let page = cx.weak_entity();
        h_flex()
            .pl(px(16.) + AVATAR_SIZE + px(12.))
            .pr_4()
            .py(px(4.))
            .gap_6()
            .justify_between()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(Label::new("Enabled").size(LabelSize::Small))
                    .child(
                        Label::new(
                            "Off: its login and settings are kept, its usage isn't read, and new \
                             threads don't use it.",
                        )
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .debug_selector({
                        let id = id.clone();
                        move || id
                    })
                    .child(
                        Switch::new(SharedString::from(id), (!paused).into()).on_click(
                            move |state, _, cx| {
                                let paused = *state != ToggleState::Selected;
                                page.update(cx, |page, cx| {
                                    page.update_account(
                                        Some(account),
                                        AccountChange::SetPaused(paused),
                                        cx,
                                    )
                                })
                                .log_err();
                            },
                        ),
                    ),
            )
            .into_any_element()
    }
}

/// The Paused tag beside a paused account's name, as its other tags.
pub(super) fn paused_tag(selector: &str, cx: &App) -> AnyElement {
    let selector = format!("account-tag-paused-{selector}");
    h_flex()
        .debug_selector(move || selector)
        .flex_none()
        .gap_0p5()
        .px_1p5()
        .rounded(px(4.))
        .bg(cx.theme().colors().element_hover)
        .child(
            Icon::new(IconName::DebugPause)
                .size(IconSize::XSmall)
                .color(Color::Muted),
        )
        .child(
            Label::new("Paused")
                .size(LabelSize::XSmall)
                .color(Color::Muted),
        )
        .into_any_element()
}

/// Where a paused account's card shows its limits.
pub(super) fn render_paused_limits(selector: &str) -> AnyElement {
    let selector = format!("account-paused-{selector}");
    div()
        .debug_selector(move || selector)
        .pl(px(16.) + AVATAR_SIZE + px(12.))
        .pr_4()
        .pb(px(14.))
        .child(
            Label::new("Its usage isn't read while it's paused.")
                .size(LabelSize::Small)
                .color(Color::Placeholder),
        )
        .into_any_element()
}

/// Where a paused account's line has its limit cells, across all of them.
pub(super) fn render_paused_cells(width: Pixels, min_width: Pixels) -> AnyElement {
    usage_cells(width, min_width)
        .flex()
        .justify_end()
        .child(
            Label::new("Not read while paused")
                .size(LabelSize::XSmall)
                .color(Color::Placeholder),
        )
        .into_any_element()
}
