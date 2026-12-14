//! agentZ's own skills (design/accounts decisions.md §17): folders with a `SKILL.md` in
//! `skills/` in the data directory. Each is linked on its own into the skills folder of every
//! account of the agents agentZ can run on accounts, so the agents' own skills stay beside
//! them, and skipped where the agent has a skill of its own by that name. Only links into
//! `skills/` are ever removed.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use agentz_protocol::accounts::{AccountId, AgentAccount};
use agentz_protocol::agents::AgentId;
pub use agentz_protocol::skills::SKILL_FILE_NAME;
use agentz_protocol::skills::{
    FOLDER_TOO_LARGE, MAX_FOLDER_SIZE, Skill, SkillFile, SkillSource, SkillUpdate, SkippedSkill,
    format_skill_file, parse_frontmatter, validate_description, validate_name,
};
use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::agent_settings::{read_json, write_json};

pub(crate) mod found;
pub(crate) mod github;

/// Where agentZ keeps its skills.
pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("skills")
}

/// The skills folder of the scope `shared` names: the machine's `skills/`, or Shared's own
/// under `shared/` (its UI wiring is a later slice).
pub(crate) fn root(data_dir: &Path, shared: bool) -> PathBuf {
    if shared {
        data_dir.join("shared").join("skills")
    } else {
        folder(data_dir)
    }
}

/// What the accounts menu chose for one of the skills (design/accounts decisions.md §20), kept
/// in `skills.json` in the data directory by the skill's name, with where the skill came from
/// and what a check found there (skills-sharing topics 8 A, 9 A).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillChoices {
    pub kept_off: Vec<AgentAccount>,
    pub source: Option<SkillSource>,
    pub update: Option<SkillUpdate>,
}

/// The `skills.json` beside the scope's folder.
pub(crate) fn choices_path(data_dir: &Path, shared: bool) -> PathBuf {
    if shared {
        data_dir.join("shared").join("skills.json")
    } else {
        data_dir.join("skills.json")
    }
}

pub(crate) fn load_choices_in(
    data_dir: &Path,
    shared: bool,
) -> Result<BTreeMap<String, SkillChoices>> {
    Ok(read_json(&choices_path(data_dir, shared))?.unwrap_or_default())
}

pub fn load_choices(data_dir: &Path) -> Result<BTreeMap<String, SkillChoices>> {
    load_choices_in(data_dir, false)
}

/// Changes the choices of the skill named `name` in the scope; a choice that ends up empty
/// is forgotten.
pub(crate) fn change_choices(
    data_dir: &Path,
    shared: bool,
    name: &str,
    change: impl FnOnce(&mut SkillChoices),
) -> Result<()> {
    let mut choices = load_choices_in(data_dir, shared)?;
    let existed = choices.contains_key(name);
    let mut entry = choices.remove(name).unwrap_or_default();
    change(&mut entry);
    if entry != SkillChoices::default() {
        choices.insert(name.to_string(), entry);
    } else if !existed {
        // Nothing was there and nothing stays: don't write a file for it.
        return Ok(());
    }
    write_json(&choices_path(data_dir, shared), &choices)
}

/// Keeps the skill named `name` off `kept_off`, or with none, forgets what was chosen for it.
pub fn set_kept_off(data_dir: &Path, name: &str, kept_off: Vec<AgentAccount>) -> Result<()> {
    change_choices(data_dir, false, name, |choices| {
        choices.kept_off = kept_off;
    })
}

/// The skills in `folder`, by name, with no account skipping them yet. A folder whose
/// `SKILL.md` can't be read is left out, as Zed leaves it out.
pub fn list(folder: &Path) -> Result<Vec<Skill>> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error).with_context(|| format!("reading {}", folder.display())),
    };
    let mut skills = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("reading {}", folder.display()))?;
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        // Adding a skill writes it in a hidden folder first.
        if name.starts_with('.') || !entry.path().is_dir() {
            continue;
        }
        let path = entry.path().join(SKILL_FILE_NAME);
        match read_frontmatter(&path) {
            Ok(frontmatter) => skills.push(Skill {
                name,
                description: frontmatter.description,
                path,
                skipped: Vec::new(),
                kept_off: Vec::new(),
                not_loaded: Vec::new(),
                source: None,
                update: None,
                edited: false,
            }),
            Err(error) => log::warn!("leaving out the skill in {}: {error:#}", path.display()),
        }
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(skills)
}

fn read_frontmatter(path: &Path) -> Result<agentz_protocol::skills::Frontmatter> {
    let content =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse_frontmatter(&content)
}

/// Add from Folder…: `files` as a skill in `folder`, named as their `SKILL.md` says. Returns
/// its name.
pub fn add(folder: &Path, files: &[SkillFile]) -> Result<String> {
    let size: usize = files.iter().map(|file| file.data.len() / 4 * 3).sum();
    anyhow::ensure!(size <= MAX_FOLDER_SIZE, FOLDER_TOO_LARGE);
    let skill_file = files
        .iter()
        .find(|file| file.path == SKILL_FILE_NAME)
        .context("The folder has no SKILL.md.")?;
    let content = String::from_utf8(decode(&skill_file.data)?).context("reading SKILL.md")?;
    let frontmatter = parse_frontmatter(&content)?;
    validate_description(&frontmatter.description).map_err(anyhow::Error::msg)?;
    write_skill(folder, &frontmatter.name, |staging| {
        for file in files {
            let path = inside(staging, &file.path)?;
            write_file(&path, &decode(&file.data)?, file.executable)?;
        }
        Ok(())
    })?;
    Ok(frontmatter.name)
}

/// Create a Skill: a skill in `folder` with a new `SKILL.md`, as Zed's form writes it.
pub fn create(folder: &Path, name: &str, description: &str, body: &str) -> Result<()> {
    validate_name(name).map_err(anyhow::Error::msg)?;
    validate_description(description).map_err(anyhow::Error::msg)?;
    if body.trim().is_empty() {
        bail!("Body is required.");
    }
    let content = format_skill_file(name, description, body)?;
    write_skill(folder, name, |staging| {
        write_file(&staging.join(SKILL_FILE_NAME), content.as_bytes(), false)
    })
}

/// Writes a skill's files into a hidden folder, then moves it in place, so a skill is never
/// linked half written.
fn write_skill(folder: &Path, name: &str, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let target = folder.join(name);
    match std::fs::symlink_metadata(&target) {
        Ok(metadata) if metadata.is_dir() => bail!(
            "A skill named \"{name}\" already exists at {}. Pick a different name.",
            target.display()
        ),
        Ok(_) => bail!(
            "A file (not a skill directory) already exists at {}. Delete it or pick a different \
             skill name.",
            target.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("checking {}", target.display()));
        }
    }
    let staging = folder.join(format!(".adding-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&staging).with_context(|| format!("creating {}", staging.display()))?;
    let written = write(&staging).and_then(|()| {
        std::fs::rename(&staging, &target)
            .with_context(|| format!("moving the skill to {}", target.display()))
    });
    if written.is_err() {
        std::fs::remove_dir_all(&staging).ok();
    }
    written
}

/// The files of the skill named `name` in `folder`, as [`add`] takes them: a browser keeps
/// Shared's skills here and gives them to its machines (`browser_file_requests.rs`).
pub fn read(folder: &Path, name: &str) -> Result<Vec<SkillFile>> {
    validate_name(name).map_err(anyhow::Error::msg)?;
    read_dir(&folder.join(name))
}

/// The files of the skill folder `root`, read as [`read`] reads them — for found skills too,
/// whose folder may carry a name that isn't a skill's. A clone's `.git` and Finder's
/// `.DS_Store` aren't part of the skill, and no link is followed: a linked file or folder
/// stays out, so a link back up can't loop nor one out leak a file.
pub fn read_dir(root: &Path) -> Result<Vec<SkillFile>> {
    let metadata =
        std::fs::symlink_metadata(root).with_context(|| format!("reading {}", root.display()))?;
    anyhow::ensure!(
        metadata.is_dir() && !metadata.is_symlink(),
        "{} isn't a plain folder",
        root.display()
    );
    let mut files = Vec::new();
    let mut size = 0;
    let mut pending = vec![Vec::<String>::new()];
    while let Some(relative) = pending.pop() {
        let directory = relative
            .iter()
            .fold(root.to_path_buf(), |path, name| path.join(name));
        let entries = std::fs::read_dir(&directory)
            .with_context(|| format!("reading {}", directory.display()))?;
        for entry in entries {
            let entry = entry.with_context(|| format!("reading {}", directory.display()))?;
            let Some(entry_name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if entry_name == ".git" || entry_name == ".DS_Store" {
                continue;
            }
            let kind = entry
                .file_type()
                .with_context(|| format!("reading {}", entry.path().display()))?;
            if kind.is_symlink() {
                continue;
            }
            let mut names = relative.clone();
            names.push(entry_name);
            if kind.is_dir() {
                pending.push(names);
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let path = entry.path();
            let metadata =
                std::fs::metadata(&path).with_context(|| format!("reading {}", path.display()))?;
            size += metadata.len() as usize;
            anyhow::ensure!(size <= MAX_FOLDER_SIZE, FOLDER_TOO_LARGE);
            let data =
                std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            files.push(SkillFile {
                path: names.join("/"),
                data: base64::engine::general_purpose::STANDARD.encode(data),
                executable: is_executable(&metadata),
            });
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// What `files` hash to, for a skill's `source` to know its own files later: every file's
/// path, decoded length and executable bit, then its bytes — CRLF normalized for text, so a
/// checked-out clone's line endings don't read as an edit. Shared's copies use it too.
pub(crate) fn files_hash(files: &[SkillFile]) -> Result<String> {
    use sha2::Digest as _;
    let mut files: Vec<&SkillFile> = files.iter().collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut hash = sha2::Sha256::new();
    for file in files {
        let bytes = decode(&file.data)?;
        let bytes = match std::str::from_utf8(&bytes) {
            Ok(text) => text.replace("\r\n", "\n").into_bytes(),
            Err(_) => bytes,
        };
        hash.update(file.path.as_bytes());
        hash.update([0]);
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update([u8::from(file.executable)]);
        hash.update(&bytes);
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// Whether the skill `name` in `folder` still has the files `expected` hashed to. What a read
/// can't carry — a link or a special file inside it — counts as an edit, so an Update never
/// quietly drops it.
pub(crate) fn is_edited(folder: &Path, name: &str, expected: &str) -> bool {
    let root = folder.join(name);
    match edited_state(&root, expected) {
        Ok(edited) => edited,
        Err(error) => {
            log::warn!("checking {} for edits: {error:#}", root.display());
            true
        }
    }
}

fn edited_state(root: &Path, expected: &str) -> Result<bool> {
    let metadata =
        std::fs::symlink_metadata(root).with_context(|| format!("reading {}", root.display()))?;
    anyhow::ensure!(
        metadata.is_dir() && !metadata.is_symlink(),
        "{} isn't a plain folder",
        root.display()
    );
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)
            .with_context(|| format!("reading {}", directory.display()))?
        {
            let entry = entry.with_context(|| format!("reading {}", directory.display()))?;
            let kind = entry
                .file_type()
                .with_context(|| format!("reading {}", entry.path().display()))?;
            if kind.is_symlink() || (!kind.is_file() && !kind.is_dir()) {
                return Ok(true);
            }
            if kind.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    Ok(files_hash(&read_dir(root)?)? != expected)
}

/// Update's Replace: swap the skill `name` in `folder` for `files` — named as their
/// `SKILL.md` says, which must be `name` — without a moment where it's gone or half written:
/// the new folder is staged beside it, the old one kept until the new one is in place, and
/// put back if the swap fails halfway. A linked skill is never replaced.
pub(crate) fn replace(folder: &Path, name: &str, files: &[SkillFile]) -> Result<()> {
    let size: usize = files.iter().map(|file| file.data.len() / 4 * 3).sum();
    anyhow::ensure!(size <= MAX_FOLDER_SIZE, FOLDER_TOO_LARGE);
    let skill_file = files
        .iter()
        .find(|file| file.path == SKILL_FILE_NAME)
        .context("The folder has no SKILL.md.")?;
    let content = String::from_utf8(decode(&skill_file.data)?).context("reading SKILL.md")?;
    let frontmatter = parse_frontmatter(&content)?;
    validate_description(&frontmatter.description).map_err(anyhow::Error::msg)?;
    anyhow::ensure!(
        frontmatter.name == name,
        "The update is for \"{}\", not \"{name}\".",
        frontmatter.name
    );
    let target = folder.join(name);
    let metadata = std::fs::symlink_metadata(&target)
        .with_context(|| format!("there's no skill named \"{name}\" to replace"))?;
    anyhow::ensure!(
        metadata.is_dir() && !metadata.is_symlink(),
        "{} is a link, not a folder",
        target.display()
    );
    let staging = folder.join(format!(".replacing-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&staging).with_context(|| format!("creating {}", staging.display()))?;
    let staged = (|| {
        for file in files {
            let path = inside(&staging, &file.path)?;
            write_file(&path, &decode(&file.data)?, file.executable)?;
        }
        Ok::<_, anyhow::Error>(())
    })();
    if let Err(error) = staged {
        if let Err(clearing) = std::fs::remove_dir_all(&staging) {
            return Err(anyhow::Error::from(error).context(format!(
                "clearing the staging folder failed too: {clearing:#}"
            )));
        }
        return Err(error);
    }
    let old = folder.join(format!(".replaced-{}", uuid::Uuid::new_v4()));
    if let Err(error) = std::fs::rename(&target, &old) {
        if let Err(clearing) = std::fs::remove_dir_all(&staging) {
            return Err(anyhow::Error::from(error)
                .context(format!("moving {} aside", target.display()))
                .context(format!(
                    "clearing the staging folder failed too: {clearing:#}"
                )));
        }
        return Err(error).with_context(|| format!("moving {} aside", target.display()));
    }
    if let Err(error) = std::fs::rename(&staging, &target) {
        let mut error = anyhow::Error::from(error)
            .context(format!("moving the update to {}", target.display()));
        if let Err(putting_back) = std::fs::rename(&old, &target) {
            error = error.context(format!(
                "putting the old folder back failed too: {putting_back:#}"
            ));
        }
        if let Err(clearing) = std::fs::remove_dir_all(&staging) {
            error = error.context(format!(
                "clearing the staging folder failed too: {clearing:#}"
            ));
        }
        return Err(error);
    }
    // The swap is done — a stray `.replaced-*` left here is worth a warning, not an error.
    if let Err(error) = std::fs::remove_dir_all(&old) {
        log::warn!("clearing {}: {error:#}", old.display());
    }
    Ok(())
}

#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &std::fs::Metadata) -> bool {
    false
}

/// Deletes the skill named `name` in `folder`. Its links go with the next sync.
pub fn delete(folder: &Path, name: &str) -> Result<()> {
    let path = inside(folder, name)?;
    anyhow::ensure!(
        !name.starts_with('.') && !name.contains('/'),
        "There's no skill named \"{name}\"."
    );
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!("There's no skill named \"{name}\".")
        }
        Err(error) => return Err(error).with_context(|| format!("checking {}", path.display())),
    };
    if metadata.is_dir() {
        std::fs::remove_dir_all(&path)
    } else {
        std::fs::remove_file(&path)
    }
    .with_context(|| format!("removing {}", path.display()))
}

fn decode(data: &str) -> Result<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .context("decoding a skill's file")
}

/// `path` in `folder`. The client names these paths, so one must not reach outside it.
fn inside(folder: &Path, path: &str) -> Result<PathBuf> {
    anyhow::ensure!(
        !path.is_empty()
            && Path::new(path)
                .components()
                .all(|component| matches!(component, Component::Normal(_))),
        "{path} isn't a path inside a skill's folder"
    );
    Ok(folder.join(path))
}

fn write_file(path: &Path, contents: &[u8], executable: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(path, contents).with_context(|| format!("writing {}", path.display()))?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
            .with_context(|| format!("making {} executable", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    Ok(())
}

/// Where one account's agent loads skills from.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillTarget {
    pub agent_id: AgentId,
    /// `None` is the agent's own home, which agentZ no longer runs agents in.
    pub account: Option<AccountId>,
    /// The folder agentZ links its skills into.
    pub folder: PathBuf,
    /// The agent's other skills folders, in its home and outside it.
    pub other_folders: Vec<PathBuf>,
    /// Whether the account loads agentZ's skills. Its agent may not be installed, or it's the
    /// agent's own home; then agentZ's links are only removed.
    pub loads: bool,
}

impl SkillTarget {
    /// Whether the skill's accounts menu leaves it on this account.
    fn takes(&self, skill: &Skill) -> bool {
        !skill
            .kept_off
            .iter()
            .any(|kept_off| kept_off.agent_id == self.agent_id && kept_off.account == self.account)
    }
}

/// Links each of `skills` (in `folder`) into each target, except where the agent has a skill of
/// its own by that name or already loads ours from another of its folders, and removes
/// agentZ's links that aren't wanted any more. Returns the skills with the accounts that
/// skipped them.
pub fn sync(folder: &Path, mut skills: Vec<Skill>, targets: &[SkillTarget]) -> Vec<Skill> {
    // Folders other agents read too (Claude's, which Devin reads) go first, so those agents
    // see the links they end up with.
    let mut ordered: Vec<&SkillTarget> = targets.iter().collect();
    ordered.sort_by_key(|target| {
        !targets
            .iter()
            .any(|other| other.other_folders.contains(&target.folder))
    });
    for target in ordered {
        let skipped = match sync_target(folder, &skills, target) {
            Ok(skipped) => skipped,
            Err(error) => {
                log::error!("linking skills into {}: {error:#}", target.folder.display());
                continue;
            }
        };
        for (index, own) in skipped {
            skills[index].skipped.push(SkippedSkill {
                agent_id: target.agent_id.clone(),
                account: target.account,
                own,
            });
        }
    }
    skills
}

/// Returns the skills the target skips, by index, with the agent's own skill of the name.
fn sync_target(
    folder: &Path,
    skills: &[Skill],
    target: &SkillTarget,
) -> Result<Vec<(usize, PathBuf)>> {
    // Checked again for every sync, cached target or not: a linked ancestor would make
    // linking and cleanup write anywhere but into the server's data.
    found::check_directory(
        folder.parent().context("missing data directory")?,
        &target.folder,
    )?;
    let ours = |path: &Path| {
        std::fs::read_link(path)
            .ok()
            .filter(|to| to.parent() == Some(folder))
    };
    match std::fs::read_dir(&target.folder) {
        Ok(entries) => {
            for entry in entries {
                let link = entry
                    .with_context(|| format!("reading {}", target.folder.display()))?
                    .path();
                let Some(to) = ours(&link) else {
                    continue;
                };
                let is_wanted = target.loads
                    && link.file_name() == to.file_name()
                    && skills.iter().any(|skill| {
                        to.file_name() == Some(OsStr::new(&skill.name)) && target.takes(skill)
                    });
                if !is_wanted {
                    remove_link(&link)?;
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).with_context(|| format!("reading {}", target.folder.display()));
        }
    }
    if !target.loads {
        return Ok(Vec::new());
    }
    let mut skipped = Vec::new();
    for (index, skill) in skills.iter().enumerate() {
        // Its link, if it had one, went above.
        if !target.takes(skill) {
            continue;
        }
        let link = target.folder.join(&skill.name);
        // agentZ's links elsewhere (an External account's, which another agent reads too)
        // aren't the agent's own.
        let own = std::iter::once(&target.folder)
            .chain(&target.other_folders)
            .map(|other| other.join(&skill.name))
            .find(|path| std::fs::symlink_metadata(path).is_ok() && ours(path).is_none());
        let to = folder.join(&skill.name);
        // Linked into a folder it reads anyway, it would load the skill twice.
        let reached = target
            .other_folders
            .iter()
            .any(|other| ours(&other.join(&skill.name)).as_ref() == Some(&to));
        if own.is_some() || reached {
            if ours(&link).is_some() {
                remove_link(&link)?;
            }
            if let Some(own) = own {
                skipped.push((index, own));
            }
            continue;
        }
        if ours(&link).is_some() {
            continue;
        }
        std::fs::create_dir_all(&target.folder)
            .with_context(|| format!("creating {}", target.folder.display()))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&to, &link)
            .with_context(|| format!("linking {} to {}", link.display(), to.display()))?;
        #[cfg(not(unix))]
        bail!("can't link {} to {}", link.display(), to.display());
    }
    Ok(skipped)
}

fn remove_link(link: &Path) -> Result<()> {
    std::fs::remove_file(link).with_context(|| format!("removing {}", link.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, contents: &str) -> SkillFile {
        SkillFile {
            path: path.into(),
            data: base64::engine::general_purpose::STANDARD.encode(contents),
            executable: false,
        }
    }

    fn names(skills: &[Skill]) -> Vec<&str> {
        skills.iter().map(|skill| skill.name.as_str()).collect()
    }

    /// The agents skipping the skill `name`, with their own skill of the name.
    #[cfg(unix)]
    fn skipped_by(skills: &[Skill], name: &str) -> Vec<(String, PathBuf)> {
        skills
            .iter()
            .find(|skill| skill.name == name)
            .expect("listed")
            .skipped
            .iter()
            .map(|skipped| (skipped.agent_id.0.to_string(), skipped.own.clone()))
            .collect()
    }

    #[test]
    fn reads_the_frontmatter_as_zed_does() {
        let frontmatter = parse_frontmatter(
            "---\nname: review\ndescription: >\n  Review a diff\n  for bugs.\n---\n\nBody.\n",
        )
        .expect("parse");
        assert_eq!(frontmatter.name, "review");
        assert_eq!(frontmatter.description, "Review a diff for bugs.\n");

        // Only a line of exactly `---` ends it.
        let frontmatter =
            parse_frontmatter("---\nname: notes\ndescription: \"---trailing\"\n---\nBody.\n")
                .expect("parse");
        assert_eq!(frontmatter.description, "---trailing");

        for (content, error) in [
            (
                "---\nname: foo\ndescription: bar\n----\nBody.\n",
                "missing closing frontmatter",
            ),
            ("No frontmatter.", "must start with YAML frontmatter"),
            ("---\nname: review\n", "missing closing frontmatter"),
            (
                "---\nname: Review\ndescription: x\n---\n",
                "only lowercase letters",
            ),
            (
                "---\nname: review\ndescription: ' '\n---\n",
                "cannot be empty",
            ),
        ] {
            let message = format!("{:#}", parse_frontmatter(content).expect_err(content));
            assert!(message.contains(error), "{content}: {message}");
        }
    }

    #[test]
    fn skills_are_added_created_and_deleted() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().join("skills");
        assert!(list(&folder).expect("list").is_empty());

        let mut script = file("scripts/run.sh", "#!/bin/sh\necho hi\n");
        script.executable = true;
        let files = vec![
            file(
                SKILL_FILE_NAME,
                "---\nname: release-notes\ndescription: Write release notes.\n---\nSteps.\n",
            ),
            script,
        ];
        assert_eq!(add(&folder, &files).expect("add"), "release-notes");
        let added = folder.join("release-notes");
        assert_eq!(
            std::fs::read_to_string(added.join("scripts/run.sh")).expect("read"),
            "#!/bin/sh\necho hi\n"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(added.join("scripts/run.sh"))
                .expect("metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111);
        }
        let error = add(&folder, &files).expect_err("added twice");
        assert!(format!("{error:#}").contains("already exists"), "{error:#}");
        let error = add(&folder, &[file("README.md", "")]).expect_err("no SKILL.md");
        assert_eq!(error.to_string(), "The folder has no SKILL.md.");
        let outside = [files[0].clone(), file("../outside.txt", "")];
        assert!(add(&folder, &outside).is_err());
        assert!(!dir.path().join("outside.txt").exists());

        create(
            &folder,
            "review",
            "Review a diff: bugs first.",
            "Read the diff.",
        )
        .expect("create");
        assert_eq!(
            std::fs::read_to_string(folder.join("review").join(SKILL_FILE_NAME)).expect("read"),
            "---\nname: review\ndescription: 'Review a diff: bugs first.'\n---\n\nRead the diff.\n"
        );
        let error = create(&folder, "Review", "x", "y").expect_err("bad name");
        assert_eq!(
            error.to_string(),
            "Skill name must contain only lowercase letters, numbers, and hyphens"
        );
        let error = create(&folder, "empty", "x", " ").expect_err("no body");
        assert_eq!(error.to_string(), "Body is required.");

        // Folders without a SKILL.md that reads, and failed adds, aren't skills.
        std::fs::create_dir_all(folder.join("broken")).expect("create");
        std::fs::write(
            folder.join("broken").join(SKILL_FILE_NAME),
            "no frontmatter",
        )
        .expect("write");
        let skills = list(&folder).expect("list");
        assert_eq!(names(&skills), ["release-notes", "review"]);
        assert_eq!(skills[1].description, "Review a diff: bugs first.");
        assert_eq!(skills[1].path, folder.join("review").join(SKILL_FILE_NAME));

        delete(&folder, "review").expect("delete");
        assert!(delete(&folder, "review").is_err());
        assert!(delete(&folder, "..").is_err());
        assert!(delete(&folder, "../skills").is_err());
        assert_eq!(names(&list(&folder).expect("list")), ["release-notes"]);
    }

    #[cfg(unix)]
    #[test]
    fn links_skills_beside_the_agents_own() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().join("skills");
        for name in ["review", "frontend-design", "release-notes"] {
            create(&folder, name, "A skill.", "Do it.").expect("create");
        }
        let target = |name: &str, other_folders: Vec<PathBuf>, loads: bool| SkillTarget {
            agent_id: AgentId::new(name.to_string()),
            account: None,
            folder: dir.path().join(name).join("skills"),
            other_folders,
            loads,
        };
        let shared = dir.path().join("shared/skills");
        // Claude has its own frontend-design, and a skill of its own beside.
        let claude = target("claude", Vec::new(), true);
        for own in ["frontend-design", "mine"] {
            std::fs::create_dir_all(claude.folder.join(own)).expect("create");
        }
        // Devin reads Claude's folder and the shared one too: Claude's frontend-design and the
        // shared one's review are its own, and it loads the rest through Claude's links.
        let devin = target("devin", vec![claude.folder.clone(), shared.clone()], true);
        std::fs::create_dir_all(shared.join("review")).expect("create");
        // Codex isn't installed, and had a link from before.
        let codex = target("codex", Vec::new(), false);
        std::fs::create_dir_all(&codex.folder).expect("create");
        std::os::unix::fs::symlink(folder.join("review"), codex.folder.join("review"))
            .expect("link");
        // Claude's folder is synced first wherever it's listed.
        let targets = [devin.clone(), claude.clone(), codex.clone()];

        let skills = sync(&folder, list(&folder).expect("list"), &targets);
        let linked = |target: &SkillTarget, name: &str| {
            std::fs::read_link(target.folder.join(name)).ok() == Some(folder.join(name))
        };
        assert!(linked(&claude, "review") && linked(&claude, "release-notes"));
        assert!(!linked(&claude, "frontend-design"));
        assert!(claude.folder.join("mine").is_dir());
        assert!(!devin.folder.exists());
        assert!(!codex.folder.join("review").exists());
        let skipped = |name: &str| skipped_by(&skills, name);
        assert_eq!(
            skipped("frontend-design"),
            [
                ("claude".into(), claude.folder.join("frontend-design")),
                ("devin".into(), claude.folder.join("frontend-design"))
            ]
        );
        assert_eq!(skipped("review"), [("devin".into(), shared.join("review"))]);
        assert!(skipped("release-notes").is_empty());

        // A skill deleted, Devin's own review gone, and Claude no longer loading ours: Devin
        // links what it no longer gets through Claude's folder, and Claude keeps only its own.
        delete(&folder, "release-notes").expect("delete");
        std::fs::remove_dir_all(shared.join("review")).expect("remove");
        let targets = [
            devin.clone(),
            SkillTarget {
                loads: false,
                ..claude.clone()
            },
        ];
        let skills = sync(&folder, list(&folder).expect("list"), &targets);
        assert!(linked(&devin, "review"));
        assert!(!devin.folder.join("release-notes").exists());
        assert!(!devin.folder.join("frontend-design").exists());
        assert!(skills.iter().all(|skill| skill.name != "release-notes"));
        assert!(skipped_by(&skills, "review").is_empty());
        assert_eq!(
            skipped_by(&skills, "frontend-design"),
            [("devin".into(), claude.folder.join("frontend-design"))]
        );
        let mut left: Vec<String> = std::fs::read_dir(&claude.folder)
            .expect("read")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        left.sort();
        assert_eq!(left, ["frontend-design", "mine"]);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_a_skill_off_the_accounts_its_menu_unchecks() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().join("skills");
        create(&folder, "review", "A skill.", "Do it.").expect("create");
        let target = |account: Option<AccountId>| SkillTarget {
            agent_id: AgentId::new("claude"),
            account,
            folder: dir
                .path()
                .join(account.map_or_else(|| "external".to_string(), |id| id.to_string()))
                .join("skills"),
            other_folders: Vec::new(),
            loads: true,
        };
        let (external, work) = (target(None), target(Some(AccountId(1))));
        let targets = [external.clone(), work.clone()];
        let linked = |target: &SkillTarget| target.folder.join("review").exists();
        sync(&folder, list(&folder).expect("list"), &targets);
        assert!(linked(&external) && linked(&work));

        set_kept_off(
            dir.path(),
            "review",
            vec![AgentAccount {
                agent_id: AgentId::new("claude"),
                account: Some(AccountId(1)),
            }],
        )
        .expect("keep it off");
        let mut skills = list(&folder).expect("list");
        skills[0].kept_off = load_choices(dir.path()).expect("load")["review"]
            .kept_off
            .clone();
        let skills = sync(&folder, skills, &targets);
        assert!(linked(&external) && !linked(&work));
        assert!(skills[0].skipped.is_empty());

        // Every account again forgets the choice.
        set_kept_off(dir.path(), "review", Vec::new()).expect("put it back");
        assert!(load_choices(dir.path()).expect("load").is_empty());
    }
}
