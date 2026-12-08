//! Adding a skill from a folder and deleting skills, on a machine or from Shared, after
//! asking, with why it failed when it does. Apart from the list that offers them.

use agentz_protocol::Request;
use gpui::{Context, Entity, PathPromptOptions};
use ui::prelude::*;
use util::ResultExt as _;

use super::super::sharing::MachineScope;
use super::super::{SettingsPage, SettingsPageEvent};
use crate::confirm_dialog::ConfirmRequest;
use crate::machines::MachineId;
use crate::project_switcher::compact_path;
use crate::server_client::ServerClient;
use crate::shared_settings::{self, SharedSection, read_skill_folder};

impl SettingsPage {
    /// Add from Folder…: a folder on this Mac with a `SKILL.md`, copied to the machine, or
    /// kept for Shared.
    pub(super) fn add_skill_from_folder(&mut self, cx: &mut Context<Self>) {
        if self.adding_skill.is_some() {
            return;
        }
        let client = self.agents_client(cx);
        let scope = self.lists_view(SharedSection::Skills, cx);
        let store = self.app_settings.clone();
        let root = store.read(cx).shared_skills_folder().clone();
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add Skill".into()),
        });
        self.skill_error = None;
        self.adding_skill = Some(cx.spawn(async move |this, cx| {
            let folder = match paths.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    log::error!("failed to pick a skill's folder: {error:#}");
                    None
                }
            };
            let added = match folder {
                Some(folder) => {
                    let files = cx
                        .background_spawn(async move { read_skill_folder(&folder) })
                        .await;
                    match (files, scope) {
                        (Ok(files), MachineScope::Machine(_)) => {
                            let request = client.read_with(cx, |client, _| {
                                client.request(Request::AddSkill(files))
                            });
                            request.await.map(|_| ())
                        }
                        (Ok(files), MachineScope::Shared) => {
                            let added = cx
                                .background_spawn(async move {
                                    shared_settings::add_skill(&root, &files)
                                })
                                .await;
                            added.map(|skill| {
                                store.update(cx, |store, cx| {
                                    store.update(|settings| settings.shared.put_skill(skill), cx)
                                })
                            })
                        }
                        (Err(error), _) => Err(error),
                    }
                }
                None => Ok(()),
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
            let request = ConfirmRequest::delete_shared_skill(
                &skill.name,
                &compact_path(&folder),
                move |_, cx| {
                    let name = name.clone();
                    page.update(cx, |page, cx| page.delete_shared_skill(name, cx))
                        .log_err();
                },
            );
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
            cx,
        );
    }

    /// Deletes one of Shared's skills, which the machines that use shared settings then delete.
    pub(super) fn delete_shared_skill(&mut self, name: String, cx: &mut Context<Self>) {
        self.skill_error = None;
        let store = self.app_settings.clone();
        let root = store.read(cx).shared_skills_folder().clone();
        cx.spawn(async move |this, cx| {
            let deleted = cx
                .background_spawn({
                    let name = name.clone();
                    async move { shared_settings::delete_skill(&root, &name) }
                })
                .await;
            match deleted {
                Ok(()) => store.update(cx, |store, cx| {
                    store.update(
                        |settings| settings.shared.skills.retain(|skill| skill.name != name),
                        cx,
                    )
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

    /// Sends a change to the machine the skill was listed on, to say why if it fails.
    pub(super) fn send_skill_request(
        &mut self,
        client: &Entity<ServerClient>,
        request: Request,
        failure: &'static str,
        cx: &mut Context<Self>,
    ) {
        self.skill_error = None;
        let response = client.read(cx).request(request);
        cx.spawn(async move |this, cx| {
            let Err(error) = response.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.skill_error = Some(format!("{failure}: {error:#}").into());
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }
}
