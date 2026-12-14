//! What "owner/repo[/folder][@ref]" or a github.com URL names, checked to be just that: no
//! other transport, no `..`, no revision expression — a client names a repository, never a
//! path on the server's disk.

use anyhow::{Result, bail};

/// A repository on GitHub, with where in it skills are read.
pub(crate) struct RepoSpec {
    /// `owner/repo`.
    pub(crate) name: String,
    /// The folder in it the listing is scoped to ("" for the whole repository), used when no
    /// ref was asked for.
    pub(crate) path: String,
    /// (ref, folder) choices, longest ref first: one for `…@ref`, every split a
    /// `/tree/<branch>/<folder>` URL could mean, since a branch's name can hold slashes.
    /// Empty: the repository's default branch at `path`.
    pub(crate) choices: Vec<(String, String)>,
}

impl RepoSpec {
    /// The spec for a skill's kept source: `repo` as `owner/repo`, at its ref and folder.
    pub(crate) fn for_source(repo: &str, ref_name: &str, path: &str) -> Result<RepoSpec> {
        if path.is_empty() {
            parse(&format!("{repo}@{ref_name}"))
        } else {
            parse(&format!("{repo}/{path}@{ref_name}"))
        }
    }
}

/// `input` as a [`RepoSpec`]: `owner/repo[/folder][@ref]`, or a `https://github.com/` URL of
/// the repository (`…/tree/<branch>/<folder>` for a folder in it too).
pub(crate) fn parse(input: &str) -> Result<RepoSpec> {
    let input = input.trim();
    if let Some(rest) = input.strip_prefix("https://") {
        url(rest)
    } else {
        short(input)
    }
}

fn short(input: &str) -> Result<RepoSpec> {
    let (head, ref_name) = match input.split_once('@') {
        Some((head, ref_name)) => (head, Some(ref_name)),
        None => (input, None),
    };
    let segments: Vec<&str> = head.split('/').collect();
    anyhow::ensure!(
        segments.len() >= 2,
        "Name the repository owner/repo, or paste its GitHub URL."
    );
    let (owner, repo) = (owner(segments[0])?, repo_name(segments[1])?);
    let path = folder(&segments[2..])?;
    let mut spec = RepoSpec {
        name: format!("{owner}/{repo}"),
        path,
        choices: Vec::new(),
    };
    if let Some(ref_name) = ref_name {
        valid_ref(ref_name)?;
        spec.choices = vec![(ref_name.to_string(), spec.path.clone())];
    }
    Ok(spec)
}

fn url(rest: &str) -> Result<RepoSpec> {
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let segments: Vec<&str> = rest.split('/').collect();
    let host = segments.first().copied().unwrap_or_default();
    anyhow::ensure!(
        host.eq_ignore_ascii_case("github.com"),
        "Only GitHub repositories are added this way."
    );
    anyhow::ensure!(segments.len() >= 3, "The URL doesn't name a repository.");
    let (owner, repo) = (owner(segments[1])?, repo_name(segments[2])?);
    let mut spec = RepoSpec {
        name: format!("{owner}/{repo}"),
        path: String::new(),
        choices: Vec::new(),
    };
    match &segments[3..] {
        [] => {}
        ["tree", rest @ ..] if !rest.is_empty() => {
            // Every way <branch>/<folder> can split, longest branch name first.
            for cut in (1..=rest.len()).rev() {
                let ref_name = rest[..cut].join("/");
                let folder = folder(&rest[cut..])?;
                if valid_ref(&ref_name).is_ok() {
                    spec.choices.push((ref_name, folder));
                }
            }
            anyhow::ensure!(
                !spec.choices.is_empty(),
                "The URL's branch name is invalid."
            );
        }
        _ => bail!("That URL isn't a repository or a folder in one."),
    }
    Ok(spec)
}

fn owner(owner: &str) -> Result<&str> {
    anyhow::ensure!(
        !owner.is_empty()
            && owner
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "\"{owner}\" isn't a repository owner"
    );
    Ok(owner)
}

fn repo_name(repo: &str) -> Result<&str> {
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    anyhow::ensure!(
        !repo.is_empty()
            && repo != "."
            && repo != ".."
            && repo
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
            && !repo.starts_with('-'),
        "\"{repo}\" isn't a repository name"
    );
    Ok(repo)
}

/// `segments` as a folder path in the repository: plain names only, so nothing reaches out of
/// the tree or into a path the filesystem would take otherwise.
fn folder(segments: &[&str]) -> Result<String> {
    for segment in segments {
        anyhow::ensure!(
            !segment.is_empty()
                && segment != &"."
                && segment != &".."
                && !segment.contains('\\')
                && !segment.contains('@')
                && !segment.chars().any(char::is_control),
            "\"{segment}\" isn't a folder name"
        );
    }
    Ok(segments.join("/"))
}

/// `name` as a plain branch, tag or commit hash — git's own rules for what a ref may look
/// like, so nothing like `HEAD~2` or `main@{1}` reaches a command line as a revision.
fn valid_ref(name: &str) -> Result<()> {
    anyhow::ensure!(
        !name.is_empty()
            && name != "@"
            && !name.contains("..")
            && !name.contains("@{")
            && !name.starts_with(['/', '-'])
            && !name.ends_with(['/', '.'])
            && !name.contains("//")
            && !name.ends_with(".lock")
            && !name.chars().any(char::is_control)
            && !name.chars().any(|c| " ~^:?*[\\".contains(c)),
        "\"{name}\" isn't a branch or tag"
    );
    Ok(())
}
