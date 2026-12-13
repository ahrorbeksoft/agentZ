//! The app's download and install against a fake release served from this machine (never
//! GitHub), and the swap on a temporary folder standing for `/Applications`.

use std::path::Path;

#[cfg(not(windows))]
use anyhow::Result;
#[cfg(unix)]
use releases::test_support::FakeRelease;
#[cfg(unix)]
use reqwest_client::ReqwestClient;

use super::*;

/// What `release.yml` publishes for this machine: a DMG holding `agentZ.app` on a Mac, a
/// tar.xz holding `agentz.app` on Linux, each app marked with its version.
#[cfg(unix)]
fn packaged_app(version: &str, scratch: &Path) -> Result<(String, Vec<u8>)> {
    let source = scratch.join("source");
    let app = source.join(APP_NAME);
    std::fs::create_dir_all(&app)?;
    std::fs::write(app.join("version"), version)?;
    let arch = std::env::consts::ARCH;
    let name = releases::app_asset_name(std::env::consts::OS, arch).expect("released here");
    let package = scratch.join(&name);
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("hdiutil");
        command
            .args(["create", "-quiet", "-volname", "agentZ", "-format", "UDZO"])
            .arg("-srcfolder")
            .arg(&source)
            .arg(&package);
        command
    } else {
        let mut command = Command::new("tar");
        command
            .arg("-cJf")
            .arg(&package)
            .arg("-C")
            .arg(&source)
            .arg(APP_NAME);
        command
    };
    reqwest_client::runtime().block_on(run(&mut command))?;
    Ok((name, std::fs::read(&package)?))
}

#[cfg(not(windows))]
fn installed(version: &str, folder: &Path) -> Result<PathBuf> {
    let app = folder.join(APP_NAME);
    std::fs::create_dir_all(&app)?;
    std::fs::write(app.join("version"), version)?;
    Ok(app)
}

/// A newer release is found, downloaded, checked against `SHA256SUMS`, unpacked and put in
/// place of the installed app, which waits aside for the next launch; that launch is told
/// it's the first of the new version, once.
#[cfg(unix)]
#[test]
fn installs_a_newer_release_in_place_of_the_app() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let (name, package) = packaged_app("9.9.9", scratch.path())?;
    let fake = FakeRelease::serve("9.9.9", vec![(name.clone(), package)], None);
    let applications = scratch.path().join("Applications");
    let app = installed("0.5.0", &applications)?;
    let updates = scratch.path().join("data").join("updates");

    let http = ReqwestClient::new();
    reqwest_client::runtime().block_on(async {
        let release = releases::read_release(&http, fake.url(), None).await?;
        assert!(releases::is_newer(release.version(), "0.5.0"));
        assert!(!releases::is_newer(release.version(), "9.9.9"));
        let steps = std::sync::Mutex::new(Vec::new());
        download_and_install(&http, &release, &name, &app, &updates, &|step| {
            steps.lock().expect("not poisoned").push(step)
        })
        .await?;
        let steps = steps.into_inner().expect("not poisoned");
        assert!(matches!(steps[0], DownloadStep::Downloading { .. }));
        assert_eq!(
            steps[steps.len() - 2..],
            [DownloadStep::Verifying, DownloadStep::Installing]
        );
        anyhow::Ok(())
    })?;

    assert_eq!(std::fs::read_to_string(app.join("version"))?, "9.9.9");
    let previous = previous_path(&app).expect("named");
    assert_eq!(std::fs::read_to_string(previous.join("version"))?, "0.5.0");
    assert!(
        !updates.join("9.9.9").exists(),
        "the download is removed once it's in place"
    );
    assert_eq!(take_updated_to(&updates, "9.9.9").as_deref(), Some("9.9.9"));
    assert_eq!(take_updated_to(&updates, "9.9.9"), None, "said once");
    // A note of another version than the one starting is dropped unsaid.
    std::fs::write(updates.join(UPDATED_TO_FILE), "9.9.9")?;
    assert_eq!(take_updated_to(&updates, "0.5.0"), None);
    assert!(!updates.join(UPDATED_TO_FILE).exists());

    reqwest_client::runtime().block_on(remove_previous(&app))?;
    assert!(!previous.exists());
    assert_eq!(std::fs::read_to_string(app.join("version"))?, "9.9.9");
    Ok(())
}

/// A download that doesn't match the release's sums installs nothing.
#[cfg(unix)]
#[test]
fn installs_nothing_that_fails_its_check() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let name = releases::app_asset_name(std::env::consts::OS, std::env::consts::ARCH)
        .expect("released here");
    let fake = FakeRelease::serve(
        "9.9.9",
        vec![(name.clone(), b"damaged".to_vec())],
        Some(format!("{}  {name}\n", "0".repeat(64))),
    );
    let app = installed("0.5.0", &scratch.path().join("Applications"))?;
    let updates = scratch.path().join("updates");
    let http = ReqwestClient::new();
    let error = reqwest_client::runtime().block_on(async {
        let release = releases::read_release(&http, fake.url(), None).await?;
        let result = download_and_install(&http, &release, &name, &app, &updates, &|_| {}).await;
        anyhow::Ok(result.expect_err("doesn't match"))
    })?;
    assert_eq!(error.step, FailedStep::Checksum);
    assert_eq!(std::fs::read_to_string(app.join("version"))?, "0.5.0");
    assert!(!previous_path(&app).expect("named").exists());
    assert_eq!(take_updated_to(&updates, "9.9.9"), None);
    Ok(())
}

/// The swap renames the new app in beside the installed one, the installed one aside, and
/// the new one to its name; leftovers of an earlier swap don't stop it. Windows' setup does
/// its own.
#[cfg(not(windows))]
#[test]
fn swaps_the_app_by_renaming() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let applications = scratch.path().join("Applications");
    let app = installed("0.5.0", &applications)?;
    let new = installed("0.5.1", &scratch.path().join("updates"))?;
    std::fs::create_dir_all(staged_path(&app).expect("named"))?;
    std::fs::create_dir_all(previous_path(&app).expect("named").join("stale"))?;

    reqwest_client::runtime().block_on(swap(&app, &new))?;
    assert_eq!(std::fs::read_to_string(app.join("version"))?, "0.5.1");
    let previous = previous_path(&app).expect("named");
    assert_eq!(std::fs::read_to_string(previous.join("version"))?, "0.5.0");
    assert!(!new.exists());
    let mut names: Vec<String> = std::fs::read_dir(&applications)?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<_>>()?;
    names.sort();
    assert_eq!(
        names,
        [format!(".{APP_NAME}.previous"), APP_NAME.to_string()]
    );
    Ok(())
}

/// Where the app runs from says whether it updates itself, and Settings says why not.
#[test]
fn says_why_a_build_doesnt_update_itself() {
    assert_eq!(
        runs_from(Path::new("/Users/someone/projects/agentZ/target/debug")),
        if cfg!(windows) {
            "Runs from target\\debug, so it doesn't update itself."
        } else {
            "Runs from target/debug, so it doesn't update itself."
        }
    );
    let home = util::paths::home_dir();
    assert_eq!(
        runs_from(&home.join("Downloads").join(APP_NAME)),
        format!(
            "Runs from ~/Downloads{}{APP_NAME}, so it doesn't update itself.",
            std::path::MAIN_SEPARATOR
        )
    );
    if cfg!(target_os = "macos") {
        assert_eq!(
            app_of_executable(Path::new("/Applications/agentZ.app/Contents/MacOS/agentz")),
            Some(PathBuf::from("/Applications/agentZ.app"))
        );
        assert_eq!(
            server_in(Path::new("/Applications/agentZ.app")),
            PathBuf::from(
                "/Applications/agentZ.app/Contents/Helpers/agentz-server.app/Contents/MacOS/agentz-server"
            )
        );
    } else if cfg!(windows) {
        let app = home.join("AppData/Local/Programs/agentZ");
        assert_eq!(
            app_of_executable(&app.join("agentz.exe")),
            Some(app.clone())
        );
        assert_eq!(server_in(&app), app.join("agentz-server.exe"));
        assert_eq!(previous_path(&app), Some(app.join(".agentz.exe.previous")));
    } else {
        assert_eq!(
            app_of_executable(&home.join(".local/agentz.app/bin/agentz")),
            Some(home.join(".local/agentz.app"))
        );
    }
    #[cfg(not(windows))]
    assert_eq!(
        app_of_executable(Path::new("/tmp/target/debug/agentz")),
        None
    );
    // This test binary is a development build, wherever it runs from.
    assert!(installed_app().is_err());
}
