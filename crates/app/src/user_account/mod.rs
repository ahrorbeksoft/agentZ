//! agentZ user accounts and end-to-end encrypted cloud sync backed by Cloudflare D1 on
//! `agent.1lc.uz` (`design/user-account`).

pub(crate) mod api;
pub(crate) mod crypto;
mod store;
pub(crate) mod vault;

pub(crate) use api::DeviceSession;
pub(crate) use store::{FirstSyncChoice, PendingFirstSync, SyncStatus, UserAccountStore, init};
pub(crate) use vault::is_self_machine;

#[cfg(test)]
mod tests;
