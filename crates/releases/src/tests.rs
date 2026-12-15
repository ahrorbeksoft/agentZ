use std::sync::Mutex;

use reqwest_client::ReqwestClient;

use super::test_support::{FakeRelease, gzip, sha256_hex};
use super::*;

const TARGET: &str = "aarch64-unknown-linux-musl";
const SERVER: &[u8] = b"#!/bin/sh\necho agentz-server\n";

fn release_with_server(checksums: Option<String>) -> FakeRelease {
    FakeRelease::serve(
        "9.9.9",
        vec![(server_asset_name(TARGET), gzip(SERVER))],
        checksums,
    )
}

/// The latest release and a given version's are read from GitHub's site; the server is
/// downloaded, checked against `SHA256SUMS`, unpacked over the destination and made runnable.
#[tokio::test(flavor = "multi_thread")]
async fn downloads_a_checked_server_from_a_release() -> Result<()> {
    let fake = release_with_server(None);
    let http = ReqwestClient::new();
    let latest = read_release(&http, fake.url(), None).await?;
    assert_eq!(latest.version(), "9.9.9");
    let tagged = read_release(&http, fake.url(), Some("9.9.9")).await?;
    assert_eq!(tagged.tag, "v9.9.9");
    let error = read_release(&http, fake.url(), Some("v1.0.0"))
        .await
        .expect_err("there's no such release");
    assert_eq!(format!("{error:#}"), "agentZ has no release v1.0.0");

    let directory = tempfile::tempdir()?;
    let destination = directory.path().join("agentz-server");
    std::fs::write(&destination, "the old server")?;
    let steps = Mutex::new(Vec::new());
    let digest = download_server(&http, &tagged, TARGET, &destination, &|step| {
        steps.lock().expect("not poisoned").push(step)
    })
    .await?;
    assert_eq!(std::fs::read(&destination)?, SERVER);
    assert_eq!(digest, sha256_hex(SERVER));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&destination)?.permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "the server is runnable");
    }
    let steps = steps.into_inner().expect("not poisoned");
    assert!(matches!(
        steps[0],
        DownloadStep::Downloading { total: Some(_), .. }
    ));
    assert_eq!(
        steps[steps.len() - 2..],
        [DownloadStep::Verifying, DownloadStep::Installing]
    );
    assert_eq!(
        std::fs::read_dir(directory.path())?.count(),
        1,
        "nothing is left beside it"
    );
    assert_eq!(
        fake.requests(),
        [
            "/releases/latest",
            "/releases/download/v9.9.9/SHA256SUMS",
            "/releases/download/v9.9.9/SHA256SUMS",
            "/releases/download/v1.0.0/SHA256SUMS",
            "/releases/download/v9.9.9/agentz-server-aarch64-unknown-linux-musl.gz",
        ]
    );
    Ok(())
}

/// A download that doesn't match the sums, or that they don't name, is deleted and nothing is
/// installed; a release missing the asset fails to download.
#[tokio::test(flavor = "multi_thread")]
async fn installs_nothing_that_fails_its_check() -> Result<()> {
    let http = ReqwestClient::new();
    let directory = tempfile::tempdir()?;
    let destination = directory.path().join("agentz-server");
    std::fs::write(&destination, "the old server")?;
    let cases = [
        (
            Some(format!(
                "{}  {}\n",
                "0".repeat(64),
                server_asset_name(TARGET)
            )),
            TARGET,
            FailedStep::Checksum,
            "doesn't match agentZ v9.9.9's SHA256SUMS",
        ),
        (
            Some(String::new()),
            TARGET,
            FailedStep::Checksum,
            "SHA256SUMS of agentZ v9.9.9 doesn't name",
        ),
        (
            None,
            "x86_64-unknown-linux-musl",
            FailedStep::Checksum,
            "doesn't name agentz-server-x86_64-unknown-linux-musl.gz",
        ),
    ];
    for (checksums, target, step, message) in cases {
        let fake = release_with_server(checksums);
        let release = read_release(&http, fake.url(), None).await?;
        let error = download_server(&http, &release, target, &destination, &|_| {})
            .await
            .expect_err("fails its check");
        assert_eq!(error.step, step);
        assert!(error.to_string().contains(message), "{error}");
        assert_eq!(std::fs::read(&destination)?, b"the old server");
        assert_eq!(std::fs::read_dir(directory.path())?.count(), 1);
    }

    // Named in the sums but missing from the release.
    let fake = FakeRelease::serve(
        "9.9.9",
        Vec::new(),
        Some(format!(
            "{}  {}\n",
            sha256_hex(SERVER),
            server_asset_name(TARGET)
        )),
    );
    let release = read_release(&http, fake.url(), None).await?;
    let error = download_server(&http, &release, TARGET, &destination, &|_| {})
        .await
        .expect_err("isn't in the release");
    assert_eq!(error.step, FailedStep::Download);
    assert_eq!(
        error.to_string(),
        "agentZ v9.9.9 has no agentz-server-aarch64-unknown-linux-musl.gz"
    );

    // Nothing answers.
    let unreachable = Release {
        tag: "v9.9.9".into(),
        assets: vec![Asset {
            name: "SHA256SUMS".into(),
            url: "http://127.0.0.1:9/SHA256SUMS".into(),
        }],
        checksums: None,
    };
    let error = download_server(&http, &unreachable, TARGET, &destination, &|_| {})
        .await
        .expect_err("can't be reached");
    assert_eq!(error.step, FailedStep::Download);
    assert_eq!(std::fs::read(&destination)?, b"the old server");
    Ok(())
}

/// When the site refuses, as it would once rate limited, the release is read from GitHub's
/// API, and downloads as well.
#[tokio::test(flavor = "multi_thread")]
async fn reads_the_api_when_the_site_refuses() -> Result<()> {
    let fake = release_with_server(None);
    fake.refuse_site();
    let http = ReqwestClient::new();
    let release = read_release(&http, fake.url(), None).await?;
    assert_eq!(release.tag, "v9.9.9");
    let directory = tempfile::tempdir()?;
    let destination = directory.path().join("agentz-server");
    download_server(&http, &release, TARGET, &destination, &|_| {}).await?;
    assert_eq!(std::fs::read(&destination)?, SERVER);
    assert_eq!(
        fake.requests()[..2],
        ["/releases/latest", "/api/releases/latest"]
    );
    assert_eq!(
        api_url(GITHUB_RELEASES_URL),
        "https://api.github.com/repos/ahrorbeksoft/agentZ"
    );
    Ok(())
}

#[test]
fn finds_checksums_as_sha256sum_lists_them() {
    let checksums = "abc  agentZ-linux-x86_64.tar.xz\ndef *agentz-server-x.gz\n";
    assert_eq!(checksum(checksums, "agentz-server-x.gz"), Some("def"));
    assert_eq!(
        checksum(checksums, "agentZ-linux-x86_64.tar.xz"),
        Some("abc")
    );
    assert_eq!(checksum(checksums, "agentZ"), None);
    assert_eq!(tag("0.5.1"), "v0.5.1");
    assert_eq!(tag("v0.5.1"), "v0.5.1");
}

/// The app's download is checked and kept as it is, for the app to unpack; one that doesn't
/// match is deleted and the destination isn't made.
#[tokio::test(flavor = "multi_thread")]
async fn downloads_a_checked_asset_as_it_is() -> Result<()> {
    const DMG: &[u8] = b"a disk image";
    let name = app_asset_name("macos", "aarch64").expect("macOS has an app");
    let fake = FakeRelease::serve("9.9.9", vec![(name.clone(), DMG.to_vec())], None);
    let http = ReqwestClient::new();
    let release = read_release(&http, fake.url(), None).await?;
    let directory = tempfile::tempdir()?;
    let destination = directory.path().join("9.9.9").join(&name);
    download_asset(&http, &release, &name, &destination, &|_| {}).await?;
    assert_eq!(std::fs::read(&destination)?, DMG);

    let fake = FakeRelease::serve(
        "9.9.9",
        vec![(name.clone(), DMG.to_vec())],
        Some(format!("{}  {name}\n", "0".repeat(64))),
    );
    let release = read_release(&http, fake.url(), None).await?;
    let mismatched = directory.path().join("other").join(&name);
    let error = download_asset(&http, &release, &name, &mismatched, &|_| {})
        .await
        .expect_err("doesn't match");
    assert_eq!(error.step, FailedStep::Checksum);
    assert!(!mismatched.exists());
    assert_eq!(
        std::fs::read_dir(directory.path().join("other"))?.count(),
        0
    );
    Ok(())
}

#[test]
fn names_the_app_and_compares_versions() {
    assert_eq!(
        app_asset_name("linux", "x86_64").as_deref(),
        Some("agentZ-linux-x86_64.tar.xz")
    );
    assert_eq!(
        app_asset_name("macos", "x86_64").as_deref(),
        Some("agentZ-macos-x86_64.dmg")
    );
    assert_eq!(
        app_asset_name("windows", "x86_64").as_deref(),
        Some("agentZ-windows-x86_64-setup.exe")
    );
    assert_eq!(app_asset_name("freebsd", "x86_64"), None);
    assert!(is_newer("0.5.1", "0.5.0"));
    assert!(is_newer("v0.10.0", "0.9.9"));
    assert!(!is_newer("0.5.0", "0.5.0"));
    assert!(!is_newer("0.4.9", "0.5.0"));
    assert!(!is_newer("latest", "0.5.0"));
}
