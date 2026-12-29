//! A thread's menu and what it does: renaming in place, pinning, the pasture's Sync and Bring
//! Back, moving a Workspaces thread to Threads, and deleting. Apart from the rows that open it,
//! which only call into it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyElement, App, Context, Entity, Focusable as _, PromptLevel, Window};
use projects::{Thread, ThreadId, WorkspaceKind};
use ui::{ContextMenu, ContextMenuEntry, prelude::*};

use super::parts::with_regenerate_title;
use super::snoozing::SnoozeItem;
use super::{RENAME_KEY_CONTEXT, Sidebar, SidebarEvent, ThreadCheckout};
use crate::machines::{MachineId, Machines, ProjectKey, ThreadKey, project_at};
use crate::project_store::{ProjectStore, RenameStart};
use crate::project_switcher::compact_path;
use crate::snooze;
use crate::thread_markdown::with_markdown_items;

#[derive(Clone, Copy)]
enum PastureAction {
    Sync,
    BringBack,
}

impl Sidebar {
    pub(super) fn start_renaming(
        &mut self,
        thread_id: ThreadKey,
        title: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .renaming_thread
            .is_some_and(|renaming| renaming != thread_id)
        {
            self.finish_renaming(cx);
        }
        // Set before editing the text so the resulting change event doesn't count as a rename.
        self.renaming_thread = None;
        self.rename_input.update(cx, |input, cx| {
            input.set_text(title, cx);
            input.select_all_text(cx);
        });
        self.renaming_thread = Some(thread_id);
        self.rename_start = self.store(thread_id.machine, cx).and_then(|store| {
            store
                .read(cx)
                .thread(thread_id.thread)
                .map(RenameStart::new)
        });
        let focus_handle = self.rename_input.focus_handle(cx);
        window.focus(&focus_handle, cx);
        // Clicking elsewhere ends the rename.
        self._rename_blur = Some(cx.on_blur(&focus_handle, window, |this, _, cx| {
            this.finish_renaming(cx)
        }));
        cx.notify();
    }

    /// Renames as you type; an empty title goes back to the automatic one.
    pub(super) fn apply_rename(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.renaming_thread else {
            return;
        };
        let Some(store) = self.store(key.machine, cx) else {
            return;
        };
        let title = self.rename_input.read(cx).text().trim().to_string();
        let is_unchanged = store
            .read(cx)
            .thread(key.thread)
            .is_none_or(|thread| thread.title == title);
        if is_unchanged {
            return;
        }
        if let Some(start) = &mut self.rename_start {
            start.note_renamed();
        }
        store.update(cx, |store, cx| {
            store.set_custom_title(key.thread, title, cx)
        });
    }

    fn finish_renaming(&mut self, cx: &mut Context<Self>) {
        self.rename_start = None;
        if self.renaming_thread.take().is_some() {
            self._rename_blur = None;
            cx.notify();
        }
    }

    /// Escape: the title goes back to what it was.
    fn cancel_renaming(&mut self, cx: &mut Context<Self>) {
        if let (Some(key), Some(start)) = (self.renaming_thread, self.rename_start.take())
            && let Some(store) = self.store(key.machine, cx)
        {
            start.restore(&store, key.thread, cx);
        }
        self.finish_renaming(cx);
    }

    pub(super) fn render_rename_input(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .debug_selector(|| "sidebar-rename".into())
            .flex_1()
            .min_w_0()
            .key_context(RENAME_KEY_CONTEXT)
            // The keys go back to the main area, as the header's rename gives them back to its
            // thread, rather than to nothing.
            .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| {
                this.finish_renaming(cx);
                cx.emit(SidebarEvent::FocusMain);
            }))
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| {
                this.cancel_renaming(cx);
                cx.emit(SidebarEvent::FocusMain);
            }))
            .child(self.rename_input.clone())
            .into_any_element()
    }

    pub(super) fn thread_checkout(
        &self,
        machine: MachineId,
        thread: &Thread,
        cx: &App,
    ) -> Option<ThreadCheckout> {
        let store = self.store(machine, cx)?;
        let store = store.read(cx);
        let folder = store.thread_folder(thread.id)?;
        let workspace = store.thread_workspace(thread.id).cloned();
        let head = store.git_head(&folder).cloned();
        Some(ThreadCheckout {
            folder,
            workspace,
            head,
        })
    }

    /// Syncs the thread's pasture, or brings its branch to the project, and says how it went.
    fn run_pasture_action(
        &mut self,
        key: ThreadKey,
        action: PastureAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.store(key.machine, cx) else {
            return;
        };
        let store = store.read(cx);
        let Some(thread) = store.thread(key.thread) else {
            return;
        };
        let project_id = thread.project_id;
        let Some(folder) = store.thread_folder(key.thread) else {
            return;
        };
        let task = match action {
            PastureAction::Sync => store.sync_workspace(project_id, folder, cx),
            PastureAction::BringBack => store.bring_back_workspace(project_id, folder, cx),
        };
        let title = match action {
            PastureAction::Sync => "Sync from Project",
            PastureAction::BringBack => "Bring Branch to Project",
        };
        cx.spawn_in(window, async move |_, cx| {
            let (level, detail) = match task.await {
                Ok(message) => (PromptLevel::Info, message),
                Err(error) => (PromptLevel::Critical, format!("{error:#}")),
            };
            let answer =
                cx.update(|window, cx| window.prompt(level, title, Some(&detail), &["OK"], cx));
            if let Ok(answer) = answer {
                answer.await.ok();
            }
        })
        .detach();
    }

    /// Pin or Unpin, Rename, Archive or Unarchive, Snooze, Mark Unread for a finished turn
    /// already seen, the pasture's actions, Project Settings, and Delete, each with its icon. A Workspaces thread's has Rename, Move to Threads and Delete,
    /// and a chat's no Project Settings. Everything is resolved lazily when the menu opens so
    /// rendering a row does no checkout/snooze/client work.
    pub(super) fn thread_menu(
        &self,
        thread_id: ThreadKey,
        is_archived: bool,
        // A terminal thread renames and deletes, and can add the folder it's in as a project.
        // It isn't archived, nor tied to the project it started in.
        is_terminal: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let sidebar = cx.entity().downgrade();
        let machine = thread_id.machine;
        move |window, cx| {
            let sidebar_for_menu = sidebar.clone();
            ContextMenu::build(window, cx, move |menu, _, cx| {
                let Some(snapshot) = sidebar_for_menu
                    .read_with(cx, |sidebar, cx| {
                        let store = sidebar.store(machine, cx)?;
                        let thread = store.read(cx).thread(thread_id.thread)?.clone();
                        let project_id = ProjectKey {
                            machine,
                            project: thread.project_id,
                        };
                        let title = SharedString::from(thread.title.clone());
                        let in_workspaces = thread.in_workspaces_section();
                        let is_chat = thread.is_chat();
                        // A terminal thread and a draft have no conversation to title them by.
                        let titles_client = (!is_terminal && !thread.is_draft)
                            .then(|| Machines::global(cx).read(cx).client(machine, cx))
                            .flatten();
                        // `None` for the threads that aren't pinned: shells, agent CLIs and
                        // Workspaces threads.
                        let is_pinned = thread.can_pin().then(|| thread.is_pinned());
                        let checkout = sidebar.thread_checkout(machine, &thread, cx);
                        let is_pasture = checkout
                            .as_ref()
                            .and_then(|checkout| checkout.workspace.as_ref())
                            .is_some_and(|workspace| workspace.kind == WorkspaceKind::Pasture);
                        // Snooze ▸ after Archive (t3code puts it after Settle), or Wake Now once
                        // snoozed.
                        let snooze_item = (!is_archived && !is_terminal)
                            .then(|| sidebar.snooze_item(thread_id, cx))
                            .flatten();
                        // A finished turn already seen, except the open thread's, which is
                        // read again at once.
                        let can_mark_unread = !is_archived
                            && sidebar.active_thread != Some(thread_id)
                            && store.read(cx).can_mark_unread(thread.id);
                        // Where a terminal is, when that's in no project yet.
                        let new_project = is_terminal
                            .then(|| {
                                let store = store.read(cx);
                                let folder = store.terminal_folder(thread.id)?;
                                project_at(store.projects(), &folder.path)
                                    .is_none()
                                    .then(|| folder.path.clone())
                            })
                            .flatten();
                        Some((
                            project_id,
                            title,
                            in_workspaces,
                            is_chat,
                            titles_client,
                            is_pinned,
                            is_pasture,
                            snooze_item,
                            new_project,
                            can_mark_unread,
                        ))
                    })
                    .ok()
                    .flatten()
                else {
                    return menu;
                };
                let (
                    project_id,
                    title,
                    in_workspaces,
                    is_chat,
                    titles_client,
                    is_pinned,
                    is_pasture,
                    snooze_item,
                    new_project,
                    can_mark_unread,
                ) = snapshot;
                let sidebar = sidebar_for_menu.clone();
                let pasture_action = |action: PastureAction| {
                    let sidebar = sidebar.clone();
                    move |window: &mut Window, cx: &mut App| {
                        sidebar
                            .update(cx, |sidebar, cx| {
                                sidebar.run_pasture_action(thread_id, action, window, cx)
                            })
                            .ok();
                    }
                };
                let rename = {
                    let sidebar = sidebar.clone();
                    let title = title.clone();
                    move |window: &mut Window, cx: &mut App| {
                        sidebar
                            .update(cx, |sidebar, cx| {
                                sidebar.start_renaming(thread_id, title.clone(), window, cx)
                            })
                            .ok();
                    }
                };
                let toggle_archived = {
                    let sidebar = sidebar.clone();
                    move |_: &mut Window, cx: &mut App| {
                        sidebar
                            .update(cx, |sidebar, cx| {
                                let Some(store) = sidebar.store(machine, cx) else {
                                    return;
                                };
                                store.update(cx, |store, cx| {
                                    if is_archived {
                                        store.unarchive_thread(thread_id.thread, cx)
                                    } else {
                                        store.archive_thread(thread_id.thread, cx)
                                    }
                                })
                            })
                            .ok();
                    }
                };
                let open_project_settings = {
                    let sidebar = sidebar.clone();
                    move |_: &mut Window, cx: &mut App| {
                        sidebar
                            .update(cx, |_, cx| {
                                cx.emit(SidebarEvent::OpenProjectSettings(project_id));
                            })
                            .ok();
                    }
                };
                let delete = {
                    let sidebar = sidebar.clone();
                    let title = title.clone();
                    move |window: &mut Window, cx: &mut App| {
                        sidebar
                            .update(cx, |sidebar, cx| {
                                sidebar.confirm_delete_thread(thread_id, title.clone(), window, cx)
                            })
                            .ok();
                    }
                };
                let menu = menu
                    .when_some(is_pinned, |menu, is_pinned| {
                        let sidebar = sidebar.clone();
                        menu.item(
                            ContextMenuEntry::new(if is_pinned { "Unpin" } else { "Pin" })
                                .icon(if is_pinned {
                                    IconName::Unpin
                                } else {
                                    IconName::Pin
                                })
                                .icon_color(Color::Muted)
                                .handler(move |_, cx| {
                                    sidebar
                                        .update(cx, |sidebar, cx| {
                                            sidebar.toggle_pinned(thread_id, is_pinned, cx)
                                        })
                                        .ok();
                                }),
                        )
                    })
                    .item(
                        ContextMenuEntry::new("Rename")
                            .icon(IconName::Pencil)
                            .icon_color(Color::Muted)
                            .handler(rename),
                    );
                let menu = match &titles_client {
                    Some(client) => with_markdown_items(
                        with_regenerate_title(menu, client, thread_id.thread, cx),
                        client,
                        thread_id.thread,
                        title,
                    ),
                    None => menu,
                };
                if in_workspaces {
                    let sidebar = sidebar.clone();
                    return menu
                        .item(
                            ContextMenuEntry::new("Move to Threads")
                                .icon(IconName::ArrowRight)
                                .icon_color(Color::Muted)
                                .handler(move |window, cx| {
                                    sidebar
                                        .update(cx, |sidebar, cx| {
                                            sidebar.move_to_agents(thread_id, window, cx)
                                        })
                                        .ok();
                                }),
                        )
                        .separator()
                        .item(
                            ContextMenuEntry::new("Delete…")
                                .icon(IconName::Trash)
                                .icon_color(Color::Muted)
                                .handler(delete),
                        );
                }
                if is_terminal {
                    let add_project = new_project.map(|path| {
                        let sidebar = sidebar.clone();
                        move |_: &mut Window, cx: &mut App| {
                            sidebar
                                .update(cx, |sidebar, cx| {
                                    sidebar.add_project(machine, path.clone(), cx)
                                })
                                .ok();
                        }
                    });
                    return menu
                        .when_some(add_project, |menu, handler| {
                            menu.item(
                                ContextMenuEntry::new("Add Project")
                                    .icon(IconName::Plus)
                                    .icon_color(Color::Muted)
                                    .handler(handler),
                            )
                        })
                        .separator()
                        .item(
                            ContextMenuEntry::new("Delete…")
                                .icon(IconName::Trash)
                                .icon_color(Color::Muted)
                                .handler(delete),
                        );
                }
                menu.item(
                    ContextMenuEntry::new(if is_archived { "Unarchive" } else { "Archive" })
                        .icon(if is_archived {
                            IconName::Undo
                        } else {
                            IconName::Archive
                        })
                        .icon_color(Color::Muted)
                        .handler(toggle_archived),
                )
                .map(|menu| match snooze_item {
                    Some(SnoozeItem::Snooze(limit_reset)) => {
                        let sidebar = sidebar.clone();
                        menu.submenu_with_colored_icon(
                            "Snooze",
                            IconName::AlarmClock,
                            Color::Muted,
                            move |menu, _, _| {
                                let sidebar = sidebar.clone();
                                snooze::snooze_menu(
                                    menu,
                                    Rc::from([thread_id]),
                                    limit_reset,
                                    move |_, cx| {
                                        sidebar
                                            .update(cx, |_, cx| {
                                                cx.emit(SidebarEvent::CustomSnooze(vec![thread_id]))
                                            })
                                            .ok();
                                    },
                                )
                            },
                        )
                    }
                    Some(SnoozeItem::WakeNow) => {
                        let sidebar = sidebar.clone();
                        menu.item(
                            ContextMenuEntry::new("Wake Now")
                                .icon(IconName::AlarmClockOff)
                                .icon_color(Color::Muted)
                                .handler(move |_, cx| {
                                    sidebar
                                        .update(cx, |sidebar, cx| {
                                            sidebar.wake_thread(thread_id, cx)
                                        })
                                        .ok();
                                }),
                        )
                    }
                    None => menu,
                })
                .when(can_mark_unread, |menu| {
                    let sidebar = sidebar.clone();
                    menu.item(
                        ContextMenuEntry::new("Mark Unread")
                            .icon(IconName::Envelope)
                            .icon_color(Color::Muted)
                            .handler(move |_, cx| {
                                sidebar
                                    .update(cx, |sidebar, cx| {
                                        if let Some(store) = sidebar.store(machine, cx) {
                                            store.update(cx, |store, cx| {
                                                store.mark_unread(thread_id.thread, cx)
                                            });
                                        }
                                    })
                                    .ok();
                            }),
                    )
                })
                .when(is_pasture, |menu| {
                    menu.separator()
                        .item(
                            ContextMenuEntry::new("Sync from Project")
                                .icon(IconName::ArrowCircle)
                                .icon_color(Color::Muted)
                                .handler(pasture_action(PastureAction::Sync)),
                        )
                        .item(
                            ContextMenuEntry::new("Bring Branch to Project")
                                .icon(IconName::GitBranch)
                                .icon_color(Color::Muted)
                                .handler(pasture_action(PastureAction::BringBack)),
                        )
                        .separator()
                })
                .when(!is_chat, |menu| {
                    menu.item(
                        ContextMenuEntry::new("Project Settings")
                            .icon(IconName::Settings)
                            .icon_color(Color::Muted)
                            .handler(open_project_settings),
                    )
                })
                .separator()
                .item(
                    ContextMenuEntry::new("Delete…")
                        .icon(IconName::Trash)
                        .icon_color(Color::Muted)
                        .handler(delete),
                )
            })
        }
    }

    /// Pins the thread above the pinned ones, or unpins it.
    fn toggle_pinned(&mut self, key: ThreadKey, is_pinned: bool, cx: &mut Context<Self>) {
        if !is_pinned {
            Machines::pin_thread(&self.machines, key, cx);
        } else if let Some(store) = self.store(key.machine, cx) {
            store.update(cx, |store, cx| store.unpin_thread(key.thread, cx));
        }
    }

    /// Makes a Workspaces thread one of the project its folder is in. Outside every project,
    /// it asks to add the folder as one first.
    fn move_to_agents(&mut self, key: ThreadKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store(key.machine, cx) else {
            return;
        };
        let new_project = {
            let store = store.read(cx);
            store
                .thread_project(key.thread)
                .is_none()
                .then(|| store.thread_folder(key.thread))
                .flatten()
        };
        let answer = new_project.map(|folder| {
            window.prompt(
                PromptLevel::Info,
                &format!("Add “{}” as a project?", compact_path(&folder)),
                Some("Threads in the Threads list belong to a project."),
                &["Add Project", "Cancel"],
                cx,
            )
        });
        cx.spawn_in(window, async move |_, cx| {
            if let Some(answer) = answer
                && answer.await != Ok(0)
            {
                return;
            }
            let moved = store.update(cx, |store, cx| store.move_to_agents(key.thread, cx));
            if let Err(error) = moved.await {
                let detail = format!("{error:#}");
                let answer = cx.update(|window, cx| {
                    window.prompt(
                        PromptLevel::Critical,
                        "Couldn't move the thread",
                        Some(&detail),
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

    /// Adds a folder on the machine as a project.
    fn add_project(&mut self, machine: MachineId, path: PathBuf, cx: &mut Context<Self>) {
        let Some(store) = self.store(machine, cx) else {
            return;
        };
        let added = store.update(cx, |store, cx| store.add_project(path, cx));
        cx.background_spawn(async move {
            if let Err(error) = added.await {
                log::error!("failed to add the project: {error:#}");
            }
        })
        .detach();
    }

    fn confirm_delete_thread(
        &mut self,
        thread_id: ThreadKey,
        title: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.store(thread_id.machine, cx) else {
            return;
        };
        let detail = delete_thread_detail(store.read(cx), thread_id.thread, cx);
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Delete “{title}”?"),
            Some(&detail),
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn(async move |_, cx| {
            if answer.await == Ok(0) {
                store.update(cx, |store, cx| store.delete_thread(thread_id.thread, cx));
            }
        })
        .detach();
    }
}

/// What Delete… on a thread removes, as its confirmation says.
pub(crate) fn delete_thread_detail(store: &ProjectStore, thread_id: ThreadId, cx: &App) -> String {
    let below = threads_deleted_with(store, &[thread_id]);
    let thread = store.thread(thread_id);
    let (noun, also) = if thread.is_some_and(Thread::is_chat) {
        // One that never started has no folder yet.
        let folder = thread
            .is_some_and(|thread| thread.workspace.is_some())
            .then(|| {
                "Its folder goes too, with the files in it, unless another thread uses it."
                    .to_string()
            });
        ("chat", folder)
    } else {
        let checkout = store
            .workspace_removed_on_delete(thread_id, cx)
            .map(|kind| {
                format!(
                    "Its {} goes too, unless it has changes or another thread uses it.",
                    kind.label().to_lowercase()
                )
            });
        ("thread", checkout)
    };
    let removed = match below {
        Some(below) => {
            format!("The {noun}, its {below} and their conversations will be removed.")
        }
        None => format!("The {noun} and its conversation will be removed."),
    };
    std::iter::once(removed)
        .chain(also)
        .chain(["This can't be undone.".to_string()])
        .collect::<Vec<_>>()
        .join(" ")
}

/// The subthreads and subchats that go with a thread, archived ones too: "3 subthreads,
/// 1 subchat", or `None` without any.
pub(crate) fn threads_deleted_with(store: &ProjectStore, threads: &[ThreadId]) -> Option<String> {
    let (subchats, all) = threads_below(store, threads);
    count_below(subchats, all)
}

/// How many subchats are under these threads, and how many threads in all.
pub(super) fn threads_below(store: &ProjectStore, threads: &[ThreadId]) -> (usize, usize) {
    let below: collections::HashSet<ThreadId> = threads
        .iter()
        .flat_map(|thread| store.thread_and_subthreads(*thread))
        .filter(|id| !threads.contains(id))
        .collect();
    let subchats = below
        .iter()
        .filter(|id| {
            store
                .thread(**id)
                .is_some_and(|thread| thread.subchat.is_some())
        })
        .count();
    (subchats, below.len())
}

/// `subchats` of `all` the threads under one, in words.
pub(super) fn count_below(subchats: usize, all: usize) -> Option<String> {
    let count = |count: usize, one: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        count => Some(format!("{count} {one}s")),
    };
    let words: Vec<String> = [
        count(all - subchats, "subthread"),
        count(subchats, "subchat"),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!words.is_empty()).then(|| words.join(", "))
}
