//! Which repository each project is in, by its primary remote, so the app can show checkouts of
//! one repository (on any machine) as one project. Ported from t3code's
//! `RepositoryIdentityResolver` and `normalizeGitRemoteUrl`. Also the branch checked out in
//! each folder projects and threads work in.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};
use projects::{GitHead, RepositoryIdentity};
use regex::Regex;

/// Every project is checked again after this, so a changed remote shows up eventually.
const FOUND_TTL: Duration = Duration::from_secs(15 * 60);
/// Short, so a folder that gains a repository or a remote shows up quickly.
const NOT_FOUND_TTL: Duration = Duration::from_secs(60);
const GIT_TIMEOUT: Duration = Duration::from_secs(10);

static REMOTE_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\S+)\s+(\S+)\s+\((fetch|push)\)$").expect("valid remote line pattern")
});
static SCP_REMOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[a-zA-Z0-9._-]+@([^:/\s]+):([^/\s]+(?:/[^/\s]+)+)$")
        .expect("valid scp remote pattern")
});
static URL_REMOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:ssh|https?|git)://").expect("valid url pattern"));

/// The identity of the repository `path` is in, or `None` outside git or without a remote. An
/// error means git couldn't tell (it couldn't start or took too long), not that there's no
/// repository.
pub(crate) async fn resolve(path: PathBuf) -> Result<Option<RepositoryIdentity>> {
    if !path.is_dir() || !may_be_in_repository(&path) {
        return Ok(None);
    }
    let Some(root) = git(&path, &["rev-parse", "--show-toplevel"]).await? else {
        return Ok(None);
    };
    let root = root.trim();
    if root.is_empty() {
        return Ok(None);
    }
    let Some(remotes) = git(Path::new(root), &["remote", "-v"]).await? else {
        return Ok(None);
    };
    Ok(primary_remote(&remote_fetch_urls(&remotes))
        .map(|(remote_name, remote_url)| identity(remote_name, remote_url, PathBuf::from(root))))
}

/// Whether the folder or one above it has a `.git`, looked for without starting git: each
/// project that isn't in a repository is checked every minute, day and night. Where that can't
/// be told, git decides.
fn may_be_in_repository(path: &Path) -> bool {
    // A symlinked project's own parents aren't those of its repository.
    let Ok(path) = std::fs::canonicalize(path) else {
        return true;
    };
    path.ancestors().any(
        |folder| match std::fs::symlink_metadata(folder.join(".git")) {
            Ok(_) => true,
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        },
    )
}

/// What git printed, or `None` when it answered with a failure, as it does outside a
/// repository.
async fn git(cwd: &Path, args: &[&str]) -> Result<Option<String>> {
    let output = tokio::time::timeout(
        GIT_TIMEOUT,
        child_process::output(&mut crate::git::command(cwd, args, &[])),
    )
    .await
    .map_err(|_| anyhow!("git {} took over {GIT_TIMEOUT:?}", args.join(" ")))?
    .context("running git")?;
    match output.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned())),
        Some(_) => Ok(None),
        None => Err(anyhow!("git {} was killed", args.join(" "))),
    }
}

/// Each remote's fetch URL, by name.
fn remote_fetch_urls(output: &str) -> BTreeMap<String, String> {
    let mut remotes = BTreeMap::new();
    for line in output.lines() {
        let Some(captures) = REMOTE_LINE.captures(line.trim()) else {
            continue;
        };
        if &captures[3] == "fetch" {
            remotes.insert(captures[1].to_string(), captures[2].to_string());
        }
    }
    remotes
}

/// `origin`, then `upstream`, then the first by name. A fork's clones are the same project
/// whichever of them has the original as its `upstream`, and not the original's, where a push
/// goes somewhere else (t3code's `repositoryGroupingKeyOf`).
fn primary_remote(remotes: &BTreeMap<String, String>) -> Option<(String, String)> {
    ["origin", "upstream"]
        .into_iter()
        .find_map(|name| Some((name.to_string(), remotes.get(name)?.clone())))
        .or_else(|| {
            remotes
                .first_key_value()
                .map(|(name, url)| (name.clone(), url.clone()))
        })
}

/// The web URL without the login in it. Tools keep a token there
/// (`https://oauth2:glpat-…@gitlab.com/team/repo.git`), and the identity goes to every app and
/// paired device, which show it and keep it.
fn without_login(remote_url: String) -> String {
    let Some((scheme, rest)) = remote_url.split_once("://").filter(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")
    }) else {
        return remote_url;
    };
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    match rest[..host_end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => remote_url,
    }
}

fn identity(remote_name: String, remote_url: String, root_path: PathBuf) -> RepositoryIdentity {
    let remote_url = without_login(remote_url);
    // Shown as the remote writes it, so `owner/agentZ` keeps its capital, while clones are
    // matched by the lowercased key.
    let repository_key = remote_repository_key(&remote_url);
    let canonical_key = repository_key.to_lowercase();
    let repository_path = repository_key
        .split('/')
        .skip(1)
        .collect::<Vec<_>>()
        .join("/");
    let segments: Vec<&str> = repository_path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    RepositoryIdentity {
        display_name: (!repository_path.is_empty()).then(|| repository_path.clone()),
        name: segments.last().map(|name| name.to_string()),
        canonical_key,
        root_path,
        remote_name,
        remote_url,
    }
}

/// The repository a remote URL names, as `host/owner/repo`, for both URL and `user@host:path`
/// forms, in the case it's written in. Lowercased, it's the stable key clones are matched by.
fn remote_repository_key(value: &str) -> String {
    let trimmed = value.trim().trim_end_matches('/');
    let trimmed = match trimmed.len().checked_sub(4) {
        Some(end)
            if trimmed
                .get(end..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".git")) =>
        {
            &trimmed[..end]
        }
        _ => trimmed,
    };
    let normalized = trimmed.to_string();

    if URL_REMOTE.is_match(&normalized) {
        let Ok(url) = url::Url::parse(&normalized) else {
            return normalized;
        };
        let segments: Vec<&str> = url
            .path()
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect();
        if let Some(host) = url.host_str().filter(|host| !host.is_empty())
            && segments.len() > 1
        {
            return azure_devops_repository_key(host, &segments)
                .unwrap_or_else(|| format!("{host}/{}", segments.join("/")));
        }
    }

    if let Some(captures) = SCP_REMOTE.captures(&normalized) {
        let host = &captures[1];
        let path = &captures[2];
        let segments: Vec<&str> = path.split('/').collect();
        return azure_devops_repository_key(host, &segments)
            .unwrap_or_else(|| format!("{host}/{path}"));
    }

    normalized
}

/// Azure DevOps over SSH names a repository `ssh.dev.azure.com/v3/{org}/{project}/{repo}`, and
/// everywhere else `dev.azure.com/{org}/{project}/_git/{repo}`. Both are keyed by the second.
fn azure_devops_repository_key(host: &str, segments: &[&str]) -> Option<String> {
    let host = host.to_lowercase();
    if host != "ssh.dev.azure.com" && host != "vs-ssh.visualstudio.com" {
        return None;
    }
    let [marker, organization, project, repository] = segments else {
        return None;
    };
    if !marker.eq_ignore_ascii_case("v3")
        || organization.is_empty()
        || project.is_empty()
        || repository.is_empty()
    {
        return None;
    }
    Some(if host == "ssh.dev.azure.com" {
        format!("dev.azure.com/{organization}/{project}/_git/{repository}")
    } else {
        format!("{organization}.visualstudio.com/{project}/_git/{repository}")
    })
}

/// Reads HEAD from the repository containing `root`, which may be a subfolder of it. Only reads
/// files, so the server can read every folder's often.
pub(crate) fn read_git_head(root: &Path) -> Option<GitHead> {
    let (git_dir, worktree) = find_git_dir(root)?;
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    Some(GitHead {
        branch: branch_from_head(&head)?,
        worktree,
    })
}

/// The git folder of the checkout `root` is in, and that checkout if it's a linked worktree.
pub(crate) fn find_git_dir(root: &Path) -> Option<(PathBuf, Option<PathBuf>)> {
    let (checkout, dot_git) = root.ancestors().find_map(|directory| {
        let dot_git = directory.join(".git");
        dot_git.exists().then(|| (directory.to_path_buf(), dot_git))
    })?;
    if dot_git.is_dir() {
        return Some((dot_git, None));
    }
    // A linked worktree's `.git` is a file pointing at its git directory.
    let contents = std::fs::read_to_string(&dot_git).ok()?;
    let git_dir = PathBuf::from(contents.trim().strip_prefix("gitdir:")?.trim());
    Some((checkout.join(git_dir), Some(checkout)))
}

fn branch_from_head(head: &str) -> Option<String> {
    let head = head.trim();
    if head.is_empty() {
        return None;
    }
    Some(match head.strip_prefix("ref:") {
        Some(reference) => {
            let reference = reference.trim();
            reference
                .strip_prefix("refs/heads/")
                .unwrap_or(reference)
                .to_string()
        }
        None => head.chars().take(7).collect(),
    })
}

/// When each project's folder was last checked, so the regular sweep only runs git when a
/// result is stale.
#[derive(Default)]
pub(crate) struct RepositoryChecks {
    checks: HashMap<PathBuf, Check>,
}

#[derive(Clone, Copy)]
enum Check {
    Running,
    Done { at: Instant, found: bool },
}

impl RepositoryChecks {
    /// Of `paths`, those whose last result is stale, marked as being checked.
    pub(crate) fn take_due(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
        now: Instant,
    ) -> Vec<PathBuf> {
        let mut due = Vec::new();
        for path in paths {
            let is_due = match self.checks.get(&path) {
                None => true,
                Some(Check::Running) => false,
                Some(Check::Done { at, found }) => {
                    let ttl = if *found { FOUND_TTL } else { NOT_FOUND_TTL };
                    now.saturating_duration_since(*at) >= ttl
                }
            };
            if is_due {
                self.checks.insert(path.clone(), Check::Running);
                due.push(path);
            }
        }
        due
    }

    pub(crate) fn finish(&mut self, path: PathBuf, found: bool, now: Instant) {
        self.checks.insert(path, Check::Done { at: now, found });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches() {
        assert_eq!(
            branch_from_head("ref: refs/heads/main\n").as_deref(),
            Some("main")
        );
        assert_eq!(
            branch_from_head("ref: refs/heads/feature/sidebar").as_deref(),
            Some("feature/sidebar")
        );
        assert_eq!(
            branch_from_head("57bfce2945aa\n").as_deref(),
            Some("57bfce2")
        );
        assert_eq!(branch_from_head(""), None);
    }

    #[test]
    fn reads_this_repository() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(read_git_head(root).is_some());
    }

    #[test]
    fn normalizes_like_t3code() {
        for (remote, key) in [
            (
                "git@github.com:T3Tools/T3Code.git",
                "github.com/t3tools/t3code",
            ),
            (
                "https://github.com/T3Tools/T3Code.git",
                "github.com/t3tools/t3code",
            ),
            (
                "ssh://git@github.com/T3Tools/T3Code",
                "github.com/t3tools/t3code",
            ),
            (
                "git@gitlab.com:T3Tools/platform/T3Code.git",
                "gitlab.com/t3tools/platform/t3code",
            ),
            (
                "https://gitlab.com/T3Tools/platform/T3Code.git",
                "gitlab.com/t3tools/platform/t3code",
            ),
            (
                "https://gitlab.company.com:8443/team/project.git",
                "gitlab.company.com/team/project",
            ),
            (
                "ssh://git@gitlab.company.com:2222/team/project.git",
                "gitlab.company.com/team/project",
            ),
            (
                "gitlab@gitlab.example.com:group/project.git",
                "gitlab.example.com/group/project",
            ),
            (
                "deploy@bitbucket.org:workspace/repo.git",
                "bitbucket.org/workspace/repo",
            ),
            (
                "git@ssh.dev.azure.com:v3/T3Tools/Platform/T3Code",
                "dev.azure.com/t3tools/platform/_git/t3code",
            ),
            (
                "ssh://git@ssh.dev.azure.com:22/v3/T3Tools/Platform/T3Code",
                "dev.azure.com/t3tools/platform/_git/t3code",
            ),
            (
                "T3Tools@vs-ssh.visualstudio.com:v3/T3Tools/Platform/T3Code",
                "t3tools.visualstudio.com/platform/_git/t3code",
            ),
            (
                "https://T3Tools.visualstudio.com/Platform/_git/T3Code",
                "t3tools.visualstudio.com/platform/_git/t3code",
            ),
            (
                "git@ssh.dev.azure.com:v4/T3Tools/Platform/T3Code",
                "ssh.dev.azure.com/v4/t3tools/platform/t3code",
            ),
            (
                "git@ssh.dev.azure.com:v3/T3Tools/T3Code",
                "ssh.dev.azure.com/v3/t3tools/t3code",
            ),
            ("https://github.com/owner/repo/", "github.com/owner/repo"),
            ("/srv/git/repo.git", "/srv/git/repo"),
            // Four bytes from its end is inside a letter.
            ("/srv/git/项目", "/srv/git/项目"),
        ] {
            assert_eq!(
                remote_repository_key(remote).to_lowercase(),
                key,
                "{remote}"
            );
        }
        assert_eq!(
            remote_repository_key("git@github.com:T3Tools/T3Code.git"),
            "github.com/T3Tools/T3Code"
        );
    }

    #[test]
    fn picks_the_primary_remote() {
        let output = "fork\tgit@github.com:me/repo.git (fetch)\n\
                      fork\tgit@github.com:me/repo.git (push)\n\
                      origin\thttps://github.com/team/repo (fetch)\n\
                      origin\tno_push (push)\n";
        let remotes = remote_fetch_urls(output);
        assert_eq!(remotes.len(), 2);
        assert_eq!(
            primary_remote(&remotes),
            Some(("origin".into(), "https://github.com/team/repo".into()))
        );
        // A fork is its own, whether or not the clone has the original too.
        let fork = remote_fetch_urls("origin\tme/repo (fetch)\nupstream\tteam/repo (fetch)\n");
        assert_eq!(
            primary_remote(&fork),
            Some(("origin".into(), "me/repo".into()))
        );
        let only_forks = remote_fetch_urls("b\turl-b (fetch)\na\turl-a (fetch)\n");
        assert_eq!(
            primary_remote(&only_forks),
            Some(("a".into(), "url-a".into()))
        );
        assert_eq!(primary_remote(&BTreeMap::new()), None);

        let identity = identity(
            "origin".into(),
            "git@github.com:Team/Repo.git".into(),
            PathBuf::from("/code/repo"),
        );
        assert_eq!(identity.canonical_key, "github.com/team/repo");
        assert_eq!(identity.display_name.as_deref(), Some("Team/Repo"));
        assert_eq!(identity.name.as_deref(), Some("Repo"));
    }

    #[test]
    fn a_login_in_the_url_is_left_out() {
        for (remote, clean) in [
            (
                "https://oauth2:glpat-secret@gitlab.com/team/repo.git",
                "https://gitlab.com/team/repo.git",
            ),
            // Nothing to make a key of but the URL itself.
            (
                "https://secret@example.com/repo",
                "https://example.com/repo",
            ),
            ("http://a:b@c@example.com", "http://example.com"),
            (
                "https://example.com/a@b/repo",
                "https://example.com/a@b/repo",
            ),
            (
                "git@github.com:team/repo.git",
                "git@github.com:team/repo.git",
            ),
        ] {
            let identity = identity("origin".into(), remote.into(), PathBuf::from("/code/repo"));
            assert_eq!(identity.remote_url, clean);
            assert!(!identity.canonical_key.contains("secret"));
        }
    }

    #[test]
    fn checks_again_once_stale() {
        let mut checks = RepositoryChecks::default();
        let start = Instant::now();
        let found = PathBuf::from("/found");
        let missing = PathBuf::from("/missing");
        let both = || [found.clone(), missing.clone()];
        assert_eq!(checks.take_due(both(), start), both());
        assert!(checks.take_due(both(), start).is_empty(), "still running");
        checks.finish(found.clone(), true, start);
        checks.finish(missing.clone(), false, start);
        assert!(
            checks
                .take_due(both(), start + NOT_FOUND_TTL / 2)
                .is_empty()
        );
        assert_eq!(
            checks.take_due(both(), start + NOT_FOUND_TTL),
            std::slice::from_ref(&missing)
        );
        assert_eq!(checks.take_due(both(), start + FOUND_TTL), [found]);
    }

    #[tokio::test]
    async fn resolves_a_checkout() {
        let folder = tempfile::tempdir().expect("temp dir");
        let repository = folder.path().join("repo");
        let nested = repository.join("crates/app");
        assert_eq!(
            resolve(repository.clone()).await.expect("resolves"),
            None,
            "not there"
        );
        std::fs::create_dir_all(&nested).expect("folders");
        assert_eq!(
            resolve(repository.clone()).await.expect("resolves"),
            None,
            "not a repository"
        );
        // Asked every minute of each such project, git isn't started for it.
        let git_ran = crate::git::commands_in(&repository);
        assert_eq!(git_ran, 0);
        crate::git::git(&repository, &["init", "--quiet"], &[])
            .await
            .expect("git init");
        assert_eq!(
            resolve(repository.clone()).await.expect("resolves"),
            None,
            "no remote"
        );
        crate::git::git(
            &repository,
            &["remote", "add", "origin", "git@github.com:Owner/Repo.git"],
            &[],
        )
        .await
        .expect("adds the remote");
        let identity = resolve(nested)
            .await
            .expect("resolves")
            .expect("a repository");
        assert_eq!(identity.canonical_key, "github.com/owner/repo");
        assert_eq!(
            dunce::canonicalize(&identity.root_path).expect("root"),
            dunce::canonicalize(&repository).expect("repository")
        );
    }
}
