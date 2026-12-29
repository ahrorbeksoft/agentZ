//! A sync's end: the vault it pulled or pushed comes into the settings, under any change made
//! here while it ran, which goes up next rather than being undone (a route switched on or
//! off in the browser took a second click when the first one's sync ended after it).

use anyhow::Result;
use gpui::Context;

use super::super::api::is_unauthorized;
use super::super::crypto::WrongVaultKey;
use super::super::vault::{VaultPayload, merge_vaults};
use super::{SyncStatus, UserAccountStore};

const PASSWORD_CHANGED: &str =
    "This account's password was changed. Sign out and in again to sync.";

impl UserAccountStore {
    /// `edits_at_start` is [`UserAccountStore::local_edits`] as the sync captured the
    /// settings; `None` for a read-only pull, which never pushes.
    pub(super) fn finish_sync(
        &mut self,
        token: &str,
        outcome: Result<(u64, i64, Option<VaultPayload>)>,
        edits_at_start: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if !self
            .session
            .as_ref()
            .is_some_and(|session| session.session_token == token)
        {
            return;
        }
        match outcome {
            Ok((revision, updated_at, maybe_vault)) => {
                self.models_went_up(maybe_vault.as_ref(), cx);
                if let Some(vault) = maybe_vault {
                    let edited_since =
                        edits_at_start.is_some_and(|edits| edits != self.local_edits);
                    if edited_since {
                        // What changed since is newer than the vault: it's kept, and pushed.
                        let local = self.capture_current_vault(cx);
                        let merged = merge_vaults(&local, &vault, Some(&vault));
                        self.apply_remote_vault(&merged, cx);
                        self.schedule_push(cx);
                    } else {
                        self.apply_remote_vault(&vault, cx);
                    }
                    self.last_remote_vault = Some(vault);
                }
                if let Some(session) = &mut self.session {
                    session.last_revision = revision;
                    session.last_synced_at = Some(updated_at);
                }
                self.persist_session();
                self.give_model_preferences(cx);
                self.push_changed_models(cx);
                self.status = SyncStatus::Synced { at: updated_at };
            }
            Err(error) if is_unauthorized(&error) => {
                self.handle_session_expired(token, format!("{error:#}"), cx);
                return;
            }
            // Changed there by a request whose answer never came back here, say.
            Err(error) if error.is::<WrongVaultKey>() => {
                self.status = SyncStatus::Error(PASSWORD_CHANGED.into());
            }
            Err(error) => {
                let msg = format!("{error:#}");
                self.status = SyncStatus::Error(msg);
            }
        }
        cx.notify();
    }
}
