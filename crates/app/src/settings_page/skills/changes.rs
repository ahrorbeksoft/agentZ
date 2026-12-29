//! Adding a skill from a folder and deleting skills, on a machine or from Shared, after
//! asking, and moving a machine's skill to Shared, with why it failed when it does. Apart
//! from the list that offers them.

use agentz_protocol::skills::SkillFile;
use agentz_protocol::{Request, Response};
use anyhow::Result;
#[cfg(not(target_family = "wasm"))]
use gpui::AppContext as _;
use gpui::{Context, Entity, Task};
use util::ResultExt as _;

use super::super::sharing::MachineScope;
use super::super::{SettingsPage, SettingsPageEvent};
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::MachineId;
use crate::project_switcher::compact_path;
use crate::server_client::ServerClient;
use crate::shared_settings::{self, SharedSection, skill_files};

impl SettingsPage {
    /// Add from Folder…: a folder on this Mac (or the browser's device) with a `SKILL.md`,
    /// copied to the machine, or kept for Shared.
    pub(super) fn add_skill_from_folder(&mut self, cx: &mut Context<Self>) {
        if self.adding_skill.is_some() {
            return;
        }
        let client = self.agents_client(cx);
        let scope = self.lists_view(SharedSection::Skills, cx);
        let store = self.app_settings.clone();
        let picked = pick_skill_folder(cx);
        self.skill_error = None;
        self.adding_skill = Some(cx.spawn(async move |this, cx| {
            let added = match picked.await {
                Ok(Some(files)) => match scope {
                    MachineScope::Machine(_) => {
                        let request = client
                            .read_with(cx, |client, _| client.request(Request::AddSkill(files)));
                        request.await.map(|_| ())
                    }
                    MachineScope::Shared => {
                        let added = cx.update(|cx| skill_files::add(files, cx)).await;
                        added.map(|skill| {
                            store.update(cx, |store, cx| {
                                store.update(|settings| settings.shared.put_skill(skill), cx)
                            })
                        })
                    }
                },
                Ok(None) => Ok(()),
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                this.adding_skill = None;
                if let Err(error) = added {
                    this.skill_error = Some(format!("Couldn't add the skill: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    pub(super) fn confirm_delete_skill(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.lists_view(SharedSection::Skills, cx) == MachineScope::Shared {
            let Some(skill) = self.shared_settings(cx).skills.get(index).cloned() else {
                return;
            };
            let folder = shared_settings::skill_folder(
                self.app_settings.read(cx).shared_skills_folder(),
                &skill.name,
            );
            let page = cx.weak_entity();
            let name = skill.name.clone();
            // A browser keeps Shared's skills on the machine it paired with first.
            let folder = if cfg!(target_family = "wasm") {
                format!(
                    "its shared copy on {}",
                    self.machines.read(cx).label(MachineId::Local, cx)
                )
            } else {
                compact_path(&folder)
            };
            let request =
                ConfirmRequest::delete_shared_skill(&skill.name, &folder, move |_, cx| {
                    let name = name.clone();
                    page.update(cx, |page, cx| page.delete_shared_skill(name, cx))
                        .log_err();
                });
            cx.emit(SettingsPageEvent::Confirm(request));
            return;
        }
        let client = self.agents_client(cx);
        let Some(skill) = client.read(cx).skills().get(index).cloned() else {
            return;
        };
        let folder = skill.path.parent().unwrap_or(&skill.path);
        let folder = match self.agents_machine {
            MachineId::Local => compact_path(folder),
            MachineId::Remote(_) => folder.display().to_string(),
        };
        let page = cx.weak_entity();
        let name = skill.name.clone();
        let request = ConfirmRequest::delete_skill(&skill.name, &folder, move |_, cx| {
            let name = name.clone();
            page.update(cx, |page, cx| page.delete_skill(&client, name, cx))
                .log_err();
        });
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    /// Deletes the skill on the machine it was listed on, to say why if that fails.
    fn delete_skill(
        &mut self,
        client: &Entity<ServerClient>,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.send_skill_request(
            client,
            Request::DeleteSkill(name),
            "Couldn't delete the skill",
            |_| {},
            cx,
        );
    }

    /// Deletes one of Shared's skills, which the machines that use shared settings then delete.
    pub(super) fn delete_shared_skill(&mut self, name: String, cx: &mut Context<Self>) {
        self.skill_error = None;
        let store = self.app_settings.clone();
        let deleted = skill_files::delete(name.clone(), cx);
        cx.spawn(async move |this, cx| {
            let deleted = deleted.await;
            match deleted {
                Ok(()) => store.update(cx, |store, cx| {
                    store.update(|settings| settings.shared.remove_skill(&name), cx)
                }),
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.skill_error =
                            Some(format!("Couldn't delete the skill: {error:#}").into());
                        cx.notify();
                    })
                    .log_err();
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Move to Shared (design/skills-sharing topic 11 A): the skill's files, read from the
    /// machine the page shows, become one of Shared's skills, and the machine's copy the one
    /// Shared gave it, so every other machine that uses shared settings gets it and this one
    /// keeps it as it is.
    pub(super) fn move_skill_to_shared(&mut self, name: String, cx: &mut Context<Self>) {
        let client = self.agents_client(cx);
        let machine = client.read(cx).machine();
        let store = self.app_settings.clone();
        let read = client.read(cx).request(Request::ReadSkill(name));
        self.skill_error = None;
        cx.spawn(async move |this, cx| {
            let files = match read.await {
                Ok(Response::SkillFiles(files)) => Ok(files),
                Ok(response) => Err(anyhow::anyhow!("unexpected response: {response:?}")),
                Err(error) => Err(error),
            };
            let added = match files {
                Ok(files) => cx.update(|cx| skill_files::add(files, cx)).await,
                Err(error) => Err(error),
            };
            match added {
                Ok(skill) => store.update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            let shared = &mut settings.shared;
                            if !shared.sets_own(machine, SharedSection::Skills) {
                                shared
                                    .sharing_mut(machine)
                                    .skills_given
                                    .insert(skill.name.clone(), skill.revision);
                            }
                            shared.put_skill(skill);
                        },
                        cx,
                    )
                }),
                Err(error) => {
                    this.update(cx, |this, cx| {
                        this.skill_error =
                            Some(format!("Couldn't move the skill to Shared: {error:#}").into());
                        cx.notify();
                    })
                    .log_err();
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Sends a change to the machine the skill was listed on, to say why if it fails, after
    /// `done`, which runs once it's answered either way.
    pub(super) fn send_skill_request(
        &mut self,
        client: &Entity<ServerClient>,
        request: Request,
        failure: &'static str,
        done: impl FnOnce(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.skill_error = None;
        let response = client.read(cx).request(request);
        cx.spawn(async move |this, cx| {
            let answered = response.await;
            this.update(cx, |this, cx| {
                done(this);
                if let Err(error) = answered {
                    this.skill_error = Some(format!("{failure}: {error:#}").into());
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }
}

/// The files of a skill's folder the user picks: on this Mac, read as the server takes them;
/// in a browser, on its device. `None` when nothing was picked.
fn pick_skill_folder(cx: &mut Context<SettingsPage>) -> Task<Result<Option<Vec<SkillFile>>>> {
    #[cfg(not(target_family = "wasm"))]
    {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add Skill".into()),
        });
        cx.background_spawn(async move {
            let folder = match paths.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    log::error!("failed to pick a skill's folder: {error:#}");
                    None
                }
            };
            folder
                .map(|folder| shared_settings::read_skill_folder(&folder))
                .transpose()
        })
    }
    #[cfg(target_family = "wasm")]
    {
        use base64::Engine as _;
        let picked = crate::browser_files::pick(crate::browser_files::PickOptions {
            folder: true,
            ..Default::default()
        });
        cx.spawn(async move |_, _| {
            let Some(files) = picked.await? else {
                return Ok(None);
            };
            let mut files: Vec<SkillFile> = files
                .into_iter()
                // A clone's `.git` and Finder's `.DS_Store` aren't part of the skill.
                .filter(|file| {
                    !file
                        .path
                        .split('/')
                        .any(|name| name == ".git" || name == ".DS_Store")
                })
                .map(|file| SkillFile {
                    path: file.path,
                    data: base64::engine::general_purpose::STANDARD.encode(file.bytes),
                    // A browser doesn't say which files may run.
                    executable: false,
                })
                .collect();
            let size: usize = files.iter().map(|file| file.data.len() / 4 * 3).sum();
            anyhow::ensure!(
                size <= agentz_protocol::skills::MAX_FOLDER_SIZE,
                agentz_protocol::skills::FOLDER_TOO_LARGE
            );
            files.sort_by(|a, b| a.path.cmp(&b.path));
            Ok(Some(files))
        })
    }
}
