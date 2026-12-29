//! A project's own skills (design/skills-sharing topics 3 B and 13 B): the project page's
//! list of them, "Give every agent this project's skills" linking them into the folders
//! the other installed agents read — out of `git status`'s way — and agentZ's skills kept
//! off in the project.

use super::*;
use crate::workspaces::project_skills;
use agentz_protocol::skills::ProjectSkill;

/// A skill folder named `name` in `folder` under `checkout`, as an agent keeps one.
fn skill(checkout: &Path, folder: &str, name: &str, description: &str) {
    let dir = checkout.join(folder).join(name);
    std::fs::create_dir_all(&dir).expect("skill folder");
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\n# {name}\n"),
    )
    .expect("SKILL.md");
}

impl TestClient {
    async fn project_skills(&mut self, project_id: ProjectId) -> Vec<ProjectSkill> {
        match self.ok(Request::ProjectSkills(project_id)).await {
            Response::ProjectSkills(found) => found.skills,
            response => panic!("unexpected response: {response:?}"),
        }
    }
}

/// Names and the folders they were found in, as the project page's list shows them.
fn listed(skills: &[ProjectSkill]) -> Vec<(String, String)> {
    skills
        .iter()
        .map(|skill| {
            (
                skill.name.clone(),
                skill.folder.to_string_lossy().into_owned(),
            )
        })
        .collect()
}

/// The names of the agents that read a found skill themselves.
fn readers(skill: &ProjectSkill) -> Vec<&str> {
    skill.agents.iter().map(|agent| agent.0.as_ref()).collect()
}

/// The switch shares the checkout's skills into the installed agent's project skills
/// folder — `.mock/skills`, the mock's — as relative links `git status` never sees, each
/// recorded in the checkout's own block of `info/exclude`. Off takes only those links
/// back: one the user replaced or made is left, as is a folder of the same name.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn project_skills_are_shared_into_the_other_agents_folders() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let checkout = server.project_dir.path();
    git(checkout, &["init", "-q", "-b", "main"]).await;
    git(checkout, &["config", "user.name", "Test"]).await;
    git(checkout, &["config", "user.email", "test@example.com"]).await;
    skill(checkout, ".claude/skills", "deploy", "Ship it.");
    skill(checkout, ".agents/skills", "db-migrate", "Move the data.");
    skill(checkout, ".mock/skills", "local", "The mock's own.");
    // Anything already where a link would go — a folder of the same name — stays.
    skill(checkout, ".mock/skills", "db-migrate", "The user's own.");
    git(checkout, &["add", "."]).await;
    git(checkout, &["commit", "-q", "-m", "skills"]).await;

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(checkout).await;

    let skills = client.project_skills(project_id).await;
    assert_eq!(
        listed(&skills),
        [
            ("db-migrate".to_string(), ".agents/skills".to_string()),
            ("deploy".to_string(), ".claude/skills".to_string()),
            ("local".to_string(), ".mock/skills".to_string())
        ],
        "{skills:?}"
    );
    assert_eq!(skills[0].description, "Move the data.");
    // A name found in two folders is listed once, and a skill's agents are the folder's
    // readers — installed or not.
    assert_eq!(
        readers(&skills[0]),
        ["antigravity-acp", "codex-acp", "devin"]
    );
    assert_eq!(readers(&skills[1]), ["claude-acp", "devin", "grok-build"]);
    assert_eq!(readers(&skills[2]), ["mock"]);

    // Off, nothing is linked: the mock reads only its own.
    assert!(!checkout.join(".mock/skills/deploy").exists());

    client
        .ok(Request::SetProjectSkills {
            project_id,
            on: true,
        })
        .await;
    let deploy_link = checkout.join(".mock/skills/deploy");
    // The link lands before its exclude, both from the same background sync: wait for both.
    eventually("the checkout's skills are linked and excluded", || {
        std::fs::symlink_metadata(&deploy_link).is_ok_and(|meta| meta.is_symlink())
            && std::fs::read_to_string(checkout.join(".git/info/exclude"))
                .is_ok_and(|text| text.contains("/.mock/skills/deploy"))
    })
    .await;
    assert_eq!(
        std::fs::read_link(&deploy_link).expect("a link"),
        PathBuf::from("../../.claude/skills/deploy")
    );
    // The user's own folder of the same name was left alone, so nothing is linked there.
    assert!(checkout.join(".mock/skills/db-migrate/SKILL.md").is_file());
    assert!(
        !std::fs::symlink_metadata(checkout.join(".mock/skills/db-migrate"))
            .expect("still there")
            .is_symlink()
    );

    // `git status` doesn't see the link: the checkout's block of the shared exclude does.
    assert_eq!(git(checkout, &["status", "--porcelain"]).await, "");
    let exclude = std::fs::read_to_string(checkout.join(".git/info/exclude"))
        .expect("info/exclude was written");
    assert!(exclude.contains("# agentZ project skills"), "{exclude}");
    assert!(
        exclude.contains("# -> ../../.claude/skills/deploy"),
        "{exclude}"
    );
    assert!(exclude.contains("/.mock/skills/deploy"), "{exclude}");
    assert!(exclude.contains("# end agentZ project skills"), "{exclude}");

    // A link the user replaced is theirs: off removes only the one that still holds its
    // record.
    std::fs::remove_file(&deploy_link).expect("remove the link");
    std::os::unix::fs::symlink("/tmp/elsewhere", &deploy_link).expect("their own link");
    client
        .ok(Request::SetProjectSkills {
            project_id,
            on: false,
        })
        .await;
    eventually("the project's switches settle", || {
        !checkout.join(".git/info/exclude").exists()
            || !std::fs::read_to_string(checkout.join(".git/info/exclude"))
                .expect("readable")
                .contains("agentZ project skills")
    })
    .await;
    assert_eq!(
        std::fs::read_link(&deploy_link).expect("their link stayed"),
        PathBuf::from("/tmp/elsewhere")
    );
    // Theirs, unexcluded as anything not agentZ's is, so git says so — and nothing more.
    assert_eq!(
        git(checkout, &["status", "--porcelain"]).await,
        "?? .mock/skills/deploy\n"
    );
}

/// Each checkout owns its block of the repository's shared `info/exclude` — a worktree's
/// off never cleans the main checkout's links — and a destination under a link is never
/// written into.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn project_skill_links_are_each_checkouts_own() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let repository = tempfile::tempdir().expect("temp dir");
    let checkout = repository.path().join("main");
    std::fs::create_dir(&checkout).expect("checkout");
    git(&checkout, &["init", "-q", "-b", "main"]).await;
    git(&checkout, &["config", "user.name", "Test"]).await;
    git(&checkout, &["config", "user.email", "test@example.com"]).await;
    skill(&checkout, ".agents/skills", "db-migrate", "Move the data.");
    git(&checkout, &["add", "."]).await;
    git(&checkout, &["commit", "-q", "-m", "skills"]).await;
    let worktree = repository.path().join("worktree");
    git(
        &checkout,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature",
            worktree.to_str().unwrap(),
        ],
    )
    .await;
    let common_dir = checkout.join(".git");
    // Two installed agents: the skill's own agent and the one links go to.
    let mut context = project_skills::Context::default();
    context.add(AgentId::new("codex-acp"), &[".agents/skills".into()], true);
    context.add(AgentId::new("mock"), &[".mock/skills".into()], true);
    // Entries of the user's own in the shared exclude are kept.
    std::fs::write(
        common_dir.join("info/exclude"),
        "# the user's own\nsecret-*.txt\n",
    )
    .expect("exclude");

    project_skills::sync(&checkout, &common_dir, "", &context, true).expect("share in main");
    project_skills::sync(&worktree, &common_dir, "", &context, true).expect("share in worktree");
    let link = |checkout: &Path| checkout.join(".mock/skills/db-migrate");
    assert_eq!(
        std::fs::read_link(link(&checkout)).expect("main's link"),
        PathBuf::from("../../.agents/skills/db-migrate")
    );
    assert_eq!(
        std::fs::read_link(link(&worktree)).expect("the worktree's link"),
        PathBuf::from("../../.agents/skills/db-migrate")
    );
    let exclude = std::fs::read_to_string(common_dir.join("info/exclude")).expect("exclude");
    assert_eq!(
        exclude.matches("# agentZ project skills ").count(),
        2,
        "{exclude}"
    );
    assert_eq!(
        exclude
            .matches("# -> ../../.agents/skills/db-migrate")
            .count(),
        2,
        "{exclude}"
    );
    assert!(exclude.contains("secret-*.txt"), "{exclude}");

    // Off in the worktree takes only its own link and block: the main checkout's stay.
    project_skills::sync(&worktree, &common_dir, "", &context, false).expect("off in worktree");
    assert!(!link(&worktree).exists());
    assert_eq!(
        std::fs::read_link(link(&checkout)).expect("main's link stayed"),
        PathBuf::from("../../.agents/skills/db-migrate")
    );
    let exclude = std::fs::read_to_string(common_dir.join("info/exclude")).expect("exclude");
    assert_eq!(
        exclude.matches("# agentZ project skills ").count(),
        1,
        "{exclude}"
    );
    assert!(exclude.contains("secret-*.txt"), "{exclude}");

    // A skills folder that is a link is never written into: the sharing fails rather
    // than reach outside the checkout.
    let outside = tempfile::tempdir().expect("outside");
    let linked = repository.path().join("linked");
    git(
        &checkout,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "linked",
            linked.to_str().unwrap(),
        ],
    )
    .await;
    std::os::unix::fs::symlink(outside.path(), linked.join(".mock")).expect("a link");
    assert!(project_skills::sync(&linked, &common_dir, "", &context, true).is_err());
    assert!(
        std::fs::read_dir(outside.path())
            .expect("outside")
            .next()
            .is_none()
    );

    // Off leaves the user's untouched and the file's other entries as they were.
    std::fs::remove_file(link(&checkout)).expect("remove the recorded link");
    std::os::unix::fs::symlink("/tmp/elsewhere", link(&checkout)).expect("their own link");
    project_skills::sync(&checkout, &common_dir, "", &context, false).expect("off in main");
    assert_eq!(
        std::fs::read_link(link(&checkout)).expect("their link stayed"),
        PathBuf::from("/tmp/elsewhere")
    );
    let exclude = std::fs::read_to_string(common_dir.join("info/exclude")).expect("exclude");
    assert!(!exclude.contains("agentZ project skills"), "{exclude}");
    assert_eq!(exclude, "# the user's own\nsecret-*.txt\n");
}

/// A block that isn't exactly what agentZ writes — a record pointing out of the checkout,
/// a pattern that climbs, a block never closed — fails the reconcile before anything is
/// touched: the links it recorded stay, and the file is left byte for byte.
#[tokio::test(flavor = "multi_thread")]
async fn a_bad_project_skills_block_touches_nothing() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let repository = tempfile::tempdir().expect("temp dir");
    let checkout = repository.path().join("main");
    std::fs::create_dir(&checkout).expect("checkout");
    git(&checkout, &["init", "-q", "-b", "main"]).await;
    git(&checkout, &["config", "user.name", "Test"]).await;
    git(&checkout, &["config", "user.email", "test@example.com"]).await;
    skill(&checkout, ".agents/skills", "db-migrate", "Move the data.");
    git(&checkout, &["add", "."]).await;
    git(&checkout, &["commit", "-q", "-m", "skills"]).await;
    let common_dir = checkout.join(".git");
    let mut context = project_skills::Context::default();
    context.add(AgentId::new("codex-acp"), &[".agents/skills".into()], true);
    context.add(AgentId::new("mock"), &[".mock/skills".into()], true);

    project_skills::sync(&checkout, &common_dir, "", &context, true).expect("share");
    let link = checkout.join(".mock/skills/db-migrate");
    assert!(std::fs::read_link(&link).is_ok(), "the link was made");
    let exclude = std::fs::read_to_string(common_dir.join("info/exclude")).expect("exclude");

    // A target out of the checkout: nothing is touched, the error says why.
    let bad = exclude.replacen(
        "# -> ../../.agents/skills/db-migrate",
        "# -> ../../../outside/db-migrate",
        1,
    );
    std::fs::write(common_dir.join("info/exclude"), &bad).expect("corrupt the record");
    let error = project_skills::sync(&checkout, &common_dir, "", &context, false)
        .expect_err("a record agentZ never writes fails the reconcile");
    assert!(format!("{error:#}").contains("malformed"), "{error:#}");
    assert!(
        std::fs::read_link(&link).is_ok(),
        "the recorded link stayed"
    );
    assert_eq!(
        std::fs::read_to_string(common_dir.join("info/exclude")).expect("exclude"),
        bad,
        "info/exclude is byte for byte"
    );

    // A pattern that climbs out of the checkout the same.
    let bad = exclude.replacen("/.mock/skills/db-migrate", "/.mock/skills/../climb", 1);
    std::fs::write(common_dir.join("info/exclude"), &bad).expect("corrupt the pattern");
    assert!(project_skills::sync(&checkout, &common_dir, "", &context, false).is_err());
    assert_eq!(
        std::fs::read_to_string(common_dir.join("info/exclude")).expect("exclude"),
        bad
    );

    // A block begun and never ended the same — and its tail is the user's own text, kept.
    let bad = format!("{exclude}# agentZ project skills 0000\n/.mock/skills/theirs\n");
    std::fs::write(common_dir.join("info/exclude"), &bad).expect("leave a block open");
    project_skills::sync(&checkout, &common_dir, "", &context, false).expect("off");
    assert!(!link.exists(), "its own links went");
    let exclude = std::fs::read_to_string(common_dir.join("info/exclude")).expect("exclude");
    assert!(
        exclude.ends_with("# agentZ project skills 0000\n/.mock/skills/theirs\n"),
        "the unclosed block stays as the user's own text: {exclude}"
    );
    assert!(exclude.contains("exclude patterns"), "{exclude}");
}

/// A skills folder that is a link is never written through — and a cleanup that would
/// reach one leaves it alone: agentZ unlinks only links it made under real folders.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn project_skills_never_reach_through_links() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let repository = tempfile::tempdir().expect("temp dir");
    let checkout = repository.path().join("main");
    std::fs::create_dir(&checkout).expect("checkout");
    git(&checkout, &["init", "-q", "-b", "main"]).await;
    git(&checkout, &["config", "user.name", "Test"]).await;
    git(&checkout, &["config", "user.email", "test@example.com"]).await;
    skill(&checkout, ".agents/skills", "db-migrate", "Move the data.");
    git(&checkout, &["add", "."]).await;
    git(&checkout, &["commit", "-q", "-m", "skills"]).await;
    let common_dir = checkout.join(".git");
    let mut context = project_skills::Context::default();
    context.add(AgentId::new("codex-acp"), &[".agents/skills".into()], true);
    context.add(AgentId::new("mock"), &[".mock/skills".into()], true);

    project_skills::sync(&checkout, &common_dir, "", &context, true).expect("share");
    let link = checkout.join(".mock/skills/db-migrate");
    assert!(std::fs::read_link(&link).is_ok());

    // .mock became a link itself, pointing at a folder with a decoy link at the recorded
    // path: the reconcile reaches neither it nor anything under it.
    let outside = tempfile::tempdir().expect("outside");
    std::fs::create_dir_all(outside.path().join("skills")).expect("decoy folder");
    std::os::unix::fs::symlink(
        "../../.agents/skills/db-migrate",
        outside.path().join("skills/db-migrate"),
    )
    .expect("decoy link");
    std::fs::remove_dir_all(checkout.join(".mock")).expect("remove .mock");
    std::os::unix::fs::symlink(outside.path(), checkout.join(".mock")).expect("link .mock");
    assert!(project_skills::sync(&checkout, &common_dir, "", &context, false).is_ok());
    assert_eq!(
        std::fs::read_link(outside.path().join("skills/db-migrate")).expect("decoy stayed"),
        PathBuf::from("../../.agents/skills/db-migrate"),
        "the linked folder's contents are the user's own"
    );
    assert!(
        !std::fs::read_to_string(common_dir.join("info/exclude"))
            .expect("exclude")
            .contains("agentZ project skills"),
        "its block no longer claims them"
    );

    // `info/exclude` itself a link is refused outright.
    let elsewhere = tempfile::tempdir().expect("elsewhere");
    let planted = elsewhere.path().join("exclude");
    std::fs::write(&planted, "# planted\n").expect("planted exclude");
    std::fs::remove_file(common_dir.join("info/exclude")).expect("remove exclude");
    std::os::unix::fs::symlink(&planted, common_dir.join("info/exclude")).expect("link it");
    assert!(project_skills::sync(&checkout, &common_dir, "", &context, true).is_err());
    assert_eq!(
        std::fs::read_to_string(&planted).expect("the planted file is untouched"),
        "# planted\n"
    );
}

/// A cloned checkout — a pasture's `.git` is a full copy — keeps the source's block under
/// the source's tag until `retag` keys it to the clone: then its own reconcile owns the
/// copied links, and the source's block and links are the source's alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloned_checkout_rekeys_its_skills_block() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let repository = tempfile::tempdir().expect("temp dir");
    let checkout = repository.path().join("main");
    std::fs::create_dir(&checkout).expect("checkout");
    git(&checkout, &["init", "-q", "-b", "main"]).await;
    git(&checkout, &["config", "user.name", "Test"]).await;
    git(&checkout, &["config", "user.email", "test@example.com"]).await;
    skill(&checkout, ".agents/skills", "db-migrate", "Move the data.");
    git(&checkout, &["add", "."]).await;
    git(&checkout, &["commit", "-q", "-m", "skills"]).await;
    let common_dir = checkout.join(".git");
    let mut context = project_skills::Context::default();
    context.add(AgentId::new("codex-acp"), &[".agents/skills".into()], true);
    context.add(AgentId::new("mock"), &[".mock/skills".into()], true);
    project_skills::sync(&checkout, &common_dir, "", &context, true).expect("share");
    let source_exclude =
        std::fs::read_to_string(common_dir.join("info/exclude")).expect("source's exclude");

    // The clone: `.git` copied wholesale, the tracked files and the links with them.
    let clone = repository.path().join("pasture");
    std::fs::create_dir_all(clone.join(".git/info")).expect("the clone");
    std::fs::copy(
        common_dir.join("info/exclude"),
        clone.join(".git/info/exclude"),
    )
    .expect("`.git` copied wholesale, exclude and all");
    std::fs::create_dir_all(clone.join(".mock/skills")).expect("clone's .mock/skills");
    std::fs::create_dir_all(clone.join(".agents/skills/db-migrate")).expect("clone's skill");
    std::fs::write(
        clone.join(".agents/skills/db-migrate/SKILL.md"),
        std::fs::read_to_string(checkout.join(".agents/skills/db-migrate/SKILL.md"))
            .expect("SKILL.md"),
    )
    .expect("clone's SKILL.md");
    crate::folder_links::make(
        Path::new("../../.agents/skills/db-migrate"),
        &clone.join(".mock/skills/db-migrate"),
    )
    .expect("clone's copied link");

    project_skills::retag(&clone, &checkout).expect("re-key the clone's block");
    // Off in the clone takes its own link and block; the source's stay, untouched.
    project_skills::sync(&clone, &clone.join(".git"), "", &context, false)
        .expect("off in the clone");
    assert!(!clone.join(".mock/skills/db-migrate").exists());
    assert_eq!(
        std::fs::read_to_string(common_dir.join("info/exclude")).expect("source's exclude"),
        source_exclude,
        "the source's file is byte for byte"
    );
    assert!(crate::folder_links::leads_to(
        &checkout.join(".mock/skills/db-migrate"),
        Path::new("../../.agents/skills/db-migrate")
    ));
}

/// The switch answers before its links are made, so the page asks for the skills next and
/// hears why they couldn't be, until a reconcile goes through again.
#[tokio::test(flavor = "multi_thread")]
async fn the_page_hears_why_a_projects_skills_were_not_linked() {
    if child_process::output(tokio::process::Command::new("git").arg("--version"))
        .await
        .is_err()
    {
        return;
    }
    let Some(server) = TestServer::start() else {
        return;
    };
    let checkout = server.project_dir.path();
    git(checkout, &["init", "-q", "-b", "main"]).await;
    skill(checkout, ".claude/skills", "deploy", "Ship it.");
    // The mock's folder is a link, which nothing is ever made through.
    let outside = tempfile::tempdir().expect("outside");
    crate::folder_links::make(outside.path(), &checkout.join(".mock")).expect("a link");

    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(checkout).await;
    for (on, fails) in [(true, true), (false, false)] {
        client
            .ok(Request::SetProjectSkills { project_id, on })
            .await;
        let Response::ProjectSkills(found) = client.ok(Request::ProjectSkills(project_id)).await
        else {
            panic!("expected the project's skills");
        };
        assert_eq!(found.skills.len(), 1);
        assert_eq!(
            found
                .error
                .as_ref()
                .is_some_and(|error| error.contains(".mock")),
            fails,
            "{found:?}"
        );
    }

    // Outside a repository nothing can be linked, so there's nothing to take away either.
    let plain = tempfile::tempdir().expect("a plain folder");
    skill(plain.path(), ".claude/skills", "deploy", "Ship it.");
    let project_id = client.add_project(plain.path()).await;
    for (on, fails) in [(true, true), (false, false)] {
        client
            .ok(Request::SetProjectSkills { project_id, on })
            .await;
        let Response::ProjectSkills(found) = client.ok(Request::ProjectSkills(project_id)).await
        else {
            panic!("expected the project's skills");
        };
        assert_eq!(found.error.is_some(), fails, "{found:?}");
    }
}
