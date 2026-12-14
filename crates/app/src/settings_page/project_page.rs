//! Settings › a project's page: its name and icon, the copy on each machine its machine picker
//! moves between, its checkouts (worktrees and pastures) with Remove, its design defaults and how
//! it's grouped. Apart from the other pages because a project's copies and checkouts have their
//! own helpers.

use std::path::PathBuf;
use std::rc::Rc;

use agentz_protocol::workspace::WorkspaceRemoval;
use gpui::{AnyElement, App, Context, Entity, PromptLevel, Window};
use projects::{Project, ProjectIcon, Workspace};
use text_input::TextInput;
use ui::{ContextMenu, DropdownMenu, IconPosition, Switch, prelude::*};
use util::ResultExt as _;

use super::header::PageHeader;
use super::rows::{on_page, render_row, render_section, render_section_with_note};
use super::search::wrap_section;
use super::{Section, SettingsPage, SettingsPageEvent};
use crate::machines::{GroupKey, MachineId, Machines, ProjectGroupingMode, ProjectKey};
use crate::project_icon_picker::{ProjectIconPicker, ProjectImagePicker};
use crate::project_info::{render_project_icon, workspace_icon};
use crate::project_store::ProjectStore;
use crate::project_switcher::compact_path;
use crate::settings_page::rows::SettingsSelect as _;

impl SettingsPage {
    pub(super) fn project(&self, key: ProjectKey, cx: &App) -> Option<Project> {
        self.machines
            .read(cx)
            .projects(key.machine, cx)?
            .read(cx)
            .project(key.project)
            .cloned()
    }

    /// The project and the checkouts combined with it, which share its name and icon.
    pub(super) fn group_members(&self, key: ProjectKey, cx: &App) -> Vec<(ProjectKey, Project)> {
        match self
            .machines
            .read(cx)
            .group_of(key.machine, key.project, cx)
        {
            Some(group) => group
                .members
                .into_iter()
                .map(|(machine, project)| {
                    (
                        ProjectKey {
                            machine,
                            project: project.id,
                        },
                        project,
                    )
                })
                .collect(),
            None => self
                .project(key, cx)
                .map(|project| (key, project))
                .into_iter()
                .collect(),
        }
    }

    /// The name the projects list shows for the project the copy is in.
    fn project_name(&self, key: ProjectKey, cx: &App) -> SharedString {
        self.machines
            .read(cx)
            .group_of(key.machine, key.project, cx)
            .map(|group| group.name())
            .or_else(|| self.project(key, cx).map(|project| project.name()))
            .unwrap_or_default()
    }

    pub(super) fn copy_keys(&self, key: ProjectKey, cx: &App) -> Vec<ProjectKey> {
        self.group_members(key, cx)
            .into_iter()
            .map(|(copy, _)| copy)
            .collect()
    }

    /// The copy whose name and icon stand for the whole project, as in the sidebar: This
    /// Mac's first. The shared sections show it whichever copy is chosen.
    pub(super) fn shared_copy(&self, key: ProjectKey, cx: &App) -> Option<(ProjectKey, Project)> {
        self.group_members(key, cx).into_iter().next()
    }

    /// Shows another copy of the open project. Its name and icon are the project's, so the
    /// shared sections' inputs stay as they are.
    pub(super) fn show_copy(&mut self, key: ProjectKey, cx: &mut Context<Self>) {
        if self.section != Section::Project(key) {
            self.scroll_content_to_top();
        }
        self.section = Section::Project(key);
        self.project_copies = self.copy_keys(key, cx);
        self.load_project_skills(key, cx);
        cx.notify();
    }

    /// Gives the project's group the icon. An image inside the project is in every copy; one
    /// outside it was picked on this Mac, so only this Mac's checkouts take it.
    pub(super) fn set_group_icon(&self, key: ProjectKey, icon: Option<ProjectIcon>, cx: &mut App) {
        let is_outside = matches!(&icon, Some(ProjectIcon::Image { path }) if path.is_absolute());
        for (member, project) in self.group_members(key, cx) {
            if project.icon == icon || (is_outside && member.machine != MachineId::Local) {
                continue;
            }
            if let Some(store) = self.machines.read(cx).projects(member.machine, cx) {
                let icon = icon.clone();
                store.update(cx, |store, cx| {
                    store.set_project_icon(member.project, icon, cx)
                });
            }
        }
    }

    /// t3code's Choose icon: an icon, an emoji or a monogram for the whole project.
    fn open_icon_picker(&mut self, key: ProjectKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, project)) = self.shared_copy(key, cx) else {
            return;
        };
        let page = cx.weak_entity();
        let name = self.project_name(key, cx);
        let picker = cx.new(|cx| {
            ProjectIconPicker::new(
                project.icon.as_ref(),
                &name,
                move |icon, _, cx| {
                    page.update(cx, |page, cx| page.set_group_icon(key, Some(icon), cx))
                        .log_err();
                },
                window,
                cx,
            )
        });
        cx.emit(SettingsPageEvent::ChooseIcon(picker));
    }

    /// t3code's Choose file: an image file in the project, as its machine lists them, or, for
    /// this Mac's copies, any file.
    fn open_image_picker(&mut self, key: ProjectKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some((shared_key, _)) = self.shared_copy(key, cx) else {
            return;
        };
        let Some(client) = self.machines.read(cx).client(shared_key.machine, cx) else {
            return;
        };
        // A browser picks one of its own files, which the project's machine then keeps.
        let has_local_copy = cfg!(target_family = "wasm")
            || self
                .group_members(key, cx)
                .iter()
                .any(|(copy, _)| copy.machine == MachineId::Local);
        let page = cx.weak_entity();
        let on_pick_external = has_local_copy.then(|| {
            let page = page.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                page.update(cx, |page, cx| page.choose_icon_file(key, cx))
                    .log_err();
            }) as Rc<dyn Fn(&mut Window, &mut App)>
        });
        let name = self.project_name(key, cx);
        let picker = cx.new(|cx| {
            ProjectImagePicker::new(
                &client,
                shared_key.project,
                name,
                move |path, _, cx| {
                    page.update(cx, |page, cx| {
                        page.set_group_icon(key, Some(ProjectIcon::Image { path }), cx)
                    })
                    .log_err();
                },
                on_pick_external,
                window,
                cx,
            )
        });
        cx.emit(SettingsPageEvent::ChooseIconFile(picker));
    }

    /// Picks a picture on the browser's device for the project's icon, and has the project's
    /// machine keep it (`BrowserFilesRequest::ImportProjectIcon`), as the desktop app names a
    /// file of its own.
    #[cfg(target_family = "wasm")]
    fn choose_icon_file(&mut self, key: ProjectKey, cx: &mut Context<Self>) {
        use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
        use agentz_protocol::{Request, Response};
        use base64::Engine as _;

        let Some(client) = self.machines.read(cx).client(key.machine, cx) else {
            return;
        };
        let picked = crate::browser_files::pick(crate::browser_files::PickOptions {
            accept: Some("image/*"),
            multiple: false,
            folder: false,
        });
        cx.spawn(async move |this, cx| {
            let Some(file) = picked.await?.and_then(|files| files.into_iter().next()) else {
                return anyhow::Ok(());
            };
            let request = Request::BrowserFiles(BrowserFilesRequest::ImportProjectIcon {
                name: file.path,
                data: base64::engine::general_purpose::STANDARD.encode(&file.bytes),
            });
            let saved = client.read_with(cx, |client, _| client.request(request));
            let path = match saved.await? {
                Response::BrowserFiles(BrowserFilesResponse::Saved(path)) => path,
                response => anyhow::bail!("unexpected response: {response:?}"),
            };
            this.update(cx, |this, cx| {
                this.set_group_icon(key, Some(ProjectIcon::Image { path }), cx)
            })?;
            Ok(())
        })
        .detach_and_log_err(cx);
    }

    /// Picks any file on this Mac for the project's icon.
    #[cfg(not(target_family = "wasm"))]
    fn choose_icon_file(&mut self, key: ProjectKey, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use as Icon".into()),
        });
        cx.spawn(async move |this, cx| {
            let path = match paths.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    log::error!("failed to pick an icon file: {error:#}");
                    None
                }
            };
            if let Some(path) = path {
                this.update(cx, |this, cx| {
                    this.set_group_icon(key, Some(ProjectIcon::Image { path }), cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// Removes the copy, the project's only one or one of several: the other machines keep
    /// theirs.
    fn confirm_remove_project(
        &mut self,
        key: ProjectKey,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.machines.read(cx).projects(key.machine, cx) else {
            return;
        };
        let (title, detail) = if self.group_members(key, cx).len() > 1 {
            (
                format!(
                    "Remove “{name}” from {}?",
                    self.machines.read(cx).label(key.machine, cx)
                ),
                "Its threads there are removed too. Nothing on disk is touched.",
            )
        } else {
            (
                format!("Remove “{name}” from agentZ?"),
                "Its threads are removed too. Nothing on disk is touched.",
            )
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(detail),
            &["Remove", "Cancel"],
            cx,
        );
        cx.spawn(async move |_, cx| {
            if answer.await == Ok(0) {
                store.update(cx, |store, cx| store.remove_project(key.project, cx));
            }
        })
        .detach();
    }

    /// Asks first, then asks again when the server finds work that removing would lose.
    fn confirm_remove_workspace(
        &mut self,
        workspace: &Workspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.project_store(cx) else {
            return;
        };
        let kind = workspace.kind.label().to_lowercase();
        let thread_count = store.read(cx).threads_in_folder(&workspace.path).len();
        let detail = match thread_count {
            0 => "Its folder is deleted from disk.".to_string(),
            1 => "Its folder is deleted from disk. 1 thread works there and stops.".to_string(),
            count => {
                format!("Its folder is deleted from disk. {count} threads work there and stop.")
            }
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Remove the {kind} at {}?", compact_path(&workspace.path)),
            Some(&detail),
            &["Remove", "Cancel"],
            cx,
        );
        let path = workspace.path.clone();
        cx.spawn_in(window, async move |_, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let removal = remove_workspace(&store, path.clone(), false, cx).await;
            let failure = match removal {
                Ok(WorkspaceRemoval::NeedsConfirmation(reason)) => {
                    let answer = cx.update(|window, cx| {
                        window.prompt(
                            PromptLevel::Warning,
                            &format!("Remove the {kind} anyway?"),
                            Some(&reason),
                            &["Remove Anyway", "Cancel"],
                            cx,
                        )
                    });
                    let Ok(answer) = answer else {
                        return;
                    };
                    if answer.await != Ok(0) {
                        return;
                    }
                    remove_workspace(&store, path, true, cx).await.err()
                }
                Ok(_) => None,
                Err(error) => Some(error),
            };
            if let Some(error) = failure {
                let answer = cx.update(|window, cx| {
                    window.prompt(
                        PromptLevel::Critical,
                        &format!("Couldn't remove the {kind}"),
                        Some(&format!("{error:#}")),
                        &["OK"],
                        cx,
                    )
                });
                if let Ok(answer) = answer {
                    answer.await.ok();
                }
            }
        })
        .detach();
    }

    /// Project Settings › Checkouts: the project's worktrees and pastures, each with its branch,
    /// folder and threads, and a way to remove it.
    fn render_checkouts(
        &self,
        machine: MachineId,
        project: &Project,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(store) = self.machines.read(cx).projects(machine, cx) else {
            return div().into_any_element();
        };
        let mut rows: Vec<AnyElement> = project
            .workspaces
            .iter()
            .enumerate()
            .map(|(index, workspace)| {
                let branch = store
                    .read(cx)
                    .git_head(&workspace.path)
                    .map(|head| head.branch.clone())
                    .or_else(|| workspace.branch.clone())
                    .unwrap_or_else(|| "No branch".to_string());
                let thread_count = store.read(cx).threads_in_folder(&workspace.path).len();
                let mut description = format!(
                    "{} · {}",
                    workspace.kind.label(),
                    compact_path(&workspace.path)
                );
                match thread_count {
                    0 => {}
                    1 => description.push_str(" · 1 thread"),
                    count => description.push_str(&format!(" · {count} threads")),
                }
                let workspace = workspace.clone();
                h_flex()
                    .px_4()
                    .py_3()
                    .gap_3()
                    .child(
                        Icon::new(workspace_icon(workspace.kind))
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(Label::new(branch).truncate())
                            .child(
                                Label::new(description)
                                    .size(LabelSize::Small)
                                    .color(Color::Muted)
                                    .truncate_middle(),
                            ),
                    )
                    .child(
                        Button::new(("remove-workspace", index), "Remove…")
                            .style(ButtonStyle::Outlined)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_remove_workspace(&workspace, window, cx)
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        if rows.is_empty() {
            rows.push(
                div()
                    .px_4()
                    .py_3()
                    .child(
                        Label::new(
                            "No worktrees or pastures yet. New Thread offers them for git \
                             repositories, and agents can make them too.",
                        )
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                    )
                    .into_any_element(),
            );
        }
        render_section("Checkouts", rows, cx)
    }

    /// The project's name, and the machine picker while it has more than one copy (the
    /// Agents and Usage pages' dropdown, with New Thread's labels).
    pub(super) fn project_header(
        &self,
        key: ProjectKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PageHeader {
        let copies = self.group_members(key, cx);
        let name = self.project_name(key, cx);
        let picker = (copies.len() > 1).then(|| {
            let machines = self.machines.read(cx);
            let rows: Vec<(ProjectKey, IconName, SharedString)> = copies
                .iter()
                .map(|(copy, _)| {
                    (
                        *copy,
                        machines.machine_icon(copy.machine, cx),
                        copy_label(*copy, &copies, cx),
                    )
                })
                .collect();
            let icon = machines.machine_icon(key.machine, cx);
            let page = cx.weak_entity();
            // Custom entries, since a toggleable entry's icon takes the check's place.
            let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
                for (copy, icon, label) in rows {
                    menu = menu.custom_entry(
                        move |_, _| {
                            h_flex()
                                .w_full()
                                .gap_1p5()
                                .debug_selector(move || {
                                    format!(
                                        "project-copy-option-{}-{}",
                                        copy.machine.slug(),
                                        copy.project.0
                                    )
                                })
                                .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                                .child(Label::new(label.clone()))
                                .child(div().flex_1().min_w(px(16.)))
                                .when(copy == key, |row| {
                                    row.child(
                                        Icon::new(IconName::Check)
                                            .size(IconSize::Small)
                                            .color(Color::Accent),
                                    )
                                })
                                .into_any_element()
                        },
                        on_page(&page, move |page, _, cx| page.show_copy(copy, cx)),
                    );
                }
                menu
            });
            let trigger = h_flex()
                .gap_1p5()
                .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
                .child(Label::new(copy_label(key, &copies, cx)))
                .into_any_element();
            div().debug_selector(|| "project-copy-picker".into()).child(
                DropdownMenu::new_with_element("project-copy", trigger, menu).settings_select(),
            )
        });
        PageHeader::new(name).actions(picker.map(IntoElement::into_any_element))
    }

    /// The project's own sections, from the copy that stands for it, then the chosen copy's:
    /// its folder and grouping under its machine's name, its checkouts, and removing it.
    pub(super) fn render_project(
        &self,
        key: ProjectKey,
        project: Project,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let colors = cx.theme().colors().clone();
        let copies = self.group_members(key, cx);
        let (shared_key, shared) = copies
            .first()
            .cloned()
            .unwrap_or_else(|| (key, project.clone()));
        // t3code's descriptions.
        let icon_description: SharedString = match &shared.icon {
            None => "Automatic: the project's favicon, or a monogram.".into(),
            Some(ProjectIcon::Icon { name, color }) => format!("{name} · {color}").into(),
            Some(ProjectIcon::Emoji { emoji }) => emoji.clone().into(),
            Some(ProjectIcon::Monogram { text, color }) => format!("{text} · {color}").into(),
            Some(ProjectIcon::Image { path }) => path.display().to_string().into(),
        };
        let has_icon = copies.iter().any(|(_, copy)| copy.icon.is_some());
        let input_box = |input: Entity<TextInput>, width: Pixels| {
            div()
                .w(width)
                .h(px(28.))
                .px_2()
                .flex()
                .items_center()
                .rounded_md()
                .border_1()
                .border_color(colors.border)
                .bg(colors.editor_background)
                .child(input)
        };
        let icon_controls = h_flex()
            .gap_2()
            .child(
                div()
                    .debug_selector(|| "project-icon".into())
                    .child(render_project_icon(
                        shared_key.machine,
                        &shared,
                        px(24.),
                        cx,
                    )),
            )
            .child(
                div().debug_selector(|| "choose-icon".into()).child(
                    Button::new("choose-icon", "Choose icon")
                        .style(ButtonStyle::Outlined)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_icon_picker(shared_key, window, cx)
                        })),
                ),
            )
            .child(
                div().debug_selector(|| "choose-icon-file".into()).child(
                    Button::new("choose-icon-file", "Choose file")
                        .style(ButtonStyle::Outlined)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_image_picker(shared_key, window, cx)
                        })),
                ),
            )
            .when(has_icon, |this| {
                this.child(
                    div().debug_selector(|| "reset-icon".into()).child(
                        Button::new("reset-icon", "Reset")
                            .style(ButtonStyle::Subtle)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_group_icon(shared_key, None, cx)
                            })),
                    ),
                )
            });
        let machine_label = self.machines.read(cx).label(key.machine, cx);
        let mut copy_rows = vec![render_row(
            "Folder",
            project.path.display().to_string(),
            div().into_any_element(),
            cx,
        )];
        copy_rows.extend(self.render_grouping(key, &project, window, cx));
        let is_combined = copies.len() > 1;
        let name = self.project_name(key, cx);
        let remove_button = div()
            .debug_selector(|| "remove-project".into())
            .child(
                Button::new(
                    "remove-project",
                    if is_combined {
                        "Remove…"
                    } else {
                        "Remove Project"
                    },
                )
                .style(ButtonStyle::Outlined)
                .color(Color::Error)
                .start_icon(
                    Icon::new(IconName::Trash)
                        .size(IconSize::Small)
                        .color(Color::Error),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.confirm_remove_project(key, name.clone(), window, cx)
                })),
            )
            .into_any_element();
        let remove_row = if is_combined {
            render_row(
                format!("Remove from {machine_label}"),
                format!(
                    "Removes this copy and its threads from agentZ. {} Files on disk are not \
                     touched.",
                    kept_copies(key, &copies, cx)
                ),
                remove_button,
                cx,
            )
        } else {
            render_row(
                "Remove project",
                "Removes the project and its threads from agentZ. Files on disk are not touched.",
                remove_button,
                cx,
            )
        };
        vec![render_section(
            "Project",
            vec![
                render_row(
                    "Name",
                    "Shown in the sidebar and thread lists. Leave it empty for the folder name.",
                    input_box(self.name_input.clone(), px(256.)).into_any_element(),
                    cx,
                ),
                render_row(
                    "Project icon",
                    icon_description,
                    icon_controls.into_any_element(),
                    cx,
                ),
            ],
            cx,
        )]
        .into_iter()
        .chain(render_repository(&project, cx))
        .chain([self.render_project_skills(key, &project, cx)])
        .chain([
            wrap_section(render_section(machine_label, copy_rows, cx), |section| {
                div()
                    .debug_selector(move || {
                        format!("project-copy-{}-{}", key.machine.slug(), key.project.0)
                    })
                    .child(section)
                    .into_any_element()
            }),
            self.render_checkouts(key.machine, &project, cx),
            self.render_project_design_defaults(key, cx),
            render_section("Danger", vec![remove_row], cx),
        ])
        .collect()
    }

    /// A project's design defaults (`design/artifacts-2`, topic 21 B): Settings › Artifacts' at
    /// first, or its own once "Use Artifacts defaults" is off, for every copy of it.
    fn render_project_design_defaults(
        &self,
        key: ProjectKey,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let group = self
            .machines
            .read(cx)
            .group_of(key.machine, key.project, cx)
            .map_or_else(|| GroupKey::of_project(key), |group| group.key);
        let settings = self.app_settings.read(cx).settings();
        let general = settings.design_defaults;
        let has_own = settings.project_design_defaults.contains_key(&group);
        let app_settings = self.app_settings.clone();
        let use_general = {
            let group = group.clone();
            Switch::new("project-design-use-general", (!has_own).into()).on_click(
                move |state, _, cx| {
                    let use_general = *state == ToggleState::Selected;
                    let group = group.clone();
                    app_settings.update(cx, |store, cx| {
                        store.update(
                            |settings| {
                                if use_general {
                                    settings.project_design_defaults.remove(&group);
                                } else {
                                    settings.project_design_defaults.insert(group, general);
                                }
                            },
                            cx,
                        )
                    })
                },
            )
        };
        let mut rows = vec![render_row(
            "Use Artifacts defaults",
            general.summary(),
            div()
                .debug_selector(|| "project-design-use-general".to_string())
                .child(use_general)
                .into_any_element(),
            cx,
        )];
        if !has_own {
            return render_section("Design defaults", rows, cx);
        }
        rows.extend(self.render_design_default_rows(Some(group), cx));
        let name = self.project_name(key, cx);
        render_section_with_note(
            "Design defaults",
            rows,
            format!("For {name}'s threads, in place of the Artifacts defaults."),
            cx,
        )
    }

    /// Whether the copy combines with the repository's other checkouts, which is saved for
    /// this copy only.
    fn render_grouping(
        &self,
        key: ProjectKey,
        project: &Project,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        project.repository.as_ref()?;
        let settings = self.app_settings.read(cx).settings();
        let default = settings.project_grouping;
        let physical = GroupKey::of_project(key);
        let current = settings.project_grouping_overrides.get(&physical).copied();
        let app_settings = self.app_settings.clone();
        let menu = ContextMenu::build(window, cx, move |mut menu, _, _| {
            let choices = std::iter::once(None).chain(ProjectGroupingMode::ALL.map(Some));
            for choice in choices {
                let label: SharedString = match choice {
                    None => format!("Default ({})", default.label()).into(),
                    Some(mode) => mode.label().into(),
                };
                let app_settings = app_settings.clone();
                let physical = physical.clone();
                menu = menu.toggleable_entry(
                    label,
                    current == choice,
                    IconPosition::End,
                    None,
                    move |_, cx| {
                        app_settings.update(cx, |store, cx| {
                            store.update(
                                |settings| {
                                    let overrides = &mut settings.project_grouping_overrides;
                                    match choice {
                                        Some(mode) => {
                                            overrides.insert(physical.clone(), mode);
                                        }
                                        None => {
                                            overrides.remove(&physical);
                                        }
                                    }
                                },
                                cx,
                            )
                        })
                    },
                );
            }
            menu
        });
        let mode = current.unwrap_or(default);
        let dropdown_label: SharedString = match current {
            Some(mode) => mode.label().into(),
            None => "Default".into(),
        };
        Some(render_row(
            "Grouping",
            mode.description(),
            DropdownMenu::new("project-grouping-override", dropdown_label, menu)
                .settings_select()
                .into_any_element(),
            cx,
        ))
    }
}

/// The repository the project's checkouts belong to.
fn render_repository(project: &Project, cx: &App) -> Option<AnyElement> {
    let repository = project.repository.as_ref()?;
    let name = repository
        .display_name
        .clone()
        .unwrap_or_else(|| repository.canonical_key.clone());
    Some(render_section(
        "Repository",
        vec![render_row(
            "Repository",
            format!(
                "{name} · {} {}",
                repository.remote_name, repository.remote_url
            ),
            div().into_any_element(),
            cx,
        )],
        cx,
    ))
}

/// The copy's machine in the project's machine picker, and its folder too while the project
/// has another copy there, as New Thread's machine menu tells them apart.
pub(super) fn copy_label(
    copy: ProjectKey,
    copies: &[(ProjectKey, Project)],
    cx: &App,
) -> SharedString {
    let label = Machines::global(cx).read(cx).label(copy.machine, cx);
    let shares_machine = copies
        .iter()
        .any(|(other, _)| *other != copy && other.machine == copy.machine);
    let path = copies
        .iter()
        .find(|(other, _)| *other == copy)
        .map(|(_, project)| &project.path);
    match path {
        Some(path) if shares_machine => {
            let folder = match copy.machine {
                MachineId::Local => compact_path(path),
                MachineId::Remote(_) => path.display().to_string(),
            };
            format!("{label} · {folder}").into()
        }
        _ => label,
    }
}

/// Who keeps the project once the copy is removed, for Remove's description.
pub(super) fn kept_copies(copy: ProjectKey, copies: &[(ProjectKey, Project)], cx: &App) -> String {
    let others: Vec<MachineId> = copies
        .iter()
        .map(|(other, _)| *other)
        .filter(|other| *other != copy)
        .map(|other| other.machine)
        .collect();
    if others == [copy.machine] {
        return "The other copy stays.".to_string();
    }
    if others.contains(&copy.machine) {
        return "The other copies stay.".to_string();
    }
    match others.as_slice() {
        [machine] => format!(
            "{} keeps its copy.",
            Machines::global(cx).read(cx).label(*machine, cx)
        ),
        [machine, rest @ ..] if rest.iter().all(|other| other == machine) => format!(
            "{} keeps its copies.",
            Machines::global(cx).read(cx).label(*machine, cx)
        ),
        _ => "Other machines keep theirs.".to_string(),
    }
}

/// The copy to show once `removed` is gone: the next of the project's copies still there, else
/// the one before it.
pub(super) fn next_copy(
    copies: &[ProjectKey],
    removed: ProjectKey,
    exists: impl Fn(ProjectKey) -> bool,
) -> Option<ProjectKey> {
    let index = copies.iter().position(|copy| *copy == removed)?;
    copies[index + 1..]
        .iter()
        .chain(copies[..index].iter().rev())
        .copied()
        .find(|copy| exists(*copy))
}

pub(crate) async fn remove_workspace(
    store: &Entity<ProjectStore>,
    path: PathBuf,
    force: bool,
    cx: &mut gpui::AsyncWindowContext,
) -> anyhow::Result<WorkspaceRemoval> {
    store
        .read_with(cx, |store, cx| store.remove_workspace(path, force, cx))
        .await
}
