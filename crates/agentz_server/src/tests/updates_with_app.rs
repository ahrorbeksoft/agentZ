//! A server updating to a newer release installs the machine's app with it, at a scratch
//! install place standing for `/Applications` (never the real one): over a server that runs
//! elsewhere, in place of one that runs from inside it, and not at all when the app runs
//! that version already. In-process servers have no socket to hand off, so each update here
//! ends failing to hand off, with what was installed in place.

use agentz_client::bare::BareConnection;
use agentz_client::ssh::RemotePlatform;
use agentz_protocol::bare::{BareResponse, UpdateFailure, UpdateStage};
use releases::app_install::{self, APP_NAME};
use releases::test_support::{FakeRelease, fake_app_server, gzip, packaged_app};

use super::*;
use crate::self_update::MachineApp;

const NEW_SERVER: &[u8] = b"#!/bin/sh\necho the new server\n";

struct Machine {
    server: TestServer,
    app: PathBuf,
    updates: PathBuf,
    _scratch: tempfile::TempDir,
}

/// Where a machine's server runs, and how it was built.
#[derive(Clone, Copy, PartialEq)]
enum Server {
    /// A published server outside the app (`~/.agentz/server`).
    Elsewhere,
    /// A published server from inside the app.
    InApp,
    /// A development build outside the app.
    Development,
}

/// A machine with agentZ `installed` in a scratch install place, its server as `kind` says,
/// reading releases at `release`.
fn machine(installed: &str, kind: Server, release: &FakeRelease) -> Option<Machine> {
    let scratch = tempfile::tempdir().expect("temp dir");
    let app = scratch.path().join("Applications").join(APP_NAME);
    std::fs::create_dir_all(&app).expect("the app");
    std::fs::write(app.join("marker"), installed).expect("the app's marker");
    fake_app_server(&app, installed).expect("the app's server");
    let executable = if kind == Server::InApp {
        app_install::server_in(&app)
    } else {
        let executable = scratch.path().join("bin").join("agentz-server");
        std::fs::create_dir_all(executable.parent().expect("a folder")).expect("bin");
        std::fs::write(&executable, "the old server").expect("the old server");
        executable
    };
    let updates = scratch.path().join("data").join("updates");
    let machine_app = MachineApp {
        places: vec![app.clone()],
        updates_dir: updates.clone(),
        published: kind != Server::Development,
    };
    let releases_url = release.url().to_string();
    let server = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        mock_agent()?,
        mock_accounts(),
        Some(crate::AgentControl {
            executable,
            socket: scratch.path().join("unused.sock"),
        }),
        move |config| {
            config.http_client = Arc::new(reqwest_client::ReqwestClient::new());
            config.releases_url = releases_url;
            config.machine_app = machine_app;
        },
    )?;
    Some(Machine {
        server,
        app,
        updates,
        _scratch: scratch,
    })
}

/// Release 9.9.9 with its server and an app whose server says 9.9.9.
fn release(scratch: &Path) -> FakeRelease {
    release_of("9.9.9", scratch)
}

/// Release `version` with its server and an app whose server says `version`.
fn release_of(version: &str, scratch: &Path) -> FakeRelease {
    let platform = RemotePlatform::current().expect("a platform agentZ publishes servers for");
    let (app_name, app) = packaged_app(scratch, |app| {
        std::fs::write(app.join("marker"), version)?;
        fake_app_server(app, version)
    })
    .expect("packages the app");
    FakeRelease::serve(
        version,
        vec![
            (
                releases::server_asset_name(platform.rust_target()),
                gzip(NEW_SERVER),
            ),
            (app_name, app),
        ],
        None,
    )
}

async fn update(machine: &Machine) -> Result<BareResponse, UpdateFailure> {
    let (client, server_side) = tokio::io::duplex(1 << 20);
    machine.server.handle.serve(server_side);
    let mut connection = BareConnection::new(client, ClientKind::App, "0.0.0-test".into(), TIMEOUT)
        .await
        .expect("connects");
    connection
        .update_to(Some("9.9.9".into()), false, &mut |_| {})
        .await
        .expect("answers")
}

fn marker(app: &Path) -> String {
    std::fs::read_to_string(app.join("marker")).expect("the app's marker")
}

fn executable(machine: &Machine) -> PathBuf {
    let scratch = machine
        .app
        .parent()
        .and_then(Path::parent)
        .expect("scratch");
    scratch.join("bin").join("agentz-server")
}

/// An older app is installed from the release before the server's own binary, checked and
/// swapped in as the app's own update does, its first launch told so; the server running
/// elsewhere is downloaded over as before.
#[tokio::test(flavor = "multi_thread")]
async fn installs_an_older_app_with_the_server() {
    let packages = tempfile::tempdir().expect("temp dir");
    let release = release(packages.path());
    let Some(machine) = machine("0.5.0", Server::Elsewhere, &release) else {
        return;
    };
    let failure = update(&machine).await.expect_err("no socket to hand off");
    assert_eq!(failure.stage, UpdateStage::HandOff, "{failure}");
    assert_eq!(marker(&machine.app), "9.9.9");
    assert_eq!(
        app_install::installed_version(&machine.app)
            .await
            .expect("reads"),
        "9.9.9"
    );
    let previous = app_install::previous_path(&machine.app).expect("named");
    assert_eq!(marker(&previous), "0.5.0", "the app before waits aside");
    assert_eq!(
        app_install::take_updated_to(&machine.updates, "9.9.9").as_deref(),
        Some("9.9.9")
    );
    assert_eq!(
        std::fs::read(executable(&machine)).expect("reads"),
        NEW_SERVER
    );
}

/// A server running from inside the app comes with the app's install: the new app's server
/// is at its path, and nothing else is downloaded over it.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_inside_the_app_comes_with_it() {
    let packages = tempfile::tempdir().expect("temp dir");
    let release = release(packages.path());
    let Some(machine) = machine("0.5.0", Server::InApp, &release) else {
        return;
    };
    let failure = update(&machine).await.expect_err("no socket to hand off");
    assert_eq!(failure.stage, UpdateStage::HandOff, "{failure}");
    assert_eq!(marker(&machine.app), "9.9.9");
    let server = std::fs::read_to_string(app_install::server_in(&machine.app)).expect("reads");
    assert!(server.contains("agentz-server 9.9.9"), "{server}");
    assert!(
        !app_install::server_in(&machine.app)
            .with_file_name("agentz-server.sha256")
            .exists(),
        "nothing is added inside the app"
    );
    let downloads = release.requests();
    assert!(
        !downloads
            .iter()
            .any(|request| request.contains("agentz-server-")),
        "the server isn't downloaded on its own: {downloads:?}"
    );
}

/// An app at the release's version already, as after the app's own One Update, is left as
/// it is; the server still updates.
#[tokio::test(flavor = "multi_thread")]
async fn leaves_an_app_that_is_current() {
    let packages = tempfile::tempdir().expect("temp dir");
    let release = release(packages.path());
    let Some(machine) = machine("9.9.9", Server::Elsewhere, &release) else {
        return;
    };
    std::fs::write(machine.app.join("marker"), "the user's own").expect("marks it");
    let failure = update(&machine).await.expect_err("no socket to hand off");
    assert_eq!(failure.stage, UpdateStage::HandOff, "{failure}");
    assert_eq!(marker(&machine.app), "the user's own");
    assert!(
        !app_install::previous_path(&machine.app)
            .expect("named")
            .exists()
    );
    let downloads = release.requests();
    assert!(
        !downloads.iter().any(|request| request.contains("agentZ-")),
        "the app isn't downloaded: {downloads:?}"
    );
    assert_eq!(
        std::fs::read(executable(&machine)).expect("reads"),
        NEW_SERVER
    );
}

/// A development server leaves the app alone, whatever its version.
#[tokio::test(flavor = "multi_thread")]
async fn a_development_server_leaves_the_app_alone() {
    let packages = tempfile::tempdir().expect("temp dir");
    let release = release(packages.path());
    let Some(machine) = machine("0.5.0", Server::Development, &release) else {
        return;
    };
    let failure = update(&machine).await.expect_err("no socket to hand off");
    assert_eq!(failure.stage, UpdateStage::HandOff, "{failure}");
    assert_eq!(marker(&machine.app), "0.5.0");
    assert_eq!(
        std::fs::read(executable(&machine)).expect("reads"),
        NEW_SERVER
    );
}

/// A server that came by other means than its own download (a hand-off to a binary uploaded
/// over SSH, say) installs its version's app as it starts, when the machine's is older.
#[tokio::test(flavor = "multi_thread")]
async fn a_starting_server_brings_an_older_app_along() {
    let packages = tempfile::tempdir().expect("temp dir");
    // The test server runs 0.0.0-test, newer than 0.0.0-alpha.
    let release = release_of("0.0.0-test", packages.path());
    let Some(machine) = machine("0.0.0-alpha", Server::Elsewhere, &release) else {
        return;
    };
    let deadline = std::time::Instant::now() + TIMEOUT;
    loop {
        // There's no app for a moment, as the new one is swapped in.
        let marker = std::fs::read_to_string(machine.app.join("marker"));
        if marker.as_deref().ok() == Some("0.0.0-test") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the app wasn't updated: {marker:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        app_install::take_updated_to(&machine.updates, "0.0.0-test").as_deref(),
        Some("0.0.0-test")
    );
    assert_eq!(
        std::fs::read(executable(&machine)).expect("reads"),
        b"the old server",
        "the server itself isn't touched"
    );
}
