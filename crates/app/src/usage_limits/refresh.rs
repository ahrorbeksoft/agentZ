//! An account's usage read again on Refresh, for what turns until the read is in: the usage
//! popover's ↻, the ring of the thread panel's Usage heading, and each agent's ↻ in the Usage
//! sheet, which keeps a [`ReadMark`] per account.

use std::time::{Duration, SystemTime};

use agentz_protocol::Request;
use agentz_protocol::accounts::{AccountId, AgentAccounts};
use agentz_protocol::agents::AgentId;
use futures::FutureExt as _;
use futures::future::Shared;
use gpui::{App, Context, Entity, Subscription, Task};
use util::ResultExt as _;

use crate::server_client::ServerClient;

/// How long it's waited for at most, for a read that never answers.
pub(crate) const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// Whether the machine took a read asked of it: a refused one never comes in.
pub(crate) type ReadStart = Shared<Task<bool>>;

/// Asks the machine to read the account's usage again. A mark of its last read is made before
/// the answer can come, as this only sends the request.
pub(crate) fn start_read(
    client: &Entity<ServerClient>,
    agent_id: AgentId,
    account: Option<AccountId>,
    cx: &App,
) -> ReadStart {
    let response = client
        .read(cx)
        .request(Request::RefreshUsage { agent_id, account });
    cx.background_executor()
        .spawn(async move { response.await.log_err().is_some() })
        .shared()
}

/// What an account's last read was as another was asked for, to tell when that one is in.
pub(crate) struct ReadMark {
    read_at: Option<SystemTime>,
    error: Option<String>,
    /// The server clears the last read's error as it reads again, so one there after that is
    /// the new read's, though it says the same.
    cleared: bool,
}

impl ReadMark {
    pub(crate) fn new(accounts: &AgentAccounts, account: Option<AccountId>) -> Self {
        let (read_at, error) = read_marks(accounts, account);
        Self {
            read_at,
            cleared: error.is_none(),
            error,
        }
    }

    /// Whether the read is in: a new one, or a failure. Asked each time the accounts change.
    pub(crate) fn is_in(&mut self, accounts: &AgentAccounts, account: Option<AccountId>) -> bool {
        let (read_at, error) = read_marks(accounts, account);
        if error.is_none() {
            self.cleared = true;
        }
        read_at != self.read_at || (error.is_some() && (self.cleared || error != self.error))
    }
}

/// A read asked for and not in yet. It's no longer waited for once this is dropped.
pub(crate) struct UsageRefresh {
    pub(crate) account: Option<AccountId>,
    _read: Subscription,
    _start: Task<()>,
    _timeout: Task<()>,
}

impl UsageRefresh {
    /// For the read `start` asked for ([`start_read`]). `done` runs once it's in, once the
    /// machine refused it, or once it has taken too long.
    pub(crate) fn new<V: 'static>(
        client: &Entity<ServerClient>,
        agent_id: AgentId,
        account: Option<AccountId>,
        start: ReadStart,
        done: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) -> Self {
        let mut mark = ReadMark::new(&client.read(cx).accounts(&agent_id), account);
        let read = cx.observe(client, move |this, client, cx| {
            if mark.is_in(&client.read(cx).accounts(&agent_id), account) {
                done(this, cx);
            }
        });
        let start = cx.spawn(async move |this, cx| {
            if !start.await {
                this.update(cx, done).log_err();
            }
        });
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READ_TIMEOUT).await;
            this.update(cx, done).log_err();
        });
        Self {
            account,
            _read: read,
            _start: start,
            _timeout: timeout,
        }
    }
}

/// When the account was last read, and the error of its last read.
pub(crate) fn read_marks(
    accounts: &AgentAccounts,
    account: Option<AccountId>,
) -> (Option<SystemTime>, Option<String>) {
    let read_at = accounts.status(account).map(|read| read.read_at);
    let error = account
        .and_then(|id| accounts.account(id))
        .and_then(|account| account.read_error.clone());
    (read_at, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accounts(error: Option<&str>) -> AgentAccounts {
        serde_json::from_value(serde_json::json!({
            "accounts": [{"id": 1, "read_error": error}],
            "last_id": 1,
        }))
        .expect("accounts")
    }

    /// A read that fails with the same words as the last one is in all the same, once the
    /// server cleared the last one's error to read again.
    #[test]
    fn a_read_that_fails_as_the_last_one_did_is_in() {
        let account = Some(AccountId(1));
        let mut mark = ReadMark::new(&accounts(Some("no answer")), account);
        assert!(!mark.is_in(&accounts(Some("no answer")), account));
        assert!(!mark.is_in(&accounts(None), account));
        assert!(mark.is_in(&accounts(Some("no answer")), account));

        // The clearing may not be seen, but other words are another read's.
        let mut mark = ReadMark::new(&accounts(Some("no answer")), account);
        assert!(mark.is_in(&accounts(Some("logged out")), account));
    }
}
