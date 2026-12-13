//! Skills and commands found where installed agents keep their own, offered to import into
//! agentZ's (design/skills-sharing topics 1 C, 7 A): the skills folders of each agent's own
//! home and every account's, and the folders its slash commands live in, all scanned without
//! writing anywhere. A folder several agents load is scanned once, and what it holds is
//! offered for every one of them. agentZ's own links are left out; a skill it already has by
//! name shows as `already_added`. A skill's folder may itself be a link to where the agent
//! really keeps it, but nothing it holds may be (see [`super::read_dir`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::skills::{
    FoundKind, FoundSkill, SKILL_FILE_NAME, Skill, parse_frontmatter, validate_name,
};
use anyhow::{Context as _, Result};
use util::ResultExt as _;

/// Where one agent loads its own skills and commands, `account` being the account whose home
/// they sit in, or `None` for the agent's own.
#[derive(Clone, Debug)]
pub struct ScanTarget {
    pub agent_id: AgentId,
    pub account: Option<AccountId>,
    /// The skills folders, each with the folder they must really sit under (the account's or
    /// the agent's home) for what they hold to be adopted.
    pub skills: Vec<(PathBuf, PathBuf)>,
    /// The command folders, paired the same way.
    pub commands: Vec<(PathBuf, PathBuf)>,
}

/// What a [`find`] scan found, with where each was found for the check adopting it makes.
pub struct Found {
    pub skills: Vec<FoundSkill>,
    /// Each found path's scan folder and home, by the path.
    origins: BTreeMap<PathBuf, Origin>,
}

struct Origin {
    home: PathBuf,
}

impl Found {
    /// The skill [`AdoptSkill`](agentz_protocol::Request::AdoptSkill) names, with the home its
    /// ancestors must really sit under.
    pub fn at(&self, path: &Path) -> Option<(&FoundSkill, &Path)> {
        let origin = self.origins.get(path)?;
        let skill = self.skills.iter().find(|skill| skill.path == path)?;
        Some((skill, &origin.home))
    }
}

/// The skills an agent's folder links into agentZ's own `skills_folder` are agentZ's, not
/// its own.
fn ours(skills_folder: &Path, path: &Path) -> bool {
    std::fs::read_link(path)
        .ok()
        .is_some_and(|to| to.parent() == Some(skills_folder))
}

/// Every part of `folder` under `root` is a plain directory — not a link, and no `..` or
/// other tricks — so reading or writing `folder` can't leave `root` through a linked
/// ancestor. Missing parts are fine: they would be created, inside `root`. `folder` must
/// start with `root`.
pub(crate) fn check_directory(root: &Path, folder: &Path) -> Result<()> {
    let mut path = root.to_path_buf();
    for part in folder.strip_prefix(root)?.components() {
        anyhow::ensure!(
            matches!(part, std::path::Component::Normal(_)),
            "Invalid folder"
        );
        path.push(part);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                anyhow::ensure!(meta.is_dir(), "{} is not a plain directory", path.display())
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

/// A folder's entries that are folders — the skills it holds. The folder itself and, when
/// `allow_links`, the linked folders in it are followed, but nothing else. An account's
/// folder never trusts them (`allow_links` off): where a link there really points could be
/// anywhere.
fn skill_dirs(folder: &Path, allow_links: bool) -> Vec<PathBuf> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            log::warn!("scanning {}: {error:#}", folder.display());
            return Vec::new();
        }
    };
    entries
        .filter_map(|entry| {
            let entry = entry.log_err()?;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') || !entry.path().is_dir() {
                return None;
            }
            if !allow_links && entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
                return None;
            }
            Some(entry.path())
        })
        .collect()
}

/// The paths of the skills `folders` hold, leaving out agentZ's links — the baseline a turn
/// starts with, whose new entries afterwards are the skills it made (topic 2 B). Only for
/// accounts' folders, which never trust linked skill folders.
pub fn account_skills(folders: &[PathBuf], skills_folder: &Path) -> BTreeSet<PathBuf> {
    folders
        .iter()
        .flat_map(|folder| skill_dirs(folder, false))
        .filter(|path| !ours(skills_folder, path))
        .collect()
}

/// The name and description of the skill folder at `path`, or `None` when it has no readable
/// `SKILL.md` (a linked `SKILL.md` reads as none: it's never followed).
pub(crate) fn skill_at(path: &Path) -> Option<(String, String)> {
    let file = path.join(SKILL_FILE_NAME);
    let metadata = std::fs::symlink_metadata(&file).log_err()?;
    if metadata.is_symlink() || !metadata.is_file() {
        return None;
    }
    let content = std::fs::read_to_string(&file).log_err()?;
    let frontmatter = parse_frontmatter(&content)
        .with_context(|| format!("reading {}", file.display()))
        .log_err()?;
    Some((frontmatter.name, frontmatter.description))
}

/// A command file's frontmatter block and its body: the `---`-delimited YAML it may start
/// with, and all that's after its closing delimiter.
fn split_command(content: &str) -> (Option<&str>, &str) {
    let trimmed = content.trim_start();
    if !trimmed.starts_with("---") {
        return (None, trimmed);
    }
    let Some(end) = trimmed[3..].find("\n---").map(|index| 3 + index + 1) else {
        return (None, trimmed);
    };
    let body = trimmed[end..]
        .split_once('\n')
        .map(|(_, body)| body)
        .unwrap_or_default();
    (Some(&trimmed[..end]), body)
}

/// A command file's body, which its adopted `SKILL.md` keeps.
pub(crate) fn command_body(content: &str) -> &str {
    split_command(content).1
}

/// A command file's description: its frontmatter's `description` if it has one, else its
/// first nonempty line, as the dialog shows it.
fn command_description(content: &str) -> String {
    let (frontmatter, body) = split_command(content);
    if let Some(serde_yaml_ng::Value::Mapping(meta)) = frontmatter
        .and_then(|frontmatter| serde_yaml_ng::from_str::<serde_yaml_ng::Value>(frontmatter).ok())
        && let Some(description) = meta
            .get(serde_yaml_ng::Value::from("description"))
            .and_then(|value| value.as_str())
    {
        return description.trim().to_string();
    }
    body.lines()
        .find_map(|line| (!line.trim().is_empty()).then(|| line.trim().to_string()))
        .unwrap_or_default()
}

/// The folders `targets` name, grouped so each is scanned once, with every agent that loads
/// it and the one account that owns it (`None` where several do, or the agent does itself).
pub fn find(targets: &[ScanTarget], skills_folder: &Path, added: &[Skill]) -> Found {
    let mut skill_groups: BTreeMap<PathBuf, Group> = BTreeMap::new();
    let mut command_groups: BTreeMap<PathBuf, Group> = BTreeMap::new();
    for target in targets {
        for (home, folder) in &target.skills {
            skill_groups.entry(folder.clone()).or_default().add(
                target.agent_id.clone(),
                target.account,
                home.clone(),
            );
        }
        for (home, folder) in &target.commands {
            command_groups.entry(folder.clone()).or_default().add(
                target.agent_id.clone(),
                target.account,
                home.clone(),
            );
        }
    }
    let mut found = Found {
        skills: Vec::new(),
        origins: BTreeMap::new(),
    };
    for (folder, group) in &skill_groups {
        // A skill folder that is itself a link is fine in an agent's own home; an account's
        // folder never trusts them.
        let account_owned = group.account().is_some();
        for path in skill_dirs(folder, !account_owned) {
            if ours(skills_folder, &path) {
                continue;
            }
            let Some((name, description)) = skill_at(&path) else {
                continue;
            };
            let already_added = added.iter().any(|skill| {
                skill.name == name
                    || path
                        .file_name()
                        .is_some_and(|file| file == skill.name.as_str())
            });
            found.skills.push(FoundSkill {
                name,
                description,
                path: path.clone(),
                agents: group.agents(),
                account: group.account(),
                kind: FoundKind::Skill,
                already_added,
            });
            found.origins.insert(
                path,
                Origin {
                    home: group.home.clone(),
                },
            );
        }
    }
    for (folder, group) in &command_groups {
        // A command folder under a linked folder is never scanned: where it really lives
        // could be anywhere.
        if let Err(error) = check_directory(&group.home, folder) {
            log::warn!("skipping commands folder {}: {error:#}", folder.display());
            continue;
        }
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                log::warn!("scanning {}: {error:#}", folder.display());
                continue;
            }
        };
        for entry in entries.filter_map(|entry| entry.log_err()) {
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(_) => continue,
            };
            // A linked command is never followed.
            if !kind.is_file() {
                continue;
            }
            let name = entry.file_name();
            let Some(stem) = name
                .to_str()
                .and_then(|name| name.strip_suffix(".md"))
                .map(str::to_string)
            else {
                continue;
            };
            // Offered only as a skill that could actually be made of it.
            if validate_name(&stem).is_err() {
                continue;
            }
            let path = entry.path();
            let content = match std::fs::read_to_string(&path) {
                Ok(content) => content,
                Err(error) => {
                    log::warn!("reading {}: {error:#}", path.display());
                    continue;
                }
            };
            let description = command_description(&content);
            if description.is_empty() {
                continue;
            }
            let already_added = added.iter().any(|skill| skill.name == stem);
            found.skills.push(FoundSkill {
                name: stem,
                description,
                path: path.clone(),
                agents: group.agents(),
                account: group.account(),
                kind: FoundKind::Command,
                already_added,
            });
            found.origins.insert(
                path,
                Origin {
                    home: group.home.clone(),
                },
            );
        }
    }
    found
        .skills
        .sort_by(|a, b| a.name.cmp(&b.name).then(a.path.cmp(&b.path)));
    found
}

/// The agents that load one folder, and the account it belongs to.
struct Group {
    agents: BTreeSet<AgentId>,
    accounts: BTreeSet<Option<AccountId>>,
    /// Where the folder must really sit to adopt what it holds: the deepest home it's under.
    home: PathBuf,
}

impl Group {
    fn add(&mut self, agent_id: AgentId, account: Option<AccountId>, home: PathBuf) {
        self.agents.insert(agent_id);
        self.accounts.insert(account);
        if home.components().count() > self.home.components().count() {
            self.home = home;
        }
    }

    fn agents(&self) -> Vec<AgentId> {
        self.agents.iter().cloned().collect()
    }

    /// The folder is an account's only if every agent that loads it there loads it on that
    /// same account.
    fn account(&self) -> Option<AccountId> {
        match self.accounts.iter().next() {
            Some(account) if self.accounts.len() == 1 => *account,
            _ => None,
        }
    }
}

impl Default for Group {
    fn default() -> Self {
        Self {
            agents: BTreeSet::new(),
            accounts: BTreeSet::new(),
            home: PathBuf::new(),
        }
    }
}

/// `path` may be adopted: it sits under `home`, and no folder between them, `home` included,
/// is a link — else what it holds could sit anywhere but where it was found. `path` itself
/// may be one for a skill, never for a command file.
pub fn ensure_real_ancestors(home: &Path, path: &Path) -> Result<()> {
    anyhow::ensure!(
        path.starts_with(home),
        "{} isn't a skill an agent keeps",
        path.display()
    );
    for ancestor in path.ancestors().skip(1) {
        if !ancestor.starts_with(home) {
            break;
        }
        let metadata = std::fs::symlink_metadata(ancestor)
            .with_context(|| format!("checking {}", ancestor.display()))?;
        anyhow::ensure!(
            !metadata.is_symlink(),
            "{} is a link, not a folder",
            ancestor.display()
        );
        if ancestor == home {
            break;
        }
    }
    Ok(())
}
