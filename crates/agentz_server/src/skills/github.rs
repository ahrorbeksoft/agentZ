//! The git behind skills from GitHub (design/skills-sharing topics 8 A, 9 A): a repository is
//! fetched once into a temporary bare clone, then its trees list and read skills without a
//! checkout — no hooks, no submodules, no links followed. All of it runs off the server loop;
//! `server/repo_skill_requests.rs` gives it the requests.
//!
//! Tests never reach the network: `remote` resolves `owner/repo` to the bare fixture in
//! `data_dir/test-github/owner/repo`, over the `file` protocol only, with no user or system
//! git config — a repository that isn't there fails, rather than falling back to a real one.
//! On a real machine the repository is fetched over https only, through the machine's own git
//! configuration, so a private one is reached by the credential helper the user already has.
//! No credential is ever read or logged by agentZ itself.

mod spec;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::skills::{
    MAX_FOLDER_SIZE, SKILL_FILE_NAME, SkillFile, SkillSource, SkillUpdate, parse_frontmatter,
};
use anyhow::{Context as _, Result, bail};
use base64::Engine as _;

pub(crate) use spec::RepoSpec;
pub(crate) use spec::parse as parse_repository;

/// Cloning a repository.
const CLONE_TIMEOUT: Duration = Duration::from_secs(120);
/// Any other command.
const GIT_TIMEOUT: Duration = Duration::from_secs(30);
/// The most one file read from the repository can be.
const MAX_FILE_READ: u64 = MAX_FOLDER_SIZE as u64;
/// The most an answer expected to be small — a sha, a count, an object kind — can print.
const MAX_REPLY: usize = 64 * 1024;
/// The most `ls-tree` can print — it lists the whole tree, entries' names included.
const MAX_TREE_LIST: usize = 8 * 1024 * 1024;
/// The most a `.claude-plugin/marketplace.json` can be.
const MAX_MARKETPLACE: usize = 1024 * 1024;

/// The repository, fetched once for one request's work and dropped with it.
pub(crate) struct Fetch {
    _dir: tempfile::TempDir,
    bare: PathBuf,
}

/// A `ls-tree` record: mode, object type and sha, then its path.
struct TreeEntry {
    mode: u32,
    kind: String,
    sha: String,
    path: String,
}

/// What `repository` is fetched from: `owner/repo`'s https URL — the machine's git
/// configuration (credential helpers included) applies — or, under test, the bare fixture in
/// `data_dir/test-github`, which a missing repository fails on rather than reaching anything
/// real.
fn remote(data_dir: &Path, spec: &RepoSpec) -> Result<String> {
    #[cfg(test)]
    {
        let local = data_dir.join("test-github").join(&spec.name);
        anyhow::ensure!(
            local.is_dir(),
            "There's no test repository for {}",
            spec.name
        );
        Ok(local.to_string_lossy().into_owned())
    }
    #[cfg(not(test))]
    {
        let _ = data_dir;
        Ok(format!("https://github.com/{}.git", spec.name))
    }
}

/// `git` run in `folder`: no prompts, nothing interactive, and under test nothing of the
/// user's — no global or system config, and only the `file` protocol, so a fixture is all it
/// can ever reach. On a real machine only `https` transports, so a repository's config or a
/// redirect can never name a local path or another scheme. The user's hooks, which their global
/// config can name for every repository, aren't for this one.
fn git(folder: &Path) -> tokio::process::Command {
    let mut command = tokio::process::Command::new("git");
    command.args(crate::git::NO_HOOKS);
    command.current_dir(folder);
    command.env("GIT_TERMINAL_PROMPT", "0");
    #[cfg(test)]
    command
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ALLOW_PROTOCOL", "file");
    #[cfg(not(test))]
    command.env("GIT_ALLOW_PROTOCOL", "https");
    child_process::without_window(&mut command);
    command
}

/// `command` spawned with its output piped and bounded: killed past `timeout` or `limit`
/// rather than left running, its stderr drained so it never stalls on it — and never
/// surfaced, a credential helper's chatter could carry a token.
async fn spawn_limited(
    command: &mut tokio::process::Command,
    limit: usize,
    timeout: Duration,
) -> Result<child_process::LimitedOutput> {
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let child = command.spawn().context("starting git")?;
    tokio::time::timeout(
        timeout,
        child_process::wait_with_limited_output(child, limit),
    )
    .await
    .context("git took too long")?
    .context("running git")
}

async fn run(
    command: &mut tokio::process::Command,
    limit: usize,
    timeout: Duration,
) -> Result<Vec<u8>> {
    let output = spawn_limited(command, limit, timeout).await?;
    let Some(status) = output.status else {
        bail!("git printed more than it could need");
    };
    if !status.success() {
        bail!("git failed ({status})");
    }
    Ok(output.stdout)
}

/// Clone the repository into a temporary bare clone: no checkout, blobs fetched as asked
/// (`--filter=blob:none`), and `--no-local` so even a local fixture goes through the transport
/// (never a hardlink into it).
pub(crate) async fn fetch(data_dir: &Path, spec: &RepoSpec) -> Result<Fetch> {
    let dir = tempfile::tempdir().context("making a folder to fetch into")?;
    let bare = dir.path().join("repo.git");
    let remote = remote(data_dir, spec)?;
    let mut command = git(dir.path());
    command
        .args([
            "clone",
            "--bare",
            "--filter=blob:none",
            "--no-local",
            "--quiet",
            "--",
        ])
        .arg(&remote)
        .arg(&bare);
    let output = spawn_limited(&mut command, MAX_REPLY, CLONE_TIMEOUT)
        .await
        .with_context(|| format!("Couldn't fetch {}", spec.name))?;
    if !output.status.is_some_and(|status| status.success()) {
        // Git's own words may name a login, and its exit code says nothing.
        log::warn!("cloning {}: git ended with {:?}", spec.name, output.status);
        bail!(
            "Couldn't fetch {}. Check its name, and that this machine can read it.",
            spec.name
        );
    }
    Ok(Fetch { _dir: dir, bare })
}

impl Fetch {
    async fn run(&self, args: &[&str], limit: usize) -> Result<Vec<u8>> {
        run(git(&self.bare).args(args), limit, GIT_TIMEOUT).await
    }

    /// The blob `sha`'s content — `cat-file blob` by object name, never a `commit:path`
    /// expression, and no more than `limit` of it.
    async fn cat_blob(&self, sha: &str, limit: usize) -> Result<Vec<u8>> {
        self.run(&["cat-file", "blob", sha], limit).await
    }

    /// `revision` as a commit sha, or `None` when it doesn't resolve — `--verify --quiet`,
    /// so guesses never become output.
    async fn rev_parse(&self, revision: &str) -> Result<Option<String>> {
        let mut command = git(&self.bare);
        command.args(["rev-parse", "--verify", "--quiet", revision]);
        let output = spawn_limited(&mut command, MAX_REPLY, GIT_TIMEOUT).await?;
        if !matches!(output.status, Some(status) if status.success()) {
            return Ok(None);
        }
        let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok((!sha.is_empty()).then_some(sha))
    }

    /// The commit `ref_name` names, exactly: `refs/heads/<ref>` or `refs/tags/<ref>` — a
    /// revision expression never reaches this — or `ref_name` itself when it's a full hash.
    pub(crate) async fn ref_commit(&self, ref_name: &str) -> Result<String> {
        let is_hash = ref_name.len() == 40 && ref_name.bytes().all(|b| b.is_ascii_hexdigit());
        for candidate in [
            format!("refs/heads/{ref_name}^{{commit}}"),
            format!("refs/tags/{ref_name}^{{commit}}"),
        ]
        .into_iter()
        .chain(is_hash.then(|| format!("{ref_name}^{{commit}}")))
        {
            if let Some(sha) = self.rev_parse(&candidate).await? {
                return Ok(sha);
            }
        }
        bail!("There's no branch or tag named \"{ref_name}\".")
    }

    /// `sha` confirmed to be a commit the repository holds — by object name only, so a
    /// client-chosen revision expression can never resolve into something else.
    pub(crate) async fn verify_commit(&self, sha: &str) -> Result<()> {
        anyhow::ensure!(
            sha.len() == 40 && sha.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "That isn't a commit the repository offered."
        );
        let kind = self.run(&["cat-file", "-t", sha], MAX_REPLY).await?;
        anyhow::ensure!(
            String::from_utf8_lossy(&kind).trim() == "commit",
            "The repository has no such commit."
        );
        Ok(())
    }

    /// The name of the branch the repository checks out by default (the bare clone's HEAD).
    async fn default_branch(&self) -> Result<String> {
        let out = self.run(&["symbolic-ref", "HEAD"], MAX_REPLY).await?;
        let target = String::from_utf8_lossy(&out).trim().to_string();
        target
            .strip_prefix("refs/heads/")
            .map(str::to_string)
            .context("the repository's default branch couldn't be read")
    }

    /// `spec` resolved: its ref (the default branch when it names none), the commit it is at,
    /// and the folder inside the repository.
    pub(crate) async fn resolve(&self, spec: &RepoSpec) -> Result<(String, String, String)> {
        for (ref_name, folder) in &spec.choices {
            if let Ok(commit) = self.ref_commit(ref_name).await {
                return Ok((ref_name.clone(), commit, folder.clone()));
            }
        }
        if spec.choices.is_empty() {
            let branch = self.default_branch().await?;
            let commit = self.ref_commit(&branch).await?;
            return Ok((branch, commit, spec.path.clone()));
        }
        bail!("The repository has no such branch or tag.")
    }

    /// `git ls-tree -z -r` under `revision`, the entries' names NUL-separated.
    async fn ls_tree(&self, revision: &str) -> Result<Vec<TreeEntry>> {
        let out = self
            .run(&["ls-tree", "-z", "-r", "-t", revision], MAX_TREE_LIST)
            .await?;
        let mut entries = Vec::new();
        for record in out.split(|byte| *byte == 0) {
            if record.is_empty() {
                continue;
            }
            let (meta, name) = record
                .iter()
                .position(|byte| *byte == b'\t')
                .and_then(|tab| {
                    Some((
                        std::str::from_utf8(&record[..tab]).ok()?,
                        std::str::from_utf8(&record[tab + 1..]).ok()?,
                    ))
                })
                .context("reading git's tree listing")?;
            let mut meta = meta.split_whitespace();
            let (Some(mode), Some(kind), Some(sha)) = (meta.next(), meta.next(), meta.next())
            else {
                bail!("reading git's tree listing");
            };
            entries.push(TreeEntry {
                mode: u32::from_str_radix(mode, 8).context("reading git's tree listing")?,
                kind: kind.to_string(),
                sha: sha.to_string(),
                path: name.to_string(),
            });
        }
        Ok(entries)
    }

    /// The sha of the tree (or blob) `commit` has at `path`; `""` is the commit's root tree.
    /// Fails when it isn't a tree.
    pub(crate) async fn tree_sha(&self, commit: &str, path: &str) -> Result<String> {
        let revision = if path.is_empty() {
            format!("{commit}^{{tree}}")
        } else {
            format!("{commit}:{path}")
        };
        let sha = self
            .rev_parse(&revision)
            .await?
            .with_context(|| format!("the repository has no folder \"{path}\" at {commit}"))?;
        let kind = self.run(&["cat-file", "-t", &sha], MAX_REPLY).await?;
        anyhow::ensure!(
            String::from_utf8_lossy(&kind).trim() == "tree",
            "\"{path}\" isn't a folder at {commit}"
        );
        Ok(sha)
    }

    /// A file's bytes at `commit`, at most `limit` of them.
    async fn show(&self, commit: &str, path: &str, limit: usize) -> Result<Vec<u8>> {
        self.run(&["show", &format!("{commit}:{path}")], limit)
            .await
            .with_context(|| format!("reading {path}"))
    }

    /// How many commits `from..to` holds; `None` when git can't count them.
    pub(crate) async fn rev_count(&self, from: &str, to: &str) -> Result<Option<usize>> {
        let out = self
            .run(
                &["rev-list", "--count", &format!("{from}..{to}")],
                MAX_REPLY,
            )
            .await;
        match out {
            Ok(out) => Ok(String::from_utf8_lossy(&out).trim().parse().ok()),
            Err(error) => {
                log::warn!("counting commits behind: {error:#}");
                Ok(None)
            }
        }
    }

    /// The folders holding a `SKILL.md` at `commit` under `path` ("" all of them, the
    /// repository's own root included), each with the file's blob sha. Entries a read can't
    /// carry — links — are left out; submodules never appear, their entries naming commits,
    /// not blobs.
    async fn skill_dirs(&self, commit: &str, path: &str) -> Result<Vec<(String, String)>> {
        let entries = self.ls_tree(commit).await?;
        let mut dirs = Vec::new();
        for entry in &entries {
            if entry.kind != "blob" || entry.mode & 0o170000 == 0o120000 {
                continue;
            }
            if entry.path != SKILL_FILE_NAME
                && !entry.path.ends_with(&format!("/{SKILL_FILE_NAME}"))
            {
                continue;
            }
            let dir = entry
                .path
                .strip_suffix(SKILL_FILE_NAME)
                .unwrap_or(&entry.path)
                .trim_end_matches('/')
                .to_string();
            if path.is_empty() || dir == path || dir.starts_with(&format!("{path}/")) {
                dirs.push((dir, entry.sha.clone()));
            }
        }
        dirs.sort();
        dirs.dedup();
        Ok(dirs)
    }

    /// The folders a `.claude-plugin/marketplace.json` names as its plugins' skills at
    /// `commit`, intersected with what `skill_dirs` found; `None` without the file, which
    /// lists every skill folder. A plugin's own `skills` are each resolved under its
    /// `source` — an explicit list names just those, never everything the plugin holds.
    async fn marketplace_dirs(
        &self,
        commit: &str,
        found: &[(String, String)],
    ) -> Result<Option<Vec<(String, String)>>> {
        const MARKETPLACE: &str = ".claude-plugin/marketplace.json";
        let Ok(content) = self.show(commit, MARKETPLACE, MAX_MARKETPLACE).await else {
            return Ok(None);
        };
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(&content) else {
            return Ok(None);
        };
        let normalize = |path: &str| path.trim_start_matches("./").trim_matches('/').to_string();
        let mut named = BTreeSet::new();
        if let Some(plugins) = json.get("plugins").and_then(|plugins| plugins.as_array()) {
            for plugin in plugins {
                let source = plugin
                    .get("source")
                    .and_then(|source| source.as_str())
                    .map(normalize)
                    .unwrap_or_default();
                if let Some(skills) = plugin.get("skills").and_then(|skills| skills.as_array()) {
                    // Explicitly named: those folders under source, nothing else it has.
                    for skill in skills.iter().filter_map(|skill| skill.as_str()) {
                        let skill = normalize(skill);
                        named.insert(if source.is_empty() {
                            skill
                        } else {
                            format!("{source}/{skill}")
                        });
                    }
                } else if !source.is_empty() {
                    for (dir, _) in found {
                        // A plugin's folder, or the skills/ convention inside it.
                        if dir == &source || dir.starts_with(&format!("{source}/")) {
                            named.insert(dir.clone());
                        }
                    }
                }
            }
        }
        Ok(Some(
            found
                .iter()
                .filter(|(dir, _)| named.contains(dir))
                .cloned()
                .collect(),
        ))
    }

    /// The skills the repository offers at `commit` under `path`: every folder with a
    /// `SKILL.md` it can name — or only those a marketplace file names — as
    /// (folder, name, description).
    pub(crate) async fn list_skills(
        &self,
        commit: &str,
        path: &str,
    ) -> Result<Vec<(String, String, String)>> {
        if !path.is_empty() {
            self.tree_sha(commit, path).await?;
        }
        let mut dirs = self.skill_dirs(commit, path).await?;
        if let Some(named) = self.marketplace_dirs(commit, &dirs).await? {
            dirs = named;
        }
        let mut skills = Vec::new();
        for (dir, sha) in dirs {
            // Read enough to refuse the file at the size limit instead of failing the whole listing.
            let content = self.cat_blob(&sha, MAX_FILE_READ as usize).await?;
            let text = String::from_utf8(content).context("reading SKILL.md")?;
            match parse_frontmatter(&text) {
                Ok(frontmatter) => skills.push((dir, frontmatter.name, frontmatter.description)),
                Err(error) => log::warn!("leaving out the skill at {dir}: {error:#}"),
            }
        }
        Ok(skills)
    }

    /// The skill folder `path`'s files at `commit`, as [`crate::skills::add`] takes them —
    /// links and anything that isn't a file left out, executable bits kept — and its git tree
    /// sha.
    pub(crate) async fn read_files(
        &self,
        commit: &str,
        path: &str,
    ) -> Result<(String, Vec<SkillFile>)> {
        let tree_sha = self.tree_sha(commit, path).await?;
        let revision = if path.is_empty() {
            commit.to_string()
        } else {
            format!("{commit}:{path}")
        };
        let entries = self.ls_tree(&revision).await?;
        let mut files = Vec::new();
        let mut size = 0_u64;
        for entry in entries {
            if entry.kind != "blob" || entry.mode & 0o170000 == 0o120000 {
                // Links and submodules never become files.
                continue;
            }
            if entry
                .path
                .split('/')
                .any(|name| name == ".git" || name == ".DS_Store")
            {
                continue;
            }
            let file_size = self.run(&["cat-file", "-s", &entry.sha], MAX_REPLY).await?;
            let file_size: u64 = String::from_utf8_lossy(&file_size)
                .trim()
                .parse()
                .context("reading a file's size")?;
            anyhow::ensure!(file_size <= MAX_FILE_READ, "{} is too large", entry.path);
            size = size.saturating_add(file_size);
            anyhow::ensure!(
                size <= MAX_FOLDER_SIZE as u64,
                "The folder is larger than 32 MB."
            );
            let data = self.cat_blob(&entry.sha, MAX_FILE_READ as usize).await?;
            files.push(SkillFile {
                path: entry.path,
                data: base64::engine::general_purpose::STANDARD.encode(data),
                executable: entry.mode & 0o777 == 0o755,
            });
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok((tree_sha, files))
    }

    /// What the skill's source moved to: its ref's commit and whether the folder's tree
    /// differs from what was added (`None` when it doesn't), with how many commits ahead.
    pub(crate) async fn check(&self, source: &SkillSource) -> Result<Option<SkillUpdate>> {
        let commit = self.ref_commit(&source.ref_name).await?;
        let tree_sha = self.tree_sha(&commit, &source.path).await?;
        if tree_sha == source.tree_sha {
            return Ok(None);
        }
        let behind = self.rev_count(&source.commit, &commit).await?.unwrap_or(0);
        Ok(Some(SkillUpdate { commit, behind }))
    }
}
