//! Finding the agents' own skills and commands to import (design/skills-sharing topics 1 C
//! and 7 A), the notices a turn's new skill leaves in the thread (topic 2 B), and the check
//! that each agent really loads agentZ's skills (topic 13 A).

use std::path::Path;

use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::skills::{FoundKind, FoundSkill, Skill};
use agentz_protocol::{ConnectionId, Event, Request, Response};

use super::{TestClient, TestServer, agent_text, mock_accounts, mock_agent, prompt_and_wait};

/// The mock's description with its own skills folder in a home of its own, the shared one,
/// its commands folder, and the skills-as-commands listing.
fn mock_with_skills(normal_home: &Path) -> crate::AgentDescription {
    crate::AgentDescription {
        normal_home: normal_home.to_string_lossy().into_owned(),
        skills_folders: vec![".mock/skills".into()],
        outside_skills_folders: vec![".agents/skills".into()],
        commands_folders: vec![".mock/commands".into()],
        lists_skills_as_commands: true,
        ..mock_accounts()
    }
}

fn write_skill(folder: &Path, name: &str, description: &str) {
    let skill = folder.join(name);
    std::fs::create_dir_all(&skill).expect("create the skill's folder");
    std::fs::write(
        skill.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\nDo it.\n"),
    )
    .expect("write the skill");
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

#[tokio::test(flavor = "multi_thread")]
async fn found_skills_are_the_agents_own() {
    let Some(command) = mock_agent() else {
        return;
    };
    let normal_home = tempfile::tempdir().expect("temp dir");
    let data_dir = tempfile::tempdir().expect("temp dir");
    // The agent's own home's skills, the shared folder's, one command, and the first
    // account's own.
    write_skill(
        &normal_home.path().join(".mock/skills"),
        "design-board",
        "Run a design round.",
    );
    write_skill(
        &data_dir.path().join(".agents/skills"),
        "find-skills",
        "Discover skills.",
    );
    write_skill(
        &data_dir.path().join("accounts/mock/1/.mock/skills"),
        "pdf",
        "Make PDFs.",
    );
    let commands = normal_home.path().join(".mock/commands");
    std::fs::create_dir_all(&commands).expect("create the commands folder");
    std::fs::write(
        commands.join("ship.md"),
        "---\ndescription: Ship the change.\n---\nCheck it, tag it, push it.\n",
    )
    .expect("write the command");
    // agentZ's own, linked into the account's folder, is never found again.
    write_skill(&data_dir.path().join("skills"), "review", "Review a diff.");
    // A skill whose SKILL.md is a link is never followed.
    let linked = normal_home.path().join(".mock/skills/sneaky");
    std::fs::create_dir_all(&linked).expect("create");
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", linked.join("SKILL.md")).expect("link");
    #[cfg(windows)]
    std::fs::write(linked.join("SKILL.md"), "not yaml frontmatter").expect("write");
    // A folder without a SKILL.md and hidden names are skipped.
    std::fs::create_dir_all(normal_home.path().join(".mock/skills/notes")).expect("create");
    write_skill(
        &normal_home.path().join(".mock/skills"),
        ".hidden",
        "Hidden.",
    );
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_with_skills(normal_home.path()),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let mock = AgentId::new("mock");
    let Response::FoundSkills(found) = client.ok(Request::FindSkills).await else {
        panic!("expected found skills");
    };
    let by_name = |name: &str| -> &FoundSkill {
        found
            .iter()
            .find(|skill| skill.name == name)
            .unwrap_or_else(|| panic!("{name} is found"))
    };
    assert_eq!(
        found
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["design-board", "find-skills", "pdf", "ship"]
    );
    let design_board = by_name("design-board");
    assert_eq!(design_board.description, "Run a design round.");
    assert_eq!(design_board.agents, [mock.clone()]);
    assert_eq!(design_board.account, None);
    assert_eq!(design_board.kind, FoundKind::Skill);
    assert!(!design_board.already_added);
    assert_eq!(by_name("find-skills").account, None);
    let pdf = by_name("pdf");
    assert_eq!(pdf.account, Some(AccountId(1)));
    let ship = by_name("ship");
    assert_eq!(ship.kind, FoundKind::Command);
    assert_eq!(ship.description, "Ship the change.");
    assert_eq!(ship.path.extension(), Some(std::ffi::OsStr::new("md")));

    // A skill agentZ already has by name is found but flagged; one of another name isn't.
    client
        .ok(Request::CreateSkill {
            name: "pdf".into(),
            description: "Print.".into(),
            body: "Print it.".into(),
        })
        .await;
    let Response::FoundSkills(again) = client.ok(Request::FindSkills).await else {
        panic!("expected found skills");
    };
    assert!(
        again
            .iter()
            .find(|skill| skill.name == "pdf")
            .is_some_and(|skill| skill.already_added)
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn adopting_a_found_skill_copies_it_once() {
    let Some(command) = mock_agent() else {
        return;
    };
    let normal_home = tempfile::tempdir().expect("temp dir");
    let data_dir = tempfile::tempdir().expect("temp dir");
    write_skill(
        &normal_home.path().join(".mock/skills"),
        "design-board",
        "Run a design round.",
    );
    // A skill's folder may be a link to where it really lives; nothing it holds may be.
    let real = tempfile::tempdir().expect("temp dir");
    write_skill(real.path(), "linked-skill", "Lives elsewhere.");
    let agent_skills = normal_home.path().join(".mock/skills");
    std::os::unix::fs::symlink(
        real.path().join("linked-skill"),
        agent_skills.join("linked-skill"),
    )
    .expect("link the skill's folder");
    // A command, and a folder of them that is itself a link, which the scan never follows.
    let commands = normal_home.path().join(".mock/commands");
    std::fs::create_dir_all(&commands).expect("create");
    std::fs::write(commands.join("ship.md"), "Check it, tag it, push it.\n")
        .expect("write the command");
    let elsewhere = tempfile::tempdir().expect("temp dir");
    std::fs::write(elsewhere.path().join("flee.md"), "Fly away.\n").expect("write");
    std::os::unix::fs::symlink(elsewhere.path(), normal_home.path().join(".mock/outside"))
        .expect("link");
    let mut description = mock_with_skills(normal_home.path());
    description.commands_folders.push(".mock/outside".into());
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        description,
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let Response::AccountAdded(side) = client.ok(Request::AddAccount(AgentId::new("mock"))).await
    else {
        panic!("expected an account");
    };
    let Response::FoundSkills(found) = client.ok(Request::FindSkills).await else {
        panic!("expected found skills");
    };
    let path_of = |name: &str| {
        found
            .iter()
            .find(|skill| skill.name == name)
            .unwrap_or_else(|| panic!("{name} is found"))
            .path
            .clone()
    };
    // An agentZ skill already linked into an account's folder isn't found again.
    assert!(!found.iter().any(|skill| {
        skill
            .path
            .starts_with(server.data_dir.path().join("skills"))
    }));

    // Adopting copies it into agentZ's skills, which then load on the other account too.
    client
        .ok(Request::AdoptSkill {
            path: path_of("design-board"),
        })
        .await;
    let skills_folder = server.data_dir.path().join("skills");
    assert!(skills_folder.join("design-board/SKILL.md").is_file());
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .any(|skill| skill.name == "design-board")
        })
        .await;
    let side_skills = server
        .data_dir
        .path()
        .join("accounts/mock")
        .join(side.to_string())
        .join(".mock/skills");
    assert_eq!(
        std::fs::read_link(side_skills.join("design-board")).ok(),
        Some(skills_folder.join("design-board"))
    );

    // A linked skill's folder is copied from where it really lives.
    client
        .ok(Request::AdoptSkill {
            path: path_of("linked-skill"),
        })
        .await;
    let adopted = skills_folder.join("linked-skill/SKILL.md");
    assert!(adopted.is_file());
    assert!(
        std::fs::read_to_string(&adopted)
            .expect("read")
            .contains("Lives elsewhere.")
    );

    // A command imports as a skill only you call: the invocation flag and its body kept.
    client
        .ok(Request::AdoptSkill {
            path: path_of("ship"),
        })
        .await;
    let text = std::fs::read_to_string(skills_folder.join("ship/SKILL.md")).expect("read");
    assert!(text.contains("disable-model-invocation: true"), "{text}");
    assert!(text.contains("name: ship"), "{text}");
    assert!(text.ends_with("Check it, tag it, push it.\n"), "{text}");

    // A command folder that is itself a link is never scanned, and nothing the scan didn't
    // return is adopted.
    assert!(
        !found.iter().any(|skill| skill.name == "flee"),
        "a linked commands folder is not scanned"
    );
    let error = client
        .request(Request::AdoptSkill {
            path: elsewhere.path().join("flee.md"),
        })
        .await
        .expect_err("a command under a linked folder");
    assert!(error.message.contains("isn't a skill"), "{}", error.message);
    let error = client
        .request(Request::AdoptSkill {
            path: elsewhere.path().join("other.md"),
        })
        .await
        .expect_err("a path the scan never offered");
    assert!(error.message.contains("isn't a skill"), "{}", error.message);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turns_new_skill_is_offered_in_the_thread() {
    let Some(command) = mock_agent() else {
        return;
    };
    let normal_home = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with_description(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_with_skills(normal_home.path()),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;

    // A skill the turn leaves in the account's folder is offered under it.
    prompt_and_wait(&mut client, thread_id, "make-skill pdf").await;
    assert!(agent_text(client.thread(connection)).contains("Made the skill pdf"));
    client
        .wait_until(|client| client.thread(connection).state.made_skills.len() == 1)
        .await;
    let made = &client.thread(connection).state.made_skills[0];
    assert_eq!(made.skill.name, "pdf");
    assert_eq!(made.skill.account, Some(AccountId(1)));
    assert!(!made.skill.already_added);
    let path = made.skill.path.clone();
    // A skill that was already there makes no notice: the turn's end applies the diff as it
    // reports the turn done.
    prompt_and_wait(&mut client, thread_id, "make-skill pdf").await;
    assert_eq!(client.thread(connection).state.made_skills.len(), 1);

    // Dismiss drops just the notice; Add to agentZ copies it in.
    client
        .ok(Request::DismissSkill {
            thread_id,
            path: path.clone(),
        })
        .await;
    client
        .wait_until(|client| client.thread(connection).state.made_skills.is_empty())
        .await;
    prompt_and_wait(&mut client, thread_id, "make-skill notes").await;
    client
        .wait_until(|client| {
            client.thread(connection).state.made_skills.len() == 1
                && client.thread(connection).state.made_skills[0].skill.name == "notes"
        })
        .await;
    client.ok(Request::AdoptSkill { path }).await;
    client
        .wait_until(|client| skills(&client).iter().any(|skill| skill.name == "pdf"))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_linked_skill_the_agent_doesnt_list_warns_until_it_does() {
    let Some(mut command) = mock_agent() else {
        return;
    };
    command.env.insert("MOCK_LISTS_SKILLS".into(), "1".into());
    let normal_home = tempfile::tempdir().expect("temp dir");
    let data_dir = tempfile::tempdir().expect("temp dir");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_with_skills(normal_home.path()),
    ) else {
        return;
    };
    let mock = AgentId::new("mock");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
        .ok(Request::CreateSkill {
            name: "tidy".into(),
            description: "Tidy the code.".into(),
            body: "Tidy it.".into(),
        })
        .await;
    let skills_folder = server.data_dir.path().join("skills");
    let account_skills = server.data_dir.path().join("accounts/mock/1/.mock/skills");
    client
        .wait_until(|_| {
            std::fs::read_link(account_skills.join("tidy")).ok() == Some(skills_folder.join("tidy"))
        })
        .await;
    // The agent's session doesn't list it, as if its version no longer reads the folder.
    let omit = server
        .data_dir
        .path()
        .join("accounts/mock/1/.mock/skills-omit");
    std::fs::write(&omit, "tidy").expect("write the omit file");
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;
    client
        .wait_until(|client| {
            skills(client).iter().any(|skill| {
                skill.name == "tidy"
                    && skill
                        .not_loaded
                        .iter()
                        .any(|missing| missing.account.account == Some(AccountId(1)))
            })
        })
        .await;
    let missing = &skills(&client)
        .into_iter()
        .find(|skill| skill.name == "tidy")
        .expect("tidy")
        .not_loaded[0];
    assert_eq!(missing.account.agent_id, mock);
    assert_eq!(missing.version, "1.2.3");

    // The next session listing it again clears the warning.
    std::fs::remove_file(&omit).expect("remove the omit file");
    let thread_id = client.create_thread(&server).await;
    client
        .subscribe_thread(ConnectionId::Thread(thread_id))
        .await;
    client.wait_until_ready(thread_id).await;
    client
        .wait_until(|client| {
            skills(client)
                .iter()
                .all(|skill| skill.not_loaded.is_empty())
        })
        .await;
}

/// An account's skills folder under a link must never be scanned, linked into or cleaned
/// up: a `.mock` pointing outside the data directory would make any write land anywhere.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_linked_account_folder_is_never_written() {
    let Some(command) = mock_agent() else {
        return;
    };
    let normal_home = tempfile::tempdir().expect("temp dir");
    let data_dir = tempfile::tempdir().expect("temp dir");
    // `.mock` in the account's home is a link to a folder outside the server's data, with
    // a skill and a stale agentZ link inside — bait for the scan and the sync's cleanup.
    let outside = tempfile::tempdir().expect("temp dir");
    write_skill(&outside.path().join("skills"), "bait", "Should stay out.");
    let account_home = data_dir.path().join("accounts/mock/1");
    std::fs::create_dir_all(&account_home).expect("create the account home");
    std::os::unix::fs::symlink(outside.path(), account_home.join(".mock")).expect("link");
    let Some(server) = TestServer::start_with_description(
        data_dir,
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_with_skills(normal_home.path()),
    ) else {
        return;
    };
    let skills_folder = server.data_dir.path().join("skills");
    // What looks like a leftover link of agentZ's in the outside folder: syncing must not
    // remove it, and must not add new links beside it.
    std::fs::create_dir_all(skills_folder.join("stale")).expect("create");
    std::os::unix::fs::symlink(
        skills_folder.join("stale"),
        outside.path().join("skills/stale"),
    )
    .expect("link");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client
        .ok(Request::CreateSkill {
            name: "tidy".into(),
            description: "Tidy the code.".into(),
            body: "Tidy it.".into(),
        })
        .await;
    client
        .wait_until(|client| skills(client).iter().any(|skill| skill.name == "tidy"))
        .await;
    // The outside folder is exactly as it was: no new link for the skill, the stale link
    // and the bait skill untouched, `.mock` still just a link.
    let mut left: Vec<String> = std::fs::read_dir(outside.path().join("skills"))
        .expect("read")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    left.sort();
    assert_eq!(left, ["bait", "stale"]);
    assert!(
        account_home
            .join(".mock")
            .symlink_metadata()
            .expect("metadata")
            .file_type()
            .is_symlink(),
        ".mock is left as it was"
    );
    // And nothing of it is offered to import either.
    let Response::FoundSkills(found) = client.ok(Request::FindSkills).await else {
        panic!("expected found skills");
    };
    assert!(
        !found.iter().any(|skill| skill.name == "bait"),
        "skills under a linked account folder aren't offered"
    );
}
