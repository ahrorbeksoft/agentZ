//! The rows of Storage's groups: threads by project, worktrees and pastures, agents, Node.js
//! and caches, each with what it takes, and deleting or clearing them after asking.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::SystemTime;

use agentz_protocol::storage::{CheckoutStorage, Storage, StorageCache};
use agentz_protocol::workspace::WorkspaceRemoval;
use gpui::{AnyElement, Context, Entity};
use projects::{ProjectId, Thread, ThreadId, WorkspaceKind};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::super::rows::CardRow;
use super::super::{SettingsPage, SettingsPageEvent};
use super::{
    CheckoutWork, StorageRow, THREAD_INDENT, THREAD_ROW, format_size, render_storage_row,
    trash_button,
};
use crate::confirm_dialog::ConfirmRequest;
use crate::controls::fold_arrow;
use crate::machines::MachineId;
use crate::project_info::{render_project_icon, workspace_icon};
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::server_client::ServerClient;
use crate::settings_page::rows::row_button;
use crate::show_more::show_more_parts;
use crate::sidebar::threads_deleted_with;
use crate::times::{format_ago, format_relative_time};

/// An open project's biggest threads shown at first, and how many more Show more adds, as the
/// Threads tab pages an agent's sessions.
const THREADS_INITIAL_COUNT: usize = 5;
const THREADS_PAGE_COUNT: usize = 25;

/// How far why a checkout couldn't be deleted is set in, under its row's name.
const CHECKOUT_FAILURE_INDENT: Pixels = px(36.);

/// A thread or chat's row.
pub(super) struct ThreadRow {
    id: ThreadId,
    title: SharedString,
    pub(super) bytes: u64,
    last_used: Option<SystemTime>,
    is_chat: bool,
    is_archived: bool,
    is_working: bool,
}

/// A project's row in Threads, with its threads biggest first.
pub(super) struct ProjectThreads {
    project_id: ProjectId,
    pub(super) bytes: u64,
    threads: Vec<ThreadRow>,
}

impl SettingsPage {
    pub(super) fn render_thread_row(
        &self,
        machine: MachineId,
        thread: &ThreadRow,
        is_indented: bool,
        is_touch: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = thread.id;
        let icon = if thread.is_archived {
            IconName::Archive
        } else if thread.is_chat {
            IconName::Chat
        } else {
            IconName::Thread
        };
        let end = (!thread.is_working).then(|| {
            trash_button(
                format!("storage-delete-thread-{}", id.0),
                is_touch,
                cx.listener(move |this, _, _, cx| this.confirm_delete_thread(machine, id, cx)),
            )
        });
        render_storage_row(
            StorageRow {
                selector: format!("storage-thread-{}", id.0),
                lead: Icon::new(icon)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                name: thread.title.clone(),
                detail: None,
                tag: thread.is_working.then(working_tag),
                bytes: thread.bytes,
                when: Some(
                    thread
                        .last_used
                        .map(|time| format_relative_time(time, crate::clock::now()))
                        .unwrap_or_default(),
                ),
                end,
                is_indented,
            },
            cx,
        )
    }

    /// A project's row, and when it's open, its biggest threads and Show more.
    pub(super) fn render_project_threads(
        &self,
        machine: MachineId,
        project: ProjectThreads,
        store: &ProjectStore,
        is_touch: bool,
        cx: &Context<Self>,
    ) -> Vec<CardRow> {
        let key = (machine, project.project_id);
        let is_open = self.storage_page.open_projects.contains(&key);
        let (name, icon) = match store.project(project.project_id) {
            Some(listed) => (
                listed.name(),
                render_project_icon(machine, listed, px(14.), cx),
            ),
            // Workspaces threads, which belong to no project.
            None => (
                SharedString::from("Workspaces"),
                Icon::new(IconName::Folder)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
            ),
        };
        let lead = h_flex()
            .gap_1p5()
            .child(fold_arrow(is_open))
            .child(icon)
            .into_any_element();
        let count = project.threads.len();
        let row = render_storage_row(
            StorageRow {
                selector: format!("storage-project-{}", project.project_id.0),
                lead,
                name,
                detail: Some(
                    if count == 1 {
                        "1 thread".to_string()
                    } else {
                        format!("{count} threads")
                    }
                    .into(),
                ),
                tag: None,
                bytes: project.bytes,
                when: None,
                end: None,
                is_indented: false,
            },
            cx,
        );
        let mut rows = vec![CardRow::from(
            div()
                .id(SharedString::from(format!(
                    "storage-project-toggle-{}",
                    project.project_id.0
                )))
                .cursor_pointer()
                .child(row)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let page = &mut this.storage_page;
                    if !page.open_projects.remove(&key) {
                        page.open_projects.insert(key);
                    }
                    cx.notify();
                }))
                .into_any_element(),
        )];
        if !is_open {
            return rows;
        }
        let shown = self
            .storage_page
            .threads_shown
            .get(&key)
            .copied()
            .unwrap_or(THREADS_INITIAL_COUNT);
        rows.extend(project.threads.into_iter().take(shown).map(|thread| {
            CardRow::lazy(Some(THREAD_ROW), cx, move |this, cx| {
                this.render_thread_row(machine, &thread, true, is_touch, cx)
            })
        }));
        let hidden = count.saturating_sub(shown);
        if hidden > 0 {
            rows.push(CardRow::from(
                h_flex()
                    .id(SharedString::from(format!(
                        "storage-show-more-{}",
                        project.project_id.0
                    )))
                    .debug_selector(move || format!("storage-show-more-{}", key.1.0))
                    .min_h(px(34.))
                    .pl(THREAD_INDENT)
                    .pr_3()
                    .gap_2p5()
                    .cursor_pointer()
                    .hover(|row| row.bg(cx.theme().colors().ghost_element_hover))
                    .children(show_more_parts(
                        hidden,
                        THREADS_PAGE_COUNT,
                        IconSize::Small,
                        LabelSize::Default,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        *this
                            .storage_page
                            .threads_shown
                            .entry(key)
                            .or_insert(THREADS_INITIAL_COUNT) += THREADS_PAGE_COUNT;
                        cx.notify();
                    }))
                    .into_any_element(),
            ));
        }
        rows
    }

    /// A worktree or pasture, with its project, kind and what its thread is doing.
    pub(super) fn render_checkout_row(
        &self,
        client: &Entity<ServerClient>,
        checkout: &CheckoutStorage,
        threads: &[ThreadId],
        store: &ProjectStore,
        is_touch: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let project = checkout
            .project_id
            .and_then(|project_id| store.project(project_id))
            .map_or_else(
                || SharedString::from(checkout.repository.clone()),
                |project| project.name(),
            );
        let threads: Vec<&Thread> = threads
            .iter()
            .filter_map(|thread_id| store.thread(*thread_id))
            .collect();
        let is_working = threads
            .iter()
            .any(|thread| store.is_thread_working(thread.id));
        let state = if is_working {
            "Its thread is working".to_string()
        } else if checkout.changed_files > 0 {
            match checkout.changed_files {
                1 => "Uncommitted changes in 1 file".to_string(),
                files => format!("Uncommitted changes in {files} files"),
            }
        } else if let Some(own_work) = &checkout.own_work {
            own_work.clone()
        } else {
            thread_state(&threads, checkout, crate::clock::now())
        };
        let tag = if is_working {
            Some(working_tag())
        } else if checkout.has_changes() {
            Some(("Has changes", Color::Success))
        } else {
            None
        };
        let name: SharedString = checkout
            .branch
            .clone()
            .or_else(|| {
                checkout
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default()
            .into();
        let key = (client.read(cx).machine(), checkout.path.clone());
        let (doing, failure) = match self.storage_page.checkout_work.get(&key) {
            Some(CheckoutWork::Deleting) => (Some("Deleting…"), None),
            Some(CheckoutWork::Cleaning) => (Some("Cleaning…"), None),
            Some(CheckoutWork::Failed(failure)) => (None, Some(failure.clone())),
            None => (None, None),
        };
        let mut buttons = Vec::new();
        if checkout.kind == WorkspaceKind::Pasture && !is_working && checkout.build_bytes > 0 {
            buttons.push(self.render_clean_pasture_button(
                client,
                key,
                name.clone(),
                checkout.build_bytes,
                is_touch,
                cx,
            ));
        }
        if tag.is_none() {
            let client = client.clone();
            let checkout = checkout.clone();
            let name = name.clone();
            buttons.push(trash_button(
                format!("storage-delete-checkout-{name}"),
                is_touch,
                cx.listener(move |this, _, _, cx| {
                    this.confirm_delete_checkout(&client, &checkout, &name, cx)
                }),
            ));
        }
        let end = match doing {
            Some(doing) => {
                let selector = format!("storage-doing-checkout-{name}");
                div()
                    .debug_selector(move || selector)
                    .child(Label::new(doing).size(LabelSize::Small).color(Color::Muted))
                    .into_any_element()
            }
            None => h_flex().gap_0p5().children(buttons).into_any_element(),
        };
        let failure = failure.map(|failure| {
            let selector = format!("storage-failed-checkout-{name}");
            div()
                .debug_selector(move || selector)
                .pl(CHECKOUT_FAILURE_INDENT)
                .pr_3()
                .pb_2()
                .child(
                    Label::new(failure)
                        .size(LabelSize::Small)
                        .color(Color::Error),
                )
        });
        let row = render_storage_row(
            StorageRow {
                selector: format!("storage-checkout-{name}"),
                lead: Icon::new(workspace_icon(checkout.kind))
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                name,
                detail: Some(format!("{project} · {} · {state}", checkout.kind.label()).into()),
                tag,
                bytes: checkout.bytes,
                when: None,
                end: Some(end),
                is_indented: false,
            },
            cx,
        );
        // Pastures of one project can be on the same branch, so the row's id is kept apart by
        // its path's, or their hovers would be one.
        div()
            .id(SharedString::from(
                checkout.path.to_string_lossy().into_owned(),
            ))
            .child(row)
            .children(failure)
            .into_any_element()
    }

    pub(super) fn render_node_row(
        &self,
        client: &Entity<ServerClient>,
        version: &str,
        bytes: u64,
        in_use: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let major = version_major(version).to_string();
        let name = format!("Node.js {major}");
        let client = client.clone();
        let button = row_button("storage-delete-node", "Delete")
            .disabled(in_use)
            .when(in_use, |button| {
                button.tooltip(Tooltip::text(
                    "An agent is running on it. Stop its threads to delete it.",
                ))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let request = this.clear_request(
                    &client,
                    StorageCache::Node,
                    ConfirmRequest::delete_storage(
                        format!("Delete Node.js {major}?"),
                        format!(
                            "It takes {}. It's downloaded again when an agent needs it.",
                            format_size(bytes)
                        ),
                        |_, _| {},
                    ),
                    cx,
                );
                cx.emit(SettingsPageEvent::Confirm(request));
            }));
        render_storage_row(
            StorageRow {
                selector: "storage-node".into(),
                lead: Icon::new(IconName::Box)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                name: name.into(),
                detail: Some(
                    "Downloaded for agents that run on Node; downloaded again when one needs it"
                        .into(),
                ),
                tag: None,
                bytes,
                when: None,
                end: Some(
                    div()
                        .debug_selector(|| "storage-delete-node".into())
                        .child(button)
                        .into_any_element(),
                ),
                is_indented: false,
            },
            cx,
        )
    }

    /// The registry's cache or the server's log, which Clear empties.
    pub(super) fn render_cache_row(
        &self,
        client: &Entity<ServerClient>,
        cache: StorageCache,
        bytes: u64,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (selector, icon, name, detail) = match cache {
            StorageCache::RegistryCache => (
                "storage-registry-cache",
                IconName::AcpRegistry,
                "Registry cache",
                "The ACP Registry's list and icons, fetched again when needed",
            ),
            StorageCache::ServerLog => (
                "storage-server-log",
                IconName::FileTextOutlined,
                "Server log",
                "Started over when it passes its limit",
            ),
            StorageCache::Node => unreachable!("Node.js has a row of its own"),
        };
        let client = client.clone();
        let button = row_button(format!("{selector}-clear"), "Clear")
            .disabled(bytes == 0)
            .on_click(cx.listener(move |this, _, _, cx| {
                let size = format_size(bytes);
                let confirm = match cache {
                    StorageCache::RegistryCache => ConfirmRequest::clear_storage(
                        "Clear the registry cache?",
                        format!(
                            "It takes {size}: the ACP Registry's list and icons, fetched again \
                             at once."
                        ),
                        |_, _| {},
                    ),
                    _ => ConfirmRequest::clear_storage(
                        "Clear the server's log?",
                        format!("It takes {size}. What the server logged so far is gone."),
                        |_, _| {},
                    ),
                };
                let request = this.clear_request(&client, cache, confirm, cx);
                cx.emit(SettingsPageEvent::Confirm(request));
            }));
        render_storage_row(
            StorageRow {
                selector: selector.into(),
                lead: Icon::new(icon)
                    .size(IconSize::Small)
                    .color(Color::Muted)
                    .into_any_element(),
                name: name.into(),
                detail: Some(detail.into()),
                tag: None,
                bytes,
                when: None,
                end: Some(
                    div()
                        .debug_selector(move || format!("{selector}-clear"))
                        .child(button)
                        .into_any_element(),
                ),
                is_indented: false,
            },
            cx,
        )
    }

    /// `confirm`, sending the Delete or Clear once it's agreed to.
    fn clear_request(
        &self,
        client: &Entity<ServerClient>,
        cache: StorageCache,
        confirm: ConfirmRequest,
        cx: &mut Context<Self>,
    ) -> ConfirmRequest {
        let page = cx.weak_entity();
        let client = client.clone();
        ConfirmRequest {
            on_confirm: std::rc::Rc::new(move |_, cx| {
                let client = client.clone();
                page.update(cx, |page, cx| page.clear_storage(&client, cache, cx))
                    .log_err();
            }),
            ..confirm
        }
    }

    fn clear_storage(
        &mut self,
        client: &Entity<ServerClient>,
        cache: StorageCache,
        cx: &mut Context<Self>,
    ) {
        self.storage_page.error = None;
        let cleared = client.read(cx).clear_storage(cache, cx);
        cx.spawn(async move |this, cx| {
            let Err(error) = cleared.await else {
                return;
            };
            let what = match cache {
                StorageCache::Node => "Couldn't delete Node.js",
                StorageCache::ServerLog => "Couldn't clear the server's log",
                StorageCache::RegistryCache => "Couldn't clear the registry cache",
            };
            this.update(cx, |this, cx| {
                this.storage_page.error = Some(format!("{what}: {error:#}").into());
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    fn confirm_delete_thread(
        &mut self,
        machine: MachineId,
        thread_id: ThreadId,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.machines.read(cx).projects(machine, cx) else {
            return;
        };
        let Some(thread) = store.read(cx).thread(thread_id).cloned() else {
            return;
        };
        let client = self.machines.read(cx).client(machine, cx);
        let bytes = client
            .and_then(|client| {
                client
                    .read(cx)
                    .storage()
                    .thread(thread_id)
                    .map(|thread| thread.bytes)
            })
            .unwrap_or_default();
        let size = format_size(bytes);
        let store_state = store.read(cx);
        let below = threads_deleted_with(store_state, &[thread_id])
            .map(|below| format!(", {below}"))
            .unwrap_or_default();
        let message = if thread.is_chat() {
            format!(
                "It takes {size}: its conversation, images{below} and folder. This can't be \
                 undone."
            )
        } else {
            // What becomes of its checkout, only when it has one.
            let checkout = match store_state.workspace_removed_on_delete(thread_id, cx) {
                Some(kind) => format!(
                    " Its {} goes too, unless it has changes or another thread uses it.",
                    kind.label().to_lowercase()
                ),
                None => store_state
                    .thread_and_subthreads(thread_id)
                    .into_iter()
                    .find_map(|id| store_state.thread_workspace(id))
                    .map(|workspace| {
                        format!(" Its {} stays.", workspace.kind.label().to_lowercase())
                    })
                    .unwrap_or_default(),
            };
            let what = match below.is_empty() {
                true => "its conversation and images".to_string(),
                false => format!("its conversation, images{below}"),
            };
            format!("It takes {size}: {what}.{checkout} This can't be undone.")
        };
        let request = ConfirmRequest::delete_storage(
            format!("Delete “{}”?", thread.title),
            message,
            move |_, cx| {
                store.update(cx, |store, cx| store.delete_thread(thread_id, cx));
            },
        );
        cx.emit(SettingsPageEvent::Confirm(request));
    }

    fn confirm_delete_checkout(
        &mut self,
        client: &Entity<ServerClient>,
        checkout: &CheckoutStorage,
        name: &SharedString,
        cx: &mut Context<Self>,
    ) {
        let size = format_size(checkout.bytes);
        let (title, message) = match checkout.kind {
            WorkspaceKind::Worktree => (
                format!("Delete the {name} worktree?"),
                format!(
                    "It takes {size}. Its folder is deleted from disk, and its branch stays. \
                     This can't be undone."
                ),
            ),
            WorkspaceKind::Pasture => (
                format!("Delete the {name} pasture?"),
                format!(
                    "It takes {size}. Its folder, a copy of the project, is deleted from disk. \
                     This can't be undone."
                ),
            ),
        };
        let page = cx.weak_entity();
        let client = client.clone();
        let path = checkout.path.clone();
        let name = name.clone();
        let request = ConfirmRequest::delete_storage(title, message, move |_, cx| {
            let machine = client.read(cx).machine();
            let store = client.read(cx).projects().clone();
            let removal = store.read(cx).remove_workspace(path.clone(), false, cx);
            let checkout = (machine, path.clone());
            let name = name.clone();
            let failure = async move {
                let failure = match removal.await {
                    Ok(WorkspaceRemoval::NeedsConfirmation(reason)) => reason,
                    Ok(_) => return None,
                    Err(error) => format!("{error:#}"),
                };
                Some(SharedString::from(format!(
                    "Couldn't delete {name}: {failure}"
                )))
            };
            page.update(cx, |page, cx| {
                page.track_checkout_work(checkout, CheckoutWork::Deleting, failure, cx)
            })
            .log_err();
        });
        cx.emit(SettingsPageEvent::Confirm(request));
    }
}

/// The chats, and the other threads by project, with their sizes, biggest first. Only those
/// the thread lists show: subthreads count in their thread, and drafts keep nothing.
pub(super) fn listed_threads(
    storage: &Storage,
    store: &ProjectStore,
) -> (Vec<ThreadRow>, Vec<ProjectThreads>) {
    let mut chats = Vec::new();
    let mut projects: BTreeMap<ProjectId, Vec<ThreadRow>> = BTreeMap::new();
    for measured in &storage.threads {
        let Some(thread) = store.thread(measured.thread_id) else {
            continue;
        };
        let row = ThreadRow {
            id: thread.id,
            title: thread.title.clone().into(),
            bytes: measured.bytes,
            last_used: thread.last_activity_at,
            is_chat: thread.is_chat(),
            is_archived: thread.archived_at.is_some(),
            is_working: store
                .thread_and_subthreads(thread.id)
                .into_iter()
                .any(|thread_id| store.is_thread_working(thread_id)),
        };
        if row.is_chat {
            chats.push(row);
        } else {
            projects.entry(thread.project_id).or_default().push(row);
        }
    }
    chats.sort_by_key(|chat| std::cmp::Reverse(chat.bytes));
    let mut projects: Vec<ProjectThreads> = projects
        .into_iter()
        .map(|(project_id, mut threads)| {
            threads.sort_by_key(|thread| std::cmp::Reverse(thread.bytes));
            ProjectThreads {
                project_id,
                bytes: threads.iter().map(|thread| thread.bytes).sum(),
                threads,
            }
        })
        .collect();
    projects.sort_by_key(|project| std::cmp::Reverse(project.bytes));
    (chats, projects)
}

/// The threads that work in each worktree and pasture, gone through once for all of them.
pub(super) fn threads_by_folder(
    checkouts: &[CheckoutStorage],
    store: &ProjectStore,
) -> HashMap<PathBuf, Vec<ThreadId>> {
    let mut folders: HashMap<PathBuf, Vec<ThreadId>> = checkouts
        .iter()
        .map(|checkout| (checkout.path.clone(), Vec::new()))
        .collect();
    if folders.is_empty() {
        return folders;
    }
    for thread in store.threads() {
        if let Some(folder) = store.thread_folder(thread.id)
            && let Some(threads) = folders.get_mut(&folder)
        {
            threads.push(thread.id);
        }
    }
    folders
}

/// The tag of a thread at work, and of a checkout one works in.
fn working_tag() -> (&'static str, Color) {
    let working = ThreadStatus::Working;
    (working.label(), working.color())
}

/// What a checkout's threads did last, when none is working: the newest one's.
pub(super) fn thread_state(
    threads: &[&Thread],
    checkout: &CheckoutStorage,
    now: SystemTime,
) -> String {
    let Some(thread) = threads.iter().max_by_key(|thread| thread.last_activity_at) else {
        if checkout.thread_deleted {
            return "Its thread was deleted".to_string();
        }
        return format!(
            "No thread uses this {}",
            checkout.kind.label().to_lowercase()
        );
    };
    match (thread.archived_at, thread.last_activity_at) {
        (Some(archived_at), _) => {
            format!("Its thread was archived {}", format_ago(archived_at, now))
        }
        (None, Some(last_activity_at)) => {
            format!("Its thread finished {}", format_ago(last_activity_at, now))
        }
        (None, None) => "Its thread finished".to_string(),
    }
}

pub(super) fn version_major(version: &str) -> &str {
    let version = version.trim_start_matches('v');
    version.split('.').next().unwrap_or(version)
}
