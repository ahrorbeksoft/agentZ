//! A thread's files, in its thread panel (`design/panels`, topics 12 to 14; `design/december-26`,
//! topic 12 A): the way back and a field on the top line, over Zed's project panel rows (24 px,
//! 20 px indents with faint guides, folder icons and the icon theme's file icons, no chevrons,
//! names colored as git sees them), the folders, a thin line, then the files. Typing in the
//! field replaces the tree with a flat ranked list, as the @ menu lists files. A file picked
//! opens in the tabbed panel's viewer (`file_viewer.rs`). `file_explorer/tree.rs` builds the
//! rows.

mod render;
#[cfg(test)]
mod tests;
mod tree;

pub(crate) use render::{LEFT_PADDING, ROW_HEIGHT, render_icon};

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agentz_protocol::{FileListing, FilesOf, GitFileStatus, Request, Response};
use collections::{HashMap, HashSet};
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding,
    Subscription, Task, UniformListScrollHandle,
};
use search_folding::{SearchText as _, typed_line};
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;
use util::ResultExt as _;

use crate::project_store::ProjectStore;
use crate::server_client::ServerClient;
use tree::FileTree;

const KEY_CONTEXT: &str = "FileExplorer";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

pub enum FileExplorerEvent {
    /// A file picked, by its whole path on its machine, at the line its search ended with.
    Open { path: PathBuf, line: Option<u32> },
    /// Escape with nothing typed, or ‹: what it took the place of comes back.
    Back,
}

/// A row the list shows: in the tree, or a search's result.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    /// Relative to the thread's folder, with `/` between names.
    pub path: String,
    pub is_dir: bool,
    pub depth: usize,
    pub is_expanded: bool,
    /// A search's matched letters, by byte in the name, then in the folder.
    pub name_matches: Vec<usize>,
    pub folder_matches: Vec<usize>,
}

impl Row {
    pub(crate) fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub(crate) fn folder(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(folder, _)| folder)
    }

    /// A folder the user seldom opens, as `.github`.
    fn is_dot_folder(&self) -> bool {
        self.is_dir && self.name().starts_with('.')
    }
}

pub struct FileExplorer {
    client: Entity<ServerClient>,
    files: FilesOf,
    query: Entity<TextInput>,
    /// The focus while the search waits to be pressed.
    browse_focus: FocusHandle,
    /// On a phone the search would bring its keyboard up over the files, most often opened to
    /// look through.
    search_waits: bool,
    root: Option<PathBuf>,
    tree: FileTree,
    statuses: HashMap<String, GitFileStatus>,
    /// Each folder's strongest status inside, which its name is drawn in.
    folder_statuses: HashMap<String, GitFileStatus>,
    error: Option<SharedString>,
    is_loading: bool,
    expanded: HashSet<String>,
    /// The rows shown: the tree's open folders, or a search's results.
    rows: Vec<Row>,
    selected: Option<usize>,
    /// The file open in the thread's place, relative to the folder, marked in the tree.
    open_file: Option<String>,
    /// The file to open the tree to once the folder is listed.
    revealing: Option<PathBuf>,
    /// The open file is still to be scrolled to, once it has a row.
    is_scrolling_to_file: bool,
    scroll: UniformListScrollHandle,
    /// ‹ is before the field: nothing over the explorer goes back.
    has_way_back: bool,
    /// It's on screen. A hidden one isn't listed again until it's opened, which does.
    is_shown: bool,
    /// The folder may have changed since it was listed, out of sight.
    is_stale: bool,
    /// Whether the machine was connected when last heard of, to list again once it's back.
    is_online: bool,
    /// When the thread last finished a turn, to list again after the next one.
    completed_at: Option<SystemTime>,
    _load: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FileExplorerEvent> for FileExplorer {}

impl Focusable for FileExplorer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.search_waits {
            self.browse_focus.clone()
        } else {
            self.query.focus_handle(cx)
        }
    }
}

impl FileExplorer {
    pub fn new(client: Entity<ServerClient>, files: FilesOf, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| TextInput::new("Find a file…", cx));
        let store = client.read(cx).projects().clone();
        let completed_at = last_completed_at(&files, store.read(cx));
        let subscriptions = vec![
            cx.subscribe(&query, |this, _, _: &TextInputEvent, cx| {
                this.selected = None;
                this.refresh_rows(cx);
            }),
            cx.observe(&store, |this, store, cx| {
                let completed_at = last_completed_at(&this.files, store.read(cx));
                if completed_at != this.completed_at {
                    this.completed_at = completed_at;
                    this.reload_in_sight(cx);
                }
            }),
            // A listing fails at once while the machine is away.
            cx.observe(&client, |this, client, cx| {
                let was_online =
                    std::mem::replace(&mut this.is_online, client.read(cx).is_online());
                if this.is_online && !was_online {
                    this.reload_in_sight(cx);
                }
            }),
        ];
        let mut this = Self {
            is_online: client.read(cx).is_online(),
            client,
            files,
            query,
            browse_focus: cx.focus_handle(),
            search_waits: false,
            root: None,
            tree: FileTree::default(),
            statuses: HashMap::default(),
            folder_statuses: HashMap::default(),
            error: None,
            is_loading: false,
            expanded: HashSet::default(),
            rows: Vec::new(),
            selected: None,
            open_file: None,
            revealing: None,
            is_scrolling_to_file: false,
            scroll: UniformListScrollHandle::new(),
            has_way_back: false,
            is_shown: true,
            is_stale: false,
            completed_at,
            _load: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.reload(cx);
        this
    }

    pub fn set_way_back(&mut self, has_way_back: bool, cx: &mut Context<Self>) {
        self.has_way_back = has_way_back;
        cx.notify();
    }

    pub fn set_search_waits(&mut self, search_waits: bool) {
        self.search_waits = search_waits;
    }

    pub fn is_shown(&self) -> bool {
        self.is_shown
    }

    /// Whether it's in sight. Back in sight, it lists what changed meanwhile.
    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        if is_shown && self.is_stale {
            self.reload(cx);
        }
    }

    fn reload_in_sight(&mut self, cx: &mut Context<Self>) {
        if self.is_shown {
            self.reload(cx);
        } else {
            self.is_stale = true;
        }
    }

    /// Lists the folder again, with what git says changed.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let client = self.client.read(cx);
        let files = client.request(Request::ListFiles(self.files.clone()));
        let statuses = client.request(Request::FileStatuses(self.files.clone()));
        self.is_loading = true;
        self.is_stale = false;
        self._load = cx.spawn(async move |this, cx| {
            let files = files.await;
            // Colors are a nicety: a server that can't say still lists.
            let statuses = statuses.await.log_err();
            this.update(cx, |this, cx| {
                this.is_loading = false;
                let selected = this
                    .selected
                    .and_then(|selected| this.rows.get(selected))
                    .map(|row| row.path.clone());
                match files {
                    Ok(Response::Files(listing)) => this.set_listing(listing),
                    Ok(response) => {
                        log::error!("unexpected answer to listing files: {response:?}");
                        this.error = Some("Couldn't list the files".into());
                    }
                    Err(error) => {
                        this.error = Some(format!("Couldn't list the files: {error:#}").into());
                    }
                }
                if let Some(Response::FileStatuses(statuses)) = statuses {
                    this.statuses = statuses
                        .into_iter()
                        .map(|status| (status.path, status.status))
                        .collect();
                    this.folder_statuses = folder_statuses(&this.statuses);
                }
                this.refresh_rows(cx);
                // The rows moved under it, and Enter would open another file.
                this.selected =
                    selected.and_then(|path| this.rows.iter().position(|row| row.path == path));
            })
            .log_err();
        });
        cx.notify();
    }

    fn set_listing(&mut self, listing: FileListing) {
        self.error = None;
        self.tree = FileTree::new(&listing.entries);
        self.root = Some(listing.root);
    }

    fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).plain_text()
    }

    pub(crate) fn has_search(&self, cx: &App) -> bool {
        !self.query_text(cx).is_empty()
    }

    /// Readies the field for a new search: what's typed there is selected, or gone.
    pub(crate) fn begin_search(&mut self, keeps_search: bool, cx: &mut Context<Self>) {
        self.query.update(cx, |query, cx| {
            if keeps_search {
                query.select_all_text(cx);
            } else if !query.text().is_empty() {
                query.set_text("", cx);
            }
        });
    }

    /// The rows again: the search's results while something's typed, or else the tree.
    fn refresh_rows(&mut self, cx: &mut Context<Self>) {
        self.open_to_file();
        let query = self.query_text(cx);
        self.rows = if query.trim().is_empty() {
            self.tree.visible_rows(&self.expanded)
        } else {
            self.tree.search(query.trim())
        };
        if self
            .selected
            .is_some_and(|selected| selected >= self.rows.len())
        {
            self.selected = None;
        }
        // Once: after that the tree stays where the user scrolls it.
        if self.is_scrolling_to_file
            && query.trim().is_empty()
            && let Some(row) = self.open_file_row()
        {
            self.is_scrolling_to_file = false;
            self.scroll
                .scroll_to_item(self.place_of(row), gpui::ScrollStrategy::Center);
        }
        cx.notify();
    }

    /// Opens the tree to `file` and marks it, once it's listed. One outside the folder leaves
    /// nothing marked.
    pub fn reveal(&mut self, file: &Path, cx: &mut Context<Self>) {
        self.open_file = None;
        self.selected = None;
        self.is_scrolling_to_file = false;
        self.revealing = Some(file.to_path_buf());
        self.refresh_rows(cx);
        // The agent may have just written it.
        if !self.is_loading
            && let Some(open) = &self.open_file
            && !self.tree.has_file(open)
        {
            self.reload(cx);
        }
    }

    /// Opens the folders around the file being revealed, once the thread's folder is known.
    fn open_to_file(&mut self) {
        let Some(root) = &self.root else {
            return;
        };
        let Some(file) = self.revealing.take() else {
            return;
        };
        self.open_file = file
            .strip_prefix(root)
            .ok()
            .map(|path| path.to_string_lossy().replace('\\', "/"));
        self.is_scrolling_to_file = self.open_file.is_some();
        let mut path = self.open_file.as_deref().unwrap_or_default();
        while let Some((folder, _)) = path.rsplit_once('/') {
            self.expanded.insert(folder.to_string());
            path = folder;
        }
    }

    /// The top folder's first file, which the thin line is before. Inside the folders there's
    /// none, nor with no folder before it or in a search's results, which are all files.
    fn first_file(&self) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.depth == 0 && !row.is_dir)
            .filter(|first| *first > 0)
    }

    /// A row's place in the list, where the thin line has one of its own.
    fn place_of(&self, row: usize) -> usize {
        row + usize::from(self.first_file().is_some_and(|first| row >= first))
    }

    fn open_file_row(&self) -> Option<usize> {
        let open = self.open_file.as_deref()?;
        self.rows.iter().position(|row| row.path == open)
    }

    /// A folder opens or closes; a file opens in the viewer.
    pub(crate) fn activate(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index).cloned() else {
            return;
        };
        self.selected = Some(index);
        let query = self.query_text(cx);
        let query = query.trim();
        if row.is_dir && query.is_empty() {
            if !self.expanded.remove(&row.path) {
                self.expanded.insert(row.path);
            }
            self.refresh_rows(cx);
        } else if let Some(root) = &self.root {
            cx.emit(FileExplorerEvent::Open {
                path: root.join(&row.path),
                // A file with a colon in its name was found by it.
                line: typed_line(query).filter(|_| !row.path.search_contains(query)),
            });
        }
        cx.notify();
    }

    fn select_next(&mut self, _: &menu::SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.move_selection(1, cx);
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_selection(-1, cx);
    }

    fn move_selection(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        let last = self.rows.len() - 1;
        let next = match self.selected.or_else(|| self.open_file_row()) {
            None if by > 0 => 0,
            None => last,
            Some(selected) => selected.saturating_add_signed(by).min(last),
        };
        self.selected = Some(next);
        self.scroll
            .scroll_to_item(self.place_of(next), gpui::ScrollStrategy::Nearest);
        cx.notify();
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        // A search opens its best match with Enter alone.
        let index = self
            .selected
            .or_else(|| (!self.query_text(cx).trim().is_empty()).then_some(0));
        if let Some(index) = index {
            self.activate(index, cx);
        }
    }

    /// Escape clears the search, or with nothing typed goes back to the thread panel.
    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.query_text(cx).is_empty() {
            cx.emit(FileExplorerEvent::Back);
        } else {
            self.query.update(cx, |query, cx| query.set_text("", cx));
        }
    }

    /// The color git's view of a row gives its name: a folder takes what changed inside it.
    pub(crate) fn status_color(&self, row: &Row) -> Option<Color> {
        let statuses = if row.is_dir {
            &self.folder_statuses
        } else {
            &self.statuses
        };
        let status = *statuses.get(&row.path)?;
        Some(match status {
            GitFileStatus::Modified => Color::Modified,
            GitFileStatus::Added | GitFileStatus::Untracked => Color::Created,
            GitFileStatus::Deleted => Color::Deleted,
            GitFileStatus::Conflicted => Color::Conflict,
        })
    }

    #[cfg(test)]
    pub(crate) fn rows(&self) -> &[Row] {
        &self.rows
    }
}

/// When the thread whose files these are last finished a turn.
fn last_completed_at(files: &FilesOf, store: &ProjectStore) -> Option<SystemTime> {
    let FilesOf::Thread(thread) = files else {
        return None;
    };
    store.thread(*thread)?.completed_at
}

/// Each folder's strongest status inside, by what changed in it.
fn folder_statuses(statuses: &HashMap<String, GitFileStatus>) -> HashMap<String, GitFileStatus> {
    let mut folders: HashMap<String, GitFileStatus> = HashMap::default();
    for (path, status) in statuses {
        let mut path = path.as_str();
        while let Some((folder, _)) = path.rsplit_once('/') {
            // The folders around it have one as strong as well.
            if folders
                .get(folder)
                .is_some_and(|known| status_rank(*known) >= status_rank(*status))
            {
                break;
            }
            folders.insert(folder.to_string(), *status);
            path = folder;
        }
    }
    folders
}

/// Which status a folder shows when several changed inside it: a conflict first, then a change,
/// then a deletion, then what's new.
fn status_rank(status: GitFileStatus) -> u8 {
    match status {
        GitFileStatus::Conflicted => 4,
        GitFileStatus::Modified => 3,
        GitFileStatus::Deleted => 2,
        GitFileStatus::Added | GitFileStatus::Untracked => 1,
    }
}
