//! Codex's renewals on a synced account's source (design/account-sync, topic 7 A): Codex
//! renews its own login, asked by agentZ. When the access token nears its end (read from the
//! token itself), or Codex nears its 8-day renewal, or a target asks, agentZ runs Codex's
//! app-server in the account's folder and asks `account/read` with `refreshToken: true`.
//! Codex writes `auth.json` itself; the change bumps the account's credential revision, and
//! the targets get the new copy with its refresh token blanked.

use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use anyhow::Result;
use util::ResultExt as _;

use crate::accounts::{self, CodexLogin};
use crate::server::Server;

/// How long after a renewal another is tried, unless the login is due.
const AFTER_RENEWAL: Duration = Duration::from_secs(5 * 60);
/// How long after a failed renewal another is tried.
const AFTER_FAILURE: Duration = Duration::from_secs(15 * 60);

impl Server {
    pub(super) fn renew_if_due(&mut self, agent_id: &AgentId, account: AccountId) {
        self.start_renewal(agent_id, account, false);
    }

    /// Has Codex renew the account's login when it's due, or `asked` by a target. Returns
    /// whether a renewal runs, for a target's pull to wait for.
    pub(super) fn start_renewal(
        &mut self,
        agent_id: &AgentId,
        account: AccountId,
        asked: bool,
    ) -> bool {
        let key = (agent_id.clone(), account);
        if self.account_sync.renewing.contains_key(&key) {
            return true;
        }
        let Ok((description, home, logs_in_with_key)) = self.syncing_account(agent_id, account)
        else {
            return false;
        };
        let Some(path) = description
            .login_sync
            .codex_auth()
            .filter(|_| !logs_in_with_key)
        else {
            return false;
        };
        let Ok(auth) = std::fs::read_to_string(home.join(path)) else {
            return false;
        };
        let due = CodexLogin::read(&auth).needs_renewal(SystemTime::now());
        let tried_lately = self
            .account_sync
            .renewed_at
            .get(&key)
            .is_some_and(|(at, renewed)| {
                at.elapsed()
                    < if *renewed {
                        AFTER_RENEWAL
                    } else {
                        AFTER_FAILURE
                    }
            });
        if !(due || asked) || tried_lately {
            return false;
        }
        let command = self.agent_command(agent_id, Some(account), true);
        let folder = accounts::reader_folder(&self.data_dir, agent_id);
        // Never beside a usage read of the same account, which runs the same app-server.
        let lock = self.account_lock(agent_id, Some(account));
        self.account_sync.renewing.insert(key.clone(), Vec::new());
        let renew = async move {
            let _held = lock.lock().await;
            accounts::renew_codex_login(command.await?, &folder?).await
        };
        let agent_id = agent_id.clone();
        self.spawn_then(renew, move |server, renewed: Result<()>| {
            let waiting = server
                .account_sync
                .renewing
                .remove(&key)
                .unwrap_or_default();
            if let Err(error) = &renewed {
                log::error!("renewing {agent_id}'s login on account {account}: {error:#}");
            }
            server
                .account_sync
                .renewed_at
                .insert(key, (Instant::now(), renewed.is_ok()));
            server.note_login_change(&agent_id, account).log_err();
            for (machine_id, answer) in waiting {
                let welcome = server.pulled_login(&agent_id, account, &machine_id);
                answer.send(welcome).ok();
            }
            server.send_changes();
        });
        true
    }
}
