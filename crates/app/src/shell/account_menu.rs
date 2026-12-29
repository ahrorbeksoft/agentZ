//! The agentZ account in the title bar and the phone's header (`design/user-account`, topic
//! 6 D): the user's picture with a dot for how the sync stands, and its menu.

use gpui::{App, Entity, Hsla, SharedString, WeakEntity, Window};
use ui::{ContextMenu, prelude::*};
use util::ResultExt as _;

use super::Shell;
use crate::controls::avatar;
use crate::settings_page::sync_status_short;
use crate::user_account::{SyncStatus, UserAccountStore, sign_out_or_confirm};

/// The account, while the user is signed in to one.
pub(super) fn signed_in_account(cx: &App) -> Option<Entity<UserAccountStore>> {
    UserAccountStore::try_global(cx).filter(|account| account.read(cx).is_signed_in())
}

/// The session ended without the user signing out, so nothing syncs until they sign in again.
pub(super) fn is_session_expired(cx: &App) -> bool {
    UserAccountStore::try_global(cx)
        .is_some_and(|account| matches!(account.read(cx).status(), SyncStatus::SessionExpired(_)))
}

/// The user's picture, on a bar of the color `behind`.
pub(super) fn render_account_picture(
    account: &UserAccountStore,
    size: Pixels,
    behind: Hsla,
    cx: &App,
) -> AnyElement {
    let status = cx.theme().status();
    let dot = match account.status() {
        SyncStatus::Error(_) | SyncStatus::NeedsFirstSyncChoice(_) => status.warning,
        SyncStatus::Syncing => status.info,
        _ => status.created,
    };
    let picture = avatar(account.username().unwrap_or_default(), None, size, cx);
    with_dot(picture, dot, behind)
}

/// The person drawn while nobody is signed in, with a warning's dot once a session expired.
pub(super) fn render_signed_out_picture(picture: AnyElement, behind: Hsla, cx: &App) -> AnyElement {
    if is_session_expired(cx) {
        with_dot(picture, cx.theme().status().warning, behind)
    } else {
        picture
    }
}

fn with_dot(picture: AnyElement, color: Hsla, behind: Hsla) -> AnyElement {
    div()
        .relative()
        .child(picture)
        .child(
            div()
                .absolute()
                .bottom(px(-1.))
                .right(px(-1.))
                .size(px(7.))
                .rounded_full()
                .border_1()
                .border_color(behind)
                .bg(color),
        )
        .into_any_element()
}

/// The signed-in account's menu, with what a header adds before Sign Out.
pub(super) fn build_account_menu(
    account: &Entity<UserAccountStore>,
    shell: &WeakEntity<Shell>,
    add: impl FnOnce(ContextMenu) -> ContextMenu + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    let heading: SharedString = {
        let account = account.read(cx);
        format!(
            "@{} · {}",
            account.username().unwrap_or_default(),
            sync_status_short(account.status(), account.last_synced_at())
        )
        .into()
    };
    let (sync, sign_out) = (account.clone(), account.clone());
    let (settings, confirm) = (shell.clone(), shell.clone());
    ContextMenu::build(window, cx, move |menu, _, _| {
        let menu = menu
            .header(heading)
            .entry("Sync Now", None, move |_, cx| {
                sync.update(cx, |account, cx| account.sync_now(cx));
            })
            .entry("Account Settings…", None, move |window, cx| {
                settings
                    .update(cx, |shell, cx| shell.open_account_settings(window, cx))
                    .log_err();
            })
            .separator();
        add(menu).entry("Sign Out", None, move |window, cx| {
            if let Some(request) = sign_out_or_confirm(&sign_out, cx) {
                confirm
                    .update(cx, |shell, cx| {
                        shell.open_confirm_dialog(request, window, cx)
                    })
                    .log_err();
            }
        })
    })
}
