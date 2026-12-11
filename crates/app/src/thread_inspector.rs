//! The thread's details (t3code's `ThreadDetailsCard`): where the thread works (its machine
//! and folder), its branch, which switches or makes another, Commit, its changes against the
//! base branch, the local servers it started, its lineage (its parent, the subthreads it
//! delegated and its subchats, with New Subchat) and how full the agent's context is. The thread's view lays these sections out
//! in its panel, among its own rows (`AgentView::render_thread_panel`).

mod git;
mod lineage;
mod lineage_tree;
pub(crate) mod rows;
mod servers;

use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use gpui::{
    Anchor, AnyElement, App, Context, Entity, EventEmitter, KeyBinding, Pixels, Stateful,
    Subscription, Task, Window, px,
};
use projects::ThreadId;
use text_input::TextInput;
use ui::{ButtonLike, ContextMenu, ContextMenuEntry, PopoverMenu, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::agent_view::humanize_token_count;
use crate::machines::{MachineId, Machines};
use crate::project_store::ProjectStore;
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;
use lineage::LineageGroup;
pub(crate) use lineage::compact_elapsed;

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
/// ("6.9/8 GB" for "6.92 GB / 8.00 GB").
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

/// What's used of the context, "170k / 1m", or "170k/1m" where the values shorten.
pub(crate) fn context_value(used: u64, size: u64, short: bool) -> String {
    let separator = if short { "/" } else { " / " };
    format!(
        "{}{separator}{}",
        humanize_token_count(used),
        humanize_token_count(size)
    )
}

/// The branches the menu lists at most before it scrolls.
const BRANCH_LIST_HEIGHT: Pixels = px(176.);
/// The foot's labels' width (56 px at the default text size), so its bars line up; a longer
/// label widens its column rather than being cut.
pub(crate) const METER_LABEL_WIDTH: Rems = rems(3.5);
/// The foot's values' width (100 px at the default text size), the machine's widest
/// ("178 GB / 228 GB") with Context's ("229k / 1M") and the usage's ("63% left"), so every
/// bar there ends at one place; a longer value widens its column, and its bar gives way.
pub(crate) const METER_VALUE_WIDTH: Rems = rems(6.25);
/// A foot row's height (28 px at the default text size), so the rows grow with their text.
pub(crate) const METER_ROW_HEIGHT: Rems = rems(1.75);
/// t3code's lineage lists: six rows at first, twelve more a click.
const LINEAGE_INITIAL_ROWS: usize = 6;
const LINEAGE_PAGE_ROWS: usize = 12;

/// t3code's context bar turns amber at 80% and red at 90%.
const CONTEXT_WARNING: f32 = 0.8;
const CONTEXT_ERROR: f32 = 0.9;

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

pub enum ThreadInspectorEvent {
    /// Show a thread of the lineage full screen: the parent, or a subthread of another branch
    /// of the tree.
    OpenThread(ThreadId),
    /// Open one of this thread's subthreads or subchats where a click opens them (Settings ›
    /// Subthreads › Where they open), or with `other_place` (⌘-click) in the other place.
    OpenSubthread { thread: ThreadId, other_place: bool },
    /// The subthread's Stop.
    StopSubthread(ThreadId),
    /// The changes row: show the diff panel against the base branch.
    OpenChangesAgainstBase,
    /// The context bar's menu, with the agent's own compact command: compact the context.
    CompactContext,
}

/// What the thread's checkout changed against its base branch (`DiffScope::AgainstBase`).
#[derive(Clone, Debug, Default, PartialEq)]
struct BaseChanges {
    base_ref: Option<String>,
    additions: usize,
    deletions: usize,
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

/// How the last branch switch, commit or subchat went, under the row that made it.
#[derive(Clone, Debug, PartialEq)]
enum GitOutcome {
    Done(SharedString),
    Failed(SharedString),
}

pub struct ThreadInspector {
    client: Entity<ServerClient>,
    store: Entity<ProjectStore>,
    thread: Entity<AgentThread>,
    thread_id: ThreadId,
    open_menu: Option<InspectorMenu>,
    branches: Option<Branches>,
    branch_input: Entity<TextInput>,
    commit_input: Entity<TextInput>,
    base_changes: Option<BaseChanges>,
    /// The turn completion the changes were last asked for: they're asked again as each turn
    /// ends.
    base_changes_asked_for: Option<Option<SystemTime>>,
    outcome: Option<(InspectorMenu, GitOutcome)>,
    /// A branch switch, a commit or a new subchat on its way.
    busy: Option<Task<()>>,
    creating_subchat: Option<Task<()>>,
    subchat_error: Option<SharedString>,
    /// The servers whose Stop is on its way, by process.
    stopping_servers: HashSet<u32>,
    /// Why the last Stop of a server failed.
    server_error: Option<SharedString>,
    /// How many rows each lineage group shows: t3code's six, then twelve more a click.
    shown_rows: HashMap<LineageGroup, usize>,
    /// Whether the lineage's finished subthreads show under "Previous agents".
    previous_expanded: bool,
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
    pub fn new(
        client: Entity<ServerClient>,
        thread: Entity<AgentThread>,
        thread_id: ThreadId,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = client.read(cx).projects().clone();
        let branch_input = cx.new(|cx| TextInput::new("New branch name", cx));
        let commit_input = cx.new(|cx| TextInput::new("Commit message", cx));
        let subscriptions = vec![
            cx.observe(&store, |this, _, cx| {
                this.load_base_changes(cx);
                this.sync_followed_subthreads(cx);
                cx.notify();
            }),
            cx.observe(&thread, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            client,
            store,
            thread,
            thread_id,
            open_menu: None,
            branches: None,
            branch_input,
            commit_input,
            base_changes: None,
            base_changes_asked_for: None,
            outcome: None,
            busy: None,
            creating_subchat: None,
            subchat_error: None,
            stopping_servers: HashSet::default(),
            server_error: None,
            shown_rows: HashMap::default(),
            previous_expanded: false,
            followed: HashMap::default(),
            card_row: None,
            card_delay: None,
            _base_changes_load: Task::ready(()),
            _branches_load: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.load_base_changes(cx);
        this.sync_followed_subthreads(cx);
        this
    }

    fn machine(&self, cx: &App) -> MachineId {
        self.client.read(cx).machine()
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
                self.switch_branch(branch, true, cx);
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
        let icon = machines.machine_icon(machine, cx);
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        let is_local = machine == MachineId::Local;
        rows::row_frame("inspector-machine")
            .debug_selector(|| "inspector-machine".into())
            .pr_1()
            .child(Icon::new(icon).size(IconSize::Medium).color(Color::Muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(rows::row_label(label, cx).truncate()),
            )
            .children(folder.map(|folder| {
                let path: SharedString = folder.display().to_string().into();
                div()
                    .debug_selector(|| "inspector-reveal-folder".into())
                    .child(
                        IconButton::new("inspector-reveal-folder", IconName::Folder)
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .disabled(!is_local)
                            .tooltip(move |_, cx| {
                                let title = if is_local {
                                    "Reveal in Finder"
                                } else {
                                    "On another machine"
                                };
                                Tooltip::with_meta(title, None, path.clone(), cx)
                            })
                            .on_click(move |_, _, cx| cx.reveal_path(&folder)),
                    )
            }))
            .into_any_element()
    }

    /// A bar of the panel's foot (t3code's context bar): a label, how full, and a value.
    pub(crate) fn render_meter(
        id: &'static str,
        label: SharedString,
        ratio: f32,
        fill: gpui::Hsla,
        value: SharedString,
        rem_size: Pixels,
        cx: &App,
    ) -> Div {
        h_flex()
            .w_full()
            .min_w_0()
            .gap_3()
            // A button centers its text, which moved a short label in from the left edge.
            .text_left()
            .child(
                div()
                    .debug_selector(move || format!("{id}-label"))
                    .min_w(foot_column_width(METER_LABEL_WIDTH, rem_size))
                    .flex_none()
                    .child(
                        Label::new(label)
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .single_line(),
                    ),
            )
            .child(
                div()
                    .debug_selector(move || format!("{id}-track"))
                    .flex_1()
                    .min_w_0()
                    .h(px(4.))
                    .rounded_full()
                    .bg(cx.theme().colors().element_background)
                    .child(
                        div()
                            .debug_selector(move || format!("{id}-fill"))
                            .h_full()
                            .rounded_full()
                            .bg(fill)
                            .w(gpui::relative(ratio.clamp(0., 1.))),
                    ),
            )
            .child(
                h_flex()
                    .debug_selector(move || format!("{id}-value"))
                    .min_w(foot_column_width(METER_VALUE_WIDTH, rem_size))
                    .flex_none()
                    .justify_end()
                    .child(Label::new(value).size(LabelSize::Small).single_line()),
            )
    }

    /// t3code's context bar: how much of the agent's context the thread fills. With the
    /// agent's own compact command, a click opens a menu that compacts it.
    pub(crate) fn render_context_bar(
        &self,
        rem_size: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let usage = thread.context_usage()?;
        let can_compact = thread
            .available_commands()
            .iter()
            .any(|command| command.name == "compact");
        let ratio = context_ratio(usage.used, usage.size);
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let fill = if ratio >= CONTEXT_ERROR {
            status.error
        } else if ratio >= CONTEXT_WARNING {
            status.warning
        } else {
            colors.text_accent
        };
        let label = context_value(usage.used, usage.size, shortens_values(rem_size));
        let tooltip = format!("Context: {}% used", (ratio * 100.).round() as u32);
        let meter = Self::render_meter(
            "inspector-context",
            "Context".into(),
            ratio,
            fill,
            label.clone().into(),
            rem_size,
            cx,
        );
        if !can_compact {
            return Some(
                div()
                    .id("inspector-context")
                    .debug_selector(|| "inspector-context".into())
                    .h(METER_ROW_HEIGHT)
                    // The usage bar under it is a button, padded as buttons are: the same
                    // inset lines the two bars up.
                    .px(DynamicSpacing::Base04.rems(cx))
                    .flex()
                    .items_center()
                    .tooltip(Tooltip::text(tooltip))
                    .child(meter)
                    .into_any_element(),
            );
        }
        // A click opens a menu that compacts, as the composer's ring does: compacting on the
        // click itself was too easy to do by accident.
        let inspector = cx.weak_entity();
        let header = format!("{label} used");
        Some(
            div()
                .debug_selector(|| "inspector-context".into())
                .child(
                    PopoverMenu::new("inspector-context-menu")
                        .full_width(true)
                        .trigger_with_tooltip(
                            ButtonLike::new("inspector-context")
                                .style(ButtonStyle::Subtle)
                                .height(METER_ROW_HEIGHT.into())
                                .full_width()
                                .child(meter),
                            Tooltip::text(tooltip),
                        )
                        .menu(move |window, cx| {
                            let inspector = inspector.clone();
                            let header = header.clone();
                            Some(ContextMenu::build(window, cx, move |menu, _, _| {
                                menu.header(header).item(
                                    ContextMenuEntry::new("Compact Context")
                                        .icon(IconName::Compact)
                                        .icon_color(Color::Muted)
                                        .handler(move |_, cx| {
                                            inspector
                                                .update(cx, |_, cx| {
                                                    cx.emit(ThreadInspectorEvent::CompactContext)
                                                })
                                                .log_err();
                                        }),
                                )
                            }))
                        })
                        .anchor(Anchor::BottomRight)
                        .offset(gpui::point(px(0.), px(-4.))),
                )
                .into_any_element(),
        )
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

/// How full the context is, from 0 to 1.
fn context_ratio(used: u64, size: u64) -> f32 {
    if size == 0 {
        return 0.;
    }
    (used as f32 / size as f32).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::context_ratio;
    use super::lineage::compact_elapsed;

    #[test]
    fn subthread_times_are_t3codes_compact_ones() {
        assert_eq!(compact_elapsed(45), "45s");
        assert_eq!(compact_elapsed(12 * 60 + 30), "12m");
        assert_eq!(compact_elapsed(90 * 60), "1.5h");
        assert_eq!(compact_elapsed(2 * 60 * 60), "2h");
        assert_eq!(compact_elapsed(11 * 60 * 60), "11h");
    }

    #[test]
    fn the_context_ratio_stays_between_empty_and_full() {
        assert_eq!(context_ratio(0, 0), 0.);
        assert_eq!(context_ratio(170_000, 1_000_000), 0.17);
        assert_eq!(context_ratio(2, 1), 1.);
    }
}
