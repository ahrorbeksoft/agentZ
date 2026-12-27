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

use std::path::{Path, PathBuf};
use std::rc::Rc;

use agentz_protocol::{FileListing, FilesOf, GitFileStatus, Request, Response};
use collections::{HashMap, HashSet};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, Subscription, Task, UniformListScrollHandle,
};
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;
use util::ResultExt as _;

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
    /// A file picked, by its whole path on its machine.
    Open(PathBuf),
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

type SidebarRow = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

pub struct FileExplorer {
    client: Entity<ServerClient>,
    files: FilesOf,
    query: Entity<TextInput>,
    root: Option<PathBuf>,
    tree: FileTree,
    statuses: HashMap<String, GitFileStatus>,
    error: Option<SharedString>,
    is_loading: bool,
    expanded: HashSet<String>,
    /// The rows shown: the tree's open folders, or a search's results.
    rows: Vec<Row>,
    selected: Option<usize>,
    /// The file open in Full Screen, relative to the folder, marked in the tree.
    open_file: Option<String>,
    /// The file to open the tree to once the folder is listed.
    revealing: Option<PathBuf>,
    /// The open file is still to be scrolled to, once it has a row.
    is_scrolling_to_file: bool,
    scroll: UniformListScrollHandle,
    /// What the sidebar shows between the field and the tree, in Workspace mode.
    sidebar_row: Option<SidebarRow>,
    /// ‹ is before the field: nothing over the explorer goes back.
    has_way_back: bool,
    _load: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FileExplorerEvent> for FileExplorer {}

impl Focusable for FileExplorer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.query.focus_handle(cx)
    }
}

impl FileExplorer {
    pub fn new(client: Entity<ServerClient>, files: FilesOf, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| TextInput::new("Find a file…", cx));
        let subscriptions = vec![cx.subscribe(&query, |this, _, _: &TextInputEvent, cx| {
            this.selected = None;
            this.refresh_rows(cx);
        })];
        let mut this = Self {
            client,
            files,
            query,
            root: None,
            tree: FileTree::default(),
            statuses: HashMap::default(),
            error: None,
            is_loading: false,
            expanded: HashSet::default(),
            rows: Vec::new(),
            selected: None,
            open_file: None,
            revealing: None,
            is_scrolling_to_file: false,
            scroll: UniformListScrollHandle::new(),
            sidebar_row: None,
            has_way_back: false,
            _load: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.reload(cx);
        this
    }

    /// Drawn as the sidebar: its field in the toolbar, then `row`, then the tree.
    pub fn in_sidebar(mut self, row: SidebarRow, cx: &mut Context<Self>) -> Self {
        self.sidebar_row = Some(row);
        self.query
            .update(cx, |query, cx| query.set_placeholder("Search files", cx));
        self
    }

    pub fn set_way_back(&mut self, has_way_back: bool, cx: &mut Context<Self>) {
        self.has_way_back = has_way_back;
        cx.notify();
    }

    /// Lists the folder again, with what git says changed.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let client = self.client.read(cx);
        let files = client.request(Request::ListFiles(self.files.clone()));
        let statuses = client.request(Request::FileStatuses(self.files.clone()));
        self.is_loading = true;
        self._load = cx.spawn(async move |this, cx| {
            let files = files.await;
            // Colors are a nicety: a server that can't say still lists.
            let statuses = statuses.await.log_err();
            this.update(cx, |this, cx| {
                this.is_loading = false;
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
                }
                this.refresh_rows(cx);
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
    }

    /// Marks the file in focus, opening the tree to it, or none.
    pub fn set_open_file(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        match file {
            Some(file) => self.reveal(&file, cx),
            None => {
                self.open_file = None;
                self.revealing = None;
                cx.notify();
            }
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
        if row.is_dir && self.query_text(cx).trim().is_empty() {
            if !self.expanded.remove(&row.path) {
                self.expanded.insert(row.path);
            }
            self.refresh_rows(cx);
        } else if let Some(root) = &self.root {
            cx.emit(FileExplorerEvent::Open(root.join(&row.path)));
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
        let status = if row.is_dir {
            let prefix = format!("{}/", row.path);
            self.statuses
                .iter()
                .filter(|(path, _)| path.starts_with(&prefix))
                .map(|(_, status)| *status)
                .max_by_key(|status| status_rank(*status))?
        } else {
            *self.statuses.get(&row.path)?
        };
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
