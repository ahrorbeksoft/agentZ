use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::app_settings::AppSettingsStore;
use crate::machines::{MachineId, Machines, MachinesEvent, ProjectKey, Scope, ThreadKey};
use crate::project_store::ProjectStore;
use crate::thread_terminals::ThreadTerminalKey;
use collections::HashMap;
use gpui::{
    App, Context, ElementId, Entity, EventEmitter, KeyBinding, ListState, MouseButton,
    Subscription, Task, UniformListScrollHandle, Window,
};
use projects::{GitHead, Thread, Workspace};
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;

mod card_motion;
#[cfg(test)]
mod card_motion_tests;
mod details;
mod drag;
mod drag_rows;
#[cfg(test)]
mod drag_tests;
mod emphasis;
#[cfg(test)]
mod emphasis_tests;
#[cfg(test)]
mod focus_tests;
mod held_thread;
#[cfg(test)]
mod held_thread_tests;
#[cfg(test)]
mod machine_filter_tests;
#[cfg(test)]
mod menu_tests;
mod parts;
mod phone_gestures;
#[cfg(test)]
mod phone_gestures_tests;
mod phone_home;
#[cfg(test)]
mod phone_home_tests;
mod recent_searches;
#[cfg(test)]
mod recent_searches_tests;
mod search;
pub(crate) mod search_field;
mod selection;
mod selection_menu;
#[cfg(test)]
mod selection_tests;
mod shelves;
mod snoozing;
mod sub_rows;
mod subthreads_menu;
#[cfg(test)]
mod subthreads_menu_tests;
mod switching;
#[cfg(test)]
mod switching_tests;
#[cfg(test)]
mod tests;
mod thread_card;
mod thread_list;
mod thread_list_rows;
mod thread_menu;
mod undo;
#[cfg(test)]
mod view_tests;

use crate::touch_pan::TouchPan;
use card_motion::CardMotion;
pub(crate) use details::details_card;
pub(crate) use drag::CarriedThread;
use drag::ThreadDrag;
use drag_rows::{LetGo, ShelvesSlide};
use held_thread::FadingLabel;
pub(crate) use held_thread::{DraggedThread, SidebarLine, render_carried_label, render_held_label};
pub(crate) use parts::{
    AWAITING_INPUT_COLOR, format_relative_time, listed_subthreads, regenerate_title,
    render_agent_with_state, render_chat_icon, render_folder_icon, render_sidebar_foot,
    render_status_dot, status_color, thread_agent_icon, with_regenerate_title,
};
use phone_gestures::{PhonePull, PhoneRowSwipe, PhoneThreadMenu};
use selection::CardSelection;
use snoozing::SnoozeMenu;
use sub_rows::HeldSubRow;
pub(crate) use sub_rows::ThreadsInPanes;
use subthreads_menu::SubthreadsMenu;
#[cfg(test)]
pub(crate) use switching::JUMP_HINT_DELAY;
pub use switching::{Direction, NextThread, OpenCard, PreviousThread};
use thread_list_rows::ThreadListRowKey;
pub(crate) use thread_menu::delete_thread_detail;
use undo::UndoNotice;

/// How often relative activity times ("5m") are re-rendered.
const ACTIVITY_REFRESH_INTERVAL: Duration = Duration::from_secs(30);
/// A card's height, and a slim row's below, in rems so they grow with Settings › Appearance ›
/// Text size as the text in them does: 78 px and 36 px at the default size. In pixels, a
/// larger text ran each card into the next.
const CARD_HEIGHT: Rems = rems(4.875);
/// t3code's Lineage shows a parent's first 6 related threads, then pages 12 at a time.
pub(crate) const SUBTHREADS_INITIAL_COUNT: usize = 6;
pub(crate) const SUBTHREADS_PAGE_COUNT: usize = 12;
pub(crate) const DETAILS_DELAY: Duration = Duration::from_millis(500);
pub const SIDEBAR_WIDTH: Pixels = px(290.);
const RENAME_KEY_CONTEXT: &str = "SidebarRename";
pub(crate) const SEARCH_KEY_CONTEXT: &str = "SidebarSearch";
pub(crate) const ARCHIVED_ROW_HEIGHT: Rems = rems(2.25);
/// t3code pages its settled shelf: recent history is the common lookup, the deep tail stays
/// behind "Show more".
const ARCHIVED_INITIAL_COUNT: usize = 10;
const ARCHIVED_PAGE_COUNT: usize = 25;
gpui::actions!(
    sidebar,
    [
        /// Undoes the threads just snoozed, archived or unpinned, while their notice shows.
        UndoThreadAction,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        // t3code's mod+z for `thread.undo`, which a terminal keeps.
        KeyBinding::new(
            text_input::secondary!("z"),
            UndoThreadAction,
            Some("Shell && !Terminal"),
        ),
        KeyBinding::new("enter", menu::Confirm, Some(RENAME_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(RENAME_KEY_CONTEXT)),
        KeyBinding::new("up", menu::SelectPrevious, Some(SEARCH_KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(SEARCH_KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(SEARCH_KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(SEARCH_KEY_CONTEXT)),
    ]);
    switching::bind_keys(cx);
}

pub enum SidebarEvent {
    OpenThread(ThreadKey),
    /// A thread's terminal, in Workspace mode, where it's a line under its card.
    OpenTerminal(ThreadTerminalKey),
    /// Pull-to-refresh on the phone home: reconnect every machine and refresh account state.
    Refresh,
    OpenProjectSettings(ProjectKey),
    /// The snooze menu's Custom…, which asks for how long, for one thread or those selected.
    CustomSnooze(Vec<ThreadKey>),
    /// The keys go back to what the main area shows, as a rename ends or Escape leaves an
    /// empty search: nothing focused, no shortcut would work.
    FocusMain,
    /// A thread was let go of out of the sidebar, where a place there may take it.
    LetGoOutside(CarriedThread),
}

/// An element id for a thread's row, unique across machines.
fn thread_element_id(prefix: &str, key: ThreadKey) -> ElementId {
    ElementId::Name(format!("{prefix}-{}-{}", key.machine.slug(), key.thread.0).into())
}

/// Where a thread works, for its card, details and menu.
struct ThreadCheckout {
    folder: PathBuf,
    workspace: Option<Workspace>,
    head: Option<GitHead>,
}

impl ThreadCheckout {
    fn branch(&self) -> Option<String> {
        self.head
            .as_ref()
            .map(|head| head.branch.clone())
            .or_else(|| self.workspace.as_ref()?.branch.clone())
    }
}

/// The shelves of one-line rows under the thread cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shelf {
    Snoozed,
    Shells,
    Workspaces,
    Archived,
}

/// The thread list, modeled on t3code's sidebar: active threads as cards and archived threads
/// in a collapsible shelf at the bottom (t3code's "Settled" shelf).
pub struct Sidebar {
    machines: Entity<Machines>,
    /// The open thread's card: its own, or for a subthread or a subchat, which the sidebar
    /// doesn't list, its top-level thread's.
    active_thread: Option<ThreadKey>,
    /// Which threads have panes, in Workspace mode, where the active thread is the one whose
    /// pane has the focus, a subthread or a chat too (`sub_rows.rs`).
    threads_in_panes: Option<ThreadsInPanes>,
    /// How many of a thread's lines show, once the user asked for more.
    sub_row_limits: HashMap<ThreadKey, usize>,
    /// How many lines each card has in the list.
    sub_row_counts: HashMap<ThreadKey, usize>,
    held_sub_row: Option<HeldSubRow>,
    /// The open draft's row as it was when the draft was opened. Like t3code, the row doesn't
    /// repaint while you type in it, and a draft never left has none.
    frozen_draft: Option<(ThreadKey, Thread)>,
    search: Entity<TextInput>,
    /// The highlighted search result, which Enter opens.
    search_index: usize,
    /// The highlighted recent search, which Enter fills in, once ↑ or ↓ picked one.
    recent_search_index: Option<usize>,
    search_scroll: UniformListScrollHandle,
    /// Search results while the thread data and query stay as they were, so hovering a
    /// result doesn't search every thread again.
    search_results_cache: std::cell::RefCell<Option<(u64, String, Rc<Vec<(MachineId, Thread)>>)>>,
    /// Raised when Machines or the app settings say the threads may have changed.
    threads_data_revision: u64,
    archived_shown: usize,
    /// Whether the Shells shelf is open. This window's alone.
    shells_expanded: bool,
    /// Whether the Working group is open. This window's alone.
    working_expanded: bool,
    /// Whether the Snoozed shelf is open. This window's alone.
    snoozed_expanded: bool,
    snooze_menu: Option<SnoozeMenu>,
    subthreads_menu: Option<SubthreadsMenu>,
    undo_notice: Option<UndoNotice>,
    /// The thread whose details popover is showing, after hovering it for a moment.
    details_thread: Option<ThreadKey>,
    /// A popover waiting out the hover delay, and the thread it's for.
    details_delay: Option<(ThreadKey, Task<()>)>,
    /// The row under the mouse.
    hovered_thread: Option<ThreadKey>,
    renaming_thread: Option<ThreadKey>,
    /// The title the thread being renamed had, which Escape goes back to.
    rename_start: Option<crate::project_store::RenameStart>,
    rename_input: Entity<TextInput>,
    _rename_blur: Option<Subscription>,
    thread_list: ListState,
    thread_list_row_keys: Vec<ThreadListRowKey>,
    /// The extra space that puts the shelves at the bottom while the list is short.
    shelf_spacing: Rc<Cell<Pixels>>,
    /// The list's frame, for that spacing to measure itself against.
    thread_list_frame: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
    thread_drag: Option<ThreadDrag>,
    /// What letting go of the thread carried outside does there, as its label says.
    carried_place: Option<&'static str>,
    /// The label of a thread let go outside, fading there.
    fading_label: Option<FadingLabel>,
    /// Where the cards were as a drag ended, until the list draws them where they landed.
    let_go: Option<LetGo>,
    shelves_slide: Option<ShelvesSlide>,
    /// The sidebar in the window, as last drawn, which a dragged thread can leave.
    bounds: Rc<Cell<Option<gpui::Bounds<Pixels>>>>,
    /// Where the Archived header is in the window, as last drawn, for dragging onto it.
    archived_top: Rc<Cell<Option<Pixels>>>,
    /// The cards moving to their new places after the list changed by itself.
    card_motion: CardMotion,
    /// The scope the list was last drawn for, and whether working threads were grouped, or
    /// none when something else was drawn in its place or the user opened or closed a group:
    /// its next change then appears at once.
    card_motion_scope: Option<(Scope, bool)>,
    /// The phone home list's scroll, which pull-to-refresh reads.
    phone_home_scroll: gpui::ScrollHandle,
    phone_pan: TouchPan,
    phone_pan_row: Option<ThreadKey>,
    phone_row_swipe: Option<PhoneRowSwipe>,
    phone_pull: PhonePull,
    phone_thread_menu: Option<PhoneThreadMenu>,
    /// The cards selected with ⌘-click or ⇧-click.
    selection: CardSelection,
    /// Whether the cards show their ⌘1–⌘9 keys, with ⌘ held for a moment.
    jump_hints_shown: bool,
    /// The cards showing a key, in the list's order, while they do.
    jump_hint_cards: Vec<ThreadKey>,
    _jump_hint_timer: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
    _activity_refresh: Task<()>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Sidebar {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let machines = Machines::global(cx);
        let search = cx.new(|cx| TextInput::new("Search…", cx));
        let rename_input = cx.new(|cx| TextInput::new("Thread title", cx));
        let subscriptions = vec![
            cx.subscribe(&rename_input, |this, _, _: &TextInputEvent, cx| {
                this.apply_rename(cx)
            }),
            cx.observe(&machines, |this, _, cx| {
                this.threads_data_revision += 1;
                cx.notify()
            }),
            cx.subscribe(&machines, |this, _, event: &MachinesEvent, cx| {
                if let MachinesEvent::Undoable(thread, undo) = event {
                    this.offer_undo(*thread, undo.clone(), cx);
                }
            }),
            // Turning chats on or off in Settings › Threads.
            cx.observe(&AppSettingsStore::global(cx), |this, _, cx| {
                this.threads_data_revision += 1;
                cx.notify()
            }),
            cx.subscribe(&search, |this, _, _: &TextInputEvent, cx| {
                this.search_index = 0;
                this.recent_search_index = None;
                this.search_scroll
                    .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                cx.notify();
            }),
        ];
        let activity_refresh = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(ACTIVITY_REFRESH_INTERVAL)
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            machines,
            active_thread: None,
            threads_in_panes: None,
            sub_row_limits: HashMap::default(),
            sub_row_counts: HashMap::default(),
            held_sub_row: None,
            frozen_draft: None,
            search,
            search_index: 0,
            recent_search_index: None,
            search_scroll: UniformListScrollHandle::new(),
            search_results_cache: std::cell::RefCell::new(None),
            threads_data_revision: 0,
            archived_shown: ARCHIVED_INITIAL_COUNT,
            shells_expanded: true,
            working_expanded: true,
            snoozed_expanded: false,
            snooze_menu: None,
            subthreads_menu: None,
            undo_notice: None,
            details_thread: None,
            details_delay: None,
            hovered_thread: None,
            renaming_thread: None,
            rename_start: None,
            rename_input,
            _rename_blur: None,
            thread_list: ListState::new(0, gpui::ListAlignment::Top, px(400.)),
            thread_list_row_keys: Vec::new(),
            shelf_spacing: Rc::default(),
            thread_list_frame: Rc::default(),
            thread_drag: None,
            carried_place: None,
            fading_label: None,
            let_go: None,
            shelves_slide: None,
            bounds: Rc::default(),
            archived_top: Rc::default(),
            card_motion: CardMotion::default(),
            card_motion_scope: None,
            phone_home_scroll: gpui::ScrollHandle::new(),
            phone_pan: TouchPan::default(),
            phone_pan_row: None,
            phone_row_swipe: None,
            phone_pull: PhonePull::default(),
            phone_thread_menu: None,
            selection: CardSelection::default(),
            jump_hints_shown: false,
            jump_hint_cards: Vec::new(),
            _jump_hint_timer: None,
            _subscriptions: subscriptions,
            _activity_refresh: activity_refresh,
        }
    }

    pub fn set_active_thread(&mut self, thread: Option<ThreadKey>, cx: &mut Context<Self>) {
        // Subthreads and subchats live in the inspector's Lineage, so their root's card is the
        // one marked.
        let thread = thread.map(|key| self.machines.read(cx).root_thread(key, cx));
        self.mark_active_thread(thread, cx);
    }

    fn mark_active_thread(&mut self, thread: Option<ThreadKey>, cx: &mut Context<Self>) {
        if self.active_thread != thread {
            // Opening a thread ends a selection, as in t3code.
            self.selection.clear();
            self.frozen_draft = thread.and_then(|key| {
                let store = self.store(key.machine, cx)?;
                let thread = store.read(cx).thread(key.thread)?;
                (thread.is_draft && thread.unsent_text.is_some()).then(|| (key, thread.clone()))
            });
        }
        self.active_thread = thread;
        cx.notify();
    }

    fn store(&self, machine: MachineId, cx: &App) -> Option<Entity<ProjectStore>> {
        self.machines.read(cx).projects(machine, cx)
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.forget_lost_drag(window, cx);
        let phone = crate::responsive::has_phone_chrome(window);
        // The field's offer names what it searches at the width it's drawn: the phone's
        // "Search threads", the desktop's shorter one.
        let placeholder = if phone { "Search threads" } else { "Search…" };
        if self.search.read(cx).placeholder() != placeholder {
            self.search
                .update(cx, |search, cx| search.set_placeholder(placeholder, cx));
        }
        if phone {
            return self.render_phone_home(window, cx);
        }
        let colors = cx.theme().colors();
        let border = colors.border;
        let panel_background = colors.panel_background;
        let sidebar_bounds = self.bounds.clone();
        let has_projects = self
            .machines
            .read(cx)
            .clients()
            .iter()
            .any(|client| !client.read(cx).projects().read(cx).projects().is_empty());

        v_flex()
            .id("sidebar")
            // As wide as the shell makes it: dragged, or narrowed to fit (`design/panels`).
            .w_full()
            .h_full()
            .flex_none()
            .border_r_1()
            .border_color(border)
            .bg(panel_background)
            .relative()
            .child(
                gpui::canvas(
                    move |bounds, _, _| sidebar_bounds.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            // A dragged thread let go of past the sidebar's edge is heard here too: a little
            // past it, it lands where it's shown, and farther out in the place it's over.
            .on_drop(cx.listener(|this, _: &DraggedThread, _, cx| this.drop_thread(cx)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|_, _, window, cx| {
                    cx.defer_in(window, |this, _, cx| this.drop_thread(cx))
                }),
            )
            .child(self.render_header(window, cx))
            // Chats need no project.
            .child(if has_projects || Machines::chats_enabled(cx) {
                self.render_threads(has_projects, window, cx)
            } else {
                self.render_empty_state().into_any_element()
            })
            .children(self.render_held_thread(window, cx))
            .children(self.render_snooze_menu())
            .children(self.render_subthreads_menu())
            .children(self.render_undo_notice(cx, false))
            // Workspace mode's status line has them.
            .children(
                self.threads_in_panes
                    .is_none()
                    .then(|| render_sidebar_foot("sidebar-foot", cx)),
            )
            .into_any_element()
    }
}
