//! The user's own instructions, which every agent loads in agentZ threads
//! (design/skills-sharing topics 5 C and 6 B): a text kept on the machine as
//! `instructions.md` in its data directory, which each account's instructions file
//! carries — Claude's by an `@` import, every other agent's joined in with the agent's
//! own file's text behind it when "Also load each agent's own instructions" is on. A file
//! agentZ writes is marked, and one that isn't is left alone with a warning. Separately,
//! [`Server::thread_instructions`] adds what a thread's prompt itself must say: who moves
//! Claude's commands to the background, the project instructions file its agent doesn't
//! read by itself, and the project's skills it isn't to use.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use agent_thread::AgentThread;
use agentz_protocol::accounts::AgentAccount;
use agentz_protocol::agents::AgentId;
use agentz_protocol::instructions::Instructions;
use anyhow::{Context as _, Result};
use projects::{ThreadId, write_durably};
use util::ResultExt as _;

use super::Server;
use crate::accounts;
use crate::agent_settings::{read_json, write_json};
use crate::orchestration_instructions::{CLAUDE_BACKGROUND_MOVES, prompt_instructions};
use crate::skills::found::check_directory;

/// The first line of an account instructions file agentZ wrote: a file without it is the
/// user's, never overwritten.
pub(crate) const MARK: &str = "<!-- agentZ: managed instructions -->\n";

fn text_path(data_dir: &Path) -> PathBuf {
    data_dir.join("instructions.md")
}

fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join("instructions.json")
}

/// The machine's settings file: only `also_agents_own` — the text is `instructions.md`'s.
#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    #[serde(default)]
    also_agents_own: bool,
}

/// What the machine starts with: the text and the switch, both missing being the default.
pub(crate) fn load(data_dir: &Path) -> Result<Instructions> {
    let text = match std::fs::read_to_string(text_path(data_dir)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("reading {}", text_path(data_dir).display()));
        }
    };
    let stored = read_json::<Stored>(&settings_path(data_dir))?.unwrap_or(Stored {
        also_agents_own: false,
    });
    Ok(Instructions {
        text,
        also_agents_own: stored.also_agents_own,
    })
}

/// `contents` atomically in `path` (renamed into place, as `write_json` does), through a
/// temporary file of its own name — never a fixed one a link could be planted at.
fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    let temporary = tempfile::NamedTempFile::new_in(path.parent().context("missing folder")?)?;
    write_durably(path, temporary.path(), |file| {
        file.write_all(contents.as_bytes())
    })
}

/// `to` as a relative path from the directory `from`, both absolute: `..` for each level
/// of `from` past their common prefix, then the rest of `to` — `@../../../instructions.md`
/// from an account's folder to the data directory's.
fn relative_path(from: &Path, to: &Path) -> PathBuf {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = from
        .iter()
        .zip(to.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut path = PathBuf::new();
    for _ in &from[common..] {
        path.push("..");
    }
    for part in &to[common..] {
        path.push(part.as_os_str());
    }
    path
}

/// The account file's new contents: Claude imports agentZ's file and, with the switch on
/// and its own file there, that too; every other agent's file holds the joined text.
/// `file_dir` is the account file's folder the `@` imports resolve from — absolute paths
/// carry spaces on every Mac, so the machine's file goes in relative — and `user_home`
/// the agents' own home the switch's file shows as `~/` under, or by its real path when
/// a home variable relocated it.
fn contents(
    imports: bool,
    settings: &Instructions,
    file_dir: &Path,
    user_home: &Path,
    text_file: &Path,
    own: Option<String>,
    own_file: Option<&Path>,
) -> String {
    if imports {
        let mut text = format!("{MARK}@{}\n", relative_path(file_dir, text_file).display());
        if let Some(file) =
            own_file.filter(|file| std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_file()))
        {
            let import = match file.strip_prefix(user_home) {
                Ok(rest) => format!("~/{}", rest.display()),
                Err(_) => file.display().to_string(),
            };
            text.push_str(&format!("@{import}\n"));
        }
        return text;
    }
    let mut text = format!("{MARK}{}\n", settings.text.trim_end());
    if let Some(own) = own {
        let own = own.trim();
        if !own.is_empty() {
            text.push_str(&format!("\n{own}\n"));
        }
    }
    text
}

/// Writes `target` to carry the machine's instructions, or removes a file of agentZ's when
/// there's nothing for it to say. An unmarked file or a link is left alone and warned of.
/// `Some(true)` when agentZ manages the file, `Some(false)` when it warned, `None` when
/// nothing was needed.
fn sync_account_file(target: &Path, managed: Option<String>) -> Result<Option<bool>> {
    let existing = match std::fs::symlink_metadata(target) {
        Ok(metadata) if metadata.is_symlink() => return Ok(Some(false)),
        Ok(_) => Some(
            std::fs::read_to_string(target)
                .with_context(|| format!("reading {}", target.display()))?,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("reading {}", target.display())),
    };
    if let Some(existing) = &existing
        && !existing.starts_with(MARK)
    {
        // Its own file: agentZ's text is never written over it, and it's warned of only
        // when agentZ had something to write there.
        return Ok(managed.as_ref().map(|_| false));
    }
    match managed {
        Some(contents) => {
            if existing.as_deref() == Some(contents.as_str()) {
                return Ok(Some(true));
            }
            if let Some(folder) = target.parent() {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("creating {}", folder.display()))?;
            }
            write_atomic(target, &contents)
                .with_context(|| format!("writing {}", target.display()))?;
        }
        // Nothing to say any more: a file agentZ wrote goes, the user's stays.
        None if existing.is_some() => std::fs::remove_file(target)
            .with_context(|| format!("removing {}", target.display()))?,
        None => return Ok(None),
    }
    Ok(Some(true))
}

impl Server {
    /// The instructions a thread's sessions are told with their first prompt: how to use
    /// agentZ's tools when the thread's agent has them, then — whatever its control — who moves
    /// Claude's commands to the background, the project instructions file it doesn't read
    /// itself, and the skills the project keeps off.
    pub(crate) fn thread_instructions(
        &self,
        thread_id: ThreadId,
        gives_agentz: bool,
    ) -> Option<String> {
        let mut text = if gives_agentz {
            prompt_instructions(self.native_subagents)
        } else {
            String::new()
        };
        let thread = self.projects.thread(thread_id);
        if thread
            .and_then(|thread| thread.agent_id.as_deref())
            .is_some_and(|agent_id| self.is_claude_agent(&AgentId::new(agent_id)))
        {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(CLAUDE_BACKGROUND_MOVES);
        }
        let folder = self.projects.thread_folder(thread_id);
        if let (Some(thread), Some(folder)) = (thread, folder) {
            let reads: Vec<String> = thread
                .agent_id
                .as_deref()
                .map(AgentId::new)
                .and_then(|agent_id| self.account_description(&agent_id))
                .map(|description| description.project_instructions)
                .unwrap_or_default();
            // A project instructions file the agent doesn't read is told to it.
            for file in ["CLAUDE.md", "AGENTS.md"] {
                if folder.join(file).is_file() && !reads.iter().any(|reads| reads == file) {
                    text.push_str(&format!(
                        "\nThis project's instructions are in {file}; read it first."
                    ));
                    break;
                }
            }
            if let Some(project) = self.projects.project(thread.project_id) {
                for name in &project.kept_off_skills {
                    text.push_str(&format!("\nDo not use the {name} skill in this project."));
                }
            }
        }
        (!text.trim().is_empty()).then_some(text)
    }

    /// The instructions every live thread is told again: the native-subagents setting or a
    /// project's switches changed what its next prompt brings.
    pub(crate) fn refresh_thread_instructions(&mut self) {
        let given_tools: std::collections::HashSet<ThreadId> =
            self.tool_sessions.values().copied().collect();
        for thread_id in self.threads.keys().copied().collect::<Vec<_>>() {
            let instructions =
                self.thread_instructions(thread_id, given_tools.contains(&thread_id));
            if let Some(thread) = self.threads.get_mut(&thread_id) {
                thread.set_instructions(instructions);
            }
        }
    }

    /// Settings › Instructions' answers: writes `instructions.md` and its switch, then
    /// carries them into every account's file.
    pub(super) fn set_instructions(&mut self, settings: Instructions) -> Result<()> {
        if settings == self.instructions {
            return Ok(());
        }
        write_atomic(&text_path(&self.data_dir), &settings.text)?;
        write_json(
            &settings_path(&self.data_dir),
            &Stored {
                also_agents_own: settings.also_agents_own,
            },
        )?;
        self.instructions = settings;
        self.sync_instructions();
        Ok(())
    }

    /// [`Self::sync_instructions`] gated the way [`Self::sync_skills`] is: only when the
    /// installed agents or the accounts changed since the last sync.
    pub(crate) fn sync_instructions_changed(&mut self, registry_changed: bool) {
        if !self.registry.knows_installed()
            || (self.instructions_synced
                && !registry_changed
                && self.accounts.revision() == self.instructions_accounts_revision)
        {
            return;
        }
        self.instructions_accounts_revision = self.accounts.revision();
        self.instructions_synced = true;
        self.sync_instructions();
    }

    /// The files themselves may have been edited by hand — `instructions.md`, or an
    /// agent's own file the switch names — so on the accounts' sync tick, and whenever an
    /// agent starts, the machine's text is read again and the accounts' files regenerated
    /// where what they'd carry changed (a fresh `instructions-file` answer sees the edit
    /// without a `SetInstructions`). Clients learn of a moved text on the next
    /// [`Self::send_changes`].
    pub(crate) fn refresh_instruction_files(&mut self) {
        match load(&self.data_dir) {
            Ok(settings) => {
                if settings != self.instructions {
                    self.instructions = settings;
                }
            }
            Err(error) => {
                log::error!("reading {}: {error:#}", text_path(&self.data_dir).display());
            }
        }
        self.sync_instructions();
    }

    /// Every installed agent's accounts' instructions files brought in step with the
    /// machine's instructions, `instructions_warnings` naming each account whose own file
    /// agentZ left alone. Runs on every [`Self::send_changes`] since accounts and agents
    /// change without a request of their own.
    pub(crate) fn sync_instructions(&mut self) {
        let settings = self.instructions.clone();
        let text_file = text_path(&self.data_dir);
        let user_home = self.skills_user_home().to_path_buf();
        let mut warnings = Vec::new();
        for agent_id in accounts::BUILT_IN_DESCRIPTIONS
            .map(AgentId::new)
            .into_iter()
            .chain(self.custom_agents.keys().cloned())
        {
            let Some(description) = self.account_description(&agent_id) else {
                continue;
            };
            if !self.agent_installed(&agent_id) {
                continue;
            }
            let imports = agent_id.0 == "claude-acp";
            let own_file = if settings.also_agents_own {
                description
                    .external_instructions_file(&user_home)
                    .log_err()
                    .flatten()
            } else {
                None
            };
            // The agent's own text is read only with the switch on, and only when it's a
            // plain file — a link's target is none of agentZ's business, and no other
            // config of the agent's is ever read.
            let own = if imports {
                None
            } else {
                own_file
                    .as_ref()
                    .filter(|file| std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_file()))
                    .and_then(|file| std::fs::read_to_string(file).log_err())
            };
            for account in &self.accounts.get(&agent_id).accounts {
                let Ok(home) = accounts::home(&self.data_dir, &agent_id, account.id) else {
                    continue;
                };
                let Some(target) = description
                    .account_instructions_file(&home)
                    .log_err()
                    .flatten()
                else {
                    continue;
                };
                // Never write into a linked folder or one that left the account's home:
                // every ancestor from the data directory down is a plain directory.
                let Some(folder) = target.parent() else {
                    continue;
                };
                if check_directory(&self.data_dir, folder).log_err().is_none() {
                    warnings.push(AgentAccount {
                        agent_id: agent_id.clone(),
                        account: Some(account.id),
                    });
                    continue;
                }
                let managed =
                    (!settings.text.trim().is_empty() || settings.also_agents_own).then(|| {
                        contents(
                            imports,
                            &settings,
                            folder,
                            &user_home,
                            &text_file,
                            own.clone(),
                            own_file.as_deref(),
                        )
                    });
                match sync_account_file(&target, managed).log_err() {
                    Some(Some(false)) => warnings.push(AgentAccount {
                        agent_id: agent_id.clone(),
                        account: Some(account.id),
                    }),
                    _ => {}
                }
            }
        }
        self.instructions_warnings = warnings;
    }
}

/// What a thread's session is told, once started: the full set of instructions for it.
pub(super) fn give_thread_instructions(
    server: &Server,
    thread: &mut AgentThread,
    thread_id: ThreadId,
    gives_agentz: bool,
) {
    thread.set_instructions(server.thread_instructions(thread_id, gives_agentz));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Claude's `@` imports resolve from the account file's folder: the machine's file is
    /// relative — absolute paths carry spaces on every Mac — and the agent's own is `~/`
    /// at its usual place, or by its real path when a home variable moved it.
    #[test]
    fn imports_are_relative_and_home_rooted() {
        let home = tempfile::tempdir().expect("home");
        let data_dir = home.path().join("Library/Application Support/agentZ");
        let file_dir = data_dir.join("accounts/claude-acp/1");
        let settings = Instructions {
            text: "Be kind.".into(),
            also_agents_own: true,
        };
        let own_file = home.path().join(".claude/CLAUDE.md");
        std::fs::create_dir_all(own_file.parent().expect("folder")).expect("folder");
        std::fs::write(&own_file, "Mine.\n").expect("its own file");
        assert_eq!(
            contents(
                true,
                &settings,
                &file_dir,
                home.path(),
                &text_path(&data_dir),
                None,
                Some(&own_file),
            ),
            format!("{MARK}@../../../instructions.md\n@~/.claude/CLAUDE.md\n")
        );
        // A file the agent's home moved out of `~` goes in by its real path.
        let moved = tempfile::tempdir().expect("moved home");
        let moved_file = moved.path().join("moved home/.claude/CLAUDE.md");
        std::fs::create_dir_all(moved_file.parent().expect("folder")).expect("folder");
        std::fs::write(&moved_file, "Mine.\n").expect("file");
        assert_eq!(
            contents(
                true,
                &settings,
                &file_dir,
                home.path(),
                &text_path(&data_dir),
                None,
                Some(&moved_file),
            ),
            format!(
                "{MARK}@../../../instructions.md\n@{}\n",
                moved_file.display()
            )
        );
    }
}
