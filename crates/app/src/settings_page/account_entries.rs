//! An account as menus show it (its avatar, name and last read), used by the settings page,
//! the sidebar, the agent view and the usage views alike.

use agentz_protocol::accounts::{AccountId, AgentAccounts, LimitResets, LimitWindow};
use gpui::{AnyElement, App};
use ui::prelude::*;

use super::MENU_AVATAR_SIZE;
use crate::controls::{account_badge, account_color, avatar};
use crate::theme_colors::words_on;

/// What a login method logs in with, from its name: "Log in with Google" gives "Google", "Use an
/// API key" "an API key", "API Key" stays, and a bare "Log In" gives nothing.
pub(super) fn login_method_subject(method: &str) -> Option<String> {
    let trimmed = method.trim();
    let lower = trimmed.to_lowercase();
    for prefix in [
        "log in with ",
        "login with ",
        "sign in with ",
        "signin with ",
        "use ",
    ] {
        if lower.starts_with(prefix) {
            return Some(trimmed[prefix.len()..].trim().to_string())
                .filter(|rest| !rest.is_empty());
        }
    }
    let is_bare = ["log in", "login", "sign in", "signin"].contains(&lower.as_str());
    (!is_bare && !trimmed.is_empty()).then(|| trimmed.to_string())
}

/// An account as the account menus show it.
#[derive(Clone)]
pub(crate) struct AccountEntry {
    pub(crate) account: Option<AccountId>,
    pub(crate) name: SharedString,
    /// Whether `name` is the account's own (an email, or Rename's), for its avatar's initial.
    pub(crate) is_named: bool,
    pub(crate) color: Option<String>,
    /// From its last read.
    pub(crate) plan: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) windows: Vec<LimitWindow>,
    pub(crate) limit_resets: Option<LimitResets>,
    /// Found logged out when last checked.
    pub(crate) is_logged_out: bool,
    /// Its Enabled is off: nothing new picks it, and its usage isn't read.
    pub(crate) is_paused: bool,
}

/// The listed accounts, for the menus that pick one.
pub(crate) fn account_entries(accounts: &AgentAccounts) -> Vec<AccountEntry> {
    accounts
        .listed()
        .into_iter()
        .map(|account| account_entry(accounts, account))
        .collect()
}

/// Any of the agent's accounts, listed or not, `None` being the agent's own login, which
/// threads from before agentZ kept every login ran on.
pub(crate) fn account_entry(accounts: &AgentAccounts, account: Option<AccountId>) -> AccountEntry {
    let name = accounts.name(account);
    let fallback = match account {
        None => "External".to_string(),
        // An API key's account has no email, and goes by its login method.
        Some(id) => accounts
            .account(id)
            .and_then(|account| account.settings.login_method.as_deref())
            .and_then(login_method_subject)
            .unwrap_or_else(|| "New account".to_string()),
    };
    let status = accounts.status(account).map(|read| &read.status);
    let logged_in = accounts.logged_in(account);
    AccountEntry {
        account,
        is_named: name.is_some(),
        name: name.unwrap_or(fallback).into(),
        color: accounts
            .choices(account)
            .and_then(|choices| choices.color.clone()),
        plan: status.and_then(|status| status.plan.clone()),
        email: status.and_then(|status| status.email.clone()),
        windows: status
            .map(|status| status.windows.clone())
            .unwrap_or_default(),
        limit_resets: status.and_then(|status| status.limit_resets),
        is_logged_out: logged_in == Some(false),
        is_paused: accounts.is_paused(account),
    }
}

/// How an account's elements are named in tests: by its id, or "external".
pub(crate) fn account_selector(account: Option<AccountId>) -> String {
    account.map_or_else(|| "external".to_string(), |id| id.to_string())
}

pub(crate) fn render_entry_avatar(entry: &AccountEntry, size: Pixels, cx: &App) -> AnyElement {
    if entry.is_named {
        let color = entry
            .color
            .as_deref()
            .and_then(|hex| account_color(hex, cx));
        avatar(&entry.name, color, size, cx)
    } else {
        account_badge(size, cx)
    }
}

/// An account in a menu: its avatar and name, and a check when it's the one chosen.
pub(crate) fn render_account_entry(entry: &AccountEntry, is_current: bool, cx: &App) -> AnyElement {
    h_flex()
        .w_full()
        .gap_1p5()
        .child(render_entry_avatar(entry, MENU_AVATAR_SIZE, cx))
        .child(crate::privacy::blur_if_email(
            format!("account-menu-{:?}-{}", entry.account, entry.name),
            &entry.name,
            Label::new(entry.name.clone()).truncate(),
            cx,
        ))
        .child(div().flex_1().min_w(px(16.)))
        .when(is_current, |row| {
            row.child(
                Icon::new(IconName::Check)
                    .size(IconSize::Small)
                    .color(Color::Accent),
            )
        })
        .into_any_element()
}

/// A small tag beside an account's name, "External" or "Default", or a route's.
pub(super) fn account_tag(label: impl Into<SharedString>, color: Color, cx: &App) -> gpui::Div {
    let fill = cx.theme().colors().element_hover;
    let words = words_on(color.color(cx), fill, cx);
    div().flex_none().px_1p5().rounded(px(4.)).bg(fill).child(
        Label::new(label)
            .size(LabelSize::XSmall)
            .color(Color::Custom(words)),
    )
}
