//! What signing out and a session's end do to the browser's data on the web
//! (`browser_data.rs`), and how a tab hears of other tabs' sign-ins and deletes. The desktop app
//! keeps its data as it is. A browser signed in without Remember me only reads the account.

use gpui::Context;
#[cfg(target_family = "wasm")]
use gpui::Task;

use super::{
    StoredAccountSession, SyncStatus, UserAccountStore, VaultPayload, decrypt_remote_vault,
};

/// Once the server has ended the session: with Delete local data, everything agentZ keeps in
/// this browser goes and the page reloads. A tab that kept the account in memory reloads
/// either way, back to what the browser had before signing in.
#[cfg(target_family = "wasm")]
pub(super) async fn after_sign_out(delete_local_data: bool) {
    if delete_local_data {
        crate::web_storage::delete_local_data_and_reload(true);
    } else if !crate::web_storage::is_remembered()
        && let Some(window) = web_sys::window()
        && let Err(error) = window.location().replace("/")
    {
        log::error!("reloading after signing out: {error:?}");
    }
}

#[cfg(not(target_family = "wasm"))]
pub(super) async fn after_sign_out(_delete_local_data: bool) {}

/// The account ended this browser's session (from another device's End, or a password
/// change): the browser then keeps nothing of it, its machines' tokens included, as Delete
/// local data does.
#[cfg(target_family = "wasm")]
pub(super) fn session_ended(cx: &mut Context<UserAccountStore>) {
    // After this update, so nothing the store writes as it ends lands in the browser.
    cx.defer(|_| crate::web_storage::delete_local_data_and_reload(true));
}

#[cfg(not(target_family = "wasm"))]
pub(super) fn session_ended(_cx: &mut Context<UserAccountStore>) {}

/// Follows other tabs: a sign-in or sign-out there (the session's key changing), and Delete
/// local data there, which this tab does too.
#[cfg(target_family = "wasm")]
pub(super) fn watch_storage(cx: &mut Context<UserAccountStore>) -> Option<Task<()>> {
    use futures::StreamExt as _;
    use wasm_bindgen::JsCast as _;
    use wasm_bindgen::closure::Closure;

    use crate::browser_data::DELETING_KEY;

    enum Heard {
        Session,
        Deleting,
    }

    let window = web_sys::window()?;
    let session_key = crate::storage::storage_key(&super::session_path());
    let (sender, mut heard) = futures::channel::mpsc::unbounded::<Heard>();
    let on_storage =
        Closure::<dyn FnMut(web_sys::StorageEvent)>::new(move |event: web_sys::StorageEvent| {
            let key = event.key();
            if key.as_deref() == Some(DELETING_KEY) {
                if event.new_value().is_some() {
                    sender.unbounded_send(Heard::Deleting).ok();
                }
            } else if key.is_none() || key.as_deref() == Some(session_key.as_str()) {
                sender.unbounded_send(Heard::Session).ok();
            }
        });
    if let Err(error) =
        window.add_event_listener_with_callback("storage", on_storage.as_ref().unchecked_ref())
    {
        log::warn!("failed to watch browser account session storage: {error:?}");
        return None;
    }
    // Kept for the lifetime of the browser tab.
    on_storage.forget();

    Some(cx.spawn(async move |this, cx| {
        while let Some(event) = heard.next().await {
            match event {
                Heard::Deleting => {
                    crate::web_storage::delete_local_data_and_reload(false);
                    break;
                }
                Heard::Session => {
                    if this
                        .update(cx, |this, cx| {
                            this.apply_external_session(super::load_session(), cx);
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    }))
}

/// Sign Out from Settings or the account menu: the web asks first, offering Delete local data,
/// with the request this returns for the caller to show; the desktop app signs out at once, as
/// it always has, and this returns `None`.
pub(crate) fn sign_out_or_confirm(
    store: &gpui::Entity<UserAccountStore>,
    cx: &mut gpui::App,
) -> Option<crate::confirm_dialog::ConfirmRequest> {
    if cfg!(target_family = "wasm") {
        Some(sign_out_confirmation(store))
    } else {
        store.update(cx, |store, cx| store.sign_out(cx));
        None
    }
}

pub(crate) fn sign_out_confirmation(
    store: &gpui::Entity<UserAccountStore>,
) -> crate::confirm_dialog::ConfirmRequest {
    let store = store.clone();
    crate::confirm_dialog::ConfirmRequest::agentz_sign_out(move |delete_local_data, _, cx| {
        store.update(cx, |store, cx| store.sign_out_and(delete_local_data, cx));
    })
}

impl UserAccountStore {
    /// Signed in without Remember me, on a browser that may be anyone's: it takes the cloud's
    /// setup but never changes it (settings, machine removals), nor turns on Cloud Relay by
    /// itself. The account's Worker refuses such a session's changes too.
    pub(crate) fn is_read_only(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| !session.remembered)
    }

    /// [`Self::sync_now`] for a session that only reads: the cloud's vault, applied as it is.
    pub(super) fn pull_only(
        &mut self,
        session: StoredAccountSession,
        vault_key: [u8; 32],
        cx: &mut Context<Self>,
    ) {
        self.status = SyncStatus::Syncing;
        cx.notify();
        let api = self.api.clone();
        cx.spawn(async move |this, cx| {
            let outcome: anyhow::Result<(u64, i64, Option<VaultPayload>)> = async {
                let remote = api.get_vault(&session.session_token).await?;
                let vault = if remote.revision > session.last_revision
                    || this.read_with(cx, |this, _| this.last_remote_vault.is_none())?
                {
                    decrypt_remote_vault(&vault_key, &remote).await?
                } else {
                    None
                };
                Ok((
                    remote.revision,
                    remote.updated_at.unwrap_or_else(super::unix_now),
                    vault,
                ))
            }
            .await;
            this.update(cx, |this, cx| {
                this.finish_sync(&session.session_token, outcome, None, cx);
            })
            .ok();
        })
        .detach();
    }
}
