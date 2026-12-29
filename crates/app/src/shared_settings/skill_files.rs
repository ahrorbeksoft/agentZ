//! Shared's skills' files: kept in the app's data directory
//! ([`crate::app_settings::AppSettingsStore::shared_skills_folder`]), or for the web app, which
//! has no folders, by its first machine's server in the same folder there
//! ([`BrowserFilesRequest`]).

use agentz_protocol::skills::SkillFile;
use anyhow::Result;
#[cfg(not(target_family = "wasm"))]
use gpui::AppContext as _;
use gpui::{App, Task};

use super::SharedSkill;
#[cfg(target_family = "wasm")]
use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
#[cfg(target_family = "wasm")]
use agentz_protocol::{Request, Response};

/// Keeps a skill folder's files as one of Shared's skills, named as its `SKILL.md` says.
pub fn add(files: Vec<SkillFile>, cx: &App) -> Task<Result<SharedSkill>> {
    #[cfg(not(target_family = "wasm"))]
    {
        let root = root(cx);
        cx.background_spawn(async move { super::add_skill(&root, &files) })
    }
    #[cfg(target_family = "wasm")]
    {
        let skill = match super::shared_skill(&files) {
            Ok(skill) => skill,
            Err(error) => return Task::ready(Err(error)),
        };
        let added = request(BrowserFilesRequest::AddSharedSkill(files), cx);
        cx.spawn(async move |_| match added.await? {
            Response::BrowserFiles(BrowserFilesResponse::SkillAdded(_)) => Ok(skill),
            response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
        })
    }
}

/// Create a Skill for Shared: a new `SKILL.md`, as Zed's form writes it.
pub fn create(name: &str, description: &str, body: &str, cx: &App) -> Task<Result<SharedSkill>> {
    match super::created_skill_files(name, description, body) {
        Ok(files) => add(files, cx),
        Err(error) => Task::ready(Err(error)),
    }
}

/// One of Shared's skills' files, to give a machine: never those of the skill it replaced on
/// another device, which every machine would then keep as the new one's. Only a browser can't
/// tell them apart.
pub fn read(skill: &SharedSkill, cx: &App) -> Task<Result<Vec<SkillFile>>> {
    #[cfg(not(target_family = "wasm"))]
    {
        let root = root(cx);
        let skill = skill.clone();
        cx.background_spawn(async move {
            anyhow::ensure!(
                are_its_own(&root, &skill)?,
                "the files here are of the skill it replaced"
            );
            super::read_skill_folder(&super::skill_folder(&root, &skill.name))
        })
    }
    #[cfg(target_family = "wasm")]
    {
        let read = request(BrowserFilesRequest::SharedSkill(skill.name.clone()), cx);
        cx.spawn(async move |_| match read.await? {
            Response::BrowserFiles(BrowserFilesResponse::SkillFiles(files)) => Ok(files),
            response => Err(anyhow::anyhow!("unexpected response: {response:?}")),
        })
    }
}

/// Deletes one of Shared's skills' files; one that's gone already is done.
pub fn delete(name: String, cx: &App) -> Task<Result<()>> {
    #[cfg(not(target_family = "wasm"))]
    {
        let root = root(cx);
        cx.background_spawn(async move { super::delete_skill(&root, &name) })
    }
    #[cfg(target_family = "wasm")]
    {
        let deleted = request(BrowserFilesRequest::DeleteSharedSkill(name), cx);
        cx.spawn(async move |_| deleted.await.map(|_| ()))
    }
}

/// Keeps the files a machine was given of the skill, in place of those of the one it replaced.
pub fn replace(skill: &SharedSkill, files: Vec<SkillFile>, cx: &App) -> Task<Result<()>> {
    #[cfg(not(target_family = "wasm"))]
    {
        let root = root(cx);
        let skill = skill.clone();
        cx.background_spawn(async move {
            match are_its_own(&root, &skill) {
                // Fetched for another machine meanwhile.
                Ok(true) => return Ok(()),
                Ok(false) => super::delete_skill(&root, &skill.name)?,
                // None are here.
                Err(_) => {}
            }
            super::add_skill(&root, &files).map(drop)
        })
    }
    #[cfg(target_family = "wasm")]
    {
        let deleted = delete(skill.name.clone(), cx);
        cx.spawn(async move |cx| {
            deleted.await?;
            cx.update(|cx| add(files, cx)).await.map(drop)
        })
    }
}

/// Deletes the files of the skill that `skill`, made on another device, replaced, so its own
/// are fetched.
#[cfg(not(target_family = "wasm"))]
pub fn delete_earlier(skill: &SharedSkill, cx: &App) -> Task<Result<()>> {
    let root = root(cx);
    let skill = skill.clone();
    cx.background_spawn(async move {
        match are_its_own(&root, &skill) {
            Ok(false) => super::delete_skill(&root, &skill.name),
            // Its own, or none.
            Ok(true) | Err(_) => Ok(()),
        }
    })
}

/// Whether the files kept by the skill's name are its own, written since it was made, and not
/// of the one it replaced on another device. A browser keeps Shared's skills in its machine's
/// folder, which may be this one.
#[cfg(not(target_family = "wasm"))]
fn are_its_own(root: &std::path::Path, skill: &SharedSkill) -> Result<bool> {
    use anyhow::Context as _;

    /// Two devices' clocks may differ by this much.
    const CLOCK_DIFFERENCE: std::time::Duration = std::time::Duration::from_secs(60);

    let file = super::skill_folder(root, &skill.name).join(super::SKILL_FILE_NAME);
    let written = std::fs::metadata(&file)
        .and_then(|metadata| metadata.modified())
        .with_context(|| format!("reading {}", file.display()))?;
    let made = std::time::UNIX_EPOCH + std::time::Duration::from_millis(skill.revision);
    Ok(written + CLOCK_DIFFERENCE >= made)
}

#[cfg(not(target_family = "wasm"))]
fn root(cx: &App) -> std::path::PathBuf {
    crate::app_settings::AppSettingsStore::global(cx)
        .read(cx)
        .shared_skills_folder()
        .clone()
}

#[cfg(target_family = "wasm")]
fn request(
    request: BrowserFilesRequest,
    cx: &App,
) -> futures::future::BoxFuture<'static, Result<Response>> {
    crate::machines::Machines::local(cx)
        .read(cx)
        .request(Request::BrowserFiles(request))
}
