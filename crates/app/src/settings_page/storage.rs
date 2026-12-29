//! Settings › Storage (design/storage): what agentZ keeps on a machine and the room it takes, as
//! the machine's server keeps it measured. The total and a bar of each kind lead; a group for
//! each kind follows, biggest first: chats, threads by project, worktrees and pastures, agents,
//! and Node.js and logs. A row that can go shows a trash button on hover (always on a touch
//! screen), which asks first and deletes for good; a working thread's data and a checkout with changes are listed with why
//! they stay. A pasture's row also shows a broom, which deletes its build output.

mod build_output;
mod cleanup;
mod groups;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use agentz_protocol::storage::{Storage, StorageCache};
use gpui::{AnyElement, App, Context, Hsla, Window};
use projects::ProjectId;
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use super::header::PageHeader;
use super::rows::{CardRow, ContentRow, divided_rows};
use super::sharing::MachineScope;
use super::skills::render_error;
use super::{Section, SettingsPage, render_section_title};
use crate::agent_icons::agent_logo_or;
use crate::controls::ACCOUNT_COLORS;
use crate::machines::MachineId;
use crate::quick_loading::loading_line;
use crate::responsive::is_touch_layout;
use crate::sizes::format_size;
use groups::{listed_threads, threads_by_folder};

const ROW_GROUP: &str = "storage-row";
/// The columns at a row's end, so sizes line up down a group.
const SIZE_WIDTH: Pixels = px(64.);
const WHEN_WIDTH: Pixels = px(34.);
const SLOT_WIDTH: Pixels = px(22.);
/// What follows a row's size: when it was last used and its trash, or its buttons, or what's
/// being done to it. As wide on every row, or the sizes wouldn't line up down the page.
const TAIL_WIDTH: Pixels = px(66.);
/// The rows there can be hundreds of, which are of one height each: every text in them is one
/// line.
const THREAD_ROW: &str = "storage-thread";
const CHECKOUT_ROW: &str = "storage-checkout";
/// How far a project's threads are set in, past its chevron and icon.
const THREAD_INDENT: Pixels = px(34.);

/// What Settings › Storage remembers while it's open.
#[derive(Default)]
pub(super) struct StoragePage {
    /// The projects whose threads are listed.
    open_projects: HashSet<(MachineId, ProjectId)>,
    /// How many of an open project's threads show.
    threads_shown: HashMap<(MachineId, ProjectId), usize>,
    /// Why the last Clear or Clean Up Now failed.
    pub(super) error: Option<SharedString>,
    /// The last cleanup run's results are unfolded.
    report_open: bool,
    /// The machines whose Clean Up Now hasn't answered yet.
    cleaning_up: HashSet<MachineId>,
    /// The machines whose Clean build output hasn't answered yet.
    cleaning_build_output: HashSet<MachineId>,
    /// What each machine's last Clean build output freed.
    build_output_freed: HashMap<MachineId, u64>,
    /// The worktrees and pastures being deleted or cleaned, and those that couldn't be.
    checkout_work: HashMap<CheckoutKey, CheckoutWork>,
    /// The machine whose server was told the page shows it, so it measures.
    pub(super) watched: Option<MachineId>,
}

/// A worktree or pasture, by its machine and folder.
type CheckoutKey = (MachineId, PathBuf);

/// What was last asked for a worktree or pasture from its row, until it's done.
enum CheckoutWork {
    Deleting,
    Cleaning,
    /// Why it couldn't be deleted or cleaned.
    Failed(SharedString),
}

/// The kinds the bar and the groups show, in their order.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Chats,
    Threads,
    Checkouts,
    Agents,
    Other,
}

impl Kind {
    const ALL: [Kind; 5] = [
        Kind::Chats,
        Kind::Threads,
        Kind::Checkouts,
        Kind::Agents,
        Kind::Other,
    ];

    fn name(self) -> &'static str {
        match self {
            Kind::Chats => "Chats",
            Kind::Threads => "Threads",
            Kind::Checkouts => "Worktrees and pastures",
            Kind::Agents => "Agents",
            Kind::Other => "Node.js and logs",
        }
    }

    /// The design's blue, green, yellow and purple, in the theme's shade, and gray.
    fn color(self, cx: &App) -> Hsla {
        let index = match self {
            Kind::Chats => 5,
            Kind::Threads => 3,
            Kind::Checkouts => 2,
            Kind::Agents => 6,
            Kind::Other => return cx.theme().colors().text_muted,
        };
        let (_, light, dark) = ACCOUNT_COLORS[index];
        gpui::rgb(if cx.theme().appearance().is_light() {
            light
        } else {
            dark
        })
        .into()
    }
}

/// What a row shows, from its icon to the button at its end.
struct StorageRow {
    selector: String,
    lead: AnyElement,
    name: SharedString,
    detail: Option<SharedString>,
    tag: Option<(&'static str, Color)>,
    bytes: u64,
    /// When it was last used, for the rows with that column.
    when: Option<String>,
    end: Option<AnyElement>,
    is_indented: bool,
}

impl SettingsPage {
    /// Has the machine the page shows measure what agentZ keeps there, and no other: as the
    /// page opens, switches machines and closes (`Request::WatchStorage`).
    pub(super) fn sync_storage_watch(&mut self, cx: &mut Context<Self>) {
        let shown = match (self.section, self.storage_view(cx)) {
            (Section::Storage, MachineScope::Machine(machine)) => Some(machine),
            _ => None,
        };
        if shown == self.storage_page.watched {
            return;
        }
        // Why a delete failed is for whoever saw it fail, not for the next visit.
        self.storage_page
            .checkout_work
            .retain(|_, work| !matches!(work, CheckoutWork::Failed(_)));
        let previous = std::mem::replace(&mut self.storage_page.watched, shown);
        self.unwatch_storage(previous, cx);
        if let Some(client) = shown.and_then(|machine| self.machines.read(cx).client(machine, cx)) {
            client.update(cx, |client, cx| client.watch_storage(true, cx));
        }
    }

    pub(super) fn unwatch_storage(&self, machine: Option<MachineId>, cx: &mut App) {
        if let Some(client) = machine.and_then(|machine| self.machines.read(cx).client(machine, cx))
        {
            client.update(cx, |client, cx| client.watch_storage(false, cx));
        }
    }

    /// Shows on a worktree's or pasture's row that `work` is being done to it, until `failure`
    /// resolves to why it couldn't be, if it couldn't. A machine that disconnects fails it too.
    fn track_checkout_work(
        &mut self,
        checkout: CheckoutKey,
        work: CheckoutWork,
        failure: impl Future<Output = Option<SharedString>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.storage_page.error = None;
        self.storage_page
            .checkout_work
            .insert(checkout.clone(), work);
        cx.spawn(async move |this, cx| {
            let failure = failure.await;
            this.update(cx, |this, cx| {
                let work = &mut this.storage_page.checkout_work;
                match failure {
                    Some(failure) => work.insert(checkout, CheckoutWork::Failed(failure)),
                    None => work.remove(&checkout),
                };
                cx.notify();
            })
            .log_err();
        })
        .detach();
        cx.notify();
    }

    fn has_failure(&self, machine: MachineId, checkout: &Path) -> bool {
        self.storage_page
            .checkout_work
            .get(&(machine, checkout.to_path_buf()))
            .is_some_and(|work| matches!(work, CheckoutWork::Failed(_)))
    }

    /// The page's header, with the machine it shows or Shared, whose cleanup rules machines
    /// take.
    pub(super) fn storage_header(&self, window: &mut Window, cx: &mut Context<Self>) -> PageHeader {
        PageHeader::new("Storage").actions(self.has_multiple_machines(cx).then(|| {
            self.render_scope_picker(
                "storage-machine",
                self.storage_view(cx),
                |this, scope, cx| this.show_storage(scope, cx),
                window,
                cx,
            )
        }))
    }

    pub(super) fn render_storage(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<ContentRow> {
        // Sizes are each machine's, so Shared has only the cleanup rules.
        if self.storage_view(cx) == MachineScope::Shared {
            return vec![ContentRow::section(self.render_shared_cleanup(window, cx))];
        }
        let is_touch = is_touch_layout(window);
        let machine = self.agents_machine;
        let client = self.agents_client(cx);
        let label = self.machines.read(cx).label(machine, cx);
        let storage = client.read(cx).storage();
        let store = self.machines.read(cx).projects(machine, cx);
        let (Some(store), true) = (store, storage.measured) else {
            let line = if client.read(cx).is_online() {
                loading_line(format!("Measuring what agentZ uses on {label}…"))
                    .label_size(LabelSize::Default)
                    .into_any_element()
            } else {
                Label::new(format!("{label} isn't connected."))
                    .color(Color::Muted)
                    .into_any_element()
            };
            return vec![ContentRow::section(render_unmeasured(line, cx))];
        };

        let (chats, project_threads) = listed_threads(storage, store.read(cx));
        let mut checkouts = storage.checkouts.clone();
        checkouts.sort_by_key(|checkout| std::cmp::Reverse(checkout.bytes));
        let mut agents = storage.agents.clone();
        agents.sort_by_key(|agent| std::cmp::Reverse(agent.bytes));
        let node = storage.node.clone();
        let (registry_cache, server_log) = (storage.registry_cache, storage.server_log);
        let cleanup = storage.cleanup.clone();
        let build_output = storage.build_output_bytes();
        let totals: Vec<(Kind, u64)> = Kind::ALL
            .into_iter()
            .map(|kind| {
                let bytes = match kind {
                    Kind::Chats => chats.iter().map(|chat| chat.bytes).sum(),
                    Kind::Threads => project_threads.iter().map(|project| project.bytes).sum(),
                    Kind::Checkouts => checkouts.iter().map(|checkout| checkout.bytes).sum(),
                    Kind::Agents => {
                        agents.iter().map(|agent| agent.bytes).sum::<u64>() + registry_cache
                    }
                    Kind::Other => node.as_ref().map_or(0, |node| node.bytes) + server_log,
                };
                (kind, bytes)
            })
            .collect();

        let mut page = vec![ContentRow::section(render_summary(
            storage, &label, &totals, cx,
        ))];
        page.extend(self.storage_page.error.clone().map(|error| {
            ContentRow::section(
                div()
                    .child(render_error(error, "storage-error"))
                    .into_any_element(),
            )
        }));
        page.push(ContentRow::section(self.render_cleanup(
            machine,
            &client,
            &cleanup,
            build_output,
            window,
            cx,
        )));
        // Chats, threads, worktrees and pastures can be hundreds, so each is a row of the
        // page's list, made as it comes into view: a hover or a step of a scroll laid out all
        // of them.
        let chat_rows = chats
            .into_iter()
            .map(|chat| {
                CardRow::lazy(Some(THREAD_ROW), cx, move |this, cx| {
                    this.render_thread_row(machine, &chat, false, is_touch, cx)
                })
            })
            .collect();
        let thread_rows = project_threads
            .into_iter()
            .flat_map(|project| {
                self.render_project_threads(machine, project, store.read(cx), is_touch, cx)
            })
            .collect();
        let threads_by_folder = Rc::new(threads_by_folder(&checkouts, store.read(cx)));
        let checkout_rows = checkouts
            .into_iter()
            .map(|checkout| {
                let (client, store) = (client.clone(), store.clone());
                let threads_by_folder = threads_by_folder.clone();
                // Why one couldn't be deleted goes under its row, over as many lines as it takes.
                let kind = (!self.has_failure(machine, &checkout.path)).then_some(CHECKOUT_ROW);
                CardRow::lazy(kind, cx, move |this, cx| {
                    let threads = threads_by_folder.get(&checkout.path);
                    let threads = threads.map_or(&[][..], Vec::as_slice);
                    let store = store.read(cx);
                    this.render_checkout_row(&client, &checkout, threads, store, is_touch, cx)
                })
            })
            .collect();
        let mut agent_rows: Vec<CardRow> = agents
            .iter()
            .map(|agent| {
                let lead = agent_logo_or(&agent.agent_id, IconName::Sparkle, Color::Muted, cx)
                    .size(IconSize::Small)
                    .into_any_element();
                let name = self
                    .registry(cx)
                    .read(cx)
                    .agent(&agent.agent_id)
                    .map(|listing| listing.name().clone())
                    .unwrap_or_else(|| agent.agent_id.0.clone());
                render_storage_row(
                    StorageRow {
                        selector: format!("storage-agent-{}", agent.agent_id.0),
                        lead,
                        name,
                        detail: Some("Installed agent · uninstall it on the Agents page".into()),
                        tag: None,
                        bytes: agent.bytes,
                        when: None,
                        end: None,
                        is_indented: false,
                    },
                    cx,
                )
                .into()
            })
            .collect();
        let registry_cache =
            self.render_cache_row(&client, StorageCache::RegistryCache, registry_cache, cx);
        agent_rows.push(registry_cache.into());
        let node = node
            .map(|node| self.render_node_row(&client, &node.version, node.bytes, node.in_use, cx));
        let log = self.render_cache_row(&client, StorageCache::ServerLog, server_log, cx);
        let other_rows = node.into_iter().chain([log]).map(CardRow::from).collect();

        let groups: [(Kind, Vec<CardRow>); 5] = [
            (Kind::Chats, chat_rows),
            (Kind::Threads, thread_rows),
            (Kind::Checkouts, checkout_rows),
            (Kind::Agents, agent_rows),
            (Kind::Other, other_rows),
        ];
        for (kind, rows) in groups {
            if rows.is_empty() {
                continue;
            }
            let total = totals
                .iter()
                .find(|(listed, _)| *listed == kind)
                .map_or(0, |(_, bytes)| *bytes);
            page.push(ContentRow::section(render_group_label(kind, total)));
            page.extend(divided_rows(rows, rems(0.625), cx));
        }
        page
    }
}

/// Before the server's first measurement, or while its machine is away.
fn render_unmeasured(line: AnyElement, cx: &App) -> AnyElement {
    v_flex()
        .debug_selector(|| "storage-measuring".into())
        .gap_2()
        .child(line)
        .child(
            div()
                .h(px(10.))
                .w_full()
                .rounded(px(5.))
                .bg(cx.theme().colors().ghost_element_selected),
        )
        .into_any_element()
}

/// macOS's Storage settings: the total and the data folder, over a bar with a color for each
/// kind, and the kinds with their sizes under it.
fn render_summary(
    storage: &Storage,
    machine: &str,
    totals: &[(Kind, u64)],
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let total: u64 = totals.iter().map(|(_, bytes)| bytes).sum();
    let segments = totals
        .iter()
        .filter(|(_, bytes)| *bytes > 0)
        .map(|(kind, bytes)| {
            let mut segment = div()
                .h_full()
                .min_w(px(2.))
                .flex_basis(px(0.))
                .bg(kind.color(cx));
            segment.style().flex_grow = Some(*bytes as f32);
            segment
        });
    let legend = totals.iter().map(|(kind, bytes)| {
        h_flex()
            .gap_1p5()
            .child(div().size(px(8.)).rounded(px(2.)).bg(kind.color(cx)))
            .child(
                Label::new(format!("{} {}", kind.name(), format_size(*bytes)))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
    });
    v_flex()
        .debug_selector(|| "storage-summary".into())
        .gap_2()
        .child(
            h_flex()
                .gap_4()
                .justify_between()
                .child(
                    h_flex()
                        .gap_1()
                        .child(Label::new("agentZ uses").color(Color::Muted))
                        .child(Label::new(format_size(total)).weight(gpui::FontWeight::SEMIBOLD))
                        .child(Label::new(format!("on {machine}")).color(Color::Muted)),
                )
                .child(
                    Label::new(storage.data_folder.clone())
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                ),
        )
        .child(
            h_flex()
                .h(px(10.))
                .w_full()
                .gap(px(2.))
                .rounded(px(5.))
                .overflow_hidden()
                .bg(colors.ghost_element_selected)
                .children(segments),
        )
        .child(h_flex().flex_wrap().gap_x_3p5().gap_y_1().children(legend))
        .into_any_element()
}

/// A group's title with its total beside it, as Settings' other sections.
fn render_group_label(kind: Kind, total: u64) -> AnyElement {
    h_flex()
        .debug_selector(move || format!("storage-group-{}", kind.name()))
        .min_h(rems(1.25))
        .gap_2()
        .child(render_section_title(kind.name()))
        .child(
            Label::new(format_size(total))
                .size(LabelSize::Small)
                .color(Color::Muted),
        )
        .into_any_element()
}

/// A row: its icon, its name over a line about it, why it stays, its size, when it was last
/// used, and its button.
fn render_storage_row(row: StorageRow, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let StorageRow {
        selector,
        lead,
        name,
        detail,
        tag,
        bytes,
        when,
        end,
        is_indented,
    } = row;
    let size_selector = format!("{selector}-size");
    // GPUI repaints for a hover only on an element with an id, which keeps its hover state.
    h_flex()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector)
        .group(ROW_GROUP)
        .min_h(px(34.))
        .py_1()
        .pr_3()
        .map(|row| {
            if is_indented {
                row.pl(THREAD_INDENT)
            } else {
                row.pl_3()
            }
        })
        .gap_2p5()
        .hover(|row| row.bg(colors.ghost_element_hover))
        .child(div().flex_none().child(lead))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(Label::new(name).truncate())
                .children(detail.map(|detail| {
                    Label::new(detail)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate()
                })),
        )
        .children(tag.map(|(text, color)| render_tag(text, color, cx)))
        .child(
            div()
                .debug_selector(move || size_selector)
                .w(SIZE_WIDTH)
                .flex_none()
                .flex()
                .justify_end()
                .child(
                    Label::new(format_size(bytes))
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                ),
        )
        .child(
            h_flex()
                .w(TAIL_WIDTH)
                .flex_none()
                .justify_between()
                .map(|tail| match when {
                    Some(when) => tail
                        .child(
                            div()
                                .w(WHEN_WIDTH)
                                .flex_none()
                                .flex()
                                .justify_end()
                                .child(Label::new(when).size(LabelSize::Small).color(Color::Muted)),
                        )
                        .child(
                            div()
                                .w(SLOT_WIDTH)
                                .flex_none()
                                .flex()
                                .justify_center()
                                .children(end),
                        ),
                    None => tail
                        .justify_end()
                        .children(end.map(|end| div().flex_none().child(end))),
                }),
        )
        .into_any_element()
}

/// Why a row stays, or what became of a workspace a cleanup looked at.
fn render_tag(text: &'static str, color: Color, cx: &App) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .bg(cx.theme().colors().ghost_element_selected)
        .child(Label::new(text).size(LabelSize::XSmall).color(color))
}

/// The trash button a row shows on hover, or always where a touch screen has no hover to give.
fn trash_button(
    selector: String,
    is_touch: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .debug_selector({
            let selector = selector.clone();
            move || selector
        })
        .when(!is_touch, |button| button.visible_on_hover(ROW_GROUP))
        .child(
            IconButton::new(SharedString::from(selector), IconName::Trash)
                .icon_size(IconSize::Small)
                .tooltip(Tooltip::text("Delete…"))
                .on_click(on_click),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests;
