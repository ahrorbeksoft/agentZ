//! Skills from a repository: Add from GitHub… and the update its source offers
//! (design/skills-sharing topics 8 A, 9 A). The repositories are fixtures under
//! `data_dir/test-github/owner/repo` — all the test resolver's `file`-only git can fetch —
//! so nothing here reaches the network.

use std::path::{Path, PathBuf};

use agentz_protocol::skills::{RepoRequest, RepoSkills, Skill, SkillEditChoice};
use agentz_protocol::{Event, Request, Response};

use super::{TestClient, TestServer};

/// `command` run in `folder`, failed loudly — through the crate's own git helper
/// (`child_process`, test-scoped config), never a bare `std::process::Command`.
async fn git(folder: &Path, args: &[&str]) -> String {
    crate::git::git(folder, args, &[])
        .await
        .expect("git runs")
        .trim()
        .to_string()
}

/// `owner/repo`'s fixture under `data_dir/test-github`, on `main`.
async fn make_repo(data_dir: &Path, name: &str) -> PathBuf {
    let folder = data_dir.join("test-github").join(name);
    std::fs::create_dir_all(&folder).expect("make the fixture's folder");
    git(&folder, &["init", "-b", "main", "."]).await;
    folder
}

/// Write `files` into the fixture and commit them all; returns the commit's sha.
async fn commit(repo: &Path, files: &[(&str, &str)]) -> String {
    for (path, content) in files {
        let file = repo.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent).expect("make the file's folder");
        }
        std::fs::write(&file, content).expect("write the file");
    }
    git(repo, &["add", "-A"]).await;
    git(
        repo,
        &[
            "-c",
            "user.email=test@agentz",
            "-c",
            "user.name=Test",
            "commit",
            "-qm",
            "fixture",
        ],
    )
    .await;
    git(repo, &["rev-parse", "HEAD"]).await
}

fn skill_md(name: &str, description: &str) -> String {
    format!("---\nname: {name}\ndescription: {description}\n---\nDo it.\n")
}

/// `RepoRequest::List`'s answer.
async fn list(client: &mut TestClient, repository: &str) -> RepoSkills {
    match client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::List {
                repository: repository.into(),
            },
        })
        .await
    {
        Response::RepoSkills(skills) => skills,
        response => panic!("unexpected response: {response:?}"),
    }
}

/// `RepoRequest::Add`.
async fn add(client: &mut TestClient, repository: &RepoSkills, paths: &[&str]) {
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Add {
                repository: repository.repo.clone(),
                commit: repository.commit.clone(),
                paths: paths.iter().map(|path| path.to_string()).collect(),
            },
        })
        .await;
}

/// The skills as the server last sent them.
fn skills(client: &TestClient) -> Vec<Skill> {
    client
        .events
        .iter()
        .rev()
        .find_map(|event| match event {
            Event::Skills(skills) => Some(skills.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The named skill in the last `Event::Skills`, waiting out the broadcast tick.
async fn skill(client: &mut TestClient, name: &str) -> Skill {
    let name = name.to_string();
    client
        .wait_until(|client| skills(client).iter().any(|skill| skill.name == name))
        .await;
    skills(client)
        .into_iter()
        .find(|skill| skill.name == name)
        .unwrap_or_else(|| panic!("{name} is listed"))
}

/// `RepoRequest::Check`.
async fn check(client: &mut TestClient) {
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Check,
        })
        .await;
}

/// The update the scope recorded for the skill — read after the request's answer, which
/// lands once the check's finding is applied.
fn update_offer(data_dir: &Path, name: &str) -> Option<agentz_protocol::skills::SkillUpdate> {
    crate::skills::load_choices_in(data_dir, false)
        .ok()
        .and_then(|choices| choices.get(name).and_then(|choices| choices.update.clone()))
}

/// A fixture with two skills and a script: `skills/pdf` (an executable `run.sh` besides its
/// `SKILL.md`) and `skills/review`.
async fn two_skill_repo(data_dir: &Path) -> (PathBuf, String) {
    let repo = make_repo(data_dir, "anthropics/skills").await;
    let script = repo.join("skills/pdf/run.sh");
    std::fs::create_dir_all(script.parent().unwrap()).expect("make the script's folder");
    std::fs::write(&script, "#!/bin/sh\necho pdf\n").expect("write the script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("make the script executable");
    }
    let sha = commit(
        &repo,
        &[
            ("skills/pdf/SKILL.md", &skill_md("pdf", "Make PDFs.")),
            ("skills/pdf/run.sh", "#!/bin/sh\necho pdf\n"),
            (
                "skills/review/SKILL.md",
                &skill_md("review", "Review a diff."),
            ),
            ("README.md", "# Skills\n"),
        ],
    )
    .await;
    (repo, sha)
}

#[tokio::test(flavor = "multi_thread")]
async fn github_skills_are_listed_by_repo_folder_url_and_ref() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (repo, sha) = two_skill_repo(data_dir.path()).await;
    let Some(_server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = _server.connect().await;

    let listed = list(&mut client, "anthropics/skills").await;
    assert_eq!(listed.repo, "anthropics/skills");
    assert_eq!(listed.ref_name, "main");
    assert_eq!(listed.commit, sha);
    assert_eq!(
        listed
            .skills
            .iter()
            .map(|skill| (skill.path.as_str(), skill.name.as_str()))
            .collect::<Vec<_>>(),
        vec![("skills/pdf", "pdf"), ("skills/review", "review")]
    );
    assert_eq!(listed.skills[0].description, "Make PDFs.");

    // A folder, a ref, and a repository or tree URL all name it the same.
    for repository in [
        "anthropics/skills/skills",
        "anthropics/skills@main",
        "anthropics/skills.git",
        "https://github.com/anthropics/skills",
        "https://github.com/anthropics/skills/tree/main/skills",
        "https://github.com/anthropics/skills/",
    ] {
        let again = list(&mut client, repository).await;
        assert_eq!(
            again.skills.len(),
            listed.skills.len(),
            "{repository} lists them"
        );
    }

    // A folder URL names its scope alone, and a tag or another branch its own commit.
    let tag = {
        git(&repo, &["tag", "v1"]).await;
        "v1"
    };
    let by_tag = list(&mut client, "anthropics/skills@v1").await;
    assert_eq!(by_tag.ref_name, tag);
    assert_eq!(by_tag.commit, sha);
    let scoped = list(
        &mut client,
        "https://github.com/anthropics/skills/tree/main/skills/pdf",
    )
    .await;
    assert_eq!(scoped.skills.len(), 1);
    assert_eq!(scoped.skills[0].name, "pdf");
}

#[tokio::test(flavor = "multi_thread")]
async fn github_skills_reject_what_isnt_a_repository() {
    let Some(_server) = TestServer::start() else {
        return;
    };
    let mut client = _server.connect().await;
    for repository in [
        "skills",
        "anthropics",
        "anthropics/skills/../escape",
        "anthropics/skills@HEAD~1",
        "https://github.com/anthropics",
        "https://gitlab.com/anthropics/skills",
        "https://github.com/anthropics/skills/pulls/3",
        "nobody/no-such-repo",
        "anthropics/skills@no-such-branch",
    ] {
        let error = client
            .request(Request::RepoSkills {
                shared: false,
                action: RepoRequest::List {
                    repository: repository.into(),
                },
            })
            .await
            .expect_err("the repository is rejected");
        assert!(!error.message.is_empty(), "{repository}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_github_skill_adds_checked_and_knows_where_from() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (_repo, sha) = two_skill_repo(data_dir.path()).await;
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;

    let listed = list(&mut client, "anthropics/skills").await;
    add(&mut client, &listed, &["skills/pdf"]).await;

    // Only the checked folder lands, with its script's executable bit kept.
    let skill_folder = server.data_dir.path().join("skills/pdf");
    assert!(skill_folder.join("SKILL.md").is_file());
    let script = skill_folder.join("run.sh");
    assert!(script.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            script.metadata().unwrap().permissions().mode() & 0o111,
            0o111
        );
    }
    assert!(!server.data_dir.path().join("skills/review").exists());

    // The row says where it came from.
    let pdf = skill(&mut client, "pdf").await;
    let source = pdf.source.expect("the skill has a source");
    assert_eq!(source.repo, "anthropics/skills");
    assert_eq!(source.path, "skills/pdf");
    assert_eq!(source.ref_name, "main");
    assert_eq!(source.commit, sha);
    assert!(!source.tree_sha.is_empty());
    assert!(!source.files_hash.is_empty());
    assert!(!source.pinned);
    assert!(!pdf.edited);
    assert!(pdf.update.is_none());

    // A folder the listing didn't offer can't be picked, and a listing's commit that moved
    // can't be taken.
    let error = client
        .request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Add {
                repository: listed.repo.clone(),
                commit: listed.commit.clone(),
                paths: vec!["skills/secret".into()],
            },
        })
        .await
        .expect_err("a folder that isn't a skill");
    assert!(error.message.contains("no skill"), "{}", error.message);
    let error = client
        .request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Add {
                repository: listed.repo.clone(),
                commit: "0".repeat(40),
                paths: vec!["skills/review".into()],
            },
        })
        .await
        .expect_err("a commit the listing isn't at");
    assert!(error.message.contains("moved"), "{}", error.message);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_github_skill_updates_through_check_ask_replace_and_keep() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (repo, _sha) = two_skill_repo(data_dir.path()).await;
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let listed = list(&mut client, "anthropics/skills").await;
    add(&mut client, &listed, &["skills/pdf"]).await;
    skill(&mut client, "pdf").await;

    // A commit that doesn't touch the skill's folder offers nothing.
    commit(&repo, &[("README.md", "# Skills\nMore.\n")]).await;
    check(&mut client).await;
    assert!(update_offer(server.data_dir.path(), "pdf").is_none());

    // One that does names where the folder moved and how far.
    let moved = commit(
        &repo,
        &[(
            "skills/pdf/SKILL.md",
            &skill_md("pdf", "Make PDFs and images."),
        )],
    )
    .await;
    check(&mut client).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.update.is_some())
        })
        .await;
    let pdf = skill(&mut client, "pdf").await;
    let update = pdf.update.expect("the check found an update");
    assert_eq!(update.commit, moved);
    assert_eq!(update.behind, 2);

    // An untouched skill just takes it.
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: update.commit.clone(),
                edits: SkillEditChoice::Ask,
            },
        })
        .await;
    client
        .wait_until(|client| {
            skills(client).iter().any(|skill| {
                skill.name == "pdf"
                    && skill.update.is_none()
                    && skill.source.as_ref().is_some_and(|s| s.commit == moved)
            })
        })
        .await;
    assert!(
        std::fs::read_to_string(server.data_dir.path().join("skills/pdf/SKILL.md"))
            .expect("the skill's file")
            .contains("and images")
    );

    // One the hand changed asks first: Replace writes the repository's over it.
    std::fs::write(
        server.data_dir.path().join("skills/pdf/SKILL.md"),
        "---\nname: pdf\ndescription: Mine.\n---\nMy version.\n",
    )
    .expect("edit the skill");
    let moved_again = commit(&repo, &[("skills/pdf/run.sh", "#!/bin/sh\necho pdf2\n")]).await;
    check(&mut client).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.update.is_some() && skill.edited)
        })
        .await;
    let response = client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: moved_again.clone(),
                edits: SkillEditChoice::Ask,
            },
        })
        .await;
    assert_eq!(response, Response::ConfirmSkillReplace(moved_again.clone()));
    // Asking wrote nothing: the hand's text and the offer both stay.
    assert!(
        std::fs::read_to_string(server.data_dir.path().join("skills/pdf/SKILL.md"))
            .expect("the skill's file")
            .contains("My version")
    );
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: moved_again.clone(),
                edits: SkillEditChoice::Replace,
            },
        })
        .await;
    client
        .wait_until(|client| {
            skills(client).iter().any(|skill| {
                skill.name == "pdf"
                    && skill.update.is_none()
                    && !skill.edited
                    && skill
                        .source
                        .as_ref()
                        .is_some_and(|s| s.commit == moved_again)
            })
        })
        .await;
    assert!(
        std::fs::read_to_string(server.data_dir.path().join("skills/pdf/SKILL.md"))
            .expect("the skill's file")
            .contains("Make PDFs")
    );

    // Keep My Changes stops it following the repository — no files written, no more offers.
    std::fs::write(
        server.data_dir.path().join("skills/pdf/SKILL.md"),
        "---\nname: pdf\ndescription: Mine.\n---\nMy version.\n",
    )
    .expect("edit the skill");
    commit(
        &repo,
        &[("skills/pdf/SKILL.md", &skill_md("pdf", "Third look."))],
    )
    .await;
    check(&mut client).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.update.is_some())
        })
        .await;
    // Keep My Changes names the offered commit exactly — a client can't hide a revision.
    let kept = update_offer(server.data_dir.path(), "pdf")
        .expect("the check's offer")
        .commit;
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: kept,
                edits: SkillEditChoice::Keep,
            },
        })
        .await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.source.is_none())
        })
        .await;
    commit(
        &repo,
        &[("skills/pdf/SKILL.md", &skill_md("pdf", "Fourth look."))],
    )
    .await;
    check(&mut client).await;
    assert!(update_offer(server.data_dir.path(), "pdf").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pinned_github_skill_is_left_alone() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (repo, _sha) = two_skill_repo(data_dir.path()).await;
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let listed = list(&mut client, "anthropics/skills").await;
    add(&mut client, &listed, &["skills/pdf"]).await;
    skill(&mut client, "pdf").await;

    // Pinning drops the update it already offered, and a check then skips it.
    commit(
        &repo,
        &[(
            "skills/pdf/SKILL.md",
            &skill_md("pdf", "Make PDFs and images."),
        )],
    )
    .await;
    check(&mut client).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.update.is_some())
        })
        .await;
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Pin {
                name: "pdf".into(),
                pinned: true,
            },
        })
        .await;
    client
        .wait_until(|client| {
            skills(client).iter().any(|skill| {
                skill.name == "pdf"
                    && skill.update.is_none()
                    && skill.source.as_ref().is_some_and(|s| s.pinned)
            })
        })
        .await;
    commit(
        &repo,
        &[("skills/pdf/SKILL.md", &skill_md("pdf", "Newer still."))],
    )
    .await;
    check(&mut client).await;
    assert!(update_offer(server.data_dir.path(), "pdf").is_none());

    // Updating it is refused while pinned; unpinning has the next check offer again.
    let error = client
        .request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: "0".repeat(40),
                edits: SkillEditChoice::Ask,
            },
        })
        .await
        .expect_err("a pinned skill isn't updated");
    assert!(error.message.contains("pinned"), "{}", error.message);
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Pin {
                name: "pdf".into(),
                pinned: false,
            },
        })
        .await;
    check(&mut client).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.update.is_some())
        })
        .await;
}

/// A skill folder that's a link in the repository is never listed, and a link inside a
/// skill's folder never becomes a file — and one dropped into agentZ's copy counts as an
/// edit, since a read can't carry it, so an update asks first.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_github_skill_never_takes_a_link() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let repo = make_repo(data_dir.path(), "anthropics/skills").await;
    let skill_dir = repo.join("skills/pdf");
    std::fs::create_dir_all(&skill_dir).expect("make the skill's folder");
    std::fs::write(skill_dir.join("SKILL.md"), skill_md("pdf", "Make PDFs."))
        .expect("write the skill");
    std::os::unix::fs::symlink("/etc/hosts", skill_dir.join("leak.txt")).expect("a link");
    // A skill whose SKILL.md is a link is left out of the listing entirely.
    let linked = repo.join("skills/linked");
    std::fs::create_dir_all(&linked).expect("make the folder");
    std::os::unix::fs::symlink("../pdf/SKILL.md", linked.join("SKILL.md")).expect("a link");
    commit(&repo, &[]).await;

    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let listed = list(&mut client, "anthropics/skills").await;
    assert_eq!(
        listed
            .skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["pdf"]
    );
    add(&mut client, &listed, &["skills/pdf"]).await;
    let skill_folder = server.data_dir.path().join("skills/pdf");
    assert!(!skill_folder.join("leak.txt").exists());
    let pdf = skill(&mut client, "pdf").await;
    assert!(!pdf.edited);

    // A link dropped into agentZ's copy counts as an edit: a read can't carry it, so an
    // update would ask first.
    std::os::unix::fs::symlink("/etc/hosts", skill_folder.join("leak.txt")).expect("a link");
    check(&mut client).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.edited)
        })
        .await;
}

/// An Update names exactly the commit the row offers — anything else is refused before a
/// byte of git runs: a 40-hex guess, a stale commit after pinning, and any Update at all
/// after Keep My Changes detached the source.
#[tokio::test(flavor = "multi_thread")]
async fn a_github_update_names_the_offered_commit_or_fails() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (repo, _sha) = two_skill_repo(data_dir.path()).await;
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let listed = list(&mut client, "anthropics/skills").await;
    add(&mut client, &listed, &["skills/pdf"]).await;
    skill(&mut client, "pdf").await;

    // Nothing offered yet: a 40-hex commit still fails — there's no offer to name.
    let error = client
        .request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: listed.commit.clone(),
                edits: SkillEditChoice::Ask,
            },
        })
        .await
        .expect_err("no update offered yet");
    assert!(error.message.contains("no update"), "{}", error.message);

    // Offer, then pin: the stale offer's commit is refused with the pinned reason.
    let moved = commit(
        &repo,
        &[(
            "skills/pdf/SKILL.md",
            &skill_md("pdf", "Make PDFs and images."),
        )],
    )
    .await;
    check(&mut client).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.update.is_some())
        })
        .await;
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Pin {
                name: "pdf".into(),
                pinned: true,
            },
        })
        .await;
    let error = client
        .request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: moved.clone(),
                edits: SkillEditChoice::Ask,
            },
        })
        .await
        .expect_err("the offer went stale with the pin");
    assert!(error.message.contains("pinned"), "{}", error.message);
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Pin {
                name: "pdf".into(),
                pinned: false,
            },
        })
        .await;
    // The pin dropped the offer — the next check makes it again.
    check(&mut client).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.update.is_some())
        })
        .await;

    // Keep detaches the source — after it, no Update names anything at all.
    let kept = update_offer(server.data_dir.path(), "pdf")
        .expect("an offer")
        .commit;
    client
        .ok(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: kept,
                edits: SkillEditChoice::Keep,
            },
        })
        .await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "pdf" && skill.source.is_none())
        })
        .await;
    let error = client
        .request(Request::RepoSkills {
            shared: false,
            action: RepoRequest::Update {
                name: "pdf".into(),
                commit: moved,
                edits: SkillEditChoice::Ask,
            },
        })
        .await
        .expect_err("a detached skill takes no update");
    // Refused at the gate — the skill's empty choices may already be gone, so it reads
    // "isn't a skill" or "didn't come from a repository"; both mean no git ever ran.
    assert!(
        error.message.contains("isn't a skill")
            || error.message.contains("didn't come from a repository"),
        "{}",
        error.message
    );
}

/// A marketplace file's plugins scope the listing: a plugin with explicit `skills` offers
/// just those, resolved under its `source` — the other folders it holds never appear.
#[tokio::test(flavor = "multi_thread")]
async fn a_marketplace_names_its_plugins_skills() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let repo = make_repo(data_dir.path(), "vendor/market").await;
    commit(
        &repo,
        &[
            (
                ".claude-plugin/marketplace.json",
                r#"{"plugins":[{"name":"acme","source":"plugins/acme","skills":["skills/one"]},{"name":"other","source":"plugins/other"}]}"#,
            ),
            (
                "plugins/acme/skills/one/SKILL.md",
                &skill_md("one", "The named one."),
            ),
            (
                "plugins/acme/skills/two/SKILL.md",
                &skill_md("two", "The plugin holds it, unnamed."),
            ),
            (
                "plugins/other/skills/free/SKILL.md",
                &skill_md("free", "The whole plugin is skills."),
            ),
            ("stray/SKILL.md", &skill_md("stray", "Outside any plugin.")),
        ],
    )
    .await;
    let Some(server) = TestServer::start_with(data_dir, tempfile::tempdir().expect("temp dir"))
    else {
        return;
    };
    let mut client = server.connect().await;
    let listed = list(&mut client, "vendor/market").await;
    assert_eq!(
        listed
            .skills
            .iter()
            .map(|skill| (skill.path.as_str(), skill.name.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("plugins/acme/skills/one", "one"),
            ("plugins/other/skills/free", "free"),
        ]
    );
}
