//! What a machine's server keeps from its clients of the variables agents run with and of MCP
//! servers' variables and headers, which hold API keys and tokens as often as not: every value.
//! Clients get the names, each with a stand-in for its value ([`StandIns`]), and write nothing
//! else to their disks. Settings asks for the values of the one form it opens
//! ([`crate::Request::SettingValues`]), and a stand-in that comes back with a change means the
//! value the server has ([`put_back`]).

use std::collections::BTreeMap;

use collections::HashMap;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::accounts::{AccountId, AccountsUpdate, AgentAccounts};
use crate::agents::{AgentId, AgentSettings, RegistrySnapshot};
use crate::mcp_servers::{McpServer, McpTransport};
use crate::messages::SessionSnapshot;

/// What a stand-in starts with, which no value of a user's does.
const STAND_IN: &str = "agentz-withheld:";
/// Enough of a digest that no two values share a stand-in.
const DIGEST_BYTES: usize = 16;

/// Makes the stand-ins. Two are the same for the same value, so clients can tell whether a
/// machine has what Shared has ([`McpTransport::is_listed_as`]).
#[derive(Clone, Debug, Default)]
pub struct StandIns {
    /// `None` makes ones that tell nothing of their values.
    salt: Option<String>,
}

impl StandIns {
    /// `salt` is random, so a value can't be looked up by its stand-in.
    pub fn salted(salt: u64) -> Self {
        Self {
            salt: Some(format!("{salt:016x}")),
        }
    }

    /// For what's written to a client's disk.
    pub fn blank() -> Self {
        Self::default()
    }

    fn of(&self, value: &str) -> String {
        match &self.salt {
            _ if value.is_empty() => String::new(),
            None => STAND_IN.to_string(),
            Some(_) if is_stand_in(value) => value.to_string(),
            Some(salt) => format!("{STAND_IN}{salt}:{}", digest(salt, value)),
        }
    }

    fn replace<'a>(&self, values: impl IntoIterator<Item = &'a mut String>) {
        for value in values {
            *value = self.of(value);
        }
    }
}

fn digest(salt: &str, value: &str) -> String {
    let digest = Sha256::new()
        .chain_update(salt)
        .chain_update(":")
        .chain_update(value)
        .finalize();
    digest[..DIGEST_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn is_stand_in(value: &str) -> bool {
    value.starts_with(STAND_IN)
}

/// Whether `stand_in` may be `value`'s: a blank one tells nothing, so it may be any's.
fn stands_for(stand_in: &str, value: &str) -> bool {
    let Some(rest) = stand_in.strip_prefix(STAND_IN) else {
        return false;
    };
    match rest.split_once(':') {
        Some((salt, kept)) => digest(salt, value) == kept,
        None => true,
    }
}

/// Puts the values the server has back for the stand-ins among a change's, found by the value
/// so a renamed variable keeps its own, or by the name for a blank one. An error names one
/// that's no longer there.
pub fn put_back<'a>(
    changed: impl IntoIterator<Item = (&'a String, &'a mut String)>,
    stored: &[(String, String)],
) -> Result<(), String> {
    for (name, value) in changed {
        if !is_stand_in(value) {
            continue;
        }
        let same_name = stored
            .iter()
            .find(|(stored, kept)| stored == name && stands_for(value, kept));
        let kept = same_name.or_else(|| {
            stored
                .iter()
                .find(|(_, kept)| value != STAND_IN && stands_for(value, kept))
        });
        let Some((_, kept)) = kept else {
            return Err(format!("{name} was changed elsewhere; open it again."));
        };
        *value = kept.clone();
    }
    Ok(())
}

/// Whose values Settings asks for ([`crate::Request::SettingValues`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValuesOf {
    /// The Environment an account runs with: its own, or the one the agent's accounts share.
    Account(AgentId, Option<AccountId>),
    /// The Environment the agent's accounts share.
    SharedAccounts(AgentId),
    CustomAgent(AgentId),
    McpServer(String),
}

/// Names and values ([`crate::Response::SettingValues`]), whose values no log shows.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Values(pub Vec<(String, String)>);

impl std::fmt::Debug for Values {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_set()
            .entries(self.0.iter().map(|(name, _)| name))
            .finish()
    }
}

impl From<BTreeMap<String, String>> for Values {
    fn from(values: BTreeMap<String, String>) -> Self {
        Self(values.into_iter().collect())
    }
}

impl From<HashMap<String, String>> for Values {
    fn from(values: HashMap<String, String>) -> Self {
        BTreeMap::from_iter(values).into()
    }
}

impl AgentSettings {
    pub fn withhold(&mut self, stand_ins: &StandIns) {
        stand_ins.replace(self.env.values_mut());
    }
}

impl AgentAccounts {
    pub fn withhold(&mut self, stand_ins: &StandIns) {
        if let Some(shared) = &mut self.shared {
            stand_ins.replace(shared.env.values_mut());
        }
        for account in &mut self.accounts {
            account.settings.withhold(stand_ins);
            // Clients ask only whether there's a login to sync.
            if let Some(digest) = &mut account.credential_sha256 {
                digest.clear();
            }
        }
    }
}

impl AccountsUpdate {
    pub fn withhold(&mut self, stand_ins: &StandIns) {
        for accounts in self.changed.values_mut() {
            accounts.withhold(stand_ins);
        }
    }
}

impl RegistrySnapshot {
    /// The variables of custom agents, whose commands their listings carry.
    pub fn withhold(&mut self, stand_ins: &StandIns) {
        let commands = self
            .agents
            .iter_mut()
            .filter_map(|agent| agent.custom_command.as_mut());
        for command in commands {
            stand_ins.replace(command.env.values_mut());
        }
    }
}

impl McpTransport {
    /// Its variables or headers.
    pub fn entries(&self) -> &[(String, String)] {
        match self {
            Self::Local { env, .. } => env,
            Self::Remote { headers, .. } => headers,
            Self::Agentz => &[],
        }
    }

    pub fn entries_mut(&mut self) -> &mut [(String, String)] {
        match self {
            Self::Local { env, .. } => env,
            Self::Remote { headers, .. } => headers,
            Self::Agentz => &mut [],
        }
    }

    /// Whether `listed`, as a machine lists its server to clients, is this one.
    pub fn is_listed_as(&self, listed: &McpTransport) -> bool {
        let mut own = self.clone();
        for ((name, value), (listed_name, listed)) in
            own.entries_mut().iter_mut().zip(listed.entries())
        {
            if name == listed_name && stands_for(listed, value) {
                *value = listed.clone();
            }
        }
        own == *listed
    }
}

impl McpServer {
    pub fn withhold(&mut self, stand_ins: &StandIns) {
        let entries = self.transport.entries_mut();
        stand_ins.replace(entries.iter_mut().map(|(_, value)| value));
    }
}

impl SessionSnapshot {
    /// Leaves out every value a client isn't to have, or to write to its disk.
    pub fn withhold(&mut self, stand_ins: &StandIns) {
        if let Some(registry) = &mut self.registry {
            registry.withhold(stand_ins);
        }
        for settings in self.agent_settings.values_mut() {
            settings.withhold(stand_ins);
        }
        for accounts in self.accounts.values_mut() {
            accounts.withhold(stand_ins);
        }
        for server in &mut self.mcp_servers {
            server.withhold(stand_ins);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    fn server(headers: &[(&str, &str)]) -> McpServer {
        McpServer {
            name: "linear".into(),
            enabled: true,
            transport: McpTransport::Remote {
                url: "https://example.com/mcp".into(),
                headers: pairs(headers),
                oauth: None,
            },
            kept_off: Vec::new(),
            sign_in: None,
            missing_environment: Vec::new(),
        }
    }

    #[test]
    fn a_change_keeps_the_values_the_client_never_had() {
        let stored = pairs(&[("A", "one"), ("B", "two"), ("C", "one")]);
        let mut listed = server(&[("A", "one"), ("B", "two"), ("C", "one")]);
        listed.withhold(&StandIns::salted(7));
        let mut changed = listed.transport.entries().to_vec();
        assert!(changed.iter().all(|(_, value)| is_stand_in(value)));

        // One renamed, one typed anew.
        changed[0].0 = "RENAMED".into();
        changed[1].1 = "three".into();
        let back = |changed: &mut Vec<(String, String)>| {
            put_back(
                changed.iter_mut().map(|(name, value)| (&*name, value)),
                &stored,
            )
        };
        back(&mut changed).expect("known");
        assert_eq!(
            changed,
            pairs(&[("RENAMED", "one"), ("B", "three"), ("C", "one")])
        );

        // A blank one, from a copy on the disk, goes by its name alone.
        let mut from_disk = pairs(&[("B", STAND_IN)]);
        back(&mut from_disk).expect("known");
        assert_eq!(from_disk, pairs(&[("B", "two")]));
        assert!(back(&mut pairs(&[("GONE", STAND_IN)])).is_err());
        // Never written as a value.
        let mut changed_since = pairs(&[("B", &StandIns::salted(7).of("four"))]);
        assert!(back(&mut changed_since).is_err());
    }

    #[test]
    fn a_shared_server_is_known_by_its_stand_ins() {
        let shared = server(&[("Authorization", "Bearer one"), ("X-Empty", "")]);
        let listed = |stand_ins: &StandIns| {
            let mut listed = shared.clone();
            listed.withhold(stand_ins);
            listed.transport
        };
        assert!(shared.transport.is_listed_as(&listed(&StandIns::salted(7))));
        // A copy on the disk can't say, so nothing is asked about it.
        assert!(shared.transport.is_listed_as(&listed(&StandIns::blank())));
        let changed = server(&[("Authorization", "Bearer two"), ("X-Empty", "")]);
        assert!(
            !changed
                .transport
                .is_listed_as(&listed(&StandIns::salted(7)))
        );
        let fewer = server(&[("Authorization", "Bearer one")]);
        assert!(!fewer.transport.is_listed_as(&listed(&StandIns::salted(7))));
    }
}
