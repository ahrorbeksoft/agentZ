//! A thread's menu and what it does: renaming in place, pinning, the pasture's Sync and Bring
//! Back, moving a Workspaces thread to Threads, and deleting. Apart from the rows that open it,
//! which only call into it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AsyncWindowContext, Context, Entity, Focusable as _, PromptLevel, WeakEntity,
    Window,
};
use projects::{Thread, ThreadId, WorkspaceKind};
use ui::utils::capitalize;
use ui::{ContextMenu, ContextMenuEntry, prelude::*};

use super::snoozing::SnoozeItem;
use super::{RENAME_KEY_CONTEXT, Sidebar, SidebarEvent, ThreadCheckout};
use crate::machines::{MachineId, Machines, ProjectKey, ThreadKey, project_at};
use crate::project_store::{ProjectStore, RenameStart};
use crate::project_switcher::compact_path;
use crate::server_client::ServerClient;
use crate::snooze;
use crate::thread_menu_entries::{
    FirstEntries, archive_entry, change_entry, move_entry, with_delete_entry, with_first_entries,
};

#[derive(Clone, Copy)]
enum PastureAction {
    Sync,
    BringBack,
}

impl Sidebar {
    pub(super) fn start_renaming(
        &mut self,
        thread_id: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .renaming_thread
            .is_some_and(|renaming| renaming != thread_id)
        {
            self.finish_renaming(cx);
        }
        // Not while its machine is offline: what's typed would be lost.
        let Some(store) = self
            .store(thread_id.machine, cx)
            .filter(|store| store.update(cx, |store, cx| store.take_change(cx)))
        else {
            return;
        };
        let Some(thread) = store.read(cx).thread(thread_id.thread).cloned() else {
            return;
        };
        // Set before editing the text so the resulting change event doesn't count as a rename.
        self.renaming_thread = None;
        self.rename_input.update(cx, |input, cx| {
            input.set_text(thread.title.clone(), cx);
            input.select_all_text(cx);
        });
        self.renaming_thread = Some(thread_id);
        self.rename_start = Some(RenameStart::new(&thread));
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
        if let Some(start) = &mut self.rename_start {
            start.rename(title, &store, key.thread, cx);
        }
    }

    fn finish_renaming(&mut self, cx: &mut Context<Self>) {
        self.rename_start = None;
        if self.renaming_thread.take().is_some() {
            self._rename_blur = None;
            // The search results kept it whatever its title.
            self.threads_data_revision += 1;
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

    pub(crate) fn is_renaming(&self) -> bool {
        self.renaming_thread.is_some()
    }

    /// Back on a phone, as Escape.
    pub(crate) fn leave_phone_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_renaming(cx);
        window.dismiss_virtual_keyboard();
        cx.emit(SidebarEvent::FocusMain);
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
        cx.spawn_in(window, async move |_, cx| {
            let (level, title, detail) = match (task.await, action) {
                (Ok(message), PastureAction::Sync) => {
                    (PromptLevel::Info, "Sync from the project", message)
                }
                (Ok(message), PastureAction::BringBack) => {
                    (PromptLevel::Info, "Bring branch to the project", message)
                }
                (Err(error), PastureAction::Sync) => (
                    PromptLevel::Critical,
                    "Couldn't sync from the project",
                    error_sentence(&error),
                ),
                (Err(error), PastureAction::BringBack) => (
                    PromptLevel::Critical,
                    "Couldn't bring the branch to the project",
                    error_sentence(&error),
                ),
            };
            let answer =
                cx.update(|window, cx| window.prompt(level, title, Some(&detail), &["OK"], cx));
            if let Ok(answer) = answer {
                answer.await.ok();
            }
        })
        .detach();
    }

    /// Pin or Unpin, Rename, Snooze, Archive or Unarchive, Mark Unread for a finished turn
    /// already seen, the pasture's actions, Project Settings, and Delete, each with its icon. A
    /// Workspaces thread's has Rename, Move to Threads and Delete, a terminal's Rename and
    /// Delete, and Add Project while the folder it's in is in none, and a chat's no Project
    /// Settings. Everything is resolved as the menu opens, so rendering a row does no
    /// checkout/snooze/client work. Offline, what changes the thread is off.
    pub(super) fn thread_menu(
        &self,
        thread_id: ThreadKey,
        // A terminal isn't archived, nor tied to the project it started in.
        is_terminal: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let sidebar = cx.entity().downgrade();
        move |window, cx| {
            let state = sidebar
                .read_with(cx, |sidebar, cx| {
                    sidebar.menu_state(thread_id, is_terminal, cx)
                })
                .ok()
                .flatten();
            let menu = ContextMenu::build(window, cx, |menu, _, cx| match state {
                Some(state) => state.fill(menu, thread_id, &sidebar, cx),
                None => menu,
            });
            sidebar
                .update(cx, |sidebar, cx| {
                    sidebar.row_menu_opened(thread_id, &menu, cx)
                })
                .ok();
            menu
        }
    }

    fn menu_state(&self, key: ThreadKey, is_terminal: bool, cx: &App) -> Option<MenuState> {
        let machine = key.machine;
        let machines = self.machines.read(cx);
        let store = self.store(machine, cx)?;
        let store = store.read(cx);
        let thread = store.thread(key.thread)?.clone();
        let is_left = machines.is_what_is_left(key, cx);
        let is_archived = thread.archived_at.is_some() || is_left;
        // A terminal and a draft have no conversation to title them by.
        let titles_client = (!is_terminal && !thread.is_draft)
            .then(|| machines.client(machine, cx))
            .flatten();
        let is_pasture = self
            .thread_checkout(machine, &thread, cx)
            .and_then(|checkout| checkout.workspace)
            .is_some_and(|workspace| workspace.kind == WorkspaceKind::Pasture);
        // Where a terminal is, when that's in no project yet.
        let new_project = is_terminal
            .then(|| store.terminal_folder(thread.id))
            .flatten()
            .filter(|folder| project_at(store.projects(), &folder.path).is_none())
            .map(|folder| folder.path.clone());
        Some(MenuState {
            project: ProjectKey {
                machine,
                project: thread.project_id,
            },
            can_move: machines.offers_move(key, cx),
            in_workspaces: thread.in_workspaces_section(),
            is_chat: thread.is_chat(),
            is_terminal,
            is_archived,
            is_left,
            is_offline: machines.shows_offline(machine, cx),
            // `None` for the threads that aren't pinned: shells, agent CLIs and Workspaces
            // threads.
            is_pinned: (thread.can_pin() && !is_left).then(|| thread.is_pinned()),
            is_pasture,
            titles_client,
            snooze: (!is_archived && !is_terminal)
                .then(|| self.snooze_item(key, cx))
                .flatten(),
            // A finished turn already seen, except the open thread's, which is read again at
            // once.
            can_mark_unread: !is_archived
                && self.active_thread != Some(key)
                && store.can_mark_unread(thread.id),
            new_project,
            title: thread.title.into(),
        })
    }

    /// A draft's menu, t3code's `handleDraftContextMenu`: it has no conversation yet to rename,
    /// archive or snooze.
    pub(super) fn draft_menu(
        &self,
        key: ThreadKey,
        cx: &mut Context<Self>,
    ) -> impl Fn(&mut Window, &mut App) -> Entity<ContextMenu> + 'static {
        let sidebar = cx.entity().downgrade();
        move |window, cx| {
            let state = sidebar
                .read_with(cx, |sidebar, cx| {
                    let store = sidebar.store(key.machine, cx)?;
                    let thread = store.read(cx).thread(key.thread)?;
                    let project =
                        (!thread.is_chat() && !thread.in_workspaces()).then_some(ProjectKey {
                            machine: key.machine,
                            project: thread.project_id,
                        });
                    let is_offline = sidebar.machines.read(cx).shows_offline(key.machine, cx);
                    Some((project, is_offline))
                })
                .ok()
                .flatten();
            let entry_sidebar = sidebar.clone();
            let menu = ContextMenu::build(window, cx, move |menu, _, _| {
                let Some((project, is_offline)) = state else {
                    return menu;
                };
                menu.when_some(project, |menu, project| {
                    menu.item(project_settings_entry(&entry_sidebar, project))
                })
                .item(change_entry(
                    "Discard Draft",
                    IconName::Close,
                    is_offline,
                    on_sidebar(&entry_sidebar, move |sidebar, _, cx| {
                        if let Some(store) = sidebar.store(key.machine, cx) {
                            store.update(cx, |store, cx| store.discard_draft(key.thread, cx));
                        }
                    }),
                ))
            });
            sidebar
                .update(cx, |sidebar, cx| sidebar.row_menu_opened(key, &menu, cx))
                .ok();
            menu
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
                show_error("Couldn't move the thread", error, cx).await;
            }
        })
        .detach();
    }

    /// Adds a folder on the machine as a project.
    fn add_project(
        &mut self,
        machine: MachineId,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(store) = self.store(machine, cx) {
            add_project(&store, path, window, cx);
        }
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

/// Where a terminal is, when that's in no project yet: what its menu's Add Project adds.
pub(crate) fn terminal_project_to_add(store: &ProjectStore, thread: ThreadId) -> Option<PathBuf> {
    let folder = store.terminal_folder(thread)?;
    project_at(store.projects(), &folder.path)
        .is_none()
        .then(|| folder.path.clone())
}

/// Adds a folder on the store's machine as a project, or says why it couldn't.
pub(crate) fn add_project(
    store: &Entity<ProjectStore>,
    path: PathBuf,
    window: &mut Window,
    cx: &mut App,
) {
    let added = store.update(cx, |store, cx| store.add_project(path, cx));
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = added.await {
                show_error("Couldn't add the project", error, cx).await;
            }
        })
        .detach();
}

/// Says why what the menu was asked for failed.
async fn show_error(title: &str, error: anyhow::Error, cx: &mut AsyncWindowContext) {
    let detail = format!("{error:#}");
    cx.prompt(PromptLevel::Critical, title, Some(&detail), &["OK"])
        .await
        .ok();
}

/// What a thread's menu offers, as it opens.
struct MenuState {
    project: ProjectKey,
    /// Whether it can go to another machine now; `None` where that isn't offered.
    can_move: Option<bool>,
    title: SharedString,
    in_workspaces: bool,
    is_chat: bool,
    is_terminal: bool,
    is_archived: bool,
    /// What's left of a thread that moved and was deleted there: to read, or to delete.
    is_left: bool,
    is_offline: bool,
    is_pinned: Option<bool>,
    is_pasture: bool,
    titles_client: Option<Entity<ServerClient>>,
    snooze: Option<SnoozeItem>,
    can_mark_unread: bool,
    new_project: Option<PathBuf>,
}

impl MenuState {
    fn fill(
        self,
        menu: ContextMenu,
        key: ThreadKey,
        sidebar: &WeakEntity<Sidebar>,
        cx: &mut App,
    ) -> ContextMenu {
        let is_offline = self.is_offline;
        let title = self.title;
        let is_pinned = self.is_pinned.unwrap_or_default();
        let is_archived = self.is_archived;
        let menu = with_first_entries(
            menu,
            FirstEntries {
                is_pinned: self.is_pinned,
                toggle_pinned: Rc::new(on_sidebar(sidebar, move |sidebar, _, cx| {
                    sidebar.toggle_pinned(key, is_pinned, cx)
                })),
                rename: Rc::new(on_sidebar(sidebar, move |sidebar, window, cx| {
                    sidebar.start_renaming(key, window, cx)
                })),
                conversation: self
                    .titles_client
                    .map(|client| (client, key.thread, title.clone())),
                is_offline,
            },
            cx,
        );
        let delete = on_sidebar(sidebar, move |sidebar, window, cx| {
            sidebar.confirm_delete_thread(key, title.clone(), window, cx)
        });
        if self.in_workspaces {
            let menu = menu.item(change_entry(
                "Move to Threads",
                IconName::ArrowRight,
                is_offline,
                on_sidebar(sidebar, move |sidebar, window, cx| {
                    sidebar.move_to_agents(key, window, cx)
                }),
            ));
            return with_delete_entry(menu, is_offline, delete);
        }
        if self.is_terminal {
            let menu = menu.when_some(self.new_project, |menu, path| {
                menu.item(change_entry(
                    "Add Project",
                    IconName::Plus,
                    is_offline,
                    on_sidebar(sidebar, move |sidebar, window, cx| {
                        sidebar.add_project(key.machine, path.clone(), window, cx)
                    }),
                ))
            });
            return with_delete_entry(menu, is_offline, delete);
        }
        let menu = menu.when_some(self.can_move, |menu, can_move| {
            menu.item(move_entry(
                can_move,
                on_sidebar(sidebar, move |_, _, cx| {
                    cx.emit(SidebarEvent::MoveToMachine(key))
                }),
            ))
        });
        let menu = match self.snooze {
            Some(SnoozeItem::Snooze(_)) if is_offline => menu.item(change_entry(
                "Snooze",
                IconName::AlarmClock,
                is_offline,
                |_, _| {},
            )),
            Some(SnoozeItem::Snooze(limit_reset)) => {
                let sidebar = sidebar.clone();
                menu.submenu_with_colored_icon(
                    "Snooze",
                    IconName::AlarmClock,
                    Color::Muted,
                    move |menu, _, cx| {
                        let custom = on_sidebar(&sidebar, move |_, _, cx| {
                            cx.emit(SidebarEvent::CustomSnooze(vec![key]))
                        });
                        snooze::snooze_menu(menu, Rc::from([key]), limit_reset, custom, cx)
                    },
                )
            }
            Some(SnoozeItem::WakeNow) => menu.item(change_entry(
                "Wake Now",
                IconName::AlarmClockOff,
                is_offline,
                on_sidebar(sidebar, move |sidebar, _, cx| sidebar.wake_thread(key, cx)),
            )),
            None => menu,
        };
        let menu = menu
            .when(!self.is_left, |menu| {
                menu.item(archive_entry(
                    is_archived,
                    is_offline,
                    on_sidebar(sidebar, move |sidebar, _, cx| {
                        let Some(store) = sidebar.store(key.machine, cx) else {
                            return;
                        };
                        store.update(cx, |store, cx| {
                            if is_archived {
                                store.unarchive_thread(key.thread, cx)
                            } else {
                                store.archive_thread(key.thread, cx)
                            }
                        })
                    }),
                ))
            })
            // Which threads were seen is this app's own to say, whatever its machine does.
            .when(self.can_mark_unread, |menu| {
                menu.item(change_entry(
                    "Mark Unread",
                    IconName::Envelope,
                    false,
                    on_sidebar(sidebar, move |sidebar, _, cx| {
                        if let Some(store) = sidebar.store(key.machine, cx) {
                            store.update(cx, |store, cx| store.mark_unread(key.thread, cx));
                        }
                    }),
                ))
            })
            .when(self.is_pasture, |menu| {
                let action = |action: PastureAction| {
                    on_sidebar(sidebar, move |sidebar, window, cx| {
                        sidebar.run_pasture_action(key, action, window, cx)
                    })
                };
                menu.separator()
                    .item(change_entry(
                        "Sync from Project",
                        IconName::ArrowCircle,
                        is_offline,
                        action(PastureAction::Sync),
                    ))
                    .item(change_entry(
                        "Bring Branch to Project",
                        IconName::GitBranch,
                        is_offline,
                        action(PastureAction::BringBack),
                    ))
                    .separator()
            })
            .when(!self.is_chat, |menu| {
                menu.item(project_settings_entry(sidebar, self.project))
            });
        with_delete_entry(menu, is_offline, delete)
    }
}

/// A menu entry's handler that runs `action` on the sidebar.
fn on_sidebar(
    sidebar: &WeakEntity<Sidebar>,
    action: impl Fn(&mut Sidebar, &mut Window, &mut Context<Sidebar>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let sidebar = sidebar.clone();
    move |window, cx| {
        sidebar
            .update(cx, |sidebar, cx| action(sidebar, window, cx))
            .ok();
    }
}

fn project_settings_entry(sidebar: &WeakEntity<Sidebar>, project: ProjectKey) -> ContextMenuEntry {
    change_entry(
        "Project Settings",
        IconName::Settings,
        false,
        on_sidebar(sidebar, move |_, _, cx| {
            cx.emit(SidebarEvent::OpenProjectSettings(project))
        }),
    )
}

/// An error, which starts small and has no end so it can follow another, as a sentence.
fn error_sentence(error: &anyhow::Error) -> String {
    let error = capitalize(format!("{error:#}").trim_end());
    if error.ends_with(['.', '!', '?', '…']) {
        error
    } else {
        format!("{error}.")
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
