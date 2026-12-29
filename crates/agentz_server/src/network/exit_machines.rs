//! The machines that may use the Agent HTTPS exit, each with a credential of its own
//! (`network/exit-machines.json`, readable by the user alone): its user name and only its
//! password's SHA-256, when it was granted and last used, and the accounts that went through.
//! A new grant replaces the machine's credential; Revoke drops it.

use std::path::{Path, PathBuf};

use agentz_protocol::https_exit::{ExitAccount, ExitMachine};
use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use super::pairing::{constant_time_eq, random_text, token_hash};

/// Uses closer together than this aren't saved each time: a turn opens many tunnels.
const SAVE_EVERY_MS: u64 = 60 * 1000;
/// The accounts a machine's line keeps, the most recent ones.
const MAX_ACCOUNTS: usize = 8;

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    machines: Vec<StoredMachine>,
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredMachine {
    machine_id: String,
    name: String,
    username: String,
    password_hash: String,
    granted_at: u64,
    #[serde(default)]
    last_used: Option<u64>,
    #[serde(default)]
    accounts: Vec<ExitAccount>,
}

pub(crate) struct ExitMachines {
    path: PathBuf,
    stored: Stored,
    /// When it was last saved, so uses aren't saved every time.
    saved_at: u64,
    /// Another server owns the file now.
    handed_off: bool,
}

impl ExitMachines {
    pub(crate) fn load(folder: &Path) -> Self {
        let path = folder.join("exit-machines.json");
        Self {
            stored: projects::load_state(&path).state,
            path,
            saved_at: 0,
            handed_off: false,
        }
    }

    fn save(&mut self, now: u64) -> Result<()> {
        if self.handed_off {
            return Ok(());
        }
        let bytes =
            serde_json::to_vec_pretty(&self.stored).context("encoding the exit's machines")?;
        super::write_private(&self.path, &bytes)?;
        self.saved_at = now;
        Ok(())
    }

    /// A new credential for the machine, replacing the one it had: its user name and password.
    pub(crate) fn grant(
        &mut self,
        machine_id: &str,
        name: &str,
        now: u64,
    ) -> Result<(String, String)> {
        let username = format!("agentz-{}", random_text(9)?);
        let password = random_text(32)?;
        let kept = self
            .stored
            .machines
            .iter()
            .position(|machine| machine.machine_id == machine_id)
            .map(|index| self.stored.machines.remove(index));
        self.stored.machines.push(StoredMachine {
            machine_id: machine_id.to_string(),
            name: name.to_string(),
            username: username.clone(),
            password_hash: token_hash(&password),
            granted_at: now,
            last_used: kept.as_ref().and_then(|kept| kept.last_used),
            accounts: kept.map(|kept| kept.accounts).unwrap_or_default(),
        });
        self.save(now)?;
        Ok((username, password))
    }

    /// Drops the machine's credential; false if it had none.
    pub(crate) fn revoke(&mut self, machine_id: &str, now: u64) -> Result<bool> {
        let before = self.stored.machines.len();
        self.stored
            .machines
            .retain(|machine| machine.machine_id != machine_id);
        if self.stored.machines.len() == before {
            return Ok(false);
        }
        self.save(now)?;
        Ok(true)
    }

    /// The machine whose credential this is.
    pub(crate) fn authenticate(&self, username: &str, password: &str) -> Option<String> {
        let hash = token_hash(password);
        self.stored
            .machines
            .iter()
            .find(|machine| {
                constant_time_eq(&machine.username, username)
                    && constant_time_eq(&machine.password_hash, &hash)
            })
            .map(|machine| machine.machine_id.clone())
    }

    pub(crate) fn contains(&self, machine_id: &str) -> bool {
        self.stored
            .machines
            .iter()
            .any(|machine| machine.machine_id == machine_id)
    }

    /// Notes a tunnel the machine opened, for `account` if the route named one. Returns
    /// whether its line changed.
    pub(crate) fn used(&mut self, machine_id: &str, account: Option<&str>, now: u64) -> bool {
        let Some(machine) = self
            .stored
            .machines
            .iter_mut()
            .find(|machine| machine.machine_id == machine_id)
        else {
            return false;
        };
        machine.last_used = Some(now);
        let mut new_account = false;
        if let Some(label) = account.map(str::trim).filter(|label| !label.is_empty()) {
            match machine
                .accounts
                .iter_mut()
                .find(|account| account.label == label)
            {
                Some(account) => account.last_used = now,
                None => {
                    new_account = true;
                    machine.accounts.push(ExitAccount {
                        label: label.chars().take(120).collect(),
                        last_used: now,
                    });
                }
            }
            machine
                .accounts
                .sort_by_key(|account| std::cmp::Reverse(account.last_used));
            machine.accounts.truncate(MAX_ACCOUNTS);
        }
        if new_account || now.saturating_sub(self.saved_at) >= SAVE_EVERY_MS {
            if let Err(error) = self.save(now) {
                log::error!("{error:#}");
            }
            return true;
        }
        false
    }

    /// Saves what uses noted since the last save, as the server stops or hands off.
    pub(crate) fn flush(&mut self, now: u64) {
        if let Err(error) = self.save(now) {
            log::error!("{error:#}");
        }
    }

    /// Stops writing: the server handed to has the file, and a machine it revokes would come
    /// back with this one's list.
    #[cfg(unix)]
    pub(crate) fn stop_saving(&mut self) {
        self.handed_off = true;
    }

    /// For Sharing, the most recently used first.
    pub(crate) fn list(&self) -> Vec<ExitMachine> {
        let mut machines: Vec<ExitMachine> = self
            .stored
            .machines
            .iter()
            .map(|machine| ExitMachine {
                machine_id: machine.machine_id.clone(),
                name: machine.name.clone(),
                granted_at: machine.granted_at,
                last_used: machine.last_used,
                accounts: machine.accounts.clone(),
            })
            .collect();
        machines.sort_by(|a, b| {
            b.last_used
                .unwrap_or(b.granted_at)
                .cmp(&a.last_used.unwrap_or(a.granted_at))
        });
        machines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    #[test]
    fn a_grant_works_until_replaced_or_revoked() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut machines = ExitMachines::load(folder.path());
        let (user, password) = machines.grant("proton-id", "proton", NOW).expect("granted");
        assert_eq!(
            machines.authenticate(&user, &password).as_deref(),
            Some("proton-id")
        );
        assert_eq!(machines.authenticate(&user, "wrong"), None);

        // Kept across a restart, with the password's hash alone.
        let reloaded = ExitMachines::load(folder.path());
        assert!(reloaded.authenticate(&user, &password).is_some());
        let file =
            std::fs::read_to_string(folder.path().join("exit-machines.json")).expect("saved");
        assert!(!file.contains(&password));

        machines.used("proton-id", Some("Claude Agent · Work"), NOW + 1);
        let (new_user, new_password) = machines
            .grant("proton-id", "proton", NOW + 2)
            .expect("granted");
        assert_eq!(machines.authenticate(&user, &password), None);
        assert!(machines.authenticate(&new_user, &new_password).is_some());
        assert_eq!(machines.list()[0].accounts[0].label, "Claude Agent · Work");

        assert!(machines.revoke("proton-id", NOW + 3).expect("revoked"));
        assert_eq!(machines.authenticate(&new_user, &new_password), None);
        assert!(machines.list().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_revoked_machine_stays_so_as_the_server_before_stops() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut before = ExitMachines::load(folder.path());
        before.grant("proton-id", "proton", NOW).expect("granted");
        before.stop_saving();
        let mut after = ExitMachines::load(folder.path());
        assert!(after.revoke("proton-id", NOW + 1).expect("revoked"));
        before.flush(NOW + 2);
        assert!(ExitMachines::load(folder.path()).list().is_empty());
    }
}
