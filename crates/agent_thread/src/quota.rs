//! An account's quota as its agent reports it over ACP (`quota/status`, unstable since schema
//! 1.23): a snapshot on request, the snapshots the agent pushes as its limits change
//! (`quota/status_update`), and the quota-exceeded error (-32003) a turn ends with at a
//! limit, which names the pool, the meter and when it resets. Claude Agent and Codex ACP
//! offer it. The owner maps the pools onto its account's windows.

use std::time::{Duration, SystemTime};

use agent_client_protocol::v1::schema as acp;
use anyhow::{Result, anyhow};
use futures::FutureExt as _;
use futures::future::BoxFuture;

use crate::{AgentThread, AgentThreadEvent, error_message};

/// ACP's quota-exceeded error.
pub const QUOTA_EXCEEDED: i32 = -32003;

/// How long an agent may take to answer `quota/status`: the account isn't read again before.
const QUOTA_TIMEOUT: Duration = Duration::from_secs(30);

/// What a turn that ended at a limit (-32003) said of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuotaExceeded {
    pub pool: Option<String>,
    pub meter: Option<String>,
    /// When the limit resets, if the agent said.
    pub resets_at: Option<SystemTime>,
}

impl QuotaExceeded {
    /// The error's account of the limit, if it's the quota-exceeded one.
    pub fn of(error: &agent_client_protocol::Error) -> Option<Self> {
        if i32::from(error.code) != QUOTA_EXCEEDED {
            return None;
        }
        let data = error.data.as_ref();
        let text = |key: &str| {
            data.and_then(|data| data.get(key))
                .and_then(|value| value.as_str())
                .map(str::to_string)
        };
        Some(Self {
            pool: text("poolId"),
            meter: text("meterId"),
            resets_at: text("resetsAt").and_then(|time| parse_time(&time)),
        })
    }
}

/// An RFC 3339 time, as ACP's quota gives them.
pub fn parse_time(text: &str) -> Option<SystemTime> {
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(SystemTime::from)
}

impl AgentThread {
    /// Whether the agent reports its quota over ACP (the `quota` capability), once connected.
    pub fn offers_quota(&self) -> bool {
        self.connection.is_some() && self.view.state.capabilities.quota.is_some()
    }

    /// Asks the agent for its quota (`quota/status`), when it offers it. The answer is every
    /// pool it knows of for the account it runs on; none when it has nothing to say yet (Claude
    /// Agent reads it from a live session).
    pub fn read_quota(&self) -> Option<BoxFuture<'static, Result<Vec<acp::QuotaPool>>>> {
        if !self.offers_quota() {
            return None;
        }
        let response = self
            .connection
            .as_ref()?
            .send_request(acp::QuotaStatusRequest::new())
            .block_task();
        Some(
            async move {
                match tokio::time::timeout(QUOTA_TIMEOUT, response).await {
                    Ok(Ok(response)) => Ok(response.pools),
                    Ok(Err(error)) => Err(anyhow!("quota/status: {}", error_message(&error))),
                    Err(_) => Err(anyhow!("quota/status: the agent didn't answer in time")),
                }
            }
            .boxed(),
        )
    }

    /// What the last turn's quota-exceeded error said, if it ended with one.
    pub fn quota_exceeded(&self) -> Option<&QuotaExceeded> {
        self.quota_exceeded.as_ref()
    }

    /// The agent pushed a new snapshot of its quota.
    pub(crate) fn quota_updated(&mut self, pools: Vec<acp::QuotaPool>) {
        self.emit(AgentThreadEvent::QuotaUpdated(pools));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_limit_from_a_quota_exceeded_error() {
        let error = agent_client_protocol::Error::new(QUOTA_EXCEEDED, "Quota exceeded").data(
            serde_json::json!({
                "poolId": "plan",
                "meterId": "five_hour",
                "resetsAt": "2026-12-17T15:00:00Z",
            }),
        );
        let exceeded = QuotaExceeded::of(&error).expect("a quota error");
        assert_eq!(exceeded.pool.as_deref(), Some("plan"));
        assert_eq!(exceeded.meter.as_deref(), Some("five_hour"));
        assert_eq!(exceeded.resets_at, parse_time("2026-12-17T15:00:00+00:00"));
        assert!(exceeded.resets_at.is_some());

        let other = agent_client_protocol::Error::new(-32603, "Usage limit reached");
        assert_eq!(QuotaExceeded::of(&other), None);
    }
}
