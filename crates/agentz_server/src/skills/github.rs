//! The git behind skills from GitHub (design/skills-sharing topics 8 A, 9 A): the repository
//! is asked which commit is meant ([`resolve`]), and that commit alone, without its history or
//! its files' contents, is fetched into a temporary bare repository ([`fetch`]). Its trees then
//! list and read skills without a checkout — no hooks, no submodules, no links followed — the
//! contents they need fetched together. All of it runs off the server loop;
//! `server/repo_skill_requests.rs` gives it the requests.
//!
//! Tests never reach the network: `remote` resolves `owner/repo` to the bare fixture in
//! `data_dir/test-github/owner/repo`, over the `file` protocol only, with no user or system
//! git config — a repository that isn't there fails, rather than falling back to a real one.
//! On a real machine the repository is fetched over https only, through the machine's own git
//! configuration, so a private one is reached by the credential helper the user already has.
//! No credential is ever read or logged by agentZ itself.

mod spec;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::skills::{
    FOLDER_TOO_LARGE, MAX_FOLDER_SIZE, SKILL_FILE_NAME, SkillFile, SkillSource, SkillUpdate,
    parse_frontmatter,
};
use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use util::ResultExt as _;

pub(crate) use spec::RepoSpec;
pub(crate) use spec::parse as parse_repository;

/// Asking the repository for its refs, or fetching from it.
const FETCH_TIMEOUT: Duration = Duration::from_secs(120);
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
/// What the repository is called in the one it's fetched into: a name of its own, so what the
/// user's git configuration says of an `origin` doesn't apply.
const REMOTE: &str = "skills";
/// How many files' contents one request asks for. A folder's sizes are checked between two, so
/// one far over the limit isn't downloaded whole first.
const BLOBS_AT_ONCE: usize = 200;

/// How many repositories were fetched for each data directory, for tests that count them.
#[cfg(test)]
static FETCHES: std::sync::Mutex<BTreeMap<PathBuf, usize>> = std::sync::Mutex::new(BTreeMap::new());

#[cfg(test)]
pub(crate) fn fetches_in(data_dir: &Path) -> usize {
    FETCHES
        .lock()
        .map(|fetches| fetches.get(data_dir).copied().unwrap_or_default())
        .unwrap_or_default()
}

/// One commit of the repository, fetched for one request's work and dropped with it.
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
    // Only from version 2 is any commit given by its name, not just a branch's or tag's tip.
    command.args(["-c", "protocol.version=2"]);
    command.current_dir(folder);
    for variable in crate::git::INHERITED_GIT_VARIABLES {
        command.env_remove(variable);
    }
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

/// [`run`] for a `command` that asks `spec`'s repository. Git's own words may name a login, and
/// its exit code says nothing, so what failed is said in others.
async fn ask_repository(command: &mut tokio::process::Command, spec: &RepoSpec) -> Result<Vec<u8>> {
    let output = spawn_limited(command, MAX_REPLY, FETCH_TIMEOUT)
        .await
        .with_context(|| format!("Couldn't fetch {}", spec.name))?;
    if !output.status.is_some_and(|status| status.success()) {
        log::warn!("fetching {}: git ended with {:?}", spec.name, output.status);
        bail!(
            "Couldn't fetch {}. Check its name, and that this machine can read it.",
            spec.name
        );
    }
    Ok(output.stdout)
}

/// A commit's full hash, the only way one is named to the repository.
fn is_hash(name: &str) -> bool {
    name.len() == 40 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// What `spec` names in the repository now, asked of it without fetching anything: its ref (the
/// default branch when it names none), the commit that is at, and the folder in the repository.
pub(crate) async fn resolve(data_dir: &Path, spec: &RepoSpec) -> Result<(String, String, String)> {
    let remote = remote(data_dir, spec)?;
    let mut command = git(&std::env::temp_dir());
    command
        .args(["ls-remote", "--symref", "--"])
        .arg(&remote)
        .arg("HEAD");
    for (ref_name, _) in &spec.choices {
        command.args([
            format!("refs/heads/{ref_name}"),
            format!("refs/tags/{ref_name}"),
            format!("refs/tags/{ref_name}^{{}}"),
        ]);
    }
    let out = ask_repository(&mut command, spec).await?;
    let out = String::from_utf8_lossy(&out);
    let mut default_branch = None;
    // By their whole names: git answers with every ref whose name ends in what was asked.
    let mut refs = BTreeMap::new();
    for line in out.lines() {
        let Some((sha, name)) = line.split_once('\t') else {
            continue;
        };
        match sha.strip_prefix("ref: ") {
            Some(target) if name == "HEAD" => default_branch = target.strip_prefix("refs/heads/"),
            Some(_) => {}
            None => {
                refs.insert(name, sha);
            }
        }
    }
    if spec.choices.is_empty() {
        let branch = default_branch.context("the repository's default branch couldn't be read")?;
        let commit = refs
            .get("HEAD")
            .context("the repository's default branch couldn't be read")?;
        return Ok((branch.to_string(), commit.to_string(), spec.path.clone()));
    }
    for (ref_name, folder) in &spec.choices {
        // An annotated tag's commit is on its `^{}` line; its own is the tag's.
        let named = [
            format!("refs/heads/{ref_name}"),
            format!("refs/tags/{ref_name}^{{}}"),
            format!("refs/tags/{ref_name}"),
        ]
        .iter()
        .find_map(|name| refs.get(name.as_str()).map(|sha| sha.to_string()));
        let commit = named.or_else(|| is_hash(ref_name).then(|| ref_name.to_ascii_lowercase()));
        if let Some(commit) = commit {
            return Ok((ref_name.clone(), commit, folder.clone()));
        }
    }
    bail!("The repository has no such branch or tag.")
}

/// Fetch `commit` alone into a temporary bare repository: no history, no checkout, and the
/// files' contents only as they're asked for (`--filter=blob:none`, which git keeps for the
/// remote).
pub(crate) async fn fetch(data_dir: &Path, spec: &RepoSpec, commit: &str) -> Result<Fetch> {
    #[cfg(test)]
    if let Ok(mut fetches) = FETCHES.lock() {
        *fetches.entry(data_dir.to_path_buf()).or_default() += 1;
    }
    let dir = tempfile::tempdir().context("making a folder to fetch into")?;
    let bare = dir.path().join("repo.git");
    let remote = remote(data_dir, spec)?;
    let mut command = git(dir.path());
    command
        .args(["init", "--bare", "--quiet"])
        .arg(&bare)
        // GitHub's repositories are, whatever the user's git makes new ones with.
        .env("GIT_DEFAULT_HASH", "sha1");
    run(&mut command, MAX_REPLY, GIT_TIMEOUT)
        .await
        .context("making a repository to fetch into")?;
    let fetch = Fetch { _dir: dir, bare };
    fetch
        .run(&["remote", "add", REMOTE, &remote], MAX_REPLY)
        .await?;
    let mut command = fetch.fetch_command(
        &[],
        &["--depth=1", "--filter=blob:none"],
        &BTreeSet::from([commit]),
    )?;
    ask_repository(&mut command, spec).await?;
    let kind = fetch.run(&["cat-file", "-t", commit], MAX_REPLY).await?;
    anyhow::ensure!(
        String::from_utf8_lossy(&kind).trim() == "commit",
        "The repository has no such commit."
    );
    Ok(fetch)
}

impl Fetch {
    async fn run(&self, args: &[&str], limit: usize) -> Result<Vec<u8>> {
        run(git(&self.bare).args(args), limit, GIT_TIMEOUT).await
    }

    /// `git fetch` of the objects `wanted` names, by their full hashes only.
    fn fetch_command(
        &self,
        config: &[&str],
        options: &[&str],
        wanted: &BTreeSet<&str>,
    ) -> Result<tokio::process::Command> {
        anyhow::ensure!(
            wanted.iter().all(|sha| is_hash(sha)),
            "That isn't a commit the repository offered."
        );
        let mut command = git(&self.bare);
        command
            .args(config)
            .args(["fetch", "--quiet", "--no-tags", "--recurse-submodules=no"])
            .args(options)
            .arg(REMOTE)
            .args(wanted);
        Ok(command)
    }

    /// Runs [`Self::fetch_command`].
    async fn fetch_objects(
        &self,
        config: &[&str],
        options: &[&str],
        wanted: &BTreeSet<&str>,
    ) -> Result<()> {
        let mut command = self.fetch_command(config, options, wanted)?;
        run(&mut command, MAX_REPLY, FETCH_TIMEOUT).await?;
        Ok(())
    }

    /// Fetches the contents of `blobs` in one request: reading one that isn't here has git
    /// connect to the repository again for it alone. When it fails, the reads still do that.
    pub(crate) async fn fetch_blobs(&self, blobs: &BTreeSet<&str>) {
        if blobs.is_empty() {
            return;
        }
        // As git's own fetch of a missing object asks: with the commit offered as one it has,
        // the server would take the blobs for sent already.
        let fetched = self
            .fetch_objects(
                &["-c", "fetch.negotiationAlgorithm=noop"],
                &["--no-write-fetch-head", "--filter=blob:none"],
                blobs,
            )
            .await;
        if let Err(error) = fetched {
            log::warn!("fetching {} files at once: {error:#}", blobs.len());
        }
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
    async fn rev_count(&self, from: &str, to: &str) -> Option<usize> {
        let out = self
            .run(
                &["rev-list", "--count", &format!("{from}..{to}")],
                MAX_REPLY,
            )
            .await;
        match out {
            Ok(out) => String::from_utf8_lossy(&out).trim().parse().ok(),
            Err(error) => {
                log::warn!("counting commits behind: {error:#}");
                None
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
        for dirs in dirs.chunks(BLOBS_AT_ONCE) {
            self.fetch_blobs(&dirs.iter().map(|(_, sha)| sha.as_str()).collect())
                .await;
            for (dir, sha) in dirs {
                // Read enough to refuse the file at the size limit instead of failing the whole listing.
                let content = self.cat_blob(sha, MAX_FILE_READ as usize).await?;
                let frontmatter = String::from_utf8(content)
                    .context("reading SKILL.md")
                    .and_then(|text| parse_frontmatter(&text));
                match frontmatter {
                    Ok(frontmatter) => {
                        skills.push((dir.clone(), frontmatter.name, frontmatter.description))
                    }
                    Err(error) => log::warn!("leaving out the skill at {dir}: {error:#}"),
                }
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
        let entries: Vec<TreeEntry> = entries
            .into_iter()
            .filter(|entry| {
                // Links and submodules never become files.
                entry.kind == "blob"
                    && entry.mode & 0o170000 != 0o120000
                    && !entry
                        .path
                        .split('/')
                        .any(|name| name == ".git" || name == ".DS_Store")
            })
            .collect();
        let mut files = Vec::new();
        let mut size = 0_u64;
        for entries in entries.chunks(BLOBS_AT_ONCE) {
            self.fetch_blobs(&entries.iter().map(|entry| entry.sha.as_str()).collect())
                .await;
            for entry in entries {
                let file_size = self.run(&["cat-file", "-s", &entry.sha], MAX_REPLY).await?;
                let file_size: u64 = String::from_utf8_lossy(&file_size)
                    .trim()
                    .parse()
                    .context("reading a file's size")?;
                anyhow::ensure!(file_size <= MAX_FILE_READ, "{} is too large", entry.path);
                size = size.saturating_add(file_size);
                anyhow::ensure!(size <= MAX_FOLDER_SIZE as u64, FOLDER_TOO_LARGE);
                let data = self.cat_blob(&entry.sha, MAX_FILE_READ as usize).await?;
                files.push(SkillFile {
                    path: entry.path.clone(),
                    data: base64::engine::general_purpose::STANDARD.encode(data),
                    executable: entry.mode & 0o777 == 0o755,
                });
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok((tree_sha, files))
    }

    /// What the sources of the skills in `sources`, by name, moved to at `commit`, the one
    /// fetched: `None` where the folder's tree still is what was added, else the commit with how
    /// many commits it is ahead. Then whether the commits could be fetched to count them.
    pub(crate) async fn check(
        &self,
        commit: &str,
        sources: &[(String, SkillSource)],
    ) -> (Vec<(String, Result<Option<SkillUpdate>>)>, bool) {
        let mut checked = Vec::new();
        let mut moved = Vec::new();
        for (name, source) in sources {
            match self.tree_sha(commit, &source.path).await {
                Ok(tree_sha) if tree_sha == source.tree_sha => {
                    checked.push((name.clone(), Ok(None)));
                }
                Ok(_) => moved.push((name, source)),
                Err(error) => checked.push((name.clone(), Err(error))),
            }
        }
        if moved.is_empty() {
            return (checked, true);
        }
        // The history only now that there's something to count, and only its commits. It holds
        // the sources' own, except one the branch was rewritten without.
        const HISTORY: [&str; 2] = ["--depth=2147483647", "--filter=tree:0"];
        let has_history = match self
            .fetch_objects(&[], &HISTORY, &BTreeSet::from([commit]))
            .await
        {
            Ok(()) => true,
            Err(error) => {
                log::warn!("fetching the commits to count: {error:#}");
                false
            }
        };
        for (name, source) in moved {
            let behind = if has_history {
                match self.rev_count(&source.commit, commit).await {
                    Some(behind) => Some(behind),
                    None => {
                        // On its own, as git refuses a whole request for one commit it lacks.
                        self.fetch_objects(
                            &[],
                            &HISTORY,
                            &BTreeSet::from([source.commit.as_str()]),
                        )
                        .await
                        .log_err();
                        self.rev_count(&source.commit, commit).await
                    }
                }
            } else {
                None
            };
            checked.push((
                name.clone(),
                Ok(Some(SkillUpdate {
                    commit: commit.to_string(),
                    behind: behind.unwrap_or(0),
                })),
            ));
        }
        (checked, has_history)
    }
}
