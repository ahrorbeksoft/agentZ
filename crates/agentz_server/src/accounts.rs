//! Each agent's accounts, kept by the server in `agents/accounts.json`, and their home folders
//! in `accounts/<agent id>/<account id>/`.

mod antigravity;
mod claude;
mod codex;
mod descriptions;
mod devin;
mod grok;
mod login_checks;
mod login_sync;
mod qoder;
mod quota;
mod readers;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use agentz_protocol::accounts::{AccountId, AgentAccounts};
use agentz_protocol::agents::AgentId;
use agentz_protocol::https_exit::NetworkExit;
use anyhow::{Context as _, Result};
use projects::{LoadedState, Saver, load_state};
use serde_json::Value;
use util::ResultExt as _;

pub use antigravity::{
    GOOGLE_LOGIN as ANTIGRAVITY_GOOGLE_LOGIN, STAND_IN_SSH_CONNECTION,
    TERMINAL_LOGIN as ANTIGRAVITY_TERMINAL_LOGIN, prepare as prepare_antigravity,
    prune_agent_logs as prune_antigravity_logs,
};
pub use codex::renew_login as renew_codex_login;
pub use descriptions::{
    AgentDescription, BUILT_IN as BUILT_IN_DESCRIPTIONS, HistoryFiles, HistoryFormat, KeyLogin,
    SHARED_SKILLS_FOLDER, built_in as built_in_description,
};
pub use login_checks::{LoggedIn, LoginCheck, StatusCommand};
pub use login_sync::{
    CodexLogin, LONG_LIVED_TOKEN_FILE, LoginSync, TokenLogin, find_token, login_sha256,
    pull_access, set_pull_access, set_target_tokens, store_long_lived_token, synced_token,
    target_tokens,
};
pub use quota::apply_quota;
pub use readers::{LimitResetOutcome, LimitResetUse, RateLimited, Read, Reader, ReaderCommand};

/// Where an API-key account keeps its key, in its folder.
pub(crate) const KEY_FILE: &str = "agentz-api-key";

type SavedAccounts = BTreeMap<AgentId, AgentAccounts>;

pub struct AccountStore {
    accounts: SavedAccounts,
    /// `None` keeps the accounts in memory only.
    saver: Option<Saver<SavedAccounts>>,
    revision: u64,
}

impl AccountStore {
    /// Accounts kept from before agentZ gave them colors get them here, and are saved so.
    /// `homes` is the folder of the accounts' home folders (`accounts`).
    pub fn load(path: Option<PathBuf>, homes: &Path) -> Self {
        let LoadedState {
            state: mut accounts,
            is_whole,
        } = path
            .as_deref()
            .map(load_state::<SavedAccounts>)
            .unwrap_or_default();
        if !is_whole && let Some(path) = &path {
            keep_exits(&mut accounts, path);
        }
        count_homes(&mut accounts, homes);
        let mut colors_given = false;
        for agent_accounts in accounts.values_mut() {
            colors_given |= agent_accounts.give_colors();
        }
        let store = Self {
            accounts,
            saver: path.map(|path| Saver::new(path, "accounts-saver")),
            revision: 0,
        };
        if colors_given {
            store.save();
        }
        store
    }

    pub fn all(&self) -> &BTreeMap<AgentId, AgentAccounts> {
        &self.accounts
    }

    pub fn get(&self, agent_id: &AgentId) -> AgentAccounts {
        self.accounts.get(agent_id).cloned().unwrap_or_default()
    }

    /// Bumped by every change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Saves what `change` changed, even when it fails partway.
    pub fn update<T>(
        &mut self,
        agent_id: &AgentId,
        change: impl FnOnce(&mut AgentAccounts) -> T,
    ) -> T {
        let accounts = self.accounts.entry(agent_id.clone()).or_default();
        let previous = accounts.clone();
        let result = change(accounts);
        if *accounts != previous {
            self.revision += 1;
            self.save();
        }
        result
    }

    fn save(&self) {
        if let Some(saver) = &self.saver {
            saver.save(self.accounts.clone());
        }
    }

    /// Writes every queued change now, for the server taking over to read them all.
    pub fn flush_saves(&self) {
        if let Some(saver) = &self.saver {
            saver.flush();
        }
    }

    /// Stops writing, dropping what's pending: another server owns the file now.
    #[cfg(unix)]
    pub fn stop_saving(&mut self) {
        if let Some(saver) = self.saver.take() {
            saver.discard();
        }
    }
}

/// Gives an account whose Network exit couldn't be read one in its place, by what's left of it:
/// going Direct instead, its agent and its usage reads would show the vendor this machine's
/// address. Its requests fail, and say so on its card, until the exit is chosen again.
fn keep_exits(accounts: &mut SavedAccounts, path: &Path) {
    let Some(written) = projects::read_file(path)
        .log_err()
        .flatten()
        .and_then(|json| serde_json::from_slice::<Value>(&json).ok())
    else {
        return;
    };
    for (agent_id, agent_accounts) in accounts {
        let Some(written) = written
            .get(agent_id.0.as_ref())
            .and_then(|agent| agent.get("accounts"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for account in &mut agent_accounts.accounts {
            if account.choices.network_exit.is_some() {
                continue;
            }
            let exit = written
                .iter()
                .find(|written| written.get("id").and_then(Value::as_u64) == Some(account.id.0))
                .and_then(|written| written.get("network_exit"))
                .filter(|exit| !exit.is_null());
            account.choices.network_exit = exit.map(|exit| {
                let text = |key: &str| exit.get(key).and_then(Value::as_str).map(str::to_string);
                NetworkExit {
                    machine_id: text("machine_id").unwrap_or_default(),
                    machine_name: text("machine_name")
                        .unwrap_or_else(|| "The other machine".to_string()),
                }
            });
        }
    }
}

/// Counts the accounts whose folders are there but which the file no longer has, as when it
/// couldn't be read: the next one gets a number of its own, not one of their folders with the
/// login and the sessions in it.
fn count_homes(accounts: &mut SavedAccounts, homes: &Path) {
    let folders = |folder: &Path| {
        std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                Some((
                    entry.as_ref().ok()?.file_name().into_string().ok()?,
                    entry.ok()?.path(),
                ))
            })
            .collect::<Vec<_>>()
    };
    for (agent, folder) in folders(homes) {
        let newest = folders(&folder)
            .iter()
            .filter_map(|(id, _)| id.parse::<u64>().ok())
            .max();
        let Some(newest) = newest else {
            continue;
        };
        let agent_accounts = accounts.entry(AgentId::new(agent)).or_default();
        agent_accounts.last_id = agent_accounts.last_id.max(newest);
    }
}

/// The folder an agentZ account keeps its login, sessions and settings in.
pub fn home(data_dir: &Path, agent_id: &AgentId, account: AccountId) -> Result<PathBuf> {
    Ok(agent_folder(data_dir, agent_id)?.join(account.to_string()))
}

/// Where the agent's accounts have their folders.
pub fn agent_folder(data_dir: &Path, agent_id: &AgentId) -> Result<PathBuf> {
    let name: &str = &agent_id.0;
    // Agent ids name a folder here, so one must not reach outside `accounts`.
    let mut components = Path::new(name).components();
    anyhow::ensure!(
        matches!(
            (components.next(), components.next()),
            (Some(Component::Normal(_)), None)
        ),
        "{agent_id} can't name a folder"
    );
    Ok(data_dir.join("accounts").join(name))
}

/// The folder the agent's reader runs in, for any of its accounts: one the user never works
/// in, so what the reader leaves there (an agent's sessions) is its own.
pub fn reader_folder(data_dir: &Path, agent_id: &AgentId) -> Result<PathBuf> {
    Ok(agent_folder(data_dir, agent_id)?.join("reader"))
}

/// The home variables ([`AgentDescription::home_variables`]) that `value_of` puts in a folder
/// in `data_dir`'s `accounts`, as agentZ sets them for an account's agent. A server started
/// from that agent's shell (an agent that relaunched the app) inherits them, and would run the
/// External account in that account's folder, where its sessions aren't.
pub fn inherited_account_variables(
    data_dir: &Path,
    descriptions: &[AgentDescription],
    value_of: impl Fn(&str) -> Option<OsString>,
) -> BTreeSet<String> {
    let accounts = data_dir.join("accounts");
    descriptions
        .iter()
        .flat_map(|description| description.home_variables.keys())
        .filter(|variable| {
            value_of(variable.as_str())
                .is_some_and(|value| Path::new(&value).starts_with(&accounts))
        })
        .cloned()
        .collect()
}

/// The API key the account in `home` logs in with, if it has one.
pub fn stored_key(home: &Path) -> Result<Option<String>> {
    let path = home.join(KEY_FILE);
    match std::fs::read_to_string(&path) {
        Ok(key) => Ok(Some(key.trim().to_string()).filter(|key| !key.is_empty())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// Keeps the key the account in `home` logs in with, or forgets it (`None`). Only the user can
/// read it, as agents keep their own logins.
pub fn store_key(home: &Path, key: Option<&str>) -> Result<()> {
    let path = home.join(KEY_FILE);
    let Some(key) = key else {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error).with_context(|| format!("removing {}", path.display()))
            }
            _ => Ok(()),
        };
    };
    std::fs::create_dir_all(home).with_context(|| format!("creating {}", home.display()))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(&path)
        .with_context(|| format!("writing {}", path.display()))?;
    std::io::Write::write_all(&mut file, key.as_bytes())
        .with_context(|| format!("writing {}", path.display()))
}

/// Deletes an account's folder, if it has one yet.
pub fn remove_home(data_dir: &Path, agent_id: &AgentId, account: AccountId) -> Result<()> {
    let home = home(data_dir, agent_id, account)?;
    match std::fs::remove_dir_all(&home) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", home.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::accounts::AccountChange;

    use super::*;

    #[test]
    fn keeps_accounts_across_loads() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("agents").join("accounts.json");
        let mock = AgentId::new("mock");
        let homes = dir.path().join("accounts");

        let mut store = AccountStore::load(Some(path.clone()), &homes);
        assert_eq!(store.get(&mock), AgentAccounts::default());
        let id = store.update(&mock, AgentAccounts::add);
        assert_eq!(store.revision(), 1);
        let failed = store.update(&mock, |accounts| {
            accounts.change(Some(AccountId(9)), AccountChange::MakeDefault)
        });
        assert!(failed.is_err());
        assert_eq!(store.revision(), 1);
        store.flush_saves();

        let store = AccountStore::load(Some(path), &homes);
        assert!(store.get(&mock).account(id).is_some());
    }

    /// An account this build can't read leaves the others, and the next one added doesn't get
    /// its number, whose folder still has its login.
    #[test]
    fn an_unreadable_account_leaves_the_others_and_its_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("agents").join("accounts.json");
        let homes = dir.path().join("accounts");
        let mock = AgentId::new("mock");
        std::fs::create_dir_all(homes.join("mock").join("3")).expect("creates");
        std::fs::create_dir_all(homes.join("mock").join("reader")).expect("creates");
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("creates");
        std::fs::write(
            &path,
            r#"{
                "mock": {"accounts": [
                    {"id": 1, "label": "Work", "at_limit": "from-the-future"},
                    {"id": 2, "network_exit": {"machine_id": "proton-id", "through": 7}},
                    {"id": "three"}
                ]},
                "other": 7
            }"#,
        )
        .expect("writes");

        let mut store = AccountStore::load(Some(path.clone()), &homes);
        let accounts = store.get(&mock);
        assert_eq!(accounts.accounts.len(), 2);
        let choices = |id: u64| {
            let account = accounts.account(AccountId(id)).expect("still there");
            &account.choices
        };
        assert_eq!(choices(1).label.as_deref(), Some("Work"));
        assert_eq!(choices(1).network_exit, None);
        assert_eq!(
            choices(2)
                .network_exit
                .as_ref()
                .map(|exit| exit.machine_id.as_str()),
            Some("proton-id"),
            "never Direct in place of an exit that can't be read"
        );
        assert_eq!(store.update(&mock, AgentAccounts::add), AccountId(4));

        // With the whole file gone too.
        std::fs::write(&path, "{").expect("writes");
        let mut store = AccountStore::load(Some(path), &homes);
        assert_eq!(store.update(&mock, AgentAccounts::add), AccountId(4));
        assert_eq!(projects::take_unreadable(dir.path()).len(), 2);
    }

    #[test]
    fn colors_accounts_kept_from_before_colors() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("accounts.json");
        std::fs::write(
            &path,
            r#"{"mock": {"accounts": [{"id": 1}, {"id": 2}], "last_id": 2}}"#,
        )
        .expect("write");
        let mock = AgentId::new("mock");
        let colors = |store: &AccountStore| {
            let accounts = store.get(&mock);
            accounts
                .listed()
                .into_iter()
                .map(|account| {
                    accounts
                        .choices(account)
                        .and_then(|choices| choices.color.clone())
                })
                .collect::<Vec<_>>()
        };

        let homes = dir.path().join("accounts");
        let store = AccountStore::load(Some(path.clone()), &homes);
        let given = colors(&store);
        assert!(given.iter().all(Option::is_some));
        assert_eq!(
            given
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            2
        );
        // Saved, so they keep them.
        assert_eq!(colors(&AccountStore::load(Some(path), &homes)), given);
    }

    #[test]
    fn keys_are_kept_for_the_user_only() {
        let dir = tempfile::tempdir().expect("temp dir");
        let home = dir.path().join("accounts").join("mock").join("1");
        assert_eq!(stored_key(&home).expect("read"), None);
        store_key(&home, Some("sk-first")).expect("store");
        store_key(&home, Some("sk-second")).expect("store");
        assert_eq!(
            stored_key(&home).expect("read").as_deref(),
            Some("sk-second")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(home.join(KEY_FILE))
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        store_key(&home, None).expect("forget");
        store_key(&home, None).expect("forget again");
        assert_eq!(stored_key(&home).expect("read"), None);
    }

    #[test]
    fn homes_stay_inside_the_data_directory() {
        let data_dir = Path::new("/data");
        assert_eq!(
            home(data_dir, &AgentId::new("claude-acp"), AccountId(2)).expect("home"),
            Path::new("/data/accounts/claude-acp/2")
        );
        for agent_id in ["..", "a/b", "/etc", ""] {
            assert!(home(data_dir, &AgentId::new(agent_id), AccountId(1)).is_err());
        }

        let dir = tempfile::tempdir().expect("temp dir");
        let mock = AgentId::new("mock");
        remove_home(dir.path(), &mock, AccountId(1)).expect("nothing to remove");
        let home = home(dir.path(), &mock, AccountId(1)).expect("home");
        std::fs::create_dir_all(home.join(".mock")).expect("create");
        remove_home(dir.path(), &mock, AccountId(1)).expect("remove");
        assert!(!home.exists());
        assert!(dir.path().join("accounts").join("mock").exists());
    }

    #[test]
    fn finds_account_folders_inherited_from_an_accounts_agent() {
        let data_dir = Path::new("/data");
        let descriptions = [
            built_in_description("claude-acp").expect("claude"),
            built_in_description("devin").expect("devin"),
        ];
        let inherited = |environment: &[(&str, &str)]| {
            let environment: BTreeMap<&str, &str> = environment.iter().copied().collect();
            inherited_account_variables(data_dir, &descriptions, |variable| {
                environment.get(variable).map(OsString::from)
            })
        };

        assert_eq!(
            inherited(&[
                ("CLAUDE_CONFIG_DIR", "/data/accounts/claude-acp/3"),
                ("XDG_DATA_HOME", "/data/accounts/devin/1/.local/share"),
                // The user's own.
                ("XDG_CONFIG_HOME", "/Users/me/.config"),
                // Not a home variable.
                ("PWD", "/data/accounts/claude-acp/3"),
            ]),
            BTreeSet::from(["CLAUDE_CONFIG_DIR".to_string(), "XDG_DATA_HOME".to_string()])
        );
        // The user's own home for Claude, even beside agentZ's data.
        assert!(inherited(&[("CLAUDE_CONFIG_DIR", "/Users/me/claude")]).is_empty());
        assert!(inherited(&[("CLAUDE_CONFIG_DIR", "/data/accounts-old/1")]).is_empty());
        assert!(inherited(&[]).is_empty());
    }
}
