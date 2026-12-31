//! What a repository to clone is named by: a link, a Git host's page, "owner/repository" on
//! GitHub, or the whole `git clone` or `gh repo clone` command a page gives to copy (t3code
//! takes those pasted too).

/// A repository to clone, as it was typed or pasted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CloneLink {
    pub url: String,
    /// The repository's own name, which its folder gets.
    pub name: String,
    /// The folder a pasted command names after the link.
    pub folder: Option<String>,
}

/// The options of `git clone` that take the next word.
const VALUE_OPTIONS: [&str; 18] = [
    "-b",
    "--branch",
    "-c",
    "--config",
    "-o",
    "--origin",
    "-u",
    "--upload-pack",
    "-j",
    "--jobs",
    "--depth",
    "--filter",
    "--reference",
    "--reference-if-able",
    "--separate-git-dir",
    "--shallow-exclude",
    "--shallow-since",
    "--template",
];

impl CloneLink {
    /// What `typed` names, or nothing when it's no repository. "owner/repository" could be a
    /// folder's path as well, so it's one only where a repository is asked for.
    pub(crate) fn asked_for(typed: &str) -> Option<Self> {
        Self::pasted(typed).or_else(|| Self::of(&on_github(typed.trim())?))
    }

    /// A link or a command that can't be anything else, a folder's path say.
    pub(crate) fn pasted(typed: &str) -> Option<Self> {
        let typed = typed.trim();
        let typed = typed.strip_prefix("$ ").unwrap_or(typed);
        let words = words(typed);
        let mut rest = words.iter().map(String::as_str);
        match (rest.next()?, rest.next()) {
            ("git", Some("clone")) => {
                let (repository, folder) = arguments(rest);
                Some(Self {
                    folder,
                    ..Self::of(&repository?)?
                })
            }
            ("gh", Some("repo")) if rest.next() == Some("clone") => {
                // What's after `--` goes to git.
                let (repository, folder) = arguments(rest.take_while(|word| *word != "--"));
                let repository = repository?;
                Some(Self {
                    folder,
                    ..Self::of(&repository).or_else(|| Self::of(&on_github(&repository)?))?
                })
            }
            (link, None) => Self::of(link),
            _ => None,
        }
    }

    fn of(link: &str) -> Option<Self> {
        let url = clone_url(link)?;
        let path = match url.split_once("://") {
            Some((_, rest)) => rest.split_once('/')?.1,
            None => url.split_once(':')?.1,
        };
        let name = path.trim_end_matches('/').rsplit('/').next()?;
        let name = name.strip_suffix(".git").unwrap_or(name);
        // What it names goes into a path.
        if ["", ".", ".."].contains(&name) || name.contains(['\\', ':', '%', '~']) {
            return None;
        }
        Some(Self {
            name: name.to_string(),
            folder: None,
            url,
        })
    }
}

/// The repository and folder among a command's arguments, passing over its options.
fn arguments<'a>(words: impl Iterator<Item = &'a str>) -> (Option<String>, Option<String>) {
    let mut named = Vec::new();
    let mut is_value = false;
    for word in words {
        if std::mem::take(&mut is_value) {
            continue;
        }
        if word.starts_with('-') {
            is_value = VALUE_OPTIONS.contains(&word);
        } else {
            named.push(word.to_string());
        }
    }
    let mut named = named.into_iter();
    (named.next(), named.next())
}

/// A command's words, one in quotes whole.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    for character in command.chars() {
        match quote {
            Some(open) if character == open => quote = None,
            Some(_) => word.push(character),
            None if matches!(character, '"' | '\'') => quote = Some(character),
            None if character.is_whitespace() => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            None => word.push(character),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The link git clones by, or nothing when `link` isn't one to another machine.
fn clone_url(link: &str) -> Option<String> {
    if link.starts_with('-') || link.contains(char::is_whitespace) {
        return None;
    }
    if let Some((scheme, rest)) = link.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        let (host, path) = rest.split_once('/')?;
        if host.is_empty() || path.trim_matches('/').is_empty() {
            return None;
        }
        return match scheme.as_str() {
            "https" | "http" => Some(format!(
                "{scheme}://{host}/{}",
                page_repository(host, path)?
            )),
            "ssh" | "git" => Some(format!("{scheme}://{rest}")),
            _ => None,
        };
    }
    // As `git@github.com:owner/repository.git`.
    if let Some((host, path)) = link.split_once(':') {
        let is_host = host.contains('@') && !host.contains('/');
        return (is_host && !path.trim_matches('/').is_empty()).then(|| link.to_string());
    }
    // A page's address without its scheme, as a browser shows it.
    let (host, path) = link.split_once('/')?;
    ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"]
        .contains(&host.trim_start_matches("www."))
        .then(|| page_repository(host, path))
        .flatten()
        .map(|path| format!("https://{host}/{path}"))
}

/// The repository's path on `host`, where `path` may be a page in it: a file, a branch, an
/// issue.
fn page_repository(host: &str, path: &str) -> Option<String> {
    let path = path.split(['?', '#']).next()?.trim_end_matches('/');
    // GitLab's groups nest, and its pages are after a "-".
    let path = path.split("/-/").next()?;
    let host = host.rsplit('@').next()?.trim_start_matches("www.");
    if !["github.com", "bitbucket.org", "codeberg.org"].contains(&host) {
        return (!path.is_empty()).then(|| path.to_string());
    }
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    let (owner, repository) = (parts.next()?, parts.next()?);
    Some(format!("{owner}/{repository}"))
}

fn on_github(typed: &str) -> Option<String> {
    let (owner, repository) = typed.split_once('/')?;
    let is_name = |name: &str| {
        !name.is_empty()
            && !name.starts_with('-')
            && !name.chars().all(|character| character == '.')
            && name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
    };
    (is_name(owner) && is_name(repository))
        .then(|| format!("https://github.com/{owner}/{repository}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pasted(typed: &str) -> Option<(String, String, Option<String>)> {
        CloneLink::pasted(typed).map(|link| (link.url, link.name, link.folder))
    }

    fn link(
        url: &str,
        name: &str,
        folder: Option<&str>,
    ) -> Option<(String, String, Option<String>)> {
        Some((url.into(), name.into(), folder.map(Into::into)))
    }

    #[test]
    fn links_and_commands_name_their_repository() {
        let https = "https://github.com/zed-industries/zed.git";
        assert_eq!(pasted(https), link(https, "zed", None));
        let ssh = "git@github.com:zed-industries/zed.git";
        assert_eq!(pasted(&format!(" {ssh}\n")), link(ssh, "zed", None));
        let port = "ssh://git@example.com:2222/team/api";
        assert_eq!(pasted(port), link(port, "api", None));
        assert_eq!(
            pasted("$ git clone --depth 1 -b main git@github.com:zed-industries/zed.git"),
            link(ssh, "zed", None)
        );
        assert_eq!(
            pasted(&format!("git clone {https} 'my editor'")),
            link(https, "zed", Some("my editor"))
        );
        assert_eq!(
            pasted("gh repo clone zed-industries/zed -- --depth 1"),
            link("https://github.com/zed-industries/zed", "zed", None)
        );
    }

    /// A page's address is copied from the browser as often as the link is.
    #[test]
    fn a_page_in_a_repository_names_it() {
        for page in [
            "https://github.com/zed-industries/zed/tree/main/crates/gpui?tab=readme#x",
            "https://github.com/zed-industries/zed/",
        ] {
            assert_eq!(
                pasted(page),
                link("https://github.com/zed-industries/zed", "zed", None)
            );
        }
        assert_eq!(
            pasted("https://gitlab.com/group/sub/project/-/issues/4"),
            link("https://gitlab.com/group/sub/project", "project", None)
        );
        assert_eq!(
            pasted("github.com/zed-industries/zed"),
            link("https://github.com/zed-industries/zed", "zed", None)
        );
    }

    #[test]
    fn a_folder_or_anything_else_is_no_repository() {
        for typed in [
            "",
            "~/projects/zed",
            "/tmp/zed",
            "C:\\projects\\zed",
            "zed-industries/zed",
            "git status",
            "git clone",
            "git clone --upload-pack=evil",
            "https://github.com",
            "https://github.com/zed-industries",
            "file:///tmp/zed",
            "ext::sh -c evil",
            "https://example.com/..",
        ] {
            assert_eq!(CloneLink::pasted(typed), None, "{typed:?}");
        }
        // Where a repository is asked for, this is one.
        let asked = CloneLink::asked_for("zed-industries/zed").expect("on GitHub");
        assert_eq!(asked.url, "https://github.com/zed-industries/zed");
        assert_eq!(CloneLink::asked_for("~/zed"), None);
        assert_eq!(CloneLink::asked_for("just words"), None);
    }
}
