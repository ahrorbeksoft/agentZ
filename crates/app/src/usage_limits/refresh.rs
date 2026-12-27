//! An account's usage read again on Refresh, for what turns until the read is in: the usage
//! popover's ↻ and the ring of the thread panel's Usage heading.

use std::time::{Duration, SystemTime};

use agentz_protocol::accounts::{AccountId, AgentAccounts};
use agentz_protocol::agents::AgentId;
use gpui::{Context, Entity, Subscription, Task};
use util::ResultExt as _;

use crate::server_client::ServerClient;

/// How long it's waited for at most, for a read that never answers.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

/// A read asked for and not in yet. It's no longer waited for once this is dropped.
pub(crate) struct UsageRefresh {
    pub(crate) account: Option<AccountId>,
    _read: Subscription,
    _timeout: Task<()>,
}

impl UsageRefresh {
    /// Made just before the read is asked for, as what the account's last one was tells when
    /// it's in: a new read, or a failure once the server has cleared the last one's error to
    /// read again. `done` runs then, or once it has taken too long.
    pub(crate) fn new<V: 'static>(
        client: &Entity<ServerClient>,
        agent_id: AgentId,
        account: Option<AccountId>,
        done: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) -> Self {
        let (read_at, error) = read_marks(&client.read(cx).accounts(&agent_id), account);
        let mut cleared = error.is_none();
        let read = cx.observe(client, move |this, client, cx| {
            let (read_at_now, error_now) =
                read_marks(&client.read(cx).accounts(&agent_id), account);
            if read_at_now != read_at || (cleared && error_now.is_some()) {
                done(this, cx);
            } else if error_now.is_none() {
                cleared = true;
            }
        });
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READ_TIMEOUT).await;
            this.update(cx, done).log_err();
        });
        Self {
            account,
            _read: read,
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
