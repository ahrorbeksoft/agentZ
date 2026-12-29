//! What signing out and a session's end do to the browser's data on the web
//! (`browser_data.rs`), and how a tab hears of other tabs' sign-ins, deletes and settings. The
//! desktop app keeps its data as it is. A browser signed in without Remember me only reads the account.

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

/// Follows other tabs: a sign-in or sign-out there (the session's key changing), Delete local
/// data there, which this tab does too, and the settings changed there. They're handled in the
/// order they came: a sign-out clears the account's machines after its session, and a tab
/// still signed in would take that for the user removing them.
#[cfg(target_family = "wasm")]
pub(super) fn watch_storage(cx: &mut Context<UserAccountStore>) -> Option<Task<()>> {
    use futures::StreamExt as _;
    use wasm_bindgen::JsCast as _;
    use wasm_bindgen::closure::Closure;

    use crate::browser_data::DELETING_KEY;

    enum Heard {
        Session,
        Settings,
        Deleting,
    }

    let window = web_sys::window()?;
    let session_key = crate::storage::storage_key(&super::session_path());
    let settings_key = crate::storage::storage_key(&paths::settings_file());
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
            } else if key.as_deref() == Some(settings_key.as_str()) {
                sender.unbounded_send(Heard::Settings).ok();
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
                Heard::Settings => {
                    if this
                        .update(cx, |this, cx| this.follow_settings(cx))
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
    /// Takes over the settings another tab saved. That tab tells the account of them, and of a
    /// machine removed there, so this one doesn't.
    #[cfg(any(target_family = "wasm", test))]
    fn follow_settings(&mut self, cx: &mut Context<Self>) {
        let Some(settings) = super::AppSettingsStore::try_global(cx) else {
            return;
        };
        self.applying_remote = true;
        settings.update(cx, |settings, cx| settings.follow_other_tabs(cx));
        // The settings' observer runs once this update is over, before what's deferred here.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            this.update(cx, |this, _| this.applying_remote = false).ok();
        });
    }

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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use gpui::{AppContext as _, TestAppContext};
    use http_client::FakeHttpClient;

    use super::super::{
        AccountApi, AppSettingsStore, StoredAccountSession, SyncCategories, UserAccountStore,
    };
    use crate::app_settings::AppSettings;

    /// A machine that's gone from the settings another tab saved is that tab's to tell the
    /// account of: this one neither marks it as removed nor syncs. One removed here still is.
    #[gpui::test]
    fn another_tabs_settings_arent_told_to_the_account(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().expect("a temporary folder");
        let path = folder.path().join("settings.json");
        let settings = cx.update(|cx| {
            crate::init_for_test(cx);
            AppSettingsStore::global(cx)
        });
        let add_machine = |settings: &mut AppSettings| {
            settings.add_machine("devbox1".into(), "root@devbox1".into());
        };
        settings.update(cx, |store, cx| {
            store.share_for_test(path.clone());
            store.update(add_machine, cx);
        });
        let account = cx.new(|cx| {
            let api = AccountApi::with_base_url(
                FakeHttpClient::with_404_response(),
                "https://agent.1lc.uz",
            );
            let mut account = UserAccountStore::new(api, false, cx);
            account.session = Some(StoredAccountSession {
                user_id: "u1".into(),
                username: "alice".into(),
                session_id: "s1".into(),
                session_token: "token-1".into(),
                vault_key_b64: String::new(),
                last_revision: 1,
                last_synced_at: None,
                categories: SyncCategories::default(),
                removed_machines: BTreeMap::new(),
                remembered: true,
            });
            account
        });
        let removed = |cx: &mut TestAppContext| -> Vec<String> {
            account.read_with(cx, |account, _| {
                let session = account.session.as_ref().expect("the session");
                session.removed_machines.keys().cloned().collect()
            })
        };

        let other_tab = serde_json::to_vec(&AppSettings::default()).expect("the settings");
        std::fs::write(&path, other_tab).expect("writes the settings");
        account.update(cx, |account, cx| account.follow_settings(cx));
        cx.run_until_parked();
        assert!(settings.read_with(cx, |store, _| store.settings().machines.is_empty()));
        assert!(removed(cx).is_empty());
        assert!(account.read_with(cx, |account, _| account.pending_push.is_none()));

        settings.update(cx, |store, cx| store.update(add_machine, cx));
        cx.run_until_parked();
        settings.update(cx, |store, cx| {
            store.update(|settings| settings.machines.clear(), cx)
        });
        cx.run_until_parked();
        assert_eq!(removed(cx), ["ssh:root@devbox1"]);
        assert!(account.read_with(cx, |account, _| account.pending_push.is_some()));

        // The other tab removes it, and this one changes something before it has heard.
        settings.update(cx, |store, cx| store.update(add_machine, cx));
        cx.run_until_parked();
        assert!(removed(cx).is_empty());
        let other_tab = serde_json::to_vec(&AppSettings::default()).expect("the settings");
        std::fs::write(&path, other_tab).expect("writes the settings");
        settings.update(cx, |store, cx| {
            store.update(
                |settings| settings.reduce_motion = crate::app_settings::ReduceMotion::On,
                cx,
            )
        });
        cx.run_until_parked();
        assert!(settings.read_with(cx, |store, _| store.settings().machines.is_empty()));
        assert!(removed(cx).is_empty());
    }
}
