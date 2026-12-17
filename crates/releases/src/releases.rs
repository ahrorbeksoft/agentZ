//! Reading agentZ's GitHub releases and downloading a server from one, checked against the
//! release's `SHA256SUMS` before it's unpacked. The app (other machines' servers) and the
//! server (its own update, `agentz-server update --latest`) share it, so there's one way a
//! release is read and checked (`design/updates/plan.md`, Reading releases and Verifying).

use std::path::Path;

use anyhow::{Context as _, Result, anyhow};
use async_compression::futures::bufread::GzipDecoder;
use futures::io::BufReader;
use futures::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use http_client::{
    AsyncBody, HttpClient, HttpRequestExt as _, RedirectPolicy, Request, StatusCode,
};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

/// agentZ's repository on GitHub. Releases are read from the site, as electron-updater reads
/// t3code's: GitHub's API allows 60 unauthenticated requests an hour for each address, shared
/// by everything behind it, and the update check failed with 403 once they ran out.
pub const GITHUB_RELEASES_URL: &str = "https://github.com/ahrorbeksoft/agentZ";
/// Names another place that answers as [`GITHUB_RELEASES_URL`] does, as tests serve a fake
/// release from a local server.
pub const RELEASES_URL_VARIABLE: &str = "AGENTZ_RELEASES_URL";
/// The release's listing of every asset's SHA-256, as `sha256sum` prints it.
const CHECKSUMS_ASSET: &str = "SHA256SUMS";
const COPY_BUFFER_SIZE: usize = 64 * 1024;

/// Where releases are read from: [`RELEASES_URL_VARIABLE`], or GitHub.
pub fn releases_url() -> String {
    std::env::var(RELEASES_URL_VARIABLE)
        .ok()
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| GITHUB_RELEASES_URL.to_string())
}

/// A published release: its tag and its assets, from its `SHA256SUMS` or GitHub's API.
#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    #[serde(rename = "tag_name")]
    pub tag: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
    /// The release's `SHA256SUMS`, once read for its assets, so a download doesn't read it
    /// again.
    #[serde(skip)]
    pub checksums: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
}

impl Release {
    /// The version it publishes: its tag without the `v`.
    pub fn version(&self) -> &str {
        self.tag.strip_prefix('v').unwrap_or(&self.tag)
    }

    pub fn asset(&self, name: &str) -> Result<&Asset> {
        self.assets
            .iter()
            .find(|asset| asset.name == name)
            .ok_or_else(|| anyhow!("agentZ {} has no {name}", self.tag))
    }
}

/// A release's page on GitHub, with its notes (`gh release create --generate-notes`).
pub fn release_notes_url(version: &str) -> String {
    format!(
        "https://github.com/ahrorbeksoft/agentZ/releases/tag/{}",
        tag(version)
    )
}

/// The tag a version is published under: `0.5.1` and `v0.5.1` are both `v0.5.1`.
pub fn tag(version: &str) -> String {
    format!("v{}", version.trim_start_matches('v'))
}

/// The asset holding the server for a Rust target.
pub fn server_asset_name(rust_target: &str) -> String {
    format!("agentz-server-{rust_target}.gz")
}

/// The newest release, or the one of `version`. A draft or prerelease is never the latest.
/// Read from the site first; GitHub's API, which is rate limited, only when the site fails.
pub async fn read_release(
    http_client: &dyn HttpClient,
    releases_url: &str,
    version: Option<&str>,
) -> Result<Release> {
    let site_error = match read_release_from_site(http_client, releases_url, version).await {
        Ok(release) => return Ok(release),
        Err(error) if error.is::<NoSuchRelease>() => return Err(error),
        Err(error) => error,
    };
    log::warn!("reading agentZ's release from {releases_url}: {site_error:#}; trying the API");
    read_release_from_api(http_client, &api_url(releases_url), version)
        .await
        .map_err(|api_error| anyhow!("{site_error:#}, and from GitHub's API: {api_error:#}"))
}

/// A version that was never released: a definite answer, which the API isn't asked to repeat.
#[derive(Debug)]
struct NoSuchRelease(String);

impl std::fmt::Display for NoSuchRelease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "agentZ has no release {}", self.0)
    }
}

impl std::error::Error for NoSuchRelease {}

/// Where GitHub's API serves the repository at `releases_url`: `api.github.com/repos/…` for
/// GitHub, `<url>/api` for anything else (a test's fake release).
fn api_url(releases_url: &str) -> String {
    match releases_url.strip_prefix("https://github.com/") {
        Some(repository) => format!("https://api.github.com/repos/{repository}"),
        None => format!("{releases_url}/api"),
    }
}

/// The release as the site has it: `releases/latest` redirects to the newest release's tag,
/// and its `SHA256SUMS` names every asset, which download from `releases/download/<tag>/`.
async fn read_release_from_site(
    http_client: &dyn HttpClient,
    releases_url: &str,
    version: Option<&str>,
) -> Result<Release> {
    let tag = match version {
        Some(version) => tag(version),
        None => latest_tag(http_client, releases_url).await?,
    };
    let download_url = |name: &str| format!("{releases_url}/releases/download/{tag}/{name}");
    let checksums_url = download_url(CHECKSUMS_ASSET);
    let checksums = match download_text(http_client, &checksums_url).await {
        Ok(checksums) => checksums,
        Err(error) if version.is_some() && error.is::<NotFound>() => {
            return Err(NoSuchRelease(tag).into());
        }
        Err(error) => return Err(error),
    };
    let mut assets: Vec<Asset> = checksums
        .lines()
        .filter_map(|line| {
            let (_, name) = line.split_once(char::is_whitespace)?;
            let name = name.trim_start();
            let name = name.strip_prefix('*').unwrap_or(name);
            (!name.is_empty()).then(|| Asset {
                name: name.to_string(),
                url: download_url(name),
            })
        })
        .collect();
    assets.push(Asset {
        name: CHECKSUMS_ASSET.to_string(),
        url: checksums_url,
    });
    Ok(Release {
        tag,
        assets,
        checksums: Some(checksums),
    })
}

/// The newest release's tag, from where the site's `releases/latest` redirects.
async fn latest_tag(http_client: &dyn HttpClient, releases_url: &str) -> Result<String> {
    let url = format!("{releases_url}/releases/latest");
    let request = Request::builder()
        .uri(&url)
        .follow_redirects(RedirectPolicy::NoFollow)
        .body(AsyncBody::empty())?;
    let response = http_client
        .send(request)
        .await
        .with_context(|| format!("reading {url}"))?;
    anyhow::ensure!(
        response.status().is_redirection(),
        "reading {url}: {}",
        response.status()
    );
    let location = response
        .headers()
        .get(http_client::http::header::LOCATION)
        .and_then(|location| location.to_str().ok())
        .with_context(|| format!("reading {url}: it leads nowhere"))?;
    location
        .rsplit_once("/releases/tag/")
        .map(|(_, tag)| tag.trim_end_matches('/'))
        .filter(|tag| !tag.is_empty())
        .map(str::to_string)
        .with_context(|| format!("agentZ has no release yet ({url} leads to {location})"))
}

/// The release as GitHub's API describes it.
async fn read_release_from_api(
    http_client: &dyn HttpClient,
    api_url: &str,
    version: Option<&str>,
) -> Result<Release> {
    let url = match version {
        Some(version) => format!("{api_url}/releases/tags/{}", tag(version)),
        None => format!("{api_url}/releases/latest"),
    };
    let request = Request::builder()
        .uri(&url)
        .header("Accept", "application/vnd.github+json")
        .follow_redirects(RedirectPolicy::FollowAll)
        .body(AsyncBody::empty())?;
    let mut response = http_client
        .send(request)
        .await
        .with_context(|| format!("reading {url}"))?;
    if response.status() == StatusCode::NOT_FOUND
        && let Some(version) = version
    {
        return Err(NoSuchRelease(tag(version)).into());
    }
    anyhow::ensure!(
        response.status().is_success(),
        "reading {url}: {}",
        response.status()
    );
    let mut body = String::new();
    response
        .body_mut()
        .read_to_string(&mut body)
        .await
        .with_context(|| format!("reading {url}"))?;
    serde_json::from_str(&body).with_context(|| format!("parsing {url}"))
}

/// An asset's SHA-256 in a `sha256sum` listing.
pub fn checksum<'a>(checksums: &'a str, asset: &str) -> Option<&'a str> {
    checksums.lines().find_map(|line| {
        let (digest, name) = line.split_once(char::is_whitespace)?;
        let name = name.trim_start();
        (name.strip_prefix('*').unwrap_or(name) == asset).then_some(digest)
    })
}

/// Where a download is, for showing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadStep {
    /// Reported as each whole percent arrives, or every megabyte when the size isn't known.
    Downloading {
        received: u64,
        total: Option<u64>,
    },
    Verifying,
    Installing,
}

/// Which part of a download failed, so each can say so (round topic 10) and the app can tell
/// a server that can't reach the release from one that can't install it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailedStep {
    /// The release, its `SHA256SUMS` or the asset couldn't be read.
    Download,
    /// The asset isn't in `SHA256SUMS`, or doesn't match it.
    Checksum,
    /// It couldn't be unpacked or put in place (permissions, a full disk).
    Install,
}

#[derive(Debug)]
pub struct DownloadError {
    pub step: FailedStep,
    pub error: anyhow::Error,
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:#}", self.error)
    }
}

impl std::error::Error for DownloadError {}

fn failed(step: FailedStep) -> impl FnOnce(anyhow::Error) -> DownloadError {
    move |error| DownloadError { step, error }
}

/// The app's download for a platform, as `release.yml` names it: the DMG for a Mac's chip,
/// Linux's tar.xz, or Windows' setup (round topic 4 A in `design/windows/`). `os` and `arch`
/// are as Rust names them (`macos`, `aarch64`).
pub fn app_asset_name(os: &str, arch: &str) -> Option<String> {
    match os {
        "macos" => Some(format!("agentZ-macos-{arch}.dmg")),
        "linux" => Some(format!("agentZ-linux-{arch}.tar.xz")),
        "windows" => Some(format!("agentZ-windows-{arch}-setup.exe")),
        _ => None,
    }
}

/// Whether `candidate` is a newer version than `current`, compared as semver. One that isn't a
/// version is never newer.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |version: &str| semver::Version::parse(version.trim_start_matches('v')).ok();
    match (parse(candidate), parse(current)) {
        (Some(candidate), Some(current)) => candidate > current,
        _ => false,
    }
}

/// Downloads `agentz-server-<rust target>.gz` from the release beside `destination`, checks it
/// against the release's `SHA256SUMS`, unpacks it and renames it over `destination`, ready
/// to run. A download that doesn't match is deleted, and `destination` is left as it was.
/// Returns the SHA-256 of the unpacked server, which the SSH installer records beside it.
pub async fn download_server(
    http_client: &dyn HttpClient,
    release: &Release,
    rust_target: &str,
    destination: &Path,
    on_step: &(dyn Fn(DownloadStep) + Send + Sync),
) -> Result<String, DownloadError> {
    let name = server_asset_name(rust_target);
    let directory = parent_directory(destination).await?;
    let compressed = download_checked(http_client, release, &name, directory, on_step).await?;

    on_step(DownloadStep::Installing);
    let unpacked = temporary_file(directory, ".agentz-server-unpack-")?;
    let install = async {
        let reader = async_fs::File::open(compressed.path())
            .await
            .context("reading the download")?;
        let mut decoder = GzipDecoder::new(BufReader::new(reader));
        let mut file = async_file(&unpacked).map_err(|error| error.error)?;
        let digest = copy_hashing(&mut decoder, &mut file, |_| {}, None)
            .await
            .with_context(|| format!("unpacking {name}"))?;
        // A browser (the web app, which shares the release reading) has no files to run.
        #[cfg(not(target_family = "wasm"))]
        util::fs::make_file_executable(unpacked.path())
            .await
            .context("making it executable")?;
        anyhow::Ok(digest)
    };
    let digest = install.await.map_err(failed(FailedStep::Install))?;
    persist(unpacked, destination)?;
    Ok(digest)
}

/// Downloads the release's asset `name` to `destination` as it is, checked against the
/// release's `SHA256SUMS` first, as the app downloads its own update. A download that doesn't
/// match is deleted, and `destination` is left as it was.
pub async fn download_asset(
    http_client: &dyn HttpClient,
    release: &Release,
    name: &str,
    destination: &Path,
    on_step: &(dyn Fn(DownloadStep) + Send + Sync),
) -> Result<(), DownloadError> {
    let directory = parent_directory(destination).await?;
    let download = download_checked(http_client, release, name, directory, on_step).await?;
    persist(download, destination)
}

/// The folder `destination` goes in, made if it's missing. Downloads go there, so the final
/// rename never crosses file systems.
async fn parent_directory(destination: &Path) -> Result<&Path, DownloadError> {
    let directory = destination
        .parent()
        .with_context(|| format!("{} has no folder", destination.display()))
        .map_err(failed(FailedStep::Install))?;
    async_fs::create_dir_all(directory)
        .await
        .with_context(|| format!("creating {}", directory.display()))
        .map_err(failed(FailedStep::Install))?;
    Ok(directory)
}

/// The release's asset `name`, downloaded into a temporary file in `directory` and checked
/// against the release's `SHA256SUMS`. Dropping it deletes it.
async fn download_checked(
    http_client: &dyn HttpClient,
    release: &Release,
    name: &str,
    directory: &Path,
    on_step: &(dyn Fn(DownloadStep) + Send + Sync),
) -> Result<tempfile::NamedTempFile, DownloadError> {
    let checksums = match &release.checksums {
        Some(checksums) => checksums.clone(),
        None => {
            let checksums = release
                .asset(CHECKSUMS_ASSET)
                .map_err(failed(FailedStep::Download))?;
            download_text(http_client, &checksums.url)
                .await
                .map_err(failed(FailedStep::Download))?
        }
    };
    let expected = checksum(&checksums, name)
        .ok_or_else(|| {
            anyhow!(
                "{CHECKSUMS_ASSET} of agentZ {} doesn't name {name}",
                release.tag
            )
        })
        .map_err(failed(FailedStep::Checksum))?
        .to_string();
    let asset = release.asset(name).map_err(failed(FailedStep::Download))?;
    let download = temporary_file(directory, ".agentz-download-")?;

    log::info!("downloading {}", asset.url);
    let mut response = http_client
        .get(&asset.url, AsyncBody::empty(), true)
        .await
        .with_context(|| format!("downloading {}", asset.url))
        .map_err(failed(FailedStep::Download))?;
    if !response.status().is_success() {
        // A release read from its sums names assets that weren't uploaded.
        let error = if response.status() == StatusCode::NOT_FOUND {
            anyhow!("agentZ {} has no {name}", release.tag)
        } else {
            anyhow!("downloading {}: {}", asset.url, response.status())
        };
        return Err(DownloadError {
            step: FailedStep::Download,
            error,
        });
    }
    let total = response
        .headers()
        .get(http_client::http::header::CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok()?.parse().ok());
    let mut file = async_file(&download)?;
    let report = |received| on_step(DownloadStep::Downloading { received, total });
    let digest = copy_hashing(response.body_mut(), &mut file, report, total)
        .await
        .with_context(|| format!("downloading {}", asset.url))
        .map_err(failed(FailedStep::Download))?;

    on_step(DownloadStep::Verifying);
    if !digest.eq_ignore_ascii_case(&expected) {
        // Dropping the temporary file deletes it.
        return Err(DownloadError {
            step: FailedStep::Checksum,
            error: anyhow!(
                "{name} doesn't match agentZ {}'s {CHECKSUMS_ASSET} (expected {expected}, got \
                 {digest})",
                release.tag
            ),
        });
    }
    Ok(download)
}

fn persist(file: tempfile::NamedTempFile, destination: &Path) -> Result<(), DownloadError> {
    file.persist(destination)
        .map(drop)
        .map_err(|error| anyhow::Error::from(error.error))
        .with_context(|| format!("installing {}", destination.display()))
        .map_err(failed(FailedStep::Install))
}

fn temporary_file(
    directory: &Path,
    prefix: &str,
) -> Result<tempfile::NamedTempFile, DownloadError> {
    tempfile::Builder::new()
        .prefix(prefix)
        .tempfile_in(directory)
        .with_context(|| format!("creating a file in {}", directory.display()))
        .map_err(failed(FailedStep::Install))
}

fn async_file(file: &tempfile::NamedTempFile) -> Result<async_fs::File, DownloadError> {
    file.as_file()
        .try_clone()
        .map(async_fs::File::from)
        .with_context(|| format!("opening {}", file.path().display()))
        .map_err(failed(FailedStep::Install))
}

/// A download that isn't there, told apart so a release that doesn't exist can say so.
#[derive(Debug)]
struct NotFound(String);

impl std::fmt::Display for NotFound {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "downloading {}: 404 Not Found", self.0)
    }
}

impl std::error::Error for NotFound {}

async fn download_text(http_client: &dyn HttpClient, url: &str) -> Result<String> {
    let mut response = http_client
        .get(url, AsyncBody::empty(), true)
        .await
        .with_context(|| format!("downloading {url}"))?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(NotFound(url.to_string()).into());
    }
    anyhow::ensure!(
        response.status().is_success(),
        "downloading {url}: {}",
        response.status()
    );
    let mut text = String::new();
    response
        .body_mut()
        .read_to_string(&mut text)
        .await
        .with_context(|| format!("reading {url}"))?;
    Ok(text)
}

/// Copies `reader` into `writer`, returning the SHA-256 of what passed. `on_progress` hears
/// how much has, at each whole percent of `total`, or every megabyte without one.
async fn copy_hashing(
    mut reader: impl AsyncRead + Unpin,
    writer: &mut (impl AsyncWrite + Unpin),
    on_progress: impl Fn(u64),
    total: Option<u64>,
) -> Result<String> {
    const UNSIZED_STEP: u64 = 1024 * 1024;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; COPY_BUFFER_SIZE];
    let mut received = 0u64;
    let mut reported = None;
    loop {
        let read = reader.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        writer.write_all(&buffer[..read]).await?;
        hasher.update(&buffer[..read]);
        received += read as u64;
        let mark = match total {
            Some(total) if total > 0 => received.saturating_mul(100) / total,
            _ => received / UNSIZED_STEP,
        };
        if reported != Some(mark) {
            reported = Some(mark);
            on_progress(received);
        }
    }
    writer.flush().await?;
    writer.close().await?;
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(not(target_family = "wasm"))]
pub mod app_install;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
mod tests;
