//! Add from GitHub… and the updates a skill's source offers it (design/skills-sharing topics
//! 8 A, 9 A). Every request's repository work runs off the server loop, one after another
//! through `repo_skills_tail` since a repository is fetched into a folder; what it staged —
//! files to add, check findings, an update's new files — is applied back on the loop, where
//! the skill's source, pin and files are re-checked, so a stale answer never writes over a
//! skill that moved while git ran. Pin and "Keep My Changes" touch no repository and are
//! answered at once.
//!
//! `shared` asks Shared's own skills folder and `shared/skills.json`; its UI wiring is a
//! later slice, so today every request comes in with `false`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::Response;
use agentz_protocol::skills::{
    RepoRequest, RepoSkill, RepoSkills, SkillEditChoice, SkillFile, SkillSource, SkillUpdate,
};
use anyhow::{Context as _, Result, anyhow, bail};
use util::ResultExt as _;

use super::{ClientId, Server};
use crate::agent_settings::{read_json, write_json};
use crate::skills::{self, github};

/// A check a day, as gh skill's: on the account-sync tick, not on every one.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// What the repository work produced, applied on the server loop. `Clone` because the queued
/// job's output is shared (the tail behind it is the same future).
#[derive(Clone)]
enum Staged {
    /// `List`'s answer.
    Listed(RepoSkills),
    /// `Add`: each skill's files, with the source it's kept under.
    Adds(Vec<StagedAdd>),
    /// `Check`: the source each skill had when the check was queued — its findings are
    /// written only where the source still is exactly that — and what each moved to.
    Checked {
        sources: BTreeMap<String, SkillSource>,
        updates: Vec<(String, Option<SkillUpdate>)>,
    },
    /// `Update`: the skill's new files, its source moved to them, and what the request asked
    /// about an edited skill.
    Updated {
        name: String,
        /// The source as the work was queued: applied only where it still is, whole.
        original: SkillSource,
        /// The commit the files were read at — the one the row offered, verified.
        commit: String,
        edits: SkillEditChoice,
        files: Vec<SkillFile>,
        source: SkillSource,
    },
}

#[derive(Clone)]
struct StagedAdd {
    files: Vec<SkillFile>,
    source: SkillSource,
}

/// When a check last ran, persisted so a restarted server doesn't check again
/// (`skills-check.json`).
#[derive(serde::Serialize, serde::Deserialize)]
struct CheckedAt {
    checked_at: u64,
}

fn checked_at_path(data_dir: &std::path::Path) -> PathBuf {
    data_dir.join("skills-check.json")
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

impl Server {
    /// `Request::RepoSkills`. Git runs off the loop; the answer goes once it's applied.
    pub(super) fn repo_skill_request(
        &mut self,
        client: ClientId,
        id: u64,
        shared: bool,
        action: RepoRequest,
    ) {
        // An Update may only land the commit the row offers — whatever its edit choice.
        if let RepoRequest::Update { name, commit, .. } = &action
            && let Err(error) = self.offered_update(shared, name, commit)
        {
            self.respond(client, id, Err(error));
            return;
        }
        // These touch no repository and are answered without queueing.
        let done = match &action {
            RepoRequest::Pin { name, pinned } => Some(self.pin_repo_skill(shared, name, *pinned)),
            RepoRequest::Update {
                name,
                edits: SkillEditChoice::Keep,
                ..
            } => Some(self.keep_repo_skill_edits(shared, name)),
            _ => None,
        };
        if let Some(result) = done {
            self.respond(client, id, result);
            return;
        }
        self.queue_repo_work(
            shared,
            action,
            Some(Box::new(
                move |server: &mut Server, result: Result<Response>| {
                    server.respond(client, id, result);
                },
            )),
        );
    }

    /// The update `commit` claims to be: the exact commit the skill's row offers — an
    /// Update naming anything else is refused, so a client can never pick its own revision.
    fn offered_update(&self, shared: bool, name: &str, commit: &str) -> Result<()> {
        anyhow::ensure!(
            commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "That isn't a commit the repository offered."
        );
        let choices = skills::load_choices_in(&self.data_dir, shared)?;
        let choices = choices
            .get(name)
            .with_context(|| format!("\"{name}\" isn't a skill."))?;
        let source = choices
            .source
            .as_ref()
            .with_context(|| format!("\"{name}\" didn't come from a repository."))?;
        anyhow::ensure!(!source.pinned, "\"{name}\" is pinned to its commit.");
        let update = choices
            .update
            .as_ref()
            .with_context(|| format!("There's no update for \"{name}\"."))?;
        anyhow::ensure!(
            update.commit == commit,
            "\"{name}\"'s update is at another commit now."
        );
        Ok(())
    }

    /// Queue `action`'s repository work behind every earlier one, in request order, then
    /// `respond` with how it applied on the loop (`None` for the daily check).
    fn queue_repo_work(
        &mut self,
        shared: bool,
        action: RepoRequest,
        respond: Option<Box<dyn FnOnce(&mut Server, Result<Response>) + Send + 'static>>,
    ) {
        // The sources as the work sees them — `Check`'s findings and `Update` itself are
        // guarded against them changing while git runs.
        let snapshot = match &action {
            RepoRequest::Check => self.sourced_skills(shared),
            RepoRequest::Update { name, .. } => self
                .sourced_skills(shared)
                .into_iter()
                .filter(|(skill, _)| skill == name)
                .collect(),
            _ => BTreeMap::new(),
        };
        let data_dir = self.data_dir.clone();
        let previous = self.repo_skills_tail.take();
        // The tail passes on only that the job ran: a queued job's staged files — a skill's
        // whole folder, base64'd — mustn't sit in memory until the next request replaces it.
        let (finished, done) = futures::channel::oneshot::channel::<()>();
        self.repo_skills_tail = Some(done);
        let job = async move {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            let staged = stage(&data_dir, action, snapshot)
                .await
                .map_err(|error| format!("{error:#}"));
            let _ = finished.send(());
            staged
        };
        self.spawn_then(job, move |server, staged| {
            let result = staged
                .map_err(anyhow::Error::msg)
                .and_then(|staged| server.apply_staged(shared, staged));
            if let Some(respond) = respond {
                respond(server, result);
            } else if let Err(error) = result {
                log::error!("checking the skills' repositories: {error:#}");
            }
        });
    }

    /// The skills with a source in the scope, by name.
    fn sourced_skills(&self, shared: bool) -> BTreeMap<String, SkillSource> {
        skills::load_choices_in(&self.data_dir, shared)
            .log_err()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(name, choices)| choices.source.map(|source| (name, source)))
            .collect()
    }

    /// The daily check (topic 9 A): on the account-sync tick, when the scope holds a skill
    /// with a source that isn't pinned, at most once a day — when it last ran is persisted
    /// so a restarted server doesn't check again.
    pub(crate) fn check_repo_skills_if_due(&mut self) {
        // Shared's skills get their repositories' wiring in a later slice.
        let shared = false;
        if self.sourced_skills(shared).is_empty() {
            return;
        }
        let checked: Option<CheckedAt> = read_json(&checked_at_path(&self.data_dir))
            .log_err()
            .flatten();
        let now = now_secs();
        if let Some(checked) = checked
            && checked.checked_at + CHECK_EVERY.as_secs() > now
        {
            return;
        }
        if self
            .repo_skills_checked_at
            .is_some_and(|at| at.elapsed() < CHECK_EVERY)
        {
            return;
        }
        self.repo_skills_checked_at = Some(Instant::now());
        if let Err(error) = write_json(
            &checked_at_path(&self.data_dir),
            &CheckedAt { checked_at: now },
        ) {
            log::error!("noting the skills check: {error:#}");
        }
        self.queue_repo_work(shared, RepoRequest::Check, None);
    }

    /// Pin to This Version / Unpin: checks skip a pinned skill, and a pending update goes
    /// with the pin.
    fn pin_repo_skill(&mut self, shared: bool, name: &str, pinned: bool) -> Result<Response> {
        let mut had_source = false;
        skills::change_choices(&self.data_dir, shared, name, |choices| {
            if let Some(source) = &mut choices.source {
                had_source = true;
                source.pinned = pinned;
                if pinned {
                    choices.update = None;
                }
            }
        })?;
        anyhow::ensure!(had_source, "\"{name}\" didn't come from a repository.");
        if !shared {
            self.list_skills();
        }
        Ok(Response::Ok)
    }

    /// Keep My Changes: the skill keeps its files and stops following its source.
    fn keep_repo_skill_edits(&mut self, shared: bool, name: &str) -> Result<Response> {
        let mut had_source = false;
        skills::change_choices(&self.data_dir, shared, name, |choices| {
            had_source = choices.source.take().is_some();
            choices.update = None;
        })?;
        anyhow::ensure!(had_source, "\"{name}\" didn't come from a repository.");
        if !shared {
            self.list_skills();
        }
        Ok(Response::Ok)
    }

    /// What staged work becomes, on the server loop: files written, choices changed, the
    /// skills read again — guarded against the skill having changed while git ran.
    fn apply_staged(&mut self, shared: bool, staged: Staged) -> Result<Response> {
        match staged {
            Staged::Listed(list) => Ok(Response::RepoSkills(list)),
            Staged::Adds(adds) => {
                let folder = skills::root(&self.data_dir, shared);
                skills::found::check_directory(&self.data_dir, &folder)?;
                let mut failed = Vec::new();
                for add in adds {
                    match skills::add(&folder, &add.files) {
                        Ok(name) => {
                            skills::change_choices(&self.data_dir, shared, &name, |choices| {
                                choices.kept_off = Vec::new();
                                choices.update = None;
                                choices.source = Some(add.source);
                            })?;
                        }
                        Err(error) => failed.push(format!("{error:#}")),
                    }
                }
                if !shared {
                    self.list_skills();
                }
                for error in &failed {
                    log::error!("adding a skill from the repository: {error}");
                }
                anyhow::ensure!(failed.is_empty(), "{}", failed.join("; "));
                Ok(Response::Ok)
            }
            Staged::Checked { sources, updates } => {
                for (name, update) in updates {
                    let expected = sources.get(&name).cloned();
                    let result = skills::change_choices(&self.data_dir, shared, &name, |choices| {
                        // Stale guard: only where the source is still what was checked.
                        if choices.source.is_some() && choices.source == expected {
                            choices.update = update.clone();
                        }
                    });
                    if let Err(error) = result {
                        log::error!("noting {name}'s update: {error:#}");
                    }
                }
                if !shared {
                    self.list_skills();
                }
                Ok(Response::Ok)
            }
            Staged::Updated {
                name,
                original,
                commit,
                edits,
                files,
                source,
            } => {
                let choices = skills::load_choices_in(&self.data_dir, shared)?;
                let current = choices
                    .get(&name)
                    .and_then(|choices| choices.source.clone())
                    .with_context(|| format!("\"{name}\" didn't come from a repository."))?;
                anyhow::ensure!(!current.pinned, "\"{name}\" is pinned to its commit.");
                anyhow::ensure!(
                    current == original,
                    "\"{name}\" changed while the update was fetched."
                );
                // The update the row offered is the only one an Update may land — and it
                // must still be on offer.
                anyhow::ensure!(
                    choices
                        .get(&name)
                        .and_then(|choices| choices.update.as_ref())
                        .is_some_and(|update| update.commit == commit),
                    "\"{name}\"'s update is at another commit now."
                );
                let folder = skills::root(&self.data_dir, shared);
                skills::found::check_directory(&self.data_dir, &folder)?;
                if edits == SkillEditChoice::Ask
                    && skills::is_edited(&folder, &name, &current.files_hash)
                {
                    return Ok(Response::ConfirmSkillReplace(commit));
                }
                skills::replace(&folder, &name, &files)?;
                skills::change_choices(&self.data_dir, shared, &name, |choices| {
                    choices.source = Some(source);
                    choices.update = None;
                })?;
                if !shared {
                    self.list_skills();
                }
                Ok(Response::Ok)
            }
        }
    }
}

/// The work, off the loop: fetch the repository once per request — once per repository for a
/// check — and stage what the loop applies.
async fn stage(
    data_dir: &PathBuf,
    action: RepoRequest,
    snapshot: BTreeMap<String, SkillSource>,
) -> Result<Staged> {
    match action {
        RepoRequest::List { repository } => {
            let spec = github::parse_repository(&repository)?;
            let fetch = github::fetch(data_dir, &spec).await?;
            let (ref_name, commit, path) = fetch.resolve(&spec).await?;
            let skills = fetch
                .list_skills(&commit, &path)
                .await?
                .into_iter()
                .map(|(path, name, description)| RepoSkill {
                    path,
                    name,
                    description,
                })
                .collect();
            Ok(Staged::Listed(RepoSkills {
                repo: spec.name.clone(),
                ref_name,
                commit,
                skills,
            }))
        }
        RepoRequest::Add {
            repository,
            commit,
            paths,
        } => {
            let spec = github::parse_repository(&repository)?;
            let fetch = github::fetch(data_dir, &spec).await?;
            let (ref_name, resolved, path) = fetch.resolve(&spec).await?;
            anyhow::ensure!(
                resolved == commit,
                "The repository moved since its skills were listed."
            );
            let listed = fetch.list_skills(&commit, &path).await?;
            // The names must all differ before a single file is staged — two picks landing
            // on one name can't be half-installed.
            let mut names = std::collections::BTreeSet::new();
            for picked in &paths {
                let Some((_, name, _)) = listed.iter().find(|(dir, _, _)| dir == picked) else {
                    bail!("There's no skill at \"{picked}\" in that commit.");
                };
                anyhow::ensure!(
                    names.insert(name.clone()),
                    "Two folders name the skill \"{name}\"."
                );
            }
            let mut adds = Vec::new();
            for picked in &paths {
                let Some((dir, _, _)) = listed.iter().find(|(dir, _, _)| dir == picked) else {
                    bail!("There's no skill at \"{picked}\" in that commit.");
                };
                let (tree_sha, files) = fetch.read_files(&commit, dir).await?;
                let files_hash = skills::files_hash(&files)?;
                adds.push(StagedAdd {
                    files,
                    source: SkillSource {
                        repo: spec.name.clone(),
                        path: dir.clone(),
                        ref_name: ref_name.clone(),
                        commit: commit.clone(),
                        tree_sha,
                        files_hash,
                        pinned: false,
                    },
                });
            }
            Ok(Staged::Adds(adds))
        }
        RepoRequest::Check => {
            let mut updates = Vec::new();
            // One fetch per repository, however many skills came from it.
            let mut fetches: BTreeMap<String, github::Fetch> = BTreeMap::new();
            for (name, source) in &snapshot {
                if source.pinned {
                    continue;
                }
                let result = async {
                    let spec =
                        github::RepoSpec::for_source(&source.repo, &source.ref_name, &source.path)?;
                    if !fetches.contains_key(&source.repo) {
                        fetches.insert(source.repo.clone(), github::fetch(data_dir, &spec).await?);
                    }
                    fetches[&source.repo].check(source).await
                }
                .await;
                match result {
                    Ok(update) => updates.push((name.clone(), update)),
                    Err(error) => log::error!("checking {name} in {}: {error:#}", source.repo),
                }
            }
            Ok(Staged::Checked {
                sources: snapshot,
                updates,
            })
        }
        RepoRequest::Update {
            name,
            commit,
            edits,
        } if edits != SkillEditChoice::Keep => {
            let source = snapshot
                .get(&name)
                .cloned()
                .with_context(|| format!("\"{name}\" didn't come from a repository."))?;
            anyhow::ensure!(!source.pinned, "\"{name}\" is pinned to its commit.");
            let spec = github::RepoSpec::for_source(&source.repo, &source.ref_name, &source.path)?;
            let fetch = github::fetch(data_dir, &spec).await?;
            // `commit` is the exact sha the offer named — verified to be a commit the
            // repository holds, never a revision resolved into one.
            fetch.verify_commit(&commit).await?;
            let (tree_sha, files) = fetch.read_files(&commit, &source.path).await?;
            let files_hash = skills::files_hash(&files)?;
            Ok(Staged::Updated {
                name,
                original: source.clone(),
                commit: commit.clone(),
                edits,
                files,
                source: SkillSource {
                    commit,
                    tree_sha,
                    files_hash,
                    ..source
                },
            })
        }
        // Pin and Keep never reach the work: they're answered when the request comes in.
        RepoRequest::Pin { .. } | RepoRequest::Update { .. } => {
            Err(anyhow!("handled without fetching"))
        }
    }
}
