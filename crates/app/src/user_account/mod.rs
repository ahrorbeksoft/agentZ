//! agentZ user accounts and end-to-end encrypted cloud sync backed by Cloudflare D1 on
//! `agent.1lc.uz` (`design/user-account`).

pub(crate) mod api;
#[cfg(test)]
pub(crate) mod apps_server;
mod cloud_relay;
pub(crate) mod crypto;
#[cfg(test)]
pub(crate) mod fake;
mod store;
pub(crate) mod vault;

#[cfg(test)]
pub(crate) use api::AccountApi;
pub(crate) use api::{ApiError, ConnectedApp, DeviceSession};
pub(crate) use cloud_relay::{enable_cloud_relay, init as init_cloud_relays};
pub(crate) use crypto::WrongPassword;
pub(crate) use store::{
    FirstSyncChoice, PendingFirstSync, SyncStatus, UserAccountStore, init, sign_out_or_confirm,
};
#[cfg(test)]
pub(crate) use store::{init_with_client, sign_out_confirmation};

pub(crate) use vault::{AccountSync, is_self_machine};

#[cfg(test)]
mod tests;
