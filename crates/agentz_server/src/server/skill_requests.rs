//! Adding and deleting agentZ's skills, finding agents' own to import, and keeping their
//! links in every account's skills folder ([`crate::skills`]).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use agentz_protocol::agents::{AgentId, InstallState};
use agentz_protocol::skills::{
    FoundKind, FoundSkill, SKILL_FILE_NAME, Skill, SkillFile, format_skill_file,
};
use agentz_protocol::{ConnectionId, Request, Response};
use anyhow::{Context as _, Result, anyhow, bail};
use base64::Engine as _;
use util::ResultExt as _;

use super::Server;
use crate::accounts;
use crate::skills::found::{self, ScanTarget};
use crate::skills::{self, SkillTarget};

impl Server {
    pub(super) fn skill_request(&mut self, request: Request) -> Result<Response> {
        let folder = skills::folder(&self.data_dir);
        // A new skill loads on every account, whatever was chosen for one of its name before.
        let forgotten = match request {
            Request::AddSkill(files) => skills::add(&folder, &files)?,
            Request::CreateSkill {
                name,
                description,
                body,
            } => {
                skills::create(&folder, &name, &description, &body)?;
                name
            }
            Request::DeleteSkill(name) => {
                skills::delete(&folder, &name)?;
                // Its source goes with it: a skill of the name added again doesn't follow
                // the old one's repository.
                skills::change_choices(&self.data_dir, &name, |choices| {
                    choices.source = None;
                    choices.update = None;
                })?;
                name
            }
            Request::SetSkillKeptOff { name, kept_off } => {
                anyhow::ensure!(
                    self.skills.iter().any(|skill| skill.name == name),
                    "There's no skill named \"{name}\"."
                );
                skills::set_kept_off(&self.data_dir, &name, kept_off)?;
                self.list_skills();
                return Ok(Response::Ok);
            }
            Request::ReadSkill(name) => {
                return Ok(Response::SkillFiles(skills::read(&folder, &name)?));
            }
            Request::FindSkills => return Ok(Response::FoundSkills(self.find_skills())),
            Request::AdoptSkill { path } => self.adopt_skill(&folder, &path)?,
            Request::DismissSkill { thread_id, path } => {
                if let Some(thread) = self.threads.get_mut(&thread_id)
                    && thread.remove_made_skill(&path)
                {
                    self.changed_connections
                        .insert(ConnectionId::Thread(thread_id));
                }
                return Ok(Response::Ok);
            }
            request => return Err(anyhow!("not a skill request: {request:?}")),
        };
        skills::set_kept_off(&self.data_dir, &forgotten, Vec::new()).log_err();
        self.list_skills();
        Ok(Response::Ok)
    }

    /// The skills and commands of every installed agent, found where they keep them
    /// (design/skills-sharing topic 7 A).
    fn find_skills(&self) -> Vec<agentz_protocol::skills::FoundSkill> {
        self.scan_found().skills
    }

    pub(super) fn scan_found(&self) -> found::Found {
        found::find(
            &self.scan_targets(),
            &skills::folder(&self.data_dir),
            &self.skills,
        )
    }

    /// Where every installed agent loads its own skills and commands: its own home's folders,
    /// and each account's. A folder is paired with the home it must really sit under for what
    /// it holds to be adopted.
    fn scan_targets(&self) -> Vec<ScanTarget> {
        let user_home = self.skills_user_home().to_path_buf();
        let folders = |home: &Path, folders: Vec<PathBuf>| {
            folders
                .into_iter()
                .map(|folder| {
                    let anchor = if folder.starts_with(home) {
                        home.to_path_buf()
                    } else {
                        folder.parent().unwrap_or_else(|| home).to_path_buf()
                    };
                    (anchor, folder)
                })
                .collect::<Vec<_>>()
        };
        let agent_ids: BTreeSet<AgentId> = self
            .custom_agents
            .keys()
            .cloned()
            .chain(accounts::BUILT_IN_DESCRIPTIONS.map(AgentId::new))
            .collect();
        let mut targets = Vec::new();
        for agent_id in agent_ids {
            let Some(description) = self.account_description(&agent_id) else {
                continue;
            };
            if !self.agent_installed(&agent_id) {
                continue;
            }
            let home = description.external_home(&user_home);
            let skills = description
                .skill_folders(&user_home, None)
                .map(|folders| {
                    folders
                        .map(|(folder, others)| {
                            std::iter::once(folder).chain(others).collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                })
                .log_err()
                .unwrap_or_default();
            let commands = description
                .commands_folders(&user_home, None)
                .log_err()
                .unwrap_or_default();
            targets.push(ScanTarget {
                agent_id: agent_id.clone(),
                account: None,
                skills: folders(&home, skills),
                commands: folders(&home, commands),
            });
            for account in &self.accounts.get(&agent_id).accounts {
                let Ok(home) = accounts::home(&self.data_dir, &agent_id, account.id) else {
                    continue;
                };
                let skills = description
                    .skill_folders(&user_home, Some(&home))
                    .map(|folders| {
                        folders
                            .map(|(folder, others)| {
                                std::iter::once(folder).chain(others).collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    })
                    .log_err()
                    .unwrap_or_default();
                let commands = description
                    .commands_folders(&user_home, Some(&home))
                    .log_err()
                    .unwrap_or_default();
                // An account's folders are checked before they are ever read: a linked
                // ancestor (say `.mock`) must not let a scan or an adoption leave its home.
                let real = |pairs: Vec<(PathBuf, PathBuf)>| -> Vec<(PathBuf, PathBuf)> {
                    pairs
                        .into_iter()
                        .filter(|(anchor, folder)| {
                            found::check_directory(anchor, folder).log_err().is_some()
                        })
                        .collect()
                };
                targets.push(ScanTarget {
                    agent_id: agent_id.clone(),
                    account: Some(account.id),
                    skills: real(folders(&home, skills)),
                    commands: real(folders(&home, commands)),
                });
            }
        }
        targets
    }

    /// Copies the found skill or command at `path` into agentZ's skills (`folder`), as
    /// [`Request::AdoptSkill`] asks, and removes its "made the skill" notices. `path` must be
    /// exactly one the scan returned.
    fn adopt_skill(&mut self, folder: &Path, path: &Path) -> Result<String> {
        let scan = self.scan_found();
        let Some((found, home)) = scan.at(path) else {
            bail!("{} isn't a skill an agent keeps (any more)", path.display());
        };
        found::ensure_real_ancestors(home, path)?;
        // An account's own skill folder may not be a link itself; the top-level linked
        // skills of an agent's own home may.
        if found.account.is_some() && found.kind == FoundKind::Skill {
            let metadata = std::fs::symlink_metadata(path)
                .with_context(|| format!("checking {}", path.display()))?;
            anyhow::ensure!(
                !metadata.is_symlink(),
                "{} is a link, not a folder",
                path.display()
            );
        }
        let name = match found.kind {
            FoundKind::Skill => {
                // A top-level link of an agent's own is copied from where it really lives;
                // `read_dir` then follows nothing inside it.
                let real = std::fs::canonicalize(path)
                    .with_context(|| format!("resolving {}", path.display()))?;
                skills::add(folder, &skills::read_dir(&real)?)?
            }
            FoundKind::Command => {
                let metadata = std::fs::symlink_metadata(path)
                    .with_context(|| format!("checking {}", path.display()))?;
                anyhow::ensure!(
                    !metadata.is_symlink(),
                    "{} is a link, not a command file",
                    path.display()
                );
                skills::add(folder, &[command_as_skill_file(path, found)?])?
            }
        };
        // Its notices go with it, on every thread that has one.
        let dismissed: Vec<_> = self
            .threads
            .iter_mut()
            .filter_map(|(thread_id, thread)| thread.remove_made_skill(path).then_some(*thread_id))
            .collect();
        for thread_id in dismissed {
            self.changed_connections
                .insert(ConnectionId::Thread(thread_id));
        }
        Ok(name)
    }

    /// Reads the skills folder again. Their links, and who skips each, follow with the next
    /// changes sent.
    pub(super) fn list_skills(&mut self) {
        self.skills = self.listed_skills();
        self.skills_synced = false;
    }

    /// The skills in the folder, with the accounts each is kept off, where each came from
    /// and what a check found there, and whether its files still are what was added.
    fn listed_skills(&self) -> Vec<Skill> {
        let folder = skills::folder(&self.data_dir);
        let mut listed = skills::list(&folder).log_err().unwrap_or_default();
        let mut choices = skills::load_choices(&self.data_dir)
            .log_err()
            .unwrap_or_default();
        for skill in &mut listed {
            if let Some(choices) = choices.remove(&skill.name) {
                skill.kept_off = choices.kept_off;
                skill.source = choices.source;
                skill.update = choices.update;
            }
        }
        listed
    }

    /// Links the skills into every account, when they or the accounts that load them changed
    /// since the last sync. Not before the registry knows which agents are installed: until
    /// then, every one reads as not installed, and its links would be removed.
    pub(super) fn sync_skills(&mut self, registry_changed: bool) {
        if !self.registry.knows_installed()
            || (self.skills_synced
                && !registry_changed
                && self.accounts.revision() == self.skill_accounts_revision)
        {
            return;
        }
        self.skill_accounts_revision = self.accounts.revision();
        let targets = self.skill_targets();
        if self.skills_synced && targets == self.skill_targets_synced {
            return;
        }
        let listed = self.listed_skills();
        self.skills = skills::sync(&skills::folder(&self.data_dir), listed, &targets);
        self.skill_targets_synced = targets;
        self.skills_synced = true;
    }

    /// The user's home the agents' own folders sit in, where skills' links are read: the
    /// real home in production, the server's data directory in tests, which a home variable
    /// in the real environment never moves.
    pub(crate) fn skills_user_home(&self) -> &std::path::Path {
        #[cfg(test)]
        {
            &self.data_dir
        }
        #[cfg(not(test))]
        {
            self.agent_cli_home
                .as_deref()
                .unwrap_or_else(|| util::paths::home_dir().as_path())
        }
    }

    /// Whether the agent's skills load at all: a custom agent always, an installed (or
    /// installing) built-in only.
    pub(super) fn agent_installed(&self, agent_id: &AgentId) -> bool {
        self.custom_agents.contains_key(agent_id)
            || matches!(
                self.registry.install_state(agent_id),
                InstallState::Installed { .. } | InstallState::Installing
            )
    }

    /// Every account of the agents agentZ can run on accounts. The External accounts of
    /// before, their own logins' homes, are no longer among them: agentZ neither links its
    /// skills into them nor takes them out — it never writes into an agent's own home.
    /// Those of agents that aren't installed don't load the skills.
    pub(super) fn skill_targets(&self) -> Vec<SkillTarget> {
        let user_home = self.skills_user_home();
        let agent_ids: BTreeSet<AgentId> = self
            .custom_agents
            .keys()
            .cloned()
            .chain(accounts::BUILT_IN_DESCRIPTIONS.map(AgentId::new))
            .collect();
        let mut targets = Vec::new();
        for agent_id in agent_ids {
            let Some(description) = self.account_description(&agent_id) else {
                continue;
            };
            let installed = self.agent_installed(&agent_id);
            for account in &self.accounts.get(&agent_id).accounts {
                let folders = accounts::home(&self.data_dir, &agent_id, account.id)
                    .and_then(|home| description.skill_folders(user_home, Some(&home)));
                match folders {
                    Ok(Some((folder, other_folders))) => targets.push(SkillTarget {
                        agent_id: agent_id.clone(),
                        account: Some(account.id),
                        folder,
                        other_folders,
                        loads: installed,
                    }),
                    Ok(None) => {}
                    Err(error) => log::error!("finding {agent_id}'s skills folders: {error:#}"),
                }
            }
        }
        targets
    }
}

/// The command file at `path` as the `SKILL.md` adopting it writes (design/skills-sharing
/// topic 7 A): its `description` (the scan's, of its frontmatter or first line), its body
/// preserved, and `disable-model-invocation` set, so it runs only when called, as agents
/// fold commands into skills.
fn command_as_skill_file(path: &Path, found: &FoundSkill) -> Result<SkillFile> {
    let content =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let body = found::command_body(&content);
    let front = format_skill_file(&found.name, &found.description, "")?;
    let text = format!(
        "{}disable-model-invocation: true\n---\n{body}",
        front.strip_suffix("---\n").context("missing delimiter")?
    );
    Ok(SkillFile {
        path: SKILL_FILE_NAME.into(),
        data: base64::engine::general_purpose::STANDARD.encode(text),
        executable: false,
    })
}
