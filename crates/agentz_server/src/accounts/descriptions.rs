//! What agentZ knows about each agent it can run on several accounts.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use agentz_protocol::accounts::AccountSupport;
use agentz_protocol::agents::AgentCommand;
use agentz_protocol::models::ModelGrammar;
use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use super::{LoginCheck, LoginSync, Reader};

/// The skills folder Codex, Devin, Grok, OpenCode and others read whatever their home, in the
/// user's home.
pub const SHARED_SKILLS_FOLDER: &str = ".agents/skills";

/// How an agent keeps its login, sessions and settings in a folder agentZ chooses. A custom
/// agent can have one in `agents/custom.json`, under `accounts`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentDescription {
    /// Variables that move the agent's config, login and sessions, each to a folder in the
    /// account's home (`""` being the home itself).
    pub home_variables: BTreeMap<String, String>,
    /// Folders those variables move that hold other programs' files too (`XDG_CONFIG_HOME`'s),
    /// by their path in the home, each with the agent's own entries there. Every other entry of
    /// the user's folder is linked into the home's, so the programs the agent runs still find
    /// theirs (`gh`'s login, `git`'s config).
    pub shared_folders: BTreeMap<String, Vec<String>>,
    /// Entries of the External account's home that every account's home links to instead of
    /// keeping its own, by their path in a home: Grok's `bin`, where its npm launcher keeps
    /// the binary it runs, and its updates put the new one.
    pub external_links: Vec<String>,
    /// Switches that keep the login in a file in the home, where it would otherwise go to a
    /// keychain entry every home shares.
    pub file_storage: BTreeMap<String, String>,
    /// Files a new account's home starts with, by their path in it, such as settings that differ
    /// from the agent's defaults.
    pub home_files: BTreeMap<String, String>,
    /// The agent's own settings files, by their path in a home, which "Copy settings from"
    /// copies. Never its login.
    pub settings_files: Vec<String>,
    /// Settings in those files that belong to the login they were made with, by file and JSON
    /// pointer, which a copy leaves out: Devin's organization.
    pub login_settings: BTreeMap<String, Vec<String>>,
    /// Where the agent keeps what a home variable would move, when none is set: the External
    /// account's home, relative to the user's home.
    pub normal_home: String,
    /// Variables the agent takes as a login, which would override the account's own.
    pub login_variables: Vec<String>,
    /// Variables the agent runs with on every account, the External one included, unless the
    /// account's Environment sets them.
    pub variables: BTreeMap<String, String>,
    /// Variables that turn on the agent's ACP v2, added to `variables` while agents are asked
    /// for v2 (Settings › General › Experimental).
    pub acp_v2_variables: BTreeMap<String, String>,
    /// The folders the agent loads skills from, by their path in a home. agentZ links its own
    /// skills into the first but the shared one ([`crate::skills`]).
    pub skills_folders: Vec<String>,
    /// Folders outside the home it loads skills from whatever its home, by their path in the
    /// user's home (`~/.agents/skills`). A skill there is the agent's own, as one in the others.
    pub outside_skills_folders: Vec<String>,
    /// The folders the agent loads slash commands from, by their path in a home, which
    /// Find Skills offers to import as skills (design/skills-sharing topic 7 A): Claude's
    /// and Qoder's `commands`, Codex's `prompts`.
    pub commands_folders: Vec<String>,
    /// The folders it reads skills from in a project checkout, relative to it
    /// (design/skills-sharing topic 3 B). The first is where a shared project's skills are
    /// linked into; a skill already in a folder it reads is never linked for it.
    pub project_skills_folders: Vec<String>,
    /// The instructions files it reads in a project checkout (`["CLAUDE.md", "AGENTS.md"]`):
    /// a checkout's file the agent doesn't read is told to it (topic 6 B).
    pub project_instructions: Vec<String>,
    /// Where the account's file for the user's own instructions goes in its home, relative
    /// to it (topic 5 C). `None` where the agent has no documented one.
    pub instructions_file: Option<String>,
    /// The CLI it is run from in a terminal on an account of it (topic 4 A). `None` where
    /// it can't be, and nothing offers a terminal on its accounts then.
    pub cli: Option<String>,
    pub login_check: LoginCheck,
    /// How agentZ reads the account's identity and limits, if it can.
    pub reader: Option<Reader>,
    /// Whether its usage is read only when something may have changed it: at login, on
    /// Refresh and after a turn, never every 5 minutes or at a reset (Antigravity's, which
    /// Google asks not to poll).
    pub no_usage_polling: bool,
    /// The agent's login method that takes a key from a variable, if it has one.
    pub key_login: Option<KeyLogin>,
    /// The vendor's page for an account's usage or billing (Open Usage Page).
    pub usage_page: Option<String>,
    /// Where the agent writes the history Stats reads its tokens from, and in what format.
    /// Without it, its usage isn't counted.
    pub history: Option<HistoryFiles>,
    /// What of an account's login syncs to the user's other machines.
    pub login_sync: LoginSync,
    /// How the agent's model values read (`design/devin-fusion`, plan §3): `Devin` folds the
    /// `fusion-<lead>-sidekick-<sidekick>` pairings into leads and sidekicks.
    pub model_grammar: ModelGrammar,
}

/// An agent's history files, which Stats reads ([`crate::usage_history`]). A custom agent
/// names them in `agents/custom.json`: `"history": {"format": "claude-code", "folder":
/// "projects"}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryFiles {
    pub format: HistoryFormat,
    /// The folder they're in, by its path in a home.
    pub folder: String,
    /// agentZ's thread titles run on the agent's CLI in its own home (Claude Code's `-p`),
    /// so their sessions there are agentZ's and read with External off too.
    #[serde(default)]
    pub title_runs: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HistoryFormat {
    /// Claude Code's transcripts, a JSON line per event, as Qoder writes them too.
    ClaudeCode,
    /// Codex's rollouts, cumulative token counts, compressed with zstd once finished.
    Codex,
    /// Grok's `updates.jsonl`, the ACP updates of each session.
    Grok,
    /// Devin's `sessions.db`, an SQLite database.
    Devin,
    /// Antigravity's conversation databases, protobuf metadata in SQLite.
    Antigravity,
}

/// A login method that reads its key from the agent's environment rather than from
/// `authenticate` (Qoder's and Antigravity's API keys). agentZ keeps an account's key in its folder and
/// starts the account's agent with the key in `variable`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyLogin {
    /// The method's id among the agent's login methods.
    pub method: String,
    pub variable: String,
    /// How agentZ reads an account that logs in with a key, in place of the agent's `reader`.
    pub reader: Option<Reader>,
}

/// The registry agents agentZ has a description of.
pub const BUILT_IN: [&str; 6] = [
    "claude-acp",
    "codex-acp",
    "devin",
    "grok-build",
    "antigravity-acp",
    "qoder",
];

/// The description of a registry agent, by its id.
pub fn built_in(agent_id: &str) -> Option<AgentDescription> {
    match agent_id {
        "claude-acp" => Some(super::claude::description()),
        "codex-acp" => Some(super::codex::description()),
        "devin" => Some(super::devin::description()),
        "grok-build" => Some(super::grok::description()),
        "antigravity-acp" => Some(super::antigravity::description()),
        "qoder" => Some(super::qoder::description()),
        _ => None,
    }
}

impl AgentDescription {
    /// What clients learn of it, with its accounts' folders in `folder`.
    pub fn support(&self, folder: PathBuf) -> AccountSupport {
        AccountSupport {
            folder,
            reads_usage: self.reader.is_some()
                || self
                    .key_login
                    .as_ref()
                    .is_some_and(|key_login| key_login.reader.is_some()),
            usage_page: self.usage_page.clone(),
            copies_settings_files: !self.settings_files.is_empty(),
            loads_skills: self
                .skill_folders(util::paths::home_dir(), None)
                .ok()
                .flatten()
                .is_some(),
            login_sync: self.login_sync.support(),
            makes_long_lived_login: self.login_sync.token_login(false).is_some(),
            model_grammar: self.model_grammar,
            cli: self.cli.clone(),
            instructions_file: self.instructions_file.clone(),
        }
    }

    /// Writes the files a new account's `home` starts with.
    pub fn start_home(&self, home: &Path) -> Result<()> {
        for (path, contents) in &self.home_files {
            write_file(&inside(home, path)?, contents)?;
        }
        Ok(())
    }

    /// The agent's own home, where its CLI keeps its login (the External account's, before
    /// agentZ kept every login): the folder the server's environment moves the whole home to,
    /// as Claude takes `CLAUDE_CONFIG_DIR`, else the agent's normal one in `user_home`. No
    /// agent runs there, but every account links what `external_links` names from it.
    pub(crate) fn external_home(&self, user_home: &Path) -> PathBuf {
        self.home_variables
            .iter()
            .filter(|(_, folder)| folder.is_empty())
            .find_map(|(variable, _)| moved_folder(variable))
            .unwrap_or_else(|| user_home.join(&self.normal_home))
    }

    /// `path` in the External account's home (`user_home` being the user's home it sits in),
    /// or in the folder a variable set in the server's environment moves it to (Devin's
    /// `.config`, by `XDG_CONFIG_HOME`).
    pub(crate) fn external_path(&self, user_home: &Path, path: &str) -> Result<PathBuf> {
        for (variable, folder) in &self.home_variables {
            if folder.is_empty() {
                continue;
            }
            if let Ok(rest) = Path::new(path).strip_prefix(folder)
                && let Some(moved) = moved_folder(variable)
            {
                return Ok(moved.join(rest));
            }
        }
        inside(&self.external_home(user_home), path)
    }

    /// Where an account loads skills from, `home` being its folder (`None` for the agent's
    /// own, in `user_home`): the folder agentZ links its skills into, and the others, where
    /// a skill is the agent's own. `None` without any to link into.
    pub fn skill_folders(
        &self,
        user_home: &Path,
        home: Option<&Path>,
    ) -> Result<Option<(PathBuf, Vec<PathBuf>)>> {
        let mut folders = self
            .skills_folders
            .iter()
            .map(|path| match home {
                Some(home) => inside(home, path),
                None => self.external_path(user_home, path),
            })
            .collect::<Result<Vec<_>>>()?;
        // agentZ never writes into the folder many agents read whatever their home.
        let shared = user_home.join(SHARED_SKILLS_FOLDER);
        let Some(index) = folders.iter().position(|folder| *folder != shared) else {
            return Ok(None);
        };
        let folder = folders.remove(index);
        for path in &self.outside_skills_folders {
            folders.push(inside(user_home, path)?);
        }
        Ok(Some((folder, folders)))
    }

    /// The account's file for the user's own instructions in its `home`
    /// (design/skills-sharing topic 5 C): `None` where the agent has no documented one.
    pub(crate) fn account_instructions_file(&self, home: &Path) -> Result<Option<PathBuf>> {
        self.instructions_file
            .as_deref()
            .map(|path| inside(home, path))
            .transpose()
    }

    /// The agent's own instructions file in the user's home, which "Also load each agent's
    /// own instructions" follows agentZ's text with.
    pub(crate) fn external_instructions_file(&self, user_home: &Path) -> Result<Option<PathBuf>> {
        self.instructions_file
            .as_deref()
            .map(|path| self.external_path(user_home, path))
            .transpose()
    }

    /// Where an account loads slash commands from, `home` being its folder (`None` for the
    /// agent's own, in `user_home`), which Find Skills scans as [`skill_folders`] does.
    pub fn commands_folders(&self, user_home: &Path, home: Option<&Path>) -> Result<Vec<PathBuf>> {
        self.commands_folders
            .iter()
            .map(|path| match home {
                Some(home) => inside(home, path),
                None => self.external_path(user_home, path),
            })
            .collect()
    }

    /// Copy settings from: the settings files of the home `from` (none for Nothing) in place
    /// of `home`'s. A file the home starts with keeps its settings over a copied one, when both
    /// are JSON objects.
    pub fn copy_settings_files(&self, from: Option<&Path>, home: &Path) -> Result<()> {
        for path in &self.settings_files {
            let target = inside(home, path)?;
            let source = from
                .map(|from| inside(from, path))
                .transpose()?
                .filter(|source| source.is_file());
            let start = self.home_files.get(path);
            let Some(source) = source else {
                match start {
                    Some(start) => write_file(&target, start)?,
                    None => remove_file(&target)?,
                }
                continue;
            };
            if let Some(folder) = target.parent() {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("creating {}", folder.display()))?;
            }
            // A copy keeps the file's permissions, since settings can hold keys.
            std::fs::copy(&source, &target)
                .with_context(|| format!("copying {} to {}", source.display(), target.display()))?;
            let login_settings = self.login_settings.get(path);
            if start.is_none() && login_settings.is_none() {
                continue;
            }
            let copied = std::fs::read_to_string(&target)
                .with_context(|| format!("reading {}", target.display()))?;
            let mut changed = start.and_then(|start| keep_settings(&copied, start));
            if let Some(pointers) = login_settings {
                let settings = changed.as_deref().unwrap_or(&copied);
                changed = without_settings(settings, pointers).or(changed);
            }
            if let Some(changed) = changed {
                write_file(&target, &changed)?;
            }
        }
        Ok(())
    }

    /// Links the user's entries into the account `home`'s shared folders, and removes links
    /// to entries that are gone; then links the External account's entries in
    /// `external_links`, once they're there. Run before each start of the account's agent, so
    /// it finds what the user added since.
    pub fn link_shared_folders(&self, home: &Path) -> Result<()> {
        for path in &self.external_links {
            let link = inside(home, path)?;
            let target = self.external_path(util::paths::home_dir(), path)?;
            if std::fs::symlink_metadata(&link).is_ok() || !target.exists() {
                continue;
            }
            if let Some(folder) = link.parent() {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("creating {}", folder.display()))?;
            }
            link_target(&target, &link)?;
        }
        for (path, own) in &self.shared_folders {
            let folder = inside(home, path)?;
            let user_folder = self
                .home_variables
                .iter()
                .filter(|(_, moved)| moved.as_str() == path.as_str())
                .find_map(|(variable, _)| moved_folder(variable))
                .unwrap_or_else(|| util::paths::home_dir().join(path));
            link_entries(&folder, &user_folder, own)?;
        }
        Ok(())
    }

    /// Makes `command` run on an agentZ account whose folder is `home`: the server's
    /// environment without the agent's login variables, then the description's `variables`
    /// (with its `acp_v2_variables` when `acp_v2` is on), then the account's Environment
    /// (`account_env`), then the home variables and file storage switches, then the key it logs
    /// in with, if any. A login variable set in the account's Environment stays, since the user
    /// set it on purpose.
    pub fn apply(
        &self,
        command: &mut AgentCommand,
        account_env: BTreeMap<String, String>,
        home: &Path,
        key: Option<String>,
        acp_v2: bool,
    ) {
        for variable in &self.login_variables {
            command.env.remove(variable);
        }
        let acp_v2_variables = self.acp_v2_variables.iter().filter(|_| acp_v2);
        command.env.extend(
            self.variables
                .iter()
                .chain(acp_v2_variables)
                .map(|(variable, value)| (variable.clone(), value.clone())),
        );
        command.env.extend(account_env);
        for (variable, folder) in &self.home_variables {
            let path = if folder.is_empty() {
                home.to_path_buf()
            } else {
                home.join(folder)
            };
            command
                .env
                .insert(variable.clone(), path.to_string_lossy().into_owned());
        }
        command.env.extend(
            self.file_storage
                .iter()
                .map(|(variable, value)| (variable.clone(), value.clone())),
        );
        if let (Some(key_login), Some(key)) = (&self.key_login, key) {
            command.env.insert(key_login.variable.clone(), key);
        }
        let env = &command.env;
        command.env_remove.extend(
            self.login_variables
                .iter()
                .filter(|variable| !env.contains_key(*variable))
                .cloned(),
        );
    }
}

/// Where a home variable moves part of the agent's home to, from the server's environment.
/// Homes a server was given (tests' own, or `agent_cli_home`'s) are never moved by it.
fn moved_folder(variable: &str) -> Option<PathBuf> {
    #[cfg(test)]
    {
        let _ = variable;
        None
    }
    #[cfg(not(test))]
    {
        std::env::var_os(variable).map(PathBuf::from)
    }
}

/// `path` in `home`. A custom agent names these paths, so one must not reach outside it.
pub(super) fn inside(home: &Path, path: &str) -> Result<PathBuf> {
    anyhow::ensure!(
        !path.is_empty()
            && Path::new(path)
                .components()
                .all(|component| matches!(component, Component::Normal(_))),
        "{path} isn't a path inside an account's home"
    );
    Ok(home.join(path))
}

pub(super) fn write_file(path: &Path, contents: &str) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .with_context(|| format!("creating {}", folder.display()))?;
    }
    std::fs::write(path, contents).with_context(|| format!("writing {}", path.display()))
}

pub(super) fn remove_file(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// `settings` without what `pointers` point to, when it's a JSON object that has any of them.
fn without_settings(settings: &str, pointers: &[String]) -> Option<String> {
    let mut settings: serde_json::Value = serde_json::from_str(settings).ok()?;
    settings.as_object()?;
    let mut removed = false;
    for pointer in pointers {
        let Some((parent, key)) = pointer.rsplit_once('/') else {
            continue;
        };
        removed |= settings
            .pointer_mut(parent)
            .and_then(serde_json::Value::as_object_mut)
            .and_then(|parent| parent.remove(key))
            .is_some();
    }
    if !removed {
        return None;
    }
    let mut text = serde_json::to_string_pretty(&settings).ok()?;
    text.push('\n');
    Some(text)
}

/// Links each entry of `user_folder` but the agent's `own` into `folder` where nothing of its
/// name is, and removes links into `user_folder` whose entry is gone. Nothing else in `folder`
/// changes: what the agent, or a program it ran, made there stays.
fn link_entries(folder: &Path, user_folder: &Path, own: &[String]) -> Result<()> {
    if folder == user_folder {
        return Ok(());
    }
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    for entry in
        std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))?
    {
        let link = entry
            .with_context(|| format!("reading {}", folder.display()))?
            .path();
        let Ok(target) = std::fs::read_link(&link) else {
            continue;
        };
        if target.parent() == Some(user_folder) && std::fs::symlink_metadata(&target).is_err() {
            remove_file(&link)?;
        }
    }
    let entries = match std::fs::read_dir(user_folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| format!("reading {}", user_folder.display()));
        }
    };
    for entry in entries {
        let name = entry
            .with_context(|| format!("reading {}", user_folder.display()))?
            .file_name();
        if own.iter().any(|own| std::ffi::OsStr::new(own) == name) {
            continue;
        }
        let link = folder.join(&name);
        if std::fs::symlink_metadata(&link).is_ok() {
            continue;
        }
        let target = user_folder.join(&name);
        link_target(&target, &link)?;
    }
    Ok(())
}

/// Windows distinguishes file and directory links; Unix has one call for both.
fn link_target(target: &Path, link: &Path) -> Result<()> {
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(target, link);
    #[cfg(windows)]
    let result = if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    };
    result.with_context(|| format!("linking {} to {}", link.display(), target.display()))
}

/// `copied` with the settings `start` sets, when both are JSON objects and they differ.
fn keep_settings(copied: &str, start: &str) -> Option<String> {
    let serde_json::Value::Object(mut settings) = serde_json::from_str(copied).ok()? else {
        return None;
    };
    let serde_json::Value::Object(start) = serde_json::from_str(start).ok()? else {
        return None;
    };
    if start
        .iter()
        .all(|(key, value)| settings.get(key) == Some(value))
    {
        return None;
    }
    settings.extend(start);
    let mut merged = serde_json::to_string_pretty(&settings).ok()?;
    merged.push('\n');
    Some(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_get_their_home_and_no_outside_login() {
        let description = AgentDescription {
            home_variables: BTreeMap::from([
                ("XDG_DATA_HOME".into(), "data".into()),
                ("AGENT_HOME".into(), String::new()),
            ]),
            shared_folders: BTreeMap::new(),
            external_links: Vec::new(),
            file_storage: BTreeMap::from([("AGENT_KEYRING".into(), "file".into())]),
            home_files: BTreeMap::new(),
            settings_files: Vec::new(),
            login_settings: BTreeMap::new(),
            normal_home: String::new(),
            login_variables: vec!["AGENT_API_KEY".into(), "GITHUB_TOKEN".into()],
            variables: BTreeMap::from([
                ("AGENT_SESSION_TIMEOUT".into(), "forever".into()),
                ("AGENT_LOG".into(), "quiet".into()),
            ]),
            acp_v2_variables: BTreeMap::from([("AGENT_ACP_V2".into(), "1".into())]),
            skills_folders: Vec::new(),
            outside_skills_folders: Vec::new(),
            commands_folders: Vec::new(),
            project_skills_folders: Vec::new(),
            project_instructions: Vec::new(),
            instructions_file: None,
            cli: None,
            login_check: LoginCheck::Session,
            reader: None,
            key_login: Some(KeyLogin {
                method: "agent-api-key".into(),
                variable: "AGENT_API_KEY".into(),
                reader: None,
            }),
            usage_page: None,
            no_usage_polling: false,
            history: None,
            login_sync: LoginSync::KeyAccounts,
            model_grammar: ModelGrammar::Plain,
        };
        let registry_command = AgentCommand {
            env: [
                ("AGENT_API_KEY".to_string(), "from-the-registry".to_string()),
                ("NODE_OPTIONS".to_string(), "--no-warnings".to_string()),
            ]
            .into_iter()
            .collect(),
            ..AgentCommand::default()
        };
        let account_env = BTreeMap::from([
            ("GITHUB_TOKEN".to_string(), "set-on-purpose".to_string()),
            ("AGENT_HOME".to_string(), "/elsewhere".to_string()),
            ("AGENT_LOG".to_string(), "debug".to_string()),
        ]);
        let mut command = registry_command.clone();
        description.apply(
            &mut command,
            account_env.clone(),
            Path::new("/data/accounts/agent/1"),
            None,
            false,
        );

        let env = |variable: &str| command.env.get(variable).map(String::as_str);
        assert_eq!(env("AGENT_API_KEY"), None);
        assert_eq!(env("GITHUB_TOKEN"), Some("set-on-purpose"));
        assert_eq!(env("NODE_OPTIONS"), Some("--no-warnings"));
        assert_eq!(env("AGENT_HOME"), Some("/data/accounts/agent/1"));
        assert_eq!(
            command.env.get("XDG_DATA_HOME").map(PathBuf::from),
            Some(Path::new("/data/accounts/agent/1").join("data"))
        );
        assert_eq!(env("AGENT_KEYRING"), Some("file"));
        assert_eq!(env("AGENT_SESSION_TIMEOUT"), Some("forever"));
        assert_eq!(env("AGENT_LOG"), Some("debug"));
        assert_eq!(env("AGENT_ACP_V2"), None);
        assert_eq!(command.env_remove, ["AGENT_API_KEY"]);

        // ACP v2's variables while it's on.
        let mut command = registry_command.clone();
        description.apply(
            &mut command,
            account_env.clone(),
            Path::new("/data/accounts/agent/1"),
            None,
            true,
        );
        assert_eq!(
            command.env.get("AGENT_ACP_V2").map(String::as_str),
            Some("1")
        );

        // An API-key account's own key goes in its place.
        let mut command = registry_command;
        description.apply(
            &mut command,
            account_env,
            Path::new("/data/accounts/agent/2"),
            Some("sk-account".into()),
            false,
        );
        assert_eq!(
            command.env.get("AGENT_API_KEY").map(String::as_str),
            Some("sk-account")
        );
        assert!(command.env_remove.is_empty());
    }

    #[test]
    fn custom_agents_describe_their_accounts() {
        let description: AgentDescription = serde_json::from_str(
            r#"{"home_variables": {"MOCK_HOME": ""}, "login_variables": ["MOCK_API_KEY"]}"#,
        )
        .expect("parse");
        assert_eq!(description.home_variables["MOCK_HOME"], "");
        assert!(description.file_storage.is_empty());
        assert_eq!(description.login_check, LoginCheck::Session);
        assert!(built_in("mock").is_none());
        for agent_id in BUILT_IN {
            let description = built_in(agent_id).expect("described");
            assert!(!description.skills_folders.is_empty(), "{agent_id}");
        }
    }

    #[test]
    fn skills_link_into_the_first_folder_but_the_shared_one() {
        #[cfg(not(windows))]
        let normal_home = "/normal";
        #[cfg(windows)]
        let normal_home = r"C:\normal";
        let user_home = Path::new("/user/home");
        let description = AgentDescription {
            normal_home: normal_home.into(),
            skills_folders: vec![".agent/skills".into(), ".agents/skills".into()],
            outside_skills_folders: vec![".claude/skills".into()],
            ..AgentDescription::default()
        };
        let home = Path::new("/data/accounts/agent/1");
        assert_eq!(
            description
                .skill_folders(user_home, Some(home))
                .expect("folders"),
            Some((
                home.join(".agent/skills"),
                vec![
                    home.join(".agents/skills"),
                    user_home.join(".claude/skills")
                ]
            ))
        );
        assert_eq!(
            description.skill_folders(user_home, None).expect("folders"),
            Some((
                Path::new(normal_home).join(".agent/skills"),
                vec![
                    Path::new(normal_home).join(".agents/skills"),
                    user_home.join(".claude/skills")
                ]
            ))
        );

        // An External account that has the user's home for its own.
        let description = AgentDescription {
            normal_home: user_home.to_string_lossy().into_owned(),
            skills_folders: vec![".agents/skills".into(), ".mock/skills".into()],
            ..AgentDescription::default()
        };
        assert_eq!(
            description.skill_folders(user_home, None).expect("folders"),
            Some((
                user_home.join(".mock/skills"),
                vec![user_home.join(".agents/skills")]
            ))
        );
        let description = AgentDescription {
            skills_folders: vec![".agents/skills".into()],
            ..description
        };
        assert_eq!(
            description.skill_folders(user_home, None).expect("folders"),
            None
        );
        assert_eq!(
            AgentDescription::default()
                .skill_folders(user_home, Some(home))
                .expect("folders"),
            None
        );
    }

    #[test]
    fn new_homes_start_with_their_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let home = dir.path().join("1");
        let description = AgentDescription {
            home_files: BTreeMap::from([(
                ".agent/settings.json".into(),
                r#"{"sync": false}"#.into(),
            )]),
            ..AgentDescription::default()
        };
        description.start_home(&home).expect("start");
        assert_eq!(
            std::fs::read_to_string(home.join(".agent/settings.json")).expect("read"),
            r#"{"sync": false}"#
        );

        for outside in ["../escape.json", "/etc/escape.json", ""] {
            let description = AgentDescription {
                home_files: BTreeMap::from([(outside.into(), "{}".into())]),
                ..AgentDescription::default()
            };
            assert!(description.start_home(&home).is_err(), "{outside}");
        }
        assert!(!dir.path().join("escape.json").exists());
    }

    #[test]
    fn copies_settings_files_but_keeps_what_homes_start_with() {
        let dir = tempfile::tempdir().expect("temp dir");
        let from = dir.path().join("from");
        let home = dir.path().join("1");
        let description = AgentDescription {
            home_files: BTreeMap::from([(
                ".agent/settings.json".into(),
                "{\"sync\": false}\n".into(),
            )]),
            settings_files: vec![".agent/settings.json".into(), ".agent/config.toml".into()],
            ..AgentDescription::default()
        };
        description.start_home(&home).expect("start");
        write_file(
            &from.join(".agent/settings.json"),
            r#"{"model": "opus", "sync": true}"#,
        )
        .expect("write");
        write_file(&from.join(".agent/config.toml"), "model = \"opus\"\n").expect("write");
        write_file(&from.join(".agent/login.json"), "{}").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(
                from.join(".agent/config.toml"),
                std::fs::Permissions::from_mode(0o600),
            )
            .expect("permissions");
        }

        description
            .copy_settings_files(Some(&from), &home)
            .expect("copy");
        let read = |path: &str| std::fs::read_to_string(home.join(path)).ok();
        let settings: serde_json::Value =
            serde_json::from_str(&read(".agent/settings.json").expect("settings")).expect("json");
        assert_eq!(
            settings,
            serde_json::json!({"model": "opus", "sync": false})
        );
        assert_eq!(
            read(".agent/config.toml").as_deref(),
            Some("model = \"opus\"\n")
        );
        assert_eq!(read(".agent/login.json"), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(home.join(".agent/config.toml"))
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // Nothing puts back what a new home has.
        description.copy_settings_files(None, &home).expect("copy");
        assert_eq!(
            read(".agent/settings.json").as_deref(),
            Some("{\"sync\": false}\n")
        );
        assert_eq!(read(".agent/config.toml"), None);
    }

    #[test]
    fn copies_leave_out_the_logins_settings() {
        let dir = tempfile::tempdir().expect("temp dir");
        let from = dir.path().join("from");
        let home = dir.path().join("1");
        let description = AgentDescription {
            settings_files: vec![".config/agent/config.json".into()],
            login_settings: BTreeMap::from([(
                ".config/agent/config.json".into(),
                vec!["/agent/org_id".into(), "/missing/key".into()],
            )]),
            ..AgentDescription::default()
        };
        let config = ".config/agent/config.json";
        write_file(
            &from.join(config),
            r#"{"model": "opus", "agent": {"org_id": "org-1", "theme": "dark"}}"#,
        )
        .expect("write");
        description
            .copy_settings_files(Some(&from), &home)
            .expect("copy");
        let read = || std::fs::read_to_string(home.join(config)).expect("read");
        let settings: serde_json::Value = serde_json::from_str(&read()).expect("json");
        assert_eq!(
            settings,
            serde_json::json!({"model": "opus", "agent": {"theme": "dark"}})
        );

        // A file without them, or one that isn't JSON, is copied as it is.
        for copied in [r#"{"model": "opus"}"#, "// comments\n{}"] {
            write_file(&from.join(config), copied).expect("write");
            description
                .copy_settings_files(Some(&from), &home)
                .expect("copy");
            assert_eq!(read(), copied);
        }
    }

    #[cfg(unix)]
    #[test]
    fn shared_folders_link_the_users_entries() {
        let dir = tempfile::tempdir().expect("temp dir");
        let user_folder = dir.path().join("user/.config");
        let folder = dir.path().join("1/.config");
        for entry in ["gh", "git", "agent"] {
            std::fs::create_dir_all(user_folder.join(entry)).expect("create");
        }
        write_file(&user_folder.join("gh/hosts.yml"), "github.com: {}\n").expect("write");
        write_file(&user_folder.join("starship.toml"), "").expect("write");
        // The agent's own, and what a program the agent ran wrote there.
        write_file(&folder.join("agent/config.json"), "{}").expect("write");
        write_file(&folder.join("git/config"), "").expect("write");
        let own = vec!["agent".to_string()];

        link_entries(&folder, &user_folder, &own).expect("link");
        let link = |name: &str| std::fs::read_link(folder.join(name)).ok();
        assert_eq!(link("gh"), Some(user_folder.join("gh")));
        assert_eq!(
            link("starship.toml"),
            Some(user_folder.join("starship.toml"))
        );
        assert_eq!(link("git"), None);
        assert_eq!(link("agent"), None);
        assert_eq!(
            std::fs::read_to_string(folder.join("gh/hosts.yml")).expect("through the link"),
            "github.com: {}\n"
        );

        // A link to an entry the user removed goes; a new entry gets one.
        std::fs::remove_file(user_folder.join("starship.toml")).expect("remove");
        std::fs::create_dir_all(user_folder.join("fish")).expect("create");
        link_entries(&folder, &user_folder, &own).expect("link again");
        assert_eq!(link("starship.toml"), None);
        assert!(!folder.join("starship.toml").exists());
        assert_eq!(link("fish"), Some(user_folder.join("fish")));
        // Without a folder of the user's, nothing is linked.
        link_entries(&folder, &dir.path().join("none"), &own).expect("no folder");
        assert_eq!(link("gh"), Some(user_folder.join("gh")));

        // Removing the account's home leaves the user's entries.
        std::fs::remove_dir_all(dir.path().join("1")).expect("remove the home");
        assert!(user_folder.join("gh/hosts.yml").is_file());
    }
}
