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

/// One of Shared's skills' files, to give a machine.
pub fn read(name: String, cx: &App) -> Task<Result<Vec<SkillFile>>> {
    #[cfg(not(target_family = "wasm"))]
    {
        let folder = super::skill_folder(&root(cx), &name);
        cx.background_spawn(async move { super::read_skill_folder(&folder) })
    }
    #[cfg(target_family = "wasm")]
    {
        let read = request(BrowserFilesRequest::SharedSkill(name), cx);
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

/// Deletes the files a skill of this name had before `skill`, written on another device,
/// replaced it, so its own are fetched. Files written since are its own: a browser keeps
/// Shared's skills in its machine's folder, which may be this one.
#[cfg(not(target_family = "wasm"))]
pub fn delete_earlier(skill: &SharedSkill, cx: &App) -> Task<Result<()>> {
    /// Two devices' clocks may differ by this much.
    const CLOCK_DIFFERENCE: std::time::Duration = std::time::Duration::from_secs(60);

    let root = root(cx);
    let skill = skill.clone();
    cx.background_spawn(async move {
        let file = super::skill_folder(&root, &skill.name).join(super::SKILL_FILE_NAME);
        let Ok(written) = std::fs::metadata(&file).and_then(|metadata| metadata.modified()) else {
            return Ok(());
        };
        let replaced = std::time::UNIX_EPOCH + std::time::Duration::from_millis(skill.revision);
        if written + CLOCK_DIFFERENCE < replaced {
            super::delete_skill(&root, &skill.name)?;
        }
        Ok(())
    })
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
