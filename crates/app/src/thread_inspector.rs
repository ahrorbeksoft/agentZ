//! The thread's details (t3code's `ThreadDetailsCard`): where the thread works (its machine
//! and folder), its branch, which switches or makes another, Commit, its changes against the
//! base branch, the local servers it started, its lineage (its parent, the subthreads it
//! delegated and its subchats, with New Subchat) and how full the agent's context is. The thread's view lays these sections out
//! in its panel, among its own rows (`AgentView::render_thread_panel`).

mod git;
mod lineage;
mod lineage_tree;
mod push;
pub(crate) mod rows;
mod servers;

use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, Hsla, KeyBinding, Pixels, Stateful,
    Subscription, Task, UniformListScrollHandle, Window, px,
};
use projects::ThreadId;
use text_input::TextInput;
use ui::{Tooltip, prelude::*};

use crate::machines::{MachineId, Machines, ThreadKey};
use crate::project_store::{BaseChanges, ProjectStore};
use crate::server_client::ServerClient;
use lineage::LineageGroup;

/// The panel docked at the thread's right (`design/thread-panel`, topic 1 A), at the default
/// text size and under it.
pub(crate) const INSPECTOR_WIDTH: Pixels = px(280.);
/// The same width in rems, which a larger text size grows up to [`MAX_INSPECTOR_WIDTH`]: the
/// foot's rows, sized in rems, clipped their values in 280 px at 24 px text.
const INSPECTOR_WIDTH_REMS: Rems = rems(17.5);
/// Between the floating panel and the view's edges, where the view is too narrow for it
/// beside the conversation.
pub(crate) const INSPECTOR_GAP: Pixels = px(12.);

const KEY_CONTEXT: &str = "ThreadInspector";

/// The widest the panel grows, at text size 18 (`design/next-ideas`, topic 13 C): past that
/// it stays, and the foot's values shorten.
const MAX_INSPECTOR_WIDTH: Pixels = px(360.);

/// The panel's width for the window's text size: 280 px, or more as larger text needs, up to
/// 360 px.
pub(crate) fn inspector_width(rem_size: Pixels) -> Pixels {
    INSPECTOR_WIDTH
        .max(INSPECTOR_WIDTH_REMS.to_pixels(rem_size))
        .min(MAX_INSPECTOR_WIDTH)
}

/// Whether the text is larger than the panel grows with, so the foot's values shorten
/// ("170k/1M" for "170k / 1M").
pub(crate) fn shortens_values(rem_size: Pixels) -> bool {
    // Text size 18's rem doesn't come out whole, so "past" means by more than rounding.
    INSPECTOR_WIDTH_REMS.to_pixels(rem_size) > MAX_INSPECTOR_WIDTH + px(0.5)
}

/// A foot column's least width at the window's text size: it grows with the text as the panel
/// does, and stops where the panel does, leaving the bars their room.
pub(crate) fn foot_column_width(width: Rems, rem_size: Pixels) -> Pixels {
    let largest_rem = MAX_INSPECTOR_WIDTH / INSPECTOR_WIDTH_REMS.0;
    width.to_pixels(rem_size.min(largest_rem))
}

const BRANCH_ROW_HEIGHT: Pixels = px(24.);
/// The branches the menu lists at most before it scrolls.
const BRANCH_LIST_HEIGHT: Pixels = px(176.);
/// The foot's labels' width (68 px at the default text size), which "Weekly limit" fits, so
/// every block's bars start at one place; a longer label widens its column rather than being
/// cut.
pub(crate) const METER_LABEL_WIDTH: Rems = rems(4.25);
/// The foot's values' width (36 px at the default text size), just "100%", so its bars end at
/// one place without a wide gap before a short value (the user's word of December 12, 2026).
/// "Used up", "Reading…" or Memory's "94% + 3.1 GB" is wider, and its bar gives way.
pub(crate) const USAGE_VALUE_WIDTH: Rems = rems(2.25);
/// A foot row's height (28 px at the default text size), so the rows grow with their text.
pub(crate) const METER_ROW_HEIGHT: Rems = rems(1.75);
/// t3code's lineage lists: six rows at first, twelve more a click.
const LINEAGE_INITIAL_ROWS: usize = 6;
const LINEAGE_PAGE_ROWS: usize = 12;

/// t3code's context bar turns amber at 80% and red at 90%, and the machine's CPU with it.
pub(crate) const METER_WARNING: f32 = 0.8;
pub(crate) const METER_ERROR: f32 = 0.9;

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
    ]);
}

pub enum ThreadInspectorEvent {
    /// Show a thread of the lineage in the thread's place: the parent, or a subthread of
    /// another branch of the tree.
    OpenThread(ThreadId),
    /// Open one of this thread's subthreads or subchats where the shell opens things,
    /// or with `other_place` (⌘-click) in the thread's place.
    OpenSubthread { thread: ThreadId, other_place: bool },
    /// The subthread's Stop.
    StopSubthread(ThreadId),
    /// The changes row: show the diff panel against the base branch.
    OpenChangesAgainstBase,
    /// The machine's row: move the thread to another one.
    MoveToMachine,
}

/// The local branches, as `Request::ListBranches` answers.
#[derive(Clone, Debug, Default, PartialEq)]
struct Branches {
    current: Option<String>,
    branches: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InspectorMenu {
    Branches,
    Commit,
}

/// How the last branch switch, commit or push went, under the row that made it.
#[derive(Clone, Debug, PartialEq)]
enum GitOutcome {
    Done(SharedString),
    Failed(SharedString),
}

pub struct ThreadInspector {
    client: Entity<ServerClient>,
    store: Entity<ProjectStore>,
    thread_id: ThreadId,
    open_menu: Option<InspectorMenu>,
    /// `None` while they load; why they couldn't be listed otherwise.
    branches: Option<Result<Branches, SharedString>>,
    branch_input: Entity<TextInput>,
    /// The branch the arrows are on in the branches' menu.
    highlighted_branch: Option<usize>,
    branch_scroll: UniformListScrollHandle,
    commit_input: Entity<TextInput>,
    /// The checkout's changes against its base: those last read, until they're in anew.
    base_changes: Option<BaseChanges>,
    /// The turn completion the changes were last asked for: they're asked again as each turn
    /// ends.
    base_changes_asked_for: Option<Option<SystemTime>>,
    outcome: Option<(InspectorMenu, GitOutcome)>,
    /// A branch switch, a commit or a push on its way.
    busy: Option<Task<()>>,
    /// Commit & Push's push, after its commit, until it's done or stopped.
    pushing: Option<push::Pushing>,
    /// The servers whose Stop is on its way, by process.
    stopping_servers: HashSet<u32>,
    /// Why the last Stop of a server failed.
    server_error: Option<SharedString>,
    /// How many rows each lineage group shows: t3code's six, then twelve more a click.
    shown_rows: HashMap<LineageGroup, usize>,
    /// The subthreads whose own are folded away under them.
    folded_subthreads: HashSet<ThreadId>,
    /// Whether the lineage's ended subthreads show under "Previous agents".
    previous_expanded: bool,
    /// The threads open beside this one, whose rows are lit.
    open_beside: HashSet<ThreadId>,
    /// The panel floats over the conversation, as a card.
    is_floating: bool,
    /// [`Self::set_shown`].
    is_shown: bool,
    /// The family's subthreads at work, followed for their latest line.
    followed: lineage_tree::FollowedSubthreads,
    /// The lineage row whose card shows beside it, after hovering it for a moment.
    card_row: Option<ThreadId>,
    /// A card waiting out the hover delay, and the row it's for.
    card_delay: Option<(ThreadId, Task<()>)>,
    _base_changes_load: Task<()>,
    _branches_load: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ThreadInspectorEvent> for ThreadInspector {}

impl ThreadInspector {
    pub fn new(client: Entity<ServerClient>, thread_id: ThreadId, cx: &mut Context<Self>) -> Self {
        let store = client.read(cx).projects().clone();
        let base_changes = store.read(cx).last_base_changes(thread_id).cloned();
        let branch_input = cx.new(|cx| TextInput::new("New branch name", cx));
        let commit_input = cx.new(|cx| TextInput::new("Commit message", cx));
        let subscriptions = vec![cx.observe(&store, |this, _, cx| {
            this.load_base_changes(cx);
            this.sync_followed_subthreads(cx);
            cx.notify();
        })];
        let mut this = Self {
            client,
            store,
            thread_id,
            open_menu: None,
            branches: None,
            branch_input,
            highlighted_branch: None,
            branch_scroll: UniformListScrollHandle::new(),
            commit_input,
            base_changes,
            base_changes_asked_for: None,
            outcome: None,
            busy: None,
            pushing: None,
            stopping_servers: HashSet::default(),
            server_error: None,
            shown_rows: HashMap::default(),
            folded_subthreads: HashSet::default(),
            previous_expanded: false,
            open_beside: HashSet::default(),
            is_floating: false,
            is_shown: false,
            followed: HashMap::default(),
            card_row: None,
            card_delay: None,
            _base_changes_load: Task::ready(()),
            _branches_load: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.sync_followed_subthreads(cx);
        this
    }

    fn machine(&self, cx: &App) -> MachineId {
        self.client.read(cx).machine()
    }

    /// Says where the panel is being drawn.
    pub(crate) fn set_floating(&mut self, is_floating: bool) {
        self.is_floating = is_floating;
    }

    /// What's behind the panel's rows, which their marks are cut out of.
    pub(crate) fn background(&self, cx: &App) -> Hsla {
        let colors = cx.theme().colors();
        if self.is_floating {
            colors.elevated_surface_background.alpha(1.)
        } else {
            colors.panel_background
        }
    }

    fn is_chat(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .is_some_and(|thread| thread.project_id == projects::ProjectId::CHATS)
    }

    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        match self.open_menu {
            Some(InspectorMenu::Branches) => {
                let branch = self.branch_input.read(cx).plain_text();
                if !branch.trim().is_empty() {
                    self.switch_branch(branch, true, cx);
                } else if let Some(branch) = self.highlighted_branch() {
                    self.switch_branch(branch, false, cx);
                }
            }
            Some(InspectorMenu::Commit) => self.commit(false, cx),
            None => {}
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.open_menu.take().is_some() {
            cx.notify();
        }
    }

    /// A row of the panel (t3code's `THREAD_DETAILS_PANEL_ROW_CLASS`). The thread's view
    /// draws its own rows with it too.
    pub(crate) fn render_row(id: &'static str, cx: &App) -> Stateful<Div> {
        let hover = rows::row_hover(cx);
        rows::row_frame(id)
            .debug_selector(move || id.into())
            .hover(move |style| style.bg(hover))
    }

    pub(crate) fn render_machine_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let machine = self.machine(cx);
        let machines = Machines::global(cx).read(cx);
        let label = machines.label(machine, cx);
        let icon = machines.machine_mark(machine, cx);
        let route_mark = machines.route_mark(machine, cx);
        let folder = self
            .store
            .read(cx)
            .thread_folder(self.thread_id)
            .filter(|_| !self.is_chat(cx));
        // Revealed by the system the user is at: This Mac's, or a browser's own computer's.
        let is_local = crate::machine_files::can_reveal(machine, cx);
        let can_move = machines.offers_move(
            ThreadKey {
                machine,
                thread: self.thread_id,
            },
            cx,
        );
        let hover = rows::row_hover(cx);
        rows::row_frame("inspector-machine")
            .debug_selector(|| "inspector-machine".into())
            // Its folder's middle is over the other rows' arrows.
            .pr(px(7.))
            .when(can_move == Some(true), |row| {
                row.cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(
                        cx.listener(|_, _, _, cx| cx.emit(ThreadInspectorEvent::MoveToMachine)),
                    )
            })
            .child(Icon::new(icon).size(IconSize::Medium).color(Color::Muted))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(rows::row_label(label, cx).truncate())
                    .children(route_mark.map(|mark| {
                        div()
                            .flex_none()
                            .debug_selector(|| "inspector-route-mark".into())
                            .child(Icon::new(mark).size(IconSize::XSmall).color(Color::Muted))
                    })),
            )
            .when_some(can_move, |row, can_move| {
                row.child(
                    div().debug_selector(|| "inspector-move".into()).child(
                        IconButton::new("inspector-move", IconName::ArrowRightLeft)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .disabled(!can_move)
                            .tooltip(Tooltip::text(if can_move {
                                "Move to another machine"
                            } else {
                                "It can move once the agent is done"
                            }))
                            .on_click(cx.listener(|_, _, _, cx| {
                                // Not the row's click too.
                                cx.stop_propagation();
                                cx.emit(ThreadInspectorEvent::MoveToMachine)
                            })),
                    ),
                )
            })
            .children(folder.map(|folder| {
                let path: SharedString = folder.display().to_string().into();
                div()
                    .debug_selector(|| "inspector-reveal-folder".into())
                    .child(
                        IconButton::new("inspector-reveal-folder", IconName::Folder)
                            .icon_size(IconSize::Small)
                            .disabled(!is_local)
                            .tooltip(move |_, cx| {
                                let title = if is_local {
                                    crate::machine_files::reveal_label(cx)
                                } else {
                                    "On another machine"
                                };
                                Tooltip::with_meta(title, None, path.clone(), cx)
                            })
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                crate::machine_files::reveal(machine, &folder, cx)
                            }),
                    )
            }))
            .into_any_element()
    }
}

#[cfg(test)]
impl ThreadInspector {
    /// The changes against the base, as the server would answer them: a test client has no
    /// connection, so no capabilities to ask with.
    pub(crate) fn set_base_changes_for_test(
        &mut self,
        base_ref: Option<&str>,
        additions: usize,
        deletions: usize,
        cx: &mut Context<Self>,
    ) {
        self.base_changes = Some(BaseChanges {
            base_ref: base_ref.map(str::to_string),
            additions,
            deletions,
        });
        cx.notify();
    }
}

/// The color of the panel's context bar: the accent, amber from 80% and red from 90%.
pub(crate) fn context_color(ratio: f32, cx: &App) -> Hsla {
    let status = cx.theme().status();
    if ratio >= METER_ERROR {
        status.error
    } else if ratio >= METER_WARNING {
        status.warning
    } else {
        cx.theme().colors().border_focused
    }
}

/// How full the context is, from 0 to 1.
pub(crate) fn context_ratio(used: u64, size: u64) -> f32 {
    if size == 0 {
        return 0.;
    }
    (used as f32 / size as f32).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::context_ratio;

    #[test]
    fn the_context_ratio_stays_between_empty_and_full() {
        assert_eq!(context_ratio(0, 0), 0.);
        assert_eq!(context_ratio(170_000, 1_000_000), 0.17);
        assert_eq!(context_ratio(2, 1), 1.);
    }
}
