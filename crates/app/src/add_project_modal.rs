//! Adding a project when there are other machines (t3code's add-project palette): pick the
//! machine, then type the folder's path there with its folders suggested as you go. This Mac's
//! folders come from the system's folder picker instead, or are typed here too where there's
//! no picker (a Linux desktop without a portal for one).

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::DirectoryEntry;
use gpui::{
    AnyElement, App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, ScrollHandle, Subscription, Task, Window, actions,
};
use text_input::{TextInput, TextInputEvent};
use ui::{ListItem, ListItemSpacing, Tooltip, WithScrollbar as _, prelude::*};

use crate::clone_project::CloneLink;
use crate::controls::{NO_MATCHES, error_line};
use crate::dialog_layout::{
    DialogFrame, PICKER_WIDTH, dialog_surface, in_sheet, sheet_header, sheet_header_action,
    sheet_search_field,
};
use crate::machines::{MachineId, Machines, ProjectKey};
use crate::quick_loading::loading_line;
use crate::server_client::ServerClient;
use search_folding::{SearchText as _, fold_search_text};

const KEY_CONTEXT: &str = "AddProjectModal";
/// Typing fast shouldn't send the machine a listing request per keystroke.
const BROWSE_DEBOUNCE: Duration = Duration::from_millis(80);

actions!(
    add_project,
    [
        /// Completes the path to the selected folder, as a shell's Tab does.
        CompleteFolder,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("tab", CompleteFolder, Some(KEY_CONTEXT)),
    ]);
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Machine,
    Path(MachineId),
}

#[derive(Clone)]
enum PathRow {
    /// Adds the typed path.
    Add(String),
    Folder(DirectoryEntry),
}

/// The folders a machine suggested for a path as it was typed, or why it couldn't.
#[derive(Default)]
struct Listing {
    /// `None` before the first answer.
    text: Option<String>,
    folders: Vec<DirectoryEntry>,
    error: Option<SharedString>,
}

impl Listing {
    /// The folders for what's typed now, when the listing answers it: it was made for that
    /// path, or for a shorter start of the same folder's name, whose folders are narrowed as
    /// the server would. `None` when the machine has to list again.
    fn answers(&self, typed: &str) -> Option<Vec<DirectoryEntry>> {
        let (listed_parent, listed_start) = split_path(self.text.as_deref()?);
        let (parent, start) = split_path(typed);
        let start = start.to_lowercase();
        if self.error.is_some()
            || parent != listed_parent
            || !start.starts_with(&listed_start.to_lowercase())
        {
            return None;
        }
        Some(
            self.folders
                .iter()
                .filter(|folder| folder.name.to_lowercase().starts_with(&start))
                .cloned()
                .collect(),
        )
    }
}

/// The folder a typed path lists and the start of the name typed after it, as
/// `Request::BrowseDirectories` splits it.
fn split_path(typed: &str) -> (&str, &str) {
    match typed.trim() {
        "" | "~" => ("~", ""),
        typed => typed.rsplit_once('/').unwrap_or(("", typed)),
    }
}

pub enum AddProjectModalEvent {
    ProjectAdded(ProjectKey),
    /// This Mac was picked; its folders come from the system's picker.
    ChooseLocalFolder,
    /// A repository's link was typed in place of a folder or a machine.
    Clone {
        machine: Option<MachineId>,
        typed: String,
    },
}

pub struct AddProjectModal {
    machines: Entity<Machines>,
    input: Entity<TextInput>,
    step: Step,
    /// Whether the machine was left to pick here, so the path step can go back to it.
    picks_machine: bool,
    machine_rows: Vec<MachineId>,
    path_rows: Vec<PathRow>,
    /// What the machine last listed. While the next answer is on its way, its rows stay, but
    /// Tab waits for the answer.
    listing: Listing,
    /// Tab was pressed before the machine listed the typed path: it completes once it has.
    completes_when_listed: bool,
    selected_index: usize,
    scroll_handle: ScrollHandle,
    adding: bool,
    error: Option<SharedString>,
    _browse: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for AddProjectModal {}
impl EventEmitter<AddProjectModalEvent> for AddProjectModal {}

impl Focusable for AddProjectModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl AddProjectModal {
    /// With no `machine`, the user picks the machine first.
    pub fn new(machine: Option<MachineId>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let machines = Machines::global(cx);
        let input = cx.new(|cx| TextInput::new("", cx));
        let subscriptions = vec![
            cx.subscribe(&input, |this, _, _: &TextInputEvent, cx| {
                this.input_changed(cx)
            }),
            cx.observe(&machines, |this, _, cx| this.update_rows(cx)),
        ];
        window.focus(&input.focus_handle(cx), cx);
        let mut this = Self {
            machines,
            input,
            step: Step::Machine,
            picks_machine: machine.is_none(),
            machine_rows: Vec::new(),
            path_rows: Vec::new(),
            listing: Listing::default(),
            completes_when_listed: false,
            selected_index: 0,
            scroll_handle: ScrollHandle::new(),
            adding: false,
            error: None,
            _browse: Task::ready(()),
            _subscriptions: subscriptions,
        };
        match machine {
            Some(machine) => this.go_to(Step::Path(machine), cx),
            None => this.go_to(Step::Machine, cx),
        }
        this
    }

    /// Says why a folder picked outside the dialog wasn't added, with its path to try again,
    /// or why it couldn't be picked at all.
    pub fn with_error(
        self,
        path: Option<&Path>,
        error: SharedString,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(path) = path {
            let path = path.to_string_lossy().into_owned();
            self.input.update(cx, |input, cx| input.set_text(path, cx));
        }
        // A change of the field clears the error, and the ones made here are still to be heard.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            this.update(cx, |this, cx| {
                this.error = Some(error);
                cx.notify();
            })
            .ok();
        });
        self
    }

    /// The error shown and the path typed.
    #[cfg(test)]
    pub fn error_for_test(&self, cx: &App) -> (Option<SharedString>, String) {
        (self.error.clone(), self.input.read(cx).text().to_string())
    }

    fn client(&self, machine: MachineId, cx: &App) -> Option<Entity<ServerClient>> {
        self.machines.read(cx).client(machine, cx)
    }

    fn go_to(&mut self, step: Step, cx: &mut Context<Self>) {
        self.step = step;
        self.selected_index = 0;
        self.error = None;
        self.listing = Listing::default();
        self.completes_when_listed = false;
        self.scroll_handle.set_offset(gpui::point(px(0.), px(0.)));
        let (placeholder, text) = match step {
            Step::Machine => ("Search machines…", ""),
            Step::Path(_) => ("Path to the project's folder", "~/"),
        };
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, cx);
            input.set_text(text, cx);
        });
    }

    fn input_changed(&mut self, cx: &mut Context<Self>) {
        if let Step::Path(_) = self.step
            && let Some(restarted) = restarted_path(self.input.read(cx).text())
        {
            let restarted = restarted.to_string();
            // Setting it changes the field again, which browses from there.
            self.input
                .update(cx, |input, cx| input.set_text(restarted, cx));
            return;
        }
        self.selected_index = 0;
        self.error = None;
        self.completes_when_listed = false;
        if let Step::Path(machine) = self.step {
            if self.clone_link(cx).is_some() {
                self.listing = Listing::default();
                self._browse = Task::ready(());
            } else {
                self.browse(machine, cx);
            }
        }
        self.update_rows(cx);
    }

    /// The repository whose link was pasted in place of a folder's path or a machine's name.
    fn clone_link(&self, cx: &App) -> Option<CloneLink> {
        CloneLink::pasted(self.input.read(cx).text())
    }

    fn clone_repository(&mut self, cx: &mut Context<Self>) {
        cx.emit(AddProjectModalEvent::Clone {
            machine: match self.step {
                Step::Machine => None,
                Step::Path(machine) => Some(machine),
            },
            typed: self.input.read(cx).text().to_string(),
        });
    }

    fn browse(&mut self, machine: MachineId, cx: &mut Context<Self>) {
        let Some(client) = self.client(machine, cx) else {
            return;
        };
        if !client.read(cx).is_online() {
            self.listing = Listing {
                error: Some(format!("{} is offline", client.read(cx).label()).into()),
                ..Default::default()
            };
            return;
        }
        let partial_path = self.input.read(cx).text().to_string();
        self._browse = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BROWSE_DEBOUNCE).await;
            let listing = client.update(cx, |client, cx| {
                client.browse_directories(partial_path.clone(), cx)
            });
            let listing = match listing.await {
                Ok(listing) => Listing {
                    text: Some(partial_path),
                    folders: listing.entries,
                    error: None,
                },
                Err(error) => Listing {
                    text: Some(partial_path),
                    folders: Vec::new(),
                    error: Some(format!("{error:#}").into()),
                },
            };
            this.update(cx, |this, cx| this.set_listing(listing, cx))
                .ok();
        });
    }

    /// The machine's answer for what's typed now: typing on drops the request before it.
    fn set_listing(&mut self, listing: Listing, cx: &mut Context<Self>) {
        self.listing = listing;
        self.update_rows(cx);
        if std::mem::take(&mut self.completes_when_listed)
            && let Some(folder) = self.first_folder()
        {
            self.enter_folder(&folder, cx);
        }
    }

    fn first_folder(&self) -> Option<DirectoryEntry> {
        self.path_rows.iter().find_map(|row| match row {
            PathRow::Folder(folder) => Some(folder.clone()),
            PathRow::Add(_) => None,
        })
    }

    fn update_rows(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().trim().to_string();
        match self.step {
            Step::Machine => {
                let query = fold_search_text(&query);
                let machines = self.machines.read(cx);
                self.machine_rows = machines
                    .clients()
                    .iter()
                    .map(|client| client.read(cx))
                    .filter(|client| query.is_empty() || client.label().search_contains(&query))
                    .map(|client| client.machine())
                    .collect();
            }
            Step::Path(_) => {
                let folders = self
                    .listing
                    .answers(&query)
                    .unwrap_or_else(|| self.listing.folders.clone());
                let add = (!query.is_empty()).then(|| PathRow::Add(query));
                self.path_rows = add
                    .into_iter()
                    .chain(folders.into_iter().map(PathRow::Folder))
                    .collect();
            }
        }
        self.selected_index = self.selected_index.min(self.row_count().saturating_sub(1));
        cx.notify();
    }

    fn row_count(&self) -> usize {
        match self.step {
            Step::Machine => self.machine_rows.len(),
            Step::Path(_) => self.path_rows.len(),
        }
    }

    fn select_next(&mut self, _: &menu::SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        let count = self.row_count();
        if count > 0 {
            self.selected_index = (self.selected_index + 1) % count;
            self.scroll_handle.scroll_to_item(self.selected_index);
            cx.notify();
        }
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.row_count();
        if count > 0 {
            self.selected_index = self.selected_index.checked_sub(1).unwrap_or(count - 1);
            self.scroll_handle.scroll_to_item(self.selected_index);
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if self.clone_link(cx).is_some() {
            return self.clone_repository(cx);
        }
        match self.step {
            Step::Machine => {
                if let Some(machine) = self.machine_rows.get(self.selected_index).copied() {
                    self.choose_machine(machine, cx);
                }
            }
            Step::Path(machine) => {
                if let Some(row) = self.path_rows.get(self.selected_index).cloned() {
                    self.choose_path_row(machine, row, cx);
                }
            }
        }
    }

    /// Goes into the selected folder, or the first one when the typed path is selected: once
    /// the machine has listed that path, if it hasn't yet.
    fn complete_folder(&mut self, _: &CompleteFolder, _: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.step, Step::Path(_)) {
            return;
        }
        if let Some(PathRow::Folder(folder)) = self.path_rows.get(self.selected_index).cloned() {
            self.enter_folder(&folder, cx);
        } else if self.is_listed(cx) {
            if let Some(folder) = self.first_folder() {
                self.enter_folder(&folder, cx);
            }
        } else {
            self.completes_when_listed = true;
        }
    }

    /// Whether the rows are the typed path's, not those of the one before it.
    fn is_listed(&self, cx: &App) -> bool {
        self.listing
            .answers(self.input.read(cx).text().trim())
            .is_some()
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.adding {
            return;
        }
        match self.step {
            Step::Path(_) if self.picks_machine => self.go_to(Step::Machine, cx),
            _ => cx.emit(DismissEvent),
        }
    }

    fn choose_machine(&mut self, machine: MachineId, cx: &mut Context<Self>) {
        // A browser's This Mac is the first machine it paired with, so its folders are browsed
        // as any other machine's are.
        let picks_local_folder = machine == MachineId::Local && cfg!(not(target_family = "wasm"));
        match machine {
            _ if picks_local_folder => cx.emit(AddProjectModalEvent::ChooseLocalFolder),
            _ => {
                if self.machines.read(cx).is_online(machine, cx) {
                    self.go_to(Step::Path(machine), cx);
                }
            }
        }
    }

    fn choose_path_row(&mut self, machine: MachineId, row: PathRow, cx: &mut Context<Self>) {
        match row {
            PathRow::Add(path) => self.add_project(machine, path, cx),
            PathRow::Folder(folder) => self.enter_folder(&folder, cx),
        }
    }

    /// Replaces the last part of the path the folder was listed for with the folder, keeping a
    /// leading `~` as typed.
    fn enter_folder(&mut self, folder: &DirectoryEntry, cx: &mut Context<Self>) {
        let listed = self.listing.text.as_deref().unwrap_or_default();
        let path = completed_path(listed, folder);
        self.input.update(cx, |input, cx| input.set_text(path, cx));
    }

    fn add_project(&mut self, machine: MachineId, path: String, cx: &mut Context<Self>) {
        if self.adding {
            return;
        }
        let Some(client) = self.client(machine, cx) else {
            return;
        };
        if !client.read(cx).is_online() {
            self.error = Some(format!("{} is offline", client.read(cx).label()).into());
            cx.notify();
            return;
        }
        let store = client.read(cx).projects().clone();
        let added = store.update(cx, |store, cx| store.add_project(PathBuf::from(path), cx));
        self.adding = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let added = added.await;
            this.update(cx, |this, cx| {
                this.adding = false;
                match added {
                    Ok(project) => cx.emit(AddProjectModalEvent::ProjectAdded(ProjectKey {
                        machine,
                        project,
                    })),
                    Err(error) => {
                        this.error = Some(format!("Couldn't add the project: {error:#}").into());
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn render_machine_row(
        &self,
        index: usize,
        machine: MachineId,
        sheet: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(client) = self.client(machine, cx) else {
            return div().into_any_element();
        };
        let client = client.read(cx);
        let is_offline = !client.is_online();
        let picks_local_folder = machine == MachineId::Local && cfg!(not(target_family = "wasm"));
        let detail: SharedString = match (picks_local_folder, is_offline) {
            (true, _) => "Choose a folder…".into(),
            (false, true) => "Offline".into(),
            (false, false) => client
                .connection()
                .map(|connection| connection.welcome().machine.hostname.clone())
                .unwrap_or_default()
                .into(),
        };
        let is_disabled = is_offline && !picks_local_folder;
        ListItem::new(("add-project-machine", index))
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .toggle_state(index == self.selected_index)
            .when(sheet, |item| item.height(px(44.)))
            .disabled(is_disabled)
            .start_slot(
                Icon::new(Machines::global(cx).read(cx).machine_mark(machine, cx))
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .child(
                        div().flex_none().child(
                            Label::new(client.label().clone())
                                .when(is_disabled, |label| label.color(Color::Disabled)),
                        ),
                    )
                    .child(
                        div().min_w_0().child(
                            Label::new(detail)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        ),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.choose_machine(machine, cx)))
            .into_any_element()
    }

    fn render_path_row(
        &self,
        index: usize,
        machine: MachineId,
        row: PathRow,
        sheet: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (icon, label, detail): (IconName, SharedString, Option<SharedString>) = match &row {
            PathRow::Add(path) => (IconName::Plus, format!("Add {path}").into(), None),
            PathRow::Folder(folder) => (
                IconName::Folder,
                folder.name.clone().into(),
                Some(folder.path.display().to_string().into()),
            ),
        };
        ListItem::new(("add-project-path", index))
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .toggle_state(index == self.selected_index)
            .when(sheet, |item| item.height(px(44.)))
            .start_slot(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .child(div().min_w_0().child(Label::new(label).truncate()))
                    .children(detail.map(|detail| {
                        div().min_w_0().child(
                            Label::new(detail)
                                .size(LabelSize::Small)
                                .color(Color::Muted)
                                .truncate(),
                        )
                    })),
            )
            .on_click(
                cx.listener(move |this, _, _, cx| this.choose_path_row(machine, row.clone(), cx)),
            )
            .into_any_element()
    }

    /// The one row in place of the others while a repository's link is typed.
    fn render_clone_row(
        &self,
        link: &CloneLink,
        sheet: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .debug_selector(|| "add-project-clone".into())
            .child(
                ListItem::new("add-project-clone")
                    .inset(true)
                    .spacing(ListItemSpacing::Sparse)
                    .toggle_state(true)
                    .when(sheet, |item| item.height(px(44.)))
                    .start_slot(
                        Icon::new(IconName::GitBranch)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                    .child(Label::new(format!("Clone {}…", link.name)).truncate())
                    .on_click(cx.listener(|this, _, _, cx| this.clone_repository(cx))),
            )
            .into_any_element()
    }

    /// What the keys do on the selected row.
    fn foot_text(&self, cx: &App) -> &'static str {
        if self.clone_link(cx).is_some() {
            return "Enter chooses where to clone it";
        }
        match self.path_rows.get(self.selected_index) {
            _ if self.adding => "Adding…",
            Some(PathRow::Folder(_)) => "Tab or Enter opens the folder",
            _ => "Tab completes a folder \u{b7} Enter adds the project",
        }
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        let title: AnyElement = match self.step {
            Step::Machine => Label::new("Add a project on…")
                .color(Color::Muted)
                .into_any_element(),
            Step::Path(machine) => h_flex()
                .gap_1p5()
                .when(self.picks_machine, |row| {
                    row.child(
                        IconButton::new("add-project-back", IconName::ArrowLeft)
                            .icon_size(IconSize::Small)
                            .tooltip(Tooltip::text("Back"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.adding {
                                    this.go_to(Step::Machine, cx)
                                }
                            })),
                    )
                })
                .child(
                    Icon::new(Machines::global(cx).read(cx).machine_mark(machine, cx))
                        .size(IconSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(format!(
                        "Add a project on {}",
                        self.machines.read(cx).label(machine, cx)
                    ))
                    .color(Color::Muted),
                )
                .into_any_element(),
        };
        h_flex()
            .px_3()
            .py_2p5()
            .gap_3()
            .border_b_1()
            .border_color(divider)
            .child(div().flex_none().child(title))
            .child(div().flex_1().min_w_0().child(self.input.clone()))
    }
}

/// A `/` or `~` typed right after the field's `~/` starts a path of its own, absolute or from
/// home, in its place: typed or pasted after it, `/tmp/project` would otherwise be read as a
/// folder in home.
fn restarted_path(typed: &str) -> Option<&str> {
    let rest = typed.strip_prefix("~/")?;
    (rest.starts_with('/') || rest.starts_with('~') || CloneLink::pasted(rest).is_some())
        .then_some(rest)
}

/// The typed path with its last part replaced by `folder`, ending in `/` so the folder's own
/// folders are suggested next.
fn completed_path(typed: &str, folder: &DirectoryEntry) -> String {
    let base = match typed.rfind('/') {
        Some(index) => &typed[..=index],
        None if typed == "~" => "~/",
        None => return format!("{}/", folder.path.display()),
    };
    format!("{base}{}/", folder.name)
}

impl Render for AddProjectModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let divider = cx.theme().colors().border;
        let sheet = in_sheet(window);
        let clone = self.clone_link(cx);
        let rows: Vec<AnyElement> = match self.step {
            _ if let Some(link) = &clone => vec![self.render_clone_row(link, sheet, cx)],
            Step::Machine => self
                .machine_rows
                .clone()
                .into_iter()
                .enumerate()
                .map(|(index, machine)| self.render_machine_row(index, machine, sheet, cx))
                .collect(),
            Step::Path(machine) => self
                .path_rows
                .clone()
                .into_iter()
                .enumerate()
                .map(|(index, row)| self.render_path_row(index, machine, row, sheet, cx))
                .collect(),
        };
        let note: Option<SharedString> = match (&self.step, &self.listing.error) {
            _ if clone.is_some() => None,
            (Step::Machine, _) => rows.is_empty().then(|| NO_MATCHES.into()),
            (Step::Path(_), Some(error)) => Some(error.clone()),
            (Step::Path(_), None) => (self.first_folder().is_none()
                && self.is_listed(cx)
                && !self.input.read(cx).text().is_empty())
            .then(|| NO_MATCHES.into()),
        };
        let error = self
            .error
            .clone()
            .map(|error| div().px_3().pb_2().child(error_line(error)));

        let rows_list = v_flex()
            .id("add-project-rows-scroll")
            .min_h_0()
            .when(sheet, |wrapper| wrapper.flex_1())
            .child(
                v_flex()
                    .id("add-project-rows")
                    .map(|list| {
                        if sheet {
                            list.size_full()
                        } else {
                            list.min_h_0().max_h(rems(26.))
                        }
                    })
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .map(|list| {
                        if sheet {
                            list.py_1().px_2()
                        } else {
                            list.p_1()
                        }
                    })
                    .children(rows)
                    .children(note.map(|note| {
                        div()
                            .px_2()
                            .py_1p5()
                            .child(Label::new(note).size(LabelSize::Small).color(Color::Muted))
                    })),
            )
            .vertical_scrollbar_for(&self.scroll_handle, window, cx);

        dialog_surface(DialogFrame::Picker, PICKER_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .debug_selector(|| "add-project-modal".into())
            .when(sheet, |root| root.flex_1().min_h_0())
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::complete_folder))
            .map(|root| {
                if !sheet {
                    return root
                        .child(self.render_header(cx))
                        .child(rows_list)
                        .children(error)
                        .when(matches!(self.step, Step::Path(_)), |modal| {
                            modal.child(
                                h_flex()
                                    .px_3()
                                    .py_1p5()
                                    .gap_3()
                                    .border_t_1()
                                    .border_color(divider)
                                    .child(
                                        Label::new(self.foot_text(cx))
                                            .size(LabelSize::Small)
                                            .color(Color::Muted),
                                    ),
                            )
                        });
                }
                let action = matches!(self.step, Step::Path(_)).then(|| {
                    sheet_header_action(
                        if clone.is_some() { "Clone" } else { "Add" },
                        self.adding,
                        cx.listener(|this, _, window, cx| this.confirm(&menu::Confirm, window, cx)),
                    )
                });
                let machine_line = match self.step {
                    Step::Path(machine) => Some(
                        h_flex()
                            .gap_1p5()
                            .pb_2()
                            .when(self.picks_machine, |row| {
                                row.child(
                                    IconButton::new("add-project-back", IconName::ArrowLeft)
                                        .icon_size(IconSize::Small)
                                        .tooltip(Tooltip::text("Back"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if !this.adding {
                                                this.go_to(Step::Machine, cx)
                                            }
                                        })),
                                )
                            })
                            .child(
                                Icon::new(Machines::global(cx).read(cx).machine_mark(machine, cx))
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            .child(
                                Label::new(format!(
                                    "on {}",
                                    self.machines.read(cx).label(machine, cx)
                                ))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                            )
                            .into_any_element(),
                    ),
                    Step::Machine => None,
                };
                let is_search = matches!(self.step, Step::Machine);
                root.child(sheet_header(
                    "Add project",
                    cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                    action,
                    cx,
                ))
                .child(
                    v_flex()
                        .px_4()
                        .pb_2()
                        .children(machine_line)
                        .child(sheet_search_field(
                            is_search.then_some(IconName::MagnifyingGlass),
                            self.input.clone(),
                            cx,
                        )),
                )
                .child(rows_list)
                .children(error)
                // The keyboard-hint footer is for keys a touch screen doesn't have
                // (`design/mobile-view`, topic 16 B); "Adding…" still shows.
                .when(matches!(self.step, Step::Path(_)) && self.adding, |modal| {
                    modal.child(div().px_4().pb_4().child(loading_line("Adding…")))
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{AddProjectModal, CompleteFolder, Listing, completed_path, restarted_path};
    use agentz_protocol::DirectoryEntry;
    use gpui::TestAppContext;
    use std::path::PathBuf;

    use crate::machines::MachineId;
    use crate::server_client::ServerClient;

    #[test]
    fn a_slash_or_tilde_after_the_default_starts_a_new_path() {
        assert_eq!(restarted_path("~//tmp/azt/proj"), Some("/tmp/azt/proj"));
        assert_eq!(restarted_path("~/~/code"), Some("~/code"));
        assert_eq!(restarted_path("~//"), Some("/"));
        let link = "https://github.com/zed-industries/zed";
        assert_eq!(restarted_path(&format!("~/{link}")), Some(link));
        assert_eq!(restarted_path("~/projects/agentZ"), None);
        assert_eq!(restarted_path("/tmp//azt"), None);
        assert_eq!(restarted_path("~/"), None);
    }

    /// Typed after the `~/` the field opens with, an absolute path replaces it, and so does a
    /// path from home, on this Mac as on another machine.
    #[gpui::test]
    fn typing_an_absolute_path_replaces_the_default(cx: &mut TestAppContext) {
        let remote = MachineId::Remote(7);
        cx.update(|cx| {
            crate::init_for_test(cx);
            let clients = [(MachineId::Local, "This Mac"), (remote, "devbox")]
                .into_iter()
                .map(|(machine, label)| ServerClient::new_for_test(machine, label.into(), cx))
                .collect();
            crate::machines::init_for_test(clients, cx);
        });
        for machine in [MachineId::Local, remote] {
            let (modal, cx) =
                cx.add_window_view(|window, cx| AddProjectModal::new(Some(machine), window, cx));
            let text = |cx: &mut gpui::VisualTestContext| {
                modal.read_with(cx, |modal, cx| modal.input.read(cx).text().to_string())
            };
            assert_eq!(text(cx), "~/");
            cx.simulate_input("/tmp/azt/proj");
            assert_eq!(text(cx), "/tmp/azt/proj");

            modal.update(cx, |modal, cx| {
                modal.input.update(cx, |input, cx| input.set_text("~/", cx))
            });
            cx.simulate_input("~/code");
            assert_eq!(text(cx), "~/code");
        }
    }

    fn listing(text: &str, parent: &str, names: &[&str]) -> Listing {
        Listing {
            text: Some(text.into()),
            folders: names
                .iter()
                .map(|name| DirectoryEntry {
                    name: name.to_string(),
                    path: PathBuf::from(parent).join(name),
                })
                .collect(),
            error: None,
        }
    }

    /// Typing on in a folder's name narrows what's listed; another folder's listing says
    /// nothing about the path.
    #[test]
    fn a_listing_answers_the_same_folder_s_longer_names() {
        let home = listing(
            "~/",
            "/home/me",
            &["Applications", "agentZ", "projects", ".ssh"],
        );
        let names = |typed: &str| -> Option<Vec<String>> {
            let folders = home.answers(typed)?;
            Some(folders.into_iter().map(|folder| folder.name).collect())
        };
        assert_eq!(names("~/ag"), Some(vec!["agentZ".to_string()]));
        assert_eq!(names("~/."), Some(vec![".ssh".to_string()]));
        assert_eq!(names("~").map(|names| names.len()), Some(4));
        assert_eq!(names("~/projects/"), None);
        assert_eq!(names("/"), None);
        let narrower = listing("~/pro", "/home/me", &["projects"]);
        assert!(narrower.answers("~/p").is_none());
        assert!(Listing::default().answers("~/").is_none());
    }

    /// Tab right after typing completes with the typed path's folders, as a shell does: from
    /// what's listed when that answers it, else once the machine has listed the path.
    #[gpui::test]
    fn tab_waits_for_the_typed_path_s_folders(cx: &mut TestAppContext) {
        let remote = MachineId::Remote(7);
        cx.update(|cx| {
            crate::init_for_test(cx);
            let clients = [(MachineId::Local, "This Mac"), (remote, "devbox")]
                .into_iter()
                .map(|(machine, label)| ServerClient::new_for_test(machine, label.into(), cx))
                .collect();
            crate::machines::init_for_test(clients, cx);
        });
        let (modal, cx) =
            cx.add_window_view(|window, cx| AddProjectModal::new(Some(remote), window, cx));
        let answer = |cx: &mut gpui::VisualTestContext, listing: Listing| {
            modal.update(cx, |modal, cx| modal.set_listing(listing, cx));
            cx.run_until_parked();
        };
        let text = |cx: &mut gpui::VisualTestContext| {
            modal.read_with(cx, |modal, cx| modal.input.read(cx).text().to_string())
        };
        answer(
            cx,
            listing("~/", "/home/me", &["Applications", "agentZ", "projects"]),
        );
        // The machine is offline to the test, so typing would put that in the listing's place.
        let type_text = |cx: &mut gpui::VisualTestContext, typed: &'static str| {
            modal.update(cx, |modal, cx| {
                let listing = std::mem::take(&mut modal.listing);
                modal
                    .input
                    .update(cx, |input, cx| input.set_text(typed, cx));
                let modal = cx.entity();
                cx.defer(move |cx| {
                    modal.update(cx, |modal, cx| {
                        modal.listing = listing;
                        modal.update_rows(cx);
                    })
                });
            });
            cx.run_until_parked();
        };
        type_text(cx, "~/pro");
        cx.dispatch_action(CompleteFolder);
        cx.run_until_parked();
        assert_eq!(text(cx), "~/projects/");

        answer(cx, listing("~/projects", "/home/me", &["projects"]));
        type_text(cx, "~/projects/");
        cx.dispatch_action(CompleteFolder);
        cx.run_until_parked();
        assert_eq!(text(cx), "~/projects/", "projects isn't in itself");
        answer(
            cx,
            listing("~/projects/", "/home/me/projects", &["agentZ", "api"]),
        );
        assert_eq!(text(cx), "~/projects/agentZ/");
    }

    #[test]
    fn completes_paths_as_typed() {
        let folder = DirectoryEntry {
            name: "agentZ".into(),
            path: PathBuf::from("/home/me/projects/agentZ"),
        };
        assert_eq!(
            completed_path("~/projects/ag", &folder),
            "~/projects/agentZ/"
        );
        assert_eq!(completed_path("~/projects/", &folder), "~/projects/agentZ/");
        assert_eq!(completed_path("~", &folder), "~/agentZ/");
        assert_eq!(
            completed_path("/home/me/projects/a", &folder),
            "/home/me/projects/agentZ/"
        );
        assert_eq!(completed_path("odd", &folder), "/home/me/projects/agentZ/");
    }
}
