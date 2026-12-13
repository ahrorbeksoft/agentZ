//! The web app's stand-in for `install.rs`: it updates where it's served (agent.1lc.uz, with
//! each release), so it only checks and shows a release, as a development build does.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use http_client::HttpClient;
use releases::{DownloadError, DownloadStep, FailedStep, Release};

pub(crate) fn updates_dir() -> PathBuf {
    PathBuf::new()
}

pub(crate) fn installed_app() -> Result<PathBuf, String> {
    Err("The web app updates itself where it's served: reload the page.".into())
}

pub(crate) fn server_in(app: &Path) -> PathBuf {
    app.to_path_buf()
}

pub(crate) async fn asset_name() -> Option<String> {
    None
}

pub(crate) async fn download_and_install(
    _http_client: &dyn HttpClient,
    _release: &Release,
    _asset: &str,
    _app: &Path,
    _updates_dir: &Path,
    _on_step: &(dyn Fn(DownloadStep) + Send + Sync),
) -> Result<(), DownloadError> {
    Err(DownloadError {
        step: FailedStep::Install,
        error: anyhow::anyhow!("the web app isn't installed"),
    })
}

pub(crate) async fn remove_previous(_app: &Path) -> Result<()> {
    Ok(())
}

pub(crate) fn take_updated_to(_updates_dir: &Path, _running: &str) -> Option<String> {
    None
}

pub(crate) async fn relaunch(_app: &Path) -> Result<()> {
    bail!("the web app isn't installed")
}

/// Runs `work` where the native installer's commands run; the page's own executor here.
pub(crate) fn on_runtime<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> impl Future<Output = Result<T, String>> {
    async move { Ok(work.await) }
}
