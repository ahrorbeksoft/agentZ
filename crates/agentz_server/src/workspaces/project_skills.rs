//! A project's own skills, shared with every installed agent (design/skills-sharing topic
//! 3 B): "Give every agent this project's skills" links the skills a checkout keeps into
//! the skills folders the other installed agents read, inside the checkout — a project's
//! `.claude/skills/deploy` shows for Codex too as `.agents/skills/deploy`, a relative
//! link. `git`'s own `info/exclude` keeps the links out of `status`, in a marked block
//! each checkout owns since a repository's worktrees share the file. Taking the switch
//! off removes only the links the block records, and only while they still point where
//! they were made to: a link the user replaced, or made themselves, is left alone.
//!
//! The records the block holds are trusted only after they're all validated: one that
//! doesn't match what agentZ writes, or a block left open, fails the whole reconcile
//! before anything is touched. A home's own folder — the user's, an agent's — is never
//! a checkout, though a git repository may sit in it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use agentz_protocol::agents::AgentId;
use agentz_protocol::skills::ProjectSkill;
use anyhow::{Context as _, Result};
use projects::write_durably;

use crate::skills::found::{check_directory, skill_at};

/// The block marking agentZ's entries in `info/exclude`, followed by a tag each checkout's
/// own so a worktree of the same repository never cleans another's.
const MARK: &str = "# agentZ project skills";
const MARK_END: &str = "# end agentZ project skills";

/// A recorded link's target, kept as a comment above its exclude pattern.
const TARGET: &str = "# -> ";

/// The skills folders the installed agents read in a project checkout, and the one each
/// links a shared skill into ([`super::super::Server::project_skills_context`]).
#[derive(Clone, Default)]
pub(crate) struct Context {
    /// Every folder any agent reads, with the agents that read it.
    folders: BTreeMap<PathBuf, BTreeSet<AgentId>>,
    /// The folders to link a shared skill into: each agent's first.
    destinations: BTreeSet<PathBuf>,
    /// Roots a project checkout can never be, though its projects sit under them — the
    /// user's own home.
    forbidden: Vec<PathBuf>,
    /// Roots a checkout can never be or sit under — the agents' own homes, where agentZ's
    /// links would be writes into real homes.
    forbidden_under: Vec<PathBuf>,
}

impl Context {
    /// `folders` are the agent's [`AgentDescription::project_skills_folders`]
    /// (crate::accounts::descriptions): its readers always, its first a destination to link
    /// into only with `links` — an agent that isn't installed reads no linked skills. A
    /// folder that isn't a plain relative path of normal components is refused: nothing is
    /// ever linked outside a checkout or through `..`.
    pub fn add(&mut self, agent_id: AgentId, folders: &[String], links: bool) {
        for (index, folder) in folders.iter().enumerate() {
            let folder = PathBuf::from(folder);
            if !safe_relative(&folder) {
                log::warn!(
                    "{agent_id} names {folder:?} for project skills, which isn't a plain \
                     relative path; skipped"
                );
                continue;
            }
            if index == 0 && links {
                self.destinations.insert(folder.clone());
            }
            self.folders
                .entry(folder)
                .or_default()
                .insert(agent_id.clone());
        }
    }

    /// `root` a checkout is never reconciled at exactly — the user's own home as a git
    /// checkout is real agent folders — while the projects it holds sit under it.
    pub fn forbid(&mut self, root: PathBuf) {
        self.forbidden.push(root);
    }

    /// `root` a checkout is never reconciled in or under — an agent's own home.
    pub fn forbid_under(&mut self, root: PathBuf) {
        self.forbidden_under.push(root);
    }

    /// `checkout` is a home agentZ never writes into — a forbidden root itself, or under a
    /// home's root. Existing roots compare canonicalized, a link in either resolved.
    fn forbidden(&self, checkout: &Path) -> bool {
        let checkout = canonical(checkout);
        self.forbidden
            .iter()
            .any(|root| canonical(root) == checkout)
            || self
                .forbidden_under
                .iter()
                .any(|root| checkout.starts_with(canonical(root)))
    }

    fn destinations(&self) -> &BTreeSet<PathBuf> {
        &self.destinations
    }
}

/// `path` resolved through its links where it exists, as itself where it doesn't.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `path` is a safe path inside a checkout: relative, nonempty, only normal components —
/// no `..`, `.`, drive or root.
fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// The skills `checkout` holds that the installed agents find, one per name (the first
/// folder wins), sorted by name. A linked skills folder or one outside the checkout is
/// never trusted, only real folders are skills — a linked one is agentZ's own or the
/// user's, never something to read through — and a `SKILL.md` naming something else than
/// its folder is skipped: a link made for it would land under the wrong name. Nothing in a
/// forbidden root is even read.
pub(crate) fn scan(checkout: &Path, context: &Context) -> Vec<ProjectSkill> {
    if context.forbidden(checkout) {
        return Vec::new();
    }
    let mut skills: Vec<ProjectSkill> = Vec::new();
    for (folder, readers) in &context.folders {
        let path = checkout.join(folder);
        if check_directory(checkout, &path).is_err() {
            continue;
        }
        let entries = match std::fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                log::warn!("scanning {}: {error:#}", path.display());
                continue;
            }
        };
        for entry in entries.filter_map(|entry| entry.ok()) {
            let dir_name = entry.file_name();
            if dir_name.to_string_lossy().starts_with('.')
                || !entry.file_type().is_ok_and(|kind| kind.is_dir())
            {
                continue;
            }
            let Some((name, description)) = skill_at(&entry.path()) else {
                continue;
            };
            if name != dir_name.to_string_lossy() || skills.iter().any(|skill| skill.name == name) {
                continue;
            }
            skills.push(ProjectSkill {
                folder: folder.clone(),
                name,
                description,
                agents: readers.iter().cloned().collect(),
            });
        }
    }
    skills.sort_by(|a, b| a.name.cmp(&b.name));
    skills
}

/// The agents `skill` reaches once shared: its own folder's readers plus every other
/// destination's, each of which gets a link.
pub(crate) fn linked_readers(context: &Context, skill: &mut ProjectSkill) {
    for destination in context.destinations() {
        if *destination == skill.folder {
            continue;
        }
        if let Some(readers) = context.folders.get(destination) {
            for agent in readers {
                if !skill.agents.contains(agent) {
                    skill.agents.push(agent.clone());
                }
            }
        }
    }
    skill.agents.sort();
}

/// `to` as a link target from inside `from`'s folder, both relative to the checkout:
/// `.claude/skills/deploy` seen from `.agents/skills` is `../../.claude/skills/deploy`.
fn relative(from: &Path, to: &Path) -> PathBuf {
    let mut target = PathBuf::new();
    for _ in from.components() {
        target.push("..");
    }
    target.join(to)
}

/// `checkout`'s own tag on its block in `info/exclude`: the file is shared with the
/// repository's worktrees, so each checkout owns a block of its own.
fn tag(checkout: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    checkout.hash(&mut hasher);
    format!("{checkout:x}", checkout = hasher.finish() as usize)
}

/// A link the block records: its path in the checkout and the target it was made with.
struct Recorded {
    path: PathBuf,
    target: PathBuf,
}

/// `record` is one agentZ could have written: `path` is `<a known skills folder>/<valid
/// name>` and `target` exactly the relative link into a known skills folder with the same
/// name — no `..` but the exact ones reaching back to the checkout's top. The path's folder
/// may be *any* known folder, destination or not: an agent uninstalled since still leaves
/// records behind, and they must stay legible so the cleanup owns them.
fn validate_record(record: &Recorded, context: &Context) -> Result<()> {
    let path = &record.path;
    anyhow::ensure!(safe_relative(path), "bad project skills record {path:?}");
    let destination = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .context("bad project skills record")?;
    anyhow::ensure!(
        context.folders.contains_key(destination),
        "{destination:?} is no folder agentZ links skills into"
    );
    let name = path.file_name().context("bad project skills record")?;
    agentz_protocol::skills::validate_name(&name.to_string_lossy())
        .map_err(|reason| anyhow::anyhow!("bad project skills record name: {reason}"))?;
    anyhow::ensure!(
        context
            .folders
            .keys()
            .any(|folder| relative(destination, &folder.join(name)) == record.target),
        "{target:?} targets no known project skills folder",
        target = record.target
    );
    Ok(())
}

/// agentZ's block for `tag` in `text`: each `TARGET` comment followed by its pattern, the
/// whole block present or an error — one begun and never closed is malformed, as is any
/// record that isn't exactly what agentZ writes, and nothing may be touched for either.
fn parse_block(
    text: &str,
    tag: &str,
    prefix: &str,
    context: &Context,
) -> Result<Option<Vec<Recorded>>> {
    let begin = format!("{MARK} {tag}");
    let end = format!("{MARK_END} {tag}");
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        if line.trim() != begin {
            continue;
        }
        let mut recorded = Vec::new();
        let mut closed = false;
        while let Some(line) = lines.next() {
            let line = line.trim();
            if line == end {
                closed = true;
                break;
            }
            let malformed = || anyhow::anyhow!("malformed project skills exclude: {line:?}");
            let target = line.strip_prefix(TARGET).ok_or_else(malformed)?.trim();
            let pattern = lines.next().ok_or_else(malformed)?.trim();
            let path = pattern
                .strip_prefix('/')
                .and_then(|pattern| pattern.strip_prefix(prefix))
                .ok_or_else(malformed)?;
            let record = Recorded {
                path: PathBuf::from(path),
                target: PathBuf::from(target),
            };
            validate_record(&record, context).map_err(|_| malformed())?;
            recorded.push(record);
        }
        anyhow::ensure!(
            closed,
            "the project skills block in info/exclude is missing its end marker"
        );
        return Ok(Some(recorded));
    }
    Ok(None)
}

/// `text` without agentZ's block for `tag`, every other entry kept as it is — including
/// the tail of a block that was never closed, which stays the user's own text then.
fn remove_block(text: &str, tag: &str) -> String {
    let begin = format!("{MARK} {tag}");
    let end = format!("{MARK_END} {tag}");
    let mut out = String::new();
    let mut block: Vec<&str> = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        if in_block {
            if line.trim() == end {
                in_block = false;
                block.clear();
            } else {
                block.push(line);
            }
            continue;
        }
        if line.trim() == begin {
            in_block = true;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    // Never closed: it isn't a block agentZ may remove, so it stays.
    for line in block {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// `link` is the link the record made: under plain directories only, a symlink still
/// pointing where it was made to.
fn is_recorded(checkout: &Path, record: &Recorded) -> bool {
    let link = checkout.join(&record.path);
    let Some(parent) = link.parent() else {
        return false;
    };
    if check_directory(checkout, parent).is_err() {
        return false;
    }
    std::fs::read_link(&link)
        .ok()
        .is_some_and(|target| target == record.target)
}

/// `target` linked at `link`, where the platform can.
#[cfg(unix)]
fn make_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn make_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

#[cfg(not(any(unix, windows)))]
fn make_link(_target: &Path, _link: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "links aren't supported",
    ))
}

/// `text` into `exclude` in one rename: a temporary file of its own name, never a fixed
/// one a link could be planted at.
fn write_exclude(exclude: &Path, text: &str) -> Result<()> {
    let temporary =
        tempfile::NamedTempFile::new_in(exclude.parent().context("missing info folder")?)?;
    write_durably(exclude, temporary.path(), |file| {
        file.write_all(text.as_bytes())
    })
}

/// Links the checkout's skills into the folders the other agents read and excludes them
/// from `git status` (`prefix` is the checkout's path in the repository the patterns are
/// anchored at, "" for a top checkout), or with `share` off takes only its own links back.
/// A link that is no longer agentZ's — replaced, or pointed elsewhere — and anything else
/// with the name is left alone. The whole of the existing block is validated before a
/// single change is made, and links made before a failure are taken back.
pub(crate) fn sync(
    checkout: &Path,
    common_dir: &Path,
    prefix: &str,
    context: &Context,
    share: bool,
) -> Result<()> {
    anyhow::ensure!(
        !context.forbidden(checkout),
        "{} is a home agentZ never writes into",
        checkout.display()
    );
    // `info/exclude` lives in the repository's .git — that file is written too, so a
    // common dir inside a home is refused just like the checkout itself.
    anyhow::ensure!(
        !context.forbidden(common_dir),
        "{} is under a home agentZ never writes into",
        common_dir.display()
    );
    let tag = tag(checkout);
    let info = common_dir.join("info");
    let exclude = info.join("exclude");
    // No link may stand where agentZ writes: not in info's ancestors, and not the file.
    check_directory(common_dir, &info)?;
    match std::fs::symlink_metadata(&exclude) {
        Ok(metadata) => anyhow::ensure!(
            metadata.is_file() && !metadata.is_symlink(),
            "{} is a link",
            exclude.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).with_context(|| format!("reading {}", exclude.display())),
    }
    let text = match std::fs::read_to_string(&exclude) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("reading {}", exclude.display())),
    };
    let recorded = parse_block(&text, &tag, prefix, context)?.unwrap_or_default();
    let wanted: BTreeSet<(PathBuf, PathBuf)> = if share {
        let mut wanted = BTreeSet::new();
        for skill in scan(checkout, context) {
            for destination in context.destinations() {
                if *destination == skill.folder {
                    continue;
                }
                wanted.insert((
                    destination.join(&skill.name),
                    relative(destination, &skill.folder.join(&skill.name)),
                ));
            }
        }
        wanted
    } else {
        BTreeSet::new()
    };
    let mut kept: Vec<Recorded> = Vec::new();
    for record in recorded {
        let want = wanted.contains(&(record.path.clone(), record.target.clone()));
        if want && is_recorded(checkout, &record) {
            kept.push(record);
            continue;
        }
        // No longer wanted, or the link doesn't hold its record any more: it goes only
        // while it is still exactly the link that was made, under real folders.
        if is_recorded(checkout, &record) {
            let link = checkout.join(&record.path);
            std::fs::remove_file(&link).with_context(|| format!("removing {}", link.display()))?;
        }
    }
    // Every parent checked before the first link is made, so a linked folder fails the
    // reconcile as a whole rather than leaving half of it.
    for (path, _) in &wanted {
        if kept.iter().any(|record| record.path == *path) {
            continue;
        }
        let link = checkout.join(path);
        if std::fs::symlink_metadata(&link).is_ok() {
            continue;
        }
        let parent = link.parent().context("missing folder")?;
        check_directory(checkout, parent)?;
    }
    let mut created: Vec<PathBuf> = Vec::new();
    for (path, target) in &wanted {
        if kept.iter().any(|record| record.path == *path) {
            continue;
        }
        let link = checkout.join(path);
        if std::fs::symlink_metadata(&link).is_ok() {
            // Anything with the name already — the user's own, link or folder — stays.
            continue;
        }
        let parent = link.parent().context("missing folder")?;
        if let Err(error) = std::fs::create_dir_all(parent)
            .and_then(|()| make_link(target, &link))
            .with_context(|| format!("linking {}", link.display()))
        {
            for created in &created {
                if let Err(removing) = std::fs::remove_file(created) {
                    log::warn!("taking back {}: {removing}", created.display());
                }
            }
            return Err(error);
        }
        created.push(link);
        kept.push(Recorded {
            path: path.clone(),
            target: target.clone(),
        });
    }
    let mut rewritten = remove_block(&text, &tag);
    if !kept.is_empty() {
        if !rewritten.is_empty() && !rewritten.ends_with('\n') {
            rewritten.push('\n');
        }
        rewritten.push_str(&format!("{MARK} {tag}\n"));
        for record in &kept {
            rewritten.push_str(&format!(
                "{TARGET}{}\n/{prefix}{}\n",
                record.target.display(),
                record.path.display()
            ));
        }
        rewritten.push_str(&format!("{MARK_END} {tag}\n"));
    }
    if rewritten != text {
        std::fs::create_dir_all(&info).with_context(|| format!("creating {}", info.display()))?;
        write_exclude(&exclude, &rewritten)?;
    }
    Ok(())
}

/// A cloned checkout keeps its source's `info/exclude` — a pasture's `.git` is a full
/// copy — so the source's block in it is re-keyed to the clone: it records links the clone
/// holds too, their paths and targets being relative. Only the tags change. A linked
/// `.git/info` or `exclude` is refused before a single read — a pasture without `info/`
/// simply has nothing to re-key.
pub(crate) fn retag(checkout: &Path, source: &Path) -> Result<()> {
    let info = checkout.join(".git").join("info");
    let exclude = info.join("exclude");
    check_directory(checkout, &info)
        .with_context(|| format!("{} is not a plain directory", info.display()))?;
    match std::fs::symlink_metadata(&exclude) {
        Ok(metadata) => anyhow::ensure!(
            metadata.is_file() && !metadata.is_symlink(),
            "{} is a link",
            exclude.display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).with_context(|| format!("reading {}", exclude.display())),
    }
    let text = match std::fs::read_to_string(&exclude) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).with_context(|| format!("reading {}", exclude.display())),
    };
    let from = tag(source);
    let to = tag(checkout);
    if !text.contains(&format!("{MARK} {from}")) {
        return Ok(());
    }
    let text = text
        .replace(&format!("{MARK} {from}"), &format!("{MARK} {to}"))
        .replace(&format!("{MARK_END} {from}"), &format!("{MARK_END} {to}"));
    write_exclude(&exclude, &text)
}

/// The repository's `.git` — shared with its worktrees, where `info/exclude` lives — and
/// the checkout's prefix in it: "" for a top checkout, `sub/dir/` for a project in a
/// repository's subfolder, which `info/exclude` patterns are anchored under.
pub(crate) async fn repo(checkout: &Path) -> Result<(PathBuf, String)> {
    let out = crate::git::git(
        checkout,
        &["rev-parse", "--git-common-dir", "--show-prefix"],
        &[],
    )
    .await?;
    let mut lines = out.lines();
    let dir = lines.next().context("no git directory")?.trim();
    let dir = PathBuf::from(dir);
    let common_dir = if dir.is_absolute() {
        dir
    } else {
        checkout.join(dir)
    };
    let prefix = lines.next().unwrap_or("").trim().to_string();
    Ok((common_dir, prefix))
}
