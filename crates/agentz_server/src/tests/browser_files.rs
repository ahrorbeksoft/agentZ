//! What the web app keeps on its first machine (Shared's skills in `shared-skills`), and the
//! machine's files it reads.

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse, content_hash};
use agentz_protocol::skills::SkillFile;
use base64::Engine as _;

use super::*;

async fn browser_files(client: &mut TestClient, request: BrowserFilesRequest) -> Response {
    client.ok(Request::BrowserFiles(request)).await
}

#[tokio::test(flavor = "multi_thread")]
async fn browsers_keep_their_picture_on_the_machine() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let base64 = base64::engine::general_purpose::STANDARD;
    let mut png = Vec::new();
    image::RgbImage::from_fn(64, 32, |x, y| image::Rgb([x as u8, y as u8, 90]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("the picture encodes");

    let Response::BrowserFiles(BrowserFilesResponse::Picture(name)) = browser_files(
        &mut client,
        BrowserFilesRequest::ImportBackground {
            data: base64.encode(&png),
        },
    )
    .await
    else {
        panic!("expected the picture's name");
    };
    assert!(name.starts_with(window_pictures::BROWSER_PREFIX));
    let pictures = window_pictures::folder(server.data_dir.path());
    for soften in [false, true] {
        let Response::BrowserFiles(BrowserFilesResponse::Data(data)) = browser_files(
            &mut client,
            BrowserFilesRequest::BackgroundPicture {
                name: name.clone(),
                soften,
            },
        )
        .await
        else {
            panic!("expected the copy's bytes");
        };
        let bytes = base64.decode(data).expect("base64");
        assert_eq!(
            bytes,
            std::fs::read(window_pictures::picture_path(&pictures, &name, soften))
                .expect("the copy")
        );
    }
    let refused = client
        .request(Request::BrowserFiles(
            BrowserFilesRequest::BackgroundPicture {
                name: "../secret".into(),
                soften: false,
            },
        ))
        .await;
    assert!(refused.is_err(), "only a picture's own name");
    let refused = client
        .request(Request::BrowserFiles(
            BrowserFilesRequest::ImportBackground {
                data: base64.encode("not a picture"),
            },
        ))
        .await;
    assert!(refused.is_err());

    // The desktop app's own picture there is never a browser's to delete.
    std::fs::write(pictures.join("1234.jpg"), "the app's").expect("writes");
    let refused = client
        .request(Request::BrowserFiles(
            BrowserFilesRequest::ForgetBackground {
                name: "1234".into(),
            },
        ))
        .await;
    assert!(refused.is_err());
    browser_files(
        &mut client,
        BrowserFilesRequest::ForgetBackground { name: name.clone() },
    )
    .await;
    assert!(!window_pictures::picture_path(&pictures, &name, false).exists());
    assert!(pictures.join("1234.jpg").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn browsers_keep_shared_skills_on_the_machine() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let base64 = base64::engine::general_purpose::STANDARD;
    let files = vec![
        SkillFile {
            path: "SKILL.md".into(),
            data: base64
                .encode("---\nname: review\ndescription: Reviews a change.\n---\nRead it.\n"),
            executable: false,
        },
        SkillFile {
            path: "scripts/run.sh".into(),
            data: base64.encode("#!/bin/sh\n"),
            executable: cfg!(unix),
        },
    ];

    let Response::BrowserFiles(BrowserFilesResponse::SkillAdded(name)) = browser_files(
        &mut client,
        BrowserFilesRequest::AddSharedSkill(files.clone()),
    )
    .await
    else {
        panic!("expected the skill's name");
    };
    assert_eq!(name, "review");
    assert!(
        server
            .data_dir
            .path()
            .join("shared-skills/review/SKILL.md")
            .exists()
    );
    let refused = client
        .request(Request::BrowserFiles(BrowserFilesRequest::AddSharedSkill(
            files.clone(),
        )))
        .await;
    assert!(refused.is_err(), "a skill of the name is there already");

    let Response::BrowserFiles(BrowserFilesResponse::SkillFiles(read)) = browser_files(
        &mut client,
        BrowserFilesRequest::SharedSkill("review".into()),
    )
    .await
    else {
        panic!("expected the skill's files");
    };
    assert_eq!(read, files);

    browser_files(
        &mut client,
        BrowserFilesRequest::DeleteSharedSkill("review".into()),
    )
    .await;
    assert!(!server.data_dir.path().join("shared-skills/review").exists());
    // Deleting one that's gone already is done.
    browser_files(
        &mut client,
        BrowserFilesRequest::DeleteSharedSkill("review".into()),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn browsers_read_the_machines_files_and_keep_project_icons_there() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let base64 = base64::engine::general_purpose::STANDARD;
    let folder = tempfile::tempdir().expect("a folder");
    let notes = folder.path().join("notes.md");
    std::fs::write(&notes, "# Notes\n").expect("written");

    let read = |path: PathBuf, known: Option<&str>| BrowserFilesRequest::ReadFile {
        path,
        known: known.map(str::to_string),
    };
    let Response::BrowserFiles(BrowserFilesResponse::File { name, data }) =
        browser_files(&mut client, read(notes.clone(), None)).await
    else {
        panic!("expected the file");
    };
    assert_eq!(name, "notes.md");
    let bytes = base64.decode(data).expect("base64");
    assert_eq!(bytes, b"# Notes\n");
    // Read again, it's sent only once something wrote it.
    let known = content_hash(&bytes);
    assert_eq!(
        browser_files(&mut client, read(notes.clone(), Some(&known))).await,
        Response::BrowserFiles(BrowserFilesResponse::Unchanged)
    );
    std::fs::write(&notes, "# Notes!\n").expect("written");
    let Response::BrowserFiles(BrowserFilesResponse::File { .. }) =
        browser_files(&mut client, read(notes.clone(), Some(&known))).await
    else {
        panic!("expected the file as it is now");
    };
    for refused in [
        read(folder.path().to_path_buf(), None),
        read(folder.path().join("missing.md"), None),
        // Nothing is opened for a file that isn't there.
        BrowserFilesRequest::OpenWithSystem(folder.path().join("missing.md")),
        BrowserFilesRequest::Reveal(folder.path().join("missing.md")),
    ] {
        assert!(
            client
                .request(Request::BrowserFiles(refused.clone()))
                .await
                .is_err(),
            "{refused:?}"
        );
    }

    let icon = |name: &str, bytes: &[u8]| BrowserFilesRequest::ImportProjectIcon {
        name: name.into(),
        data: base64.encode(bytes),
    };
    let Response::BrowserFiles(BrowserFilesResponse::Saved(path)) =
        browser_files(&mut client, icon("Logo.PNG", b"png bytes")).await
    else {
        panic!("expected where the icon is kept");
    };
    assert!(path.starts_with(server.data_dir.path().join("project-icons")));
    assert_eq!(path.extension().and_then(|e| e.to_str()), Some("png"));
    assert_eq!(std::fs::read(&path).expect("kept"), b"png bytes");
    // The same picture again is the same file.
    let Response::BrowserFiles(BrowserFilesResponse::Saved(again)) =
        browser_files(&mut client, icon("copy.png", b"png bytes")).await
    else {
        panic!("expected where the icon is kept");
    };
    assert_eq!(again, path);
    assert!(
        client
            .request(Request::BrowserFiles(icon("notes.txt", b"text")))
            .await
            .is_err(),
        "only pictures"
    );
}
