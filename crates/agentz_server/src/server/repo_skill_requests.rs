//! Add from GitHub… and the updates a skill's source offers it (design/skills-sharing topics
//! 8 A, 9 A). Every request's repository work runs off the server loop, in a folder of its own:
//! adds and updates one after another through `repo_skills_tail`, so they land in request
//! order, listings and checks at once. What it staged —
//! files to add, check findings, an update's new files — is applied back on the loop, where
//! the skill's source and offered update are re-checked, so a stale answer never writes over
//! a skill that moved while git ran.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::Response;
use agentz_protocol::skills::{
    RepoRequest, RepoSkill, RepoSkills, SkillFile, SkillSource, SkillUpdate,
};
use anyhow::{Context as _, Result, bail};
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
    /// written only where the source still is exactly that — and what each moved to, where the
    /// source is at another commit than the last check saw.
    Checked {
        sources: BTreeMap<String, SkillSource>,
        updates: Vec<CheckedSkill>,
    },
    /// `Update`: the skill's new files, and its source moved to them.
    Updated {
        name: String,
        /// The source as the work was queued: applied only where it still is, whole.
        original: SkillSource,
        /// The commit the files were read at — the one the row offered, verified.
        commit: String,
        files: Vec<SkillFile>,
        source: SkillSource,
    },
}

#[derive(Clone)]
struct CheckedSkill {
    name: String,
    /// The commit its source's ref is at now, unless the next check should look at it again.
    looked_at: Option<String>,
    update: Option<SkillUpdate>,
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
    pub(super) fn repo_skill_request(&mut self, client: ClientId, id: u64, action: RepoRequest) {
        // An Update may only land the commit the row offers.
        if let RepoRequest::Update { name, commit } = &action
            && let Err(error) = self.offered_update(name, commit)
        {
            self.respond(client, id, Err(error));
            return;
        }
        self.queue_repo_work(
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
    fn offered_update(&self, name: &str, commit: &str) -> Result<()> {
        anyhow::ensure!(
            commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "That isn't a commit the repository offered."
        );
        let choices = skills::load_choices(&self.data_dir)?;
        let choices = choices
            .get(name)
            .with_context(|| format!("\"{name}\" isn't a skill."))?;
        anyhow::ensure!(
            choices.source.is_some(),
            "\"{name}\" didn't come from a repository."
        );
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

    /// Run `action`'s repository work, an add or update behind every earlier one, then
    /// `respond` with how it applied on the loop (`None` for the daily check).
    fn queue_repo_work(
        &mut self,
        action: RepoRequest,
        respond: Option<Box<dyn FnOnce(&mut Server, Result<Response>) + Send + 'static>>,
    ) {
        // The sources as the work sees them — `Check`'s findings and `Update` itself are
        // guarded against them changing while git runs.
        let snapshot = match &action {
            RepoRequest::Check => self.sourced_skills(),
            RepoRequest::Update { name, .. } => self
                .sourced_skills()
                .into_iter()
                .filter(|(skill, _)| skill == name)
                .collect(),
            _ => BTreeMap::new(),
        };
        let looked_at = match &action {
            RepoRequest::Check => self.sources_looked_at(&snapshot),
            _ => BTreeMap::new(),
        };
        let data_dir = self.data_dir.clone();
        // The tail passes on only that the job ran: a queued job's staged files — a skill's
        // whole folder, base64'd — mustn't sit in memory until the next request replaces it.
        let turn =
            matches!(action, RepoRequest::Add { .. } | RepoRequest::Update { .. }).then(|| {
                let (finished, done) = futures::channel::oneshot::channel::<()>();
                (self.repo_skills_tail.replace(done), finished)
            });
        let job = async move {
            let finished = match turn {
                Some((previous, finished)) => {
                    if let Some(previous) = previous {
                        // An earlier one that was dropped is as finished.
                        previous.await.ok();
                    }
                    Some(finished)
                }
                None => None,
            };
            let staged = stage(&data_dir, action, snapshot, looked_at)
                .await
                .map_err(|error| format!("{error:#}"));
            if let Some(finished) = finished {
                // No one waits behind the last.
                finished.send(()).ok();
            }
            staged
        };
        self.spawn_then(job, move |server, staged| {
            let result = staged
                .map_err(anyhow::Error::msg)
                .and_then(|staged| server.apply_staged(staged));
            if let Some(respond) = respond {
                respond(server, result);
            } else if let Err(error) = result {
                log::error!("checking the skills' repositories: {error:#}");
            }
        });
    }

    /// The skills with a source, by name.
    fn sourced_skills(&self) -> BTreeMap<String, SkillSource> {
        skills::load_choices(&self.data_dir)
            .log_err()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(name, choices)| choices.source.map(|source| (name, source)))
            .collect()
    }

    /// The commit each of `sources` was last found at, by the skill's name: what a check since
    /// the server started saw, else that of the update on offer.
    fn sources_looked_at(
        &self,
        sources: &BTreeMap<String, SkillSource>,
    ) -> BTreeMap<String, String> {
        let mut choices = skills::load_choices(&self.data_dir)
            .log_err()
            .unwrap_or_default();
        sources
            .iter()
            .filter_map(|(name, source)| {
                let commit = match self.repo_skills_looked_at.get(name) {
                    Some((looked, commit)) if looked == source => commit.clone(),
                    _ => {
                        let update = choices.remove(name)?.update?;
                        // An offer with no count is looked at again, to count it.
                        (update.behind > 0).then_some(update.commit)?
                    }
                };
                Some((name.clone(), commit))
            })
            .collect()
    }

    /// The daily check (topic 9 A): on the account-sync tick, when there's a skill with a
    /// source, at most once a day — when it last ran is persisted
    /// so a restarted server doesn't check again.
    pub(crate) fn check_repo_skills_if_due(&mut self) {
        if self.sourced_skills().is_empty() {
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
        self.queue_repo_work(RepoRequest::Check, None);
    }

    /// What staged work becomes, on the server loop: files written, choices changed, the
    /// skills read again — guarded against the skill having changed while git ran.
    fn apply_staged(&mut self, staged: Staged) -> Result<Response> {
        match staged {
            Staged::Listed(list) => Ok(Response::RepoSkills(list)),
            Staged::Adds(adds) => {
                let folder = skills::folder(&self.data_dir);
                skills::found::check_directory(&self.data_dir, &folder)?;
                let mut failed = Vec::new();
                for add in adds {
                    match skills::add(&folder, &add.files) {
                        Ok(name) => {
                            skills::change_choices(&self.data_dir, &name, |choices| {
                                choices.kept_off = Vec::new();
                                choices.update = None;
                                choices.source = Some(add.source);
                            })?;
                        }
                        Err(error) => failed.push(format!("{error:#}")),
                    }
                }
                self.list_skills();
                for error in &failed {
                    log::error!("adding a skill from the repository: {error}");
                }
                anyhow::ensure!(failed.is_empty(), "{}", failed.join("; "));
                Ok(Response::Ok)
            }
            Staged::Checked { sources, updates } => {
                for CheckedSkill {
                    name,
                    looked_at,
                    update,
                } in updates
                {
                    let Some(source) = sources.get(&name) else {
                        continue;
                    };
                    let result = skills::change_choices(&self.data_dir, &name, |choices| {
                        // Stale guard: only where the source is still what was checked.
                        if choices.source.as_ref() == Some(source) {
                            choices.update = update;
                        }
                    });
                    match result {
                        Ok(()) => {
                            if let Some(commit) = looked_at {
                                self.repo_skills_looked_at
                                    .insert(name, (source.clone(), commit));
                            } else {
                                self.repo_skills_looked_at.remove(&name);
                            }
                        }
                        Err(error) => log::error!("noting {name}'s update: {error:#}"),
                    }
                }
                self.list_skills();
                Ok(Response::Ok)
            }
            Staged::Updated {
                name,
                original,
                commit,
                files,
                source,
            } => {
                let choices = skills::load_choices(&self.data_dir)?;
                let current = choices
                    .get(&name)
                    .and_then(|choices| choices.source.clone())
                    .with_context(|| format!("\"{name}\" didn't come from a repository."))?;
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
                let folder = skills::folder(&self.data_dir);
                skills::found::check_directory(&self.data_dir, &folder)?;
                skills::replace(&folder, &name, &files)?;
                skills::change_choices(&self.data_dir, &name, |choices| {
                    choices.source = Some(source);
                    choices.update = None;
                })?;
                self.list_skills();
                Ok(Response::Ok)
            }
        }
    }
}

/// The work, off the loop: fetch the commit once per request — for a check, once for each of
/// the skills' refs that moved since `looked_at` — and stage what the loop applies.
async fn stage(
    data_dir: &PathBuf,
    action: RepoRequest,
    snapshot: BTreeMap<String, SkillSource>,
    looked_at: BTreeMap<String, String>,
) -> Result<Staged> {
    match action {
        RepoRequest::List { repository } => {
            let spec = github::parse_repository(&repository)?;
            let (ref_name, commit, path) = github::resolve(data_dir, &spec).await?;
            let fetch = github::fetch(data_dir, &spec, &commit).await?;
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
            let (ref_name, resolved, path) = github::resolve(data_dir, &spec).await?;
            anyhow::ensure!(
                resolved == commit,
                "The repository moved since its skills were listed."
            );
            let fetch = github::fetch(data_dir, &spec, &commit).await?;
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
                adds.push(StagedAdd {
                    files,
                    source: SkillSource {
                        repo: spec.name.clone(),
                        path: dir.clone(),
                        ref_name: ref_name.clone(),
                        commit: commit.clone(),
                        tree_sha,
                    },
                });
            }
            Ok(Staged::Adds(adds))
        }
        RepoRequest::Check => {
            let mut updates = Vec::new();
            // Asked once per ref, however many skills came from it.
            let mut by_ref: BTreeMap<(&str, &str), Vec<(String, SkillSource)>> = BTreeMap::new();
            for (name, source) in &snapshot {
                by_ref
                    .entry((&source.repo, &source.ref_name))
                    .or_default()
                    .push((name.clone(), source.clone()));
            }
            for ((repo, ref_name), skills) in by_ref {
                match check_ref(data_dir, repo, ref_name, skills, &looked_at).await {
                    Ok(checked) => updates.extend(checked),
                    Err(error) => log::error!("checking {repo} at {ref_name}: {error:#}"),
                }
            }
            Ok(Staged::Checked {
                sources: snapshot,
                updates,
            })
        }
        RepoRequest::Update { name, commit } => {
            let source = snapshot
                .get(&name)
                .cloned()
                .with_context(|| format!("\"{name}\" didn't come from a repository."))?;
            let spec = github::RepoSpec::for_source(&source.repo, &source.ref_name, &source.path)?;
            // `commit` is the exact sha the offer named — fetched as the commit it is, never a
            // revision resolved into one.
            let fetch = github::fetch(data_dir, &spec, &commit).await?;
            let (tree_sha, files) = fetch.read_files(&commit, &source.path).await?;
            Ok(Staged::Updated {
                name,
                original: source.clone(),
                commit: commit.clone(),
                files,
                source: SkillSource {
                    commit,
                    tree_sha,
                    ..source
                },
            })
        }
    }
}

/// What `skills`, all from `repo` at `ref_name`, moved to: nothing for one whose source is
/// where the last check saw it, and no fetch unless the ref is at a commit none of them know.
async fn check_ref(
    data_dir: &Path,
    repo: &str,
    ref_name: &str,
    skills: Vec<(String, SkillSource)>,
    looked_at: &BTreeMap<String, String>,
) -> Result<Vec<CheckedSkill>> {
    let spec = github::RepoSpec::for_source(repo, ref_name, "")?;
    let (_, commit, _) = github::resolve(data_dir, &spec).await?;
    let (same, moved): (Vec<_>, Vec<_>) = skills
        .into_iter()
        .filter(|(name, _)| looked_at.get(name) != Some(&commit))
        .partition(|(_, source)| source.commit == commit);
    let mut checked: Vec<CheckedSkill> = same
        .into_iter()
        .map(|(name, _)| CheckedSkill {
            name,
            looked_at: Some(commit.clone()),
            update: None,
        })
        .collect();
    if moved.is_empty() {
        return Ok(checked);
    }
    let fetch = github::fetch(data_dir, &spec, &commit).await?;
    let (found, has_history) = fetch.check(&commit, &moved).await;
    for (name, update) in found {
        match update {
            Ok(update) => checked.push(CheckedSkill {
                name,
                // An offer whose commits couldn't be counted is counted by the next check.
                looked_at: (has_history || update.is_none()).then(|| commit.clone()),
                update,
            }),
            Err(error) => log::error!("checking {name} in {repo}: {error:#}"),
        }
    }
    Ok(checked)
}
