//! What the server learns about a project: its repository, branch, copy and icon.

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn projects_learn_their_repository() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    for args in [
        &["init", "--quiet"][..],
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/Owner/Repo.git",
        ],
    ] {
        crate::git::git(folder, args, &[]).await.expect("git");
    }
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    client
        .wait_until(|client| {
            client.projects.as_ref().is_some_and(|projects| {
                projects.projects.iter().any(|project| {
                    project.id == project_id
                        && project
                            .repository
                            .as_ref()
                            .map(|r| r.canonical_key.as_str())
                            == Some("github.com/owner/repo")
                })
            })
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn projects_show_their_branch() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    crate::git::git(
        folder,
        &["init", "--quiet", "--initial-branch", "first"],
        &[],
    )
    .await
    .expect("git");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    let branch = |client: &TestClient| {
        let projects = client.projects.as_ref()?;
        let project = projects
            .projects
            .iter()
            .find(|project| project.id == project_id)?;
        projects
            .git_heads
            .iter()
            .find(|(folder, _)| *folder == project.path)
            .map(|(_, head)| head.branch.clone())
    };
    client
        .wait_until(|client| branch(client).as_deref() == Some("first"))
        .await;
    // A switch made outside agentZ shows at the next refresh.
    crate::git::git(folder, &["checkout", "--quiet", "-b", "second"], &[])
        .await
        .expect("git");
    client
        .wait_until(|client| branch(client).as_deref() == Some("second"))
        .await;
}

/// A project the app combines with copies on other machines is sent with how it stands in
/// git, read again with the branches.
#[tokio::test(flavor = "multi_thread")]
async fn combined_projects_show_how_their_copy_stands() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    for args in [
        &["init", "--quiet", "--initial-branch", "main"][..],
        &["add", "-A"],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "--quiet",
            "--allow-empty",
            "-m",
            "Start",
        ],
    ] {
        crate::git::git(folder, args, &[]).await.expect("git");
    }
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    let status = move |client: &TestClient| {
        client
            .projects
            .as_ref()?
            .copy_statuses
            .iter()
            .find(|(project, _)| *project == project_id)
            .map(|(_, status)| status.clone())
    };
    assert_eq!(status(&client), None);
    client
        .ok(Request::SetPeers(Peers {
            this_machine: "mac".into(),
            is_remote: false,
            machines: vec![PeerMachine {
                name: "devbox".into(),
                id: None,
                host: None,
                online: true,
            }],
            checkouts: vec![PeerCheckouts {
                project_id,
                checkouts: vec![PeerCheckout {
                    machine: "devbox".into(),
                    path: "/root/project".into(),
                }],
            }],
        }))
        .await;
    client
        .wait_until(|client| {
            status(client).is_some_and(|status| {
                status.branch.as_deref() == Some("main") && status.commit.is_some()
            })
        })
        .await;
    std::fs::write(folder.join("notes.md"), "one\n").expect("write");
    client
        .wait_until(|client| status(client).is_some_and(|status| status.changed_files == 1))
        .await;
}

/// Each machine's server finds its projects' favicons, and sends one to a client that can't
/// read it from its own disk.
#[tokio::test(flavor = "multi_thread")]
async fn projects_show_their_favicon() {
    use base64::Engine as _;
    let Some(server) = TestServer::start() else {
        return;
    };
    // As the server keeps it: macOS's temporary folders are under a link, `/var`.
    let folder = &dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    let favicon = |client: &TestClient| {
        let projects = client.projects.as_ref()?;
        projects
            .favicons
            .iter()
            .find(|(id, _)| *id == project_id)
            .map(|(_, path)| path.clone())
    };
    // An icon added later shows at the next refresh.
    std::fs::create_dir_all(folder.join("public")).expect("a folder");
    std::fs::write(folder.join("public/favicon.svg"), "<svg/>").expect("written");
    let expected = folder.join("public/favicon.svg");
    server
        .handle
        .on_server(|server| server.refresh_favicons())
        .await;
    client
        .wait_until(|client| favicon(client).as_ref() == Some(&expected))
        .await;
    let Response::ProjectFavicon(data) = client.ok(Request::ProjectFavicon(project_id)).await
    else {
        panic!("not a favicon");
    };
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .expect("base64"),
        b"<svg/>"
    );
}

/// An image file in the project, chosen for its icon, comes before the favicon found, as
/// long as it's there.
#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_icon_file_comes_before_the_favicon() {
    let Some(server) = TestServer::start() else {
        return;
    };
    // As the server keeps it: macOS's temporary folders are under a link, `/var`.
    let folder = &dunce::canonicalize(server.project_dir.path()).expect("canonical path");
    std::fs::create_dir_all(folder.join("public")).expect("a folder");
    std::fs::write(folder.join("public/favicon.svg"), "<svg/>").expect("written");
    std::fs::create_dir_all(folder.join("assets")).expect("a folder");
    std::fs::write(folder.join("assets/Logo.PNG"), "png").expect("written");
    std::fs::write(folder.join("assets/notes.txt"), "text").expect("written");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let project_id = client.add_project(folder).await;
    let favicon = |client: &TestClient| {
        let projects = client.projects.as_ref()?;
        projects
            .favicons
            .iter()
            .find(|(id, _)| *id == project_id)
            .map(|(_, path)| path.clone())
    };
    client
        .wait_until(|client| favicon(client) == Some(folder.join("public/favicon.svg")))
        .await;

    let Response::Files(listing) = client.ok(Request::ProjectImageFiles(project_id)).await else {
        panic!("not a listing");
    };
    let mut images: Vec<&str> = listing
        .entries
        .iter()
        .map(|entry| entry.path.as_str())
        .collect();
    images.sort();
    assert_eq!(images, ["assets/Logo.PNG", "public/favicon.svg"]);

    let choose = |path: &str| Request::SetProjectIcon {
        project_id,
        icon: Some(projects::ProjectIcon::Image { path: path.into() }),
    };
    client.ok(choose("assets/Logo.PNG")).await;
    client
        .wait_until(|client| favicon(client) == Some(folder.join("assets/Logo.PNG")))
        .await;
    // A chosen file that's gone gives the favicon back.
    client.ok(choose("assets/missing.png")).await;
    client
        .wait_until(|client| favicon(client) == Some(folder.join("public/favicon.svg")))
        .await;
}
