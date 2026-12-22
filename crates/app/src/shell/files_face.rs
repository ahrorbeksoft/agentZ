//! The sidebar as files (`design/small-and-wide`, topic 20 A), in Workspace mode: the tree of
//! the checkout the thread in focus works in, or of a project picked in its row. A file opens
//! in a pane, and the one in focus is marked.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::FilesOf;
use gpui::{AnyElement, App, Context, Entity, Focusable as _, Subscription, Window};
use projects::{ProjectId, project_at};
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use super::Shell;
use crate::BrowseFiles;
use crate::app_settings::{AppSettingsStore, is_sidebar_hidden};
use crate::file_explorer::{FileExplorer, FileExplorerEvent};
use crate::machines::{MachineId, ProjectKey, ThreadKey};
use crate::project_info::render_project_icon;
use crate::spaces_view::PaneItem;

/// How many folders keep their tree as it was left.
const KEPT_EXPLORERS: usize = 5;

/// The folder whose files show.
#[derive(Clone, Debug, PartialEq)]
struct FilesPlace {
    machine: MachineId,
    folder: PathBuf,
}

struct KeptExplorer {
    place: FilesPlace,
    explorer: Entity<FileExplorer>,
    _events: Subscription,
}

#[derive(Default)]
pub(super) struct FilesFace {
    is_shown: bool,
    place: Option<FilesPlace>,
    /// The thread whose checkout it last followed, and when its turn had ended then: the files
    /// are listed again after each.
    followed: Option<(ThreadKey, Option<SystemTime>)>,
    /// The file in focus it was opened to.
    revealed: Option<PathBuf>,
    /// The folders shown, the last one last.
    explorers: Vec<KeptExplorer>,
}

impl Shell {
    pub(super) fn shows_files_face(&self, cx: &App) -> bool {
        self.files_face.is_shown && self.in_workspace(cx)
    }

    pub(super) fn show_threads_face(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.files_face.is_shown = false;
        self.reveal_sidebar(window, cx);
    }

    /// Turns the sidebar to the files, for the user to look in or type in.
    pub(super) fn show_files_face(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.files_face.is_shown = true;
        self.reveal_sidebar(window, cx);
        self.follow_files(cx);
        self.open_explorer(window, cx);
        if let Some(kept) = self.files_face.explorers.last() {
            kept.explorer.update(cx, |explorer, cx| explorer.reload(cx));
            window.focus(&kept.explorer.read(cx).focus_handle(cx), cx);
        }
    }

    pub(super) fn browse_files(
        &mut self,
        _: &BrowseFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_files_face(window, cx);
    }

    /// The sidebar comes back if it's hidden, over the panes in a window too narrow for it.
    fn reveal_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) {
        if crate::responsive::sidebar_is_drawer(window) {
            self.tablet_drawer_open = true;
        } else if is_sidebar_hidden(cx) {
            AppSettingsStore::global(cx).update(cx, |store, cx| {
                store.update(|settings| settings.is_sidebar_hidden = false, cx)
            });
        }
        cx.notify();
    }

    /// Before drawing: the files of the thread in focus, with the file in focus marked.
    pub(super) fn prepare_files_face(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_files_face(cx) {
            return;
        }
        self.follow_files(cx);
        self.open_explorer(window, cx);
    }

    /// Goes to another folder only as another thread gets the focus: a project picked stays
    /// until then, and a chat, a terminal or an empty pane leave the files there are.
    fn follow_files(&mut self, cx: &mut Context<Self>) {
        let focused = self
            .spaces_view
            .read(cx)
            .focused_thread(cx)
            .and_then(|key| {
                let store = self.machines.read(cx).projects(key.machine, cx)?;
                let store = store.read(cx);
                let thread = store
                    .thread(key.thread)
                    .filter(|thread| !thread.is_chat())?;
                Some((key, thread.completed_at, store.thread_folder(key.thread)?))
            });
        if let Some((thread, completed_at, folder)) = focused {
            let before = self.files_face.followed.replace((thread, completed_at));
            match before {
                Some((followed, turn)) if followed == thread => {
                    if turn != completed_at
                        && let Some(kept) = self.files_face.explorers.last()
                    {
                        // Its agent may have made files, or removed some.
                        let explorer = kept.explorer.clone();
                        explorer.update(cx, |explorer, cx| explorer.reload(cx));
                    }
                }
                _ => {
                    self.files_face.place = Some(FilesPlace {
                        machine: thread.machine,
                        folder,
                    })
                }
            }
        }
        if self.files_face.place.is_none() {
            self.files_face.place = self.first_files_place(cx);
        }
    }

    /// With no thread in focus yet: the project New Thread goes to, else the workspace's
    /// folder.
    fn first_files_place(&self, cx: &App) -> Option<FilesPlace> {
        let project = self
            .latest_project(cx)
            .filter(|project| project.project != ProjectId::CHATS)
            .and_then(|project| self.place_of_project(project, cx));
        project.or_else(|| {
            let (machine, space) = self.spaces_view.read(cx).space_on_screen(cx)?;
            Some(FilesPlace {
                machine,
                folder: space.current_folder().to_path_buf(),
            })
        })
    }

    fn place_of_project(&self, key: ProjectKey, cx: &App) -> Option<FilesPlace> {
        let store = self.machines.read(cx).projects(key.machine, cx)?;
        let folder = store.read(cx).project(key.project)?.path.clone();
        Some(FilesPlace {
            machine: key.machine,
            folder,
        })
    }

    /// Has the place's explorer last among those kept, opened to the file in focus.
    fn open_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.files_face.place.clone() else {
            return;
        };
        let explorers = &mut self.files_face.explorers;
        let is_shown = explorers.last().is_some_and(|kept| kept.place == place);
        if !is_shown {
            self.files_face.revealed = None;
            if let Some(index) = explorers.iter().position(|kept| kept.place == place) {
                let kept = explorers.remove(index);
                kept.explorer.update(cx, |explorer, cx| explorer.reload(cx));
                explorers.push(kept);
            } else {
                let Some(client) = self.machines.read(cx).client(place.machine, cx) else {
                    return;
                };
                let shell = cx.entity().downgrade();
                let explorer = cx.new(|cx| {
                    FileExplorer::new(client, FilesOf::Folder(place.folder.clone()), cx).in_sidebar(
                        Rc::new(move |_, cx| {
                            shell
                                .update(cx, |shell, cx| shell.render_files_project(cx))
                                .log_err()
                                .unwrap_or_else(|| gpui::Empty.into_any_element())
                        }),
                        cx,
                    )
                });
                let events = cx.subscribe_in(
                    &explorer,
                    window,
                    |this, _, event: &FileExplorerEvent, window, cx| match event {
                        FileExplorerEvent::Open(path) => this.open_browsed_file(path, window, cx),
                        FileExplorerEvent::Back => {
                            this.tablet_drawer_open = false;
                            this.focus_main(window, cx);
                        }
                    },
                );
                explorers.push(KeptExplorer {
                    place,
                    explorer,
                    _events: events,
                });
                if explorers.len() > KEPT_EXPLORERS {
                    explorers.remove(0);
                }
            }
        }
        let machine = self.files_face.place.as_ref().map(|place| place.machine);
        let file = match self.spaces_view.read(cx).focused_item(cx) {
            Some(PaneItem::File {
                machine: on, path, ..
            }) if Some(on) == machine => Some(path),
            _ => None,
        };
        if self.files_face.revealed != file {
            self.files_face.revealed = file.clone();
            if let Some(kept) = self.files_face.explorers.last() {
                kept.explorer
                    .update(cx, |explorer, cx| explorer.set_open_file(file, cx));
            }
        }
    }

    fn open_browsed_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.files_face.place.clone() else {
            return;
        };
        // Its lines go to the thread at work in that folder.
        let thread = self
            .files_face
            .followed
            .map(|(thread, _)| thread)
            .filter(|key| {
                key.machine == place.machine
                    && self
                        .machines
                        .read(cx)
                        .projects(key.machine, cx)
                        .and_then(|store| store.read(cx).thread_folder(key.thread))
                        .is_some_and(|folder| folder == place.folder)
            });
        self.tablet_drawer_open = false;
        let item = PaneItem::file(place.machine, thread.map(|key| key.thread), path);
        self.spaces_view
            .update(cx, |view, cx| view.open_item(item, window, cx));
    }

    pub(super) fn render_files_face(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.shows_files_face(cx) {
            return None;
        }
        let colors = cx.theme().colors();
        Some(
            div()
                .debug_selector(|| "files-face".into())
                .size_full()
                .border_r_1()
                .border_color(colors.border)
                .bg(colors.panel_background)
                .children(
                    self.files_face
                        .explorers
                        .last()
                        .map(|kept| kept.explorer.clone()),
                )
                .into_any_element(),
        )
    }

    /// Whose files they are, which picks another project's.
    fn render_files_project(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(place) = &self.files_face.place else {
            return gpui::Empty.into_any_element();
        };
        let machines = self.machines.read(cx);
        let project = machines
            .projects(place.machine, cx)
            .and_then(|store| project_at(store.read(cx).projects(), &place.folder).cloned());
        let (icon, name) = match &project {
            Some(project) => (
                render_project_icon(place.machine, project, px(16.), cx),
                machines.project_label(place.machine, project, cx),
            ),
            None => (
                Icon::new(IconName::Folder)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                place
                    .folder
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| place.folder.display().to_string())
                    .into(),
            ),
        };
        let folder = match machines.has_remotes() {
            true => format!(
                "{} · {}",
                machines.label(place.machine, cx),
                place.folder.display()
            ),
            false => place.folder.display().to_string(),
        };
        let shell = cx.entity().downgrade();
        let trigger = ui::ButtonLike::new("files-project").child(
            h_flex()
                .min_w_0()
                .gap_2()
                .child(icon)
                .child(Label::new(name).truncate())
                .child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
        );
        h_flex()
            .debug_selector(|| "files-project".into())
            .flex_none()
            .h(px(32.))
            .px_1()
            .child(
                PopoverMenu::new("files-project-menu")
                    .trigger_with_tooltip(trigger, Tooltip::text(folder))
                    .menu(move |window, cx| {
                        let shell = shell.upgrade()?;
                        let machines = shell.read(cx).machines.clone();
                        let machines = machines.read(cx);
                        let projects: Vec<_> = machines
                            .project_groups(cx)
                            .into_iter()
                            .filter_map(|group| {
                                let target = machines.new_thread_member(&group, cx)?;
                                Some((group, target))
                            })
                            .collect();
                        let shell = shell.downgrade();
                        Some(ContextMenu::build(window, cx, move |mut menu, _, _| {
                            for (group, target) in projects {
                                let shell = shell.clone();
                                menu = menu.custom_entry(
                                    move |_, cx| {
                                        h_flex()
                                            .gap_2()
                                            .children(group.primary().map(|(machine, project)| {
                                                render_project_icon(machine, project, px(16.), cx)
                                            }))
                                            .child(Label::new(group.name()))
                                            .into_any_element()
                                    },
                                    move |_, cx| {
                                        shell
                                            .update(cx, |shell, cx| {
                                                shell.files_face.place =
                                                    shell.place_of_project(target, cx);
                                                cx.notify();
                                            })
                                            .log_err();
                                    },
                                );
                            }
                            menu
                        }))
                    })
                    .anchor(gpui::Anchor::TopLeft)
                    .offset(gpui::point(px(0.), px(4.))),
            )
            .into_any_element()
    }
}
