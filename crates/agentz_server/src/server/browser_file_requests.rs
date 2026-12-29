//! [`Request::BrowserFiles`]: what the web app keeps on its first machine in place of files of
//! its own (`agentz_protocol::browser_files`): Shared's skills in `shared-skills`, the folder
//! the desktop app on this machine keeps them in; projects' icons
//! picked from a browser's files in `project-icons`; and this machine's files, read for a
//! browser or opened by the system for one on this machine (`system_open`).

use std::path::Path;

use agentz_protocol::Response;
use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse, content_hash};
use anyhow::{Context as _, Result};
use base64::Engine as _;

use super::{ClientId, Server};
// Only the docs link to it.
#[cfg(doc)]
use agentz_protocol::Request;

/// Where the desktop app keeps Shared's skills, in the data directory it shares with This
/// Mac's server (`AppSettingsStore::shared_skills_folder`).
const SHARED_SKILLS_FOLDER: &str = "shared-skills";
/// Where pictures for projects' icons picked from a browser's files are kept.
const PROJECT_ICONS_FOLDER: &str = "project-icons";

impl Server {
    pub(super) fn browser_files_request(
        &mut self,
        client: ClientId,
        id: u64,
        request: BrowserFilesRequest,
    ) {
        let data_dir = self.data_dir.clone();
        // Copying a picture decodes and scales it, which takes a moment.
        self.spawn_then(
            async move {
                tokio::task::spawn_blocking(move || answer(&data_dir, request))
                    .await
                    .context("the work stopped")?
            },
            move |server, result| server.respond(client, id, result),
        );
    }
}

fn answer(data_dir: &Path, request: BrowserFilesRequest) -> Result<Response> {
    let pictures = window_pictures::folder(data_dir);
    let skills = data_dir.join(SHARED_SKILLS_FOLDER);
    let base64 = base64::engine::general_purpose::STANDARD;
    let response = match request {
        BrowserFilesRequest::ImportBackground { data } => {
            let bytes = base64.decode(data).context("decoding the picture")?;
            let name =
                window_pictures::import_bytes(&bytes, &pictures, window_pictures::BROWSER_PREFIX)?;
            BrowserFilesResponse::Picture(name)
        }
        BrowserFilesRequest::BackgroundPicture { name, soften } => {
            anyhow::ensure!(
                window_pictures::is_plain_name(&name),
                "{name:?} isn't a picture's name"
            );
            let path = window_pictures::picture_path(&pictures, &name, soften);
            let bytes =
                std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            BrowserFilesResponse::Data(base64.encode(bytes))
        }
        BrowserFilesRequest::ForgetBackground { name } => {
            // Only a browser's own: the desktop app's are its to delete.
            anyhow::ensure!(
                name.starts_with(window_pictures::BROWSER_PREFIX),
                "{name:?} isn't a browser's picture"
            );
            window_pictures::remove(&pictures, &name)?;
            return Ok(Response::Ok);
        }
        BrowserFilesRequest::AddSharedSkill(files) => {
            std::fs::create_dir_all(&skills)
                .with_context(|| format!("creating {}", skills.display()))?;
            BrowserFilesResponse::SkillAdded(crate::skills::add(&skills, &files)?)
        }
        BrowserFilesRequest::SharedSkill(name) => {
            BrowserFilesResponse::SkillFiles(crate::skills::read(&skills, &name)?)
        }
        BrowserFilesRequest::DeleteSharedSkill(name) => {
            if skills.join(&name).exists() {
                crate::skills::delete(&skills, &name)?;
            }
            return Ok(Response::Ok);
        }
        BrowserFilesRequest::ImportProjectIcon { name, data } => {
            let bytes = base64.decode(data).context("decoding the picture")?;
            BrowserFilesResponse::Saved(import_project_icon(
                &data_dir.join(PROJECT_ICONS_FOLDER),
                &name,
                &bytes,
            )?)
        }
        BrowserFilesRequest::ReadFile { path, known } => {
            let (name, bytes) = crate::system_open::read(&path)?;
            if known.is_some_and(|known| known == content_hash(&bytes)) {
                BrowserFilesResponse::Unchanged
            } else {
                BrowserFilesResponse::File {
                    name,
                    data: base64.encode(bytes),
                }
            }
        }
        BrowserFilesRequest::OpenWithSystem(path) => {
            crate::system_open::open(&path)?;
            return Ok(Response::Ok);
        }
        BrowserFilesRequest::Reveal(path) => {
            crate::system_open::reveal(&path)?;
            return Ok(Response::Ok);
        }
    };
    Ok(Response::BrowserFiles(response))
}

/// Keeps the picture under its content's hash, so picking the same one again doesn't copy it
/// twice, with the picked file's extension, which tells clients how to show it.
fn import_project_icon(folder: &Path, name: &str, bytes: &[u8]) -> Result<std::path::PathBuf> {
    use sha2::Digest as _;
    let extension = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_lowercase)
        .filter(|extension| {
            matches!(
                extension.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "bmp"
            )
        })
        .with_context(|| format!("{name} isn't a picture agentZ shows"))?;
    anyhow::ensure!(!bytes.is_empty(), "{name} is empty");
    let hash = sha2::Sha256::digest(bytes);
    let stem: String = hash[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    let path = folder.join(format!("{stem}.{extension}"));
    if !path.exists() {
        std::fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(path)
}
