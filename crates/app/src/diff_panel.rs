//! A thread's changes next to its conversation, as t3code's diff panel shows them: the latest
//! turn or all of them, file by file, and files ticked off as viewed collapse. The server
//! computes the diff from its checkpoints; the panel reloads it whenever a turn ends, or, while
//! it's hidden, once it shows again. Until a scope is picked it shows the latest turn, or
//! where that changed no files, what's different from the base branch (`choose_scope`).

use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::diff::{DiffScope, DiffStatus, ThreadDiff};
use agentz_protocol::{Request, Response};
use anyhow::{Context as _, Result, bail};
use collections::{HashMap, HashSet};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable, KeyBinding, ListAlignment, ListState,
    Subscription, Task, UniformListScrollHandle, Window, list,
};
use projects::ThreadId;
use ui::prelude::*;

use crate::open_in_editor::Choices;
use crate::quick_loading::{loading_line, shown_once_slow};
use crate::server_client::ServerClient;

mod actions;
pub(crate) mod file_list;
mod header;
mod loading;
mod review;
mod rows;
mod undo;

use rows::{Row, build_rows, content_hash, render_row};
use undo::UndoNotice;

/// t3code's 5 seconds before a working tree or branch diff is asked for again.
const LIVE_REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
pub(crate) const KEY_CONTEXT: &str = "DiffPanel";

gpui::actions!(
    diff_panel,
    [
        /// Marks the current file viewed and goes to the next unviewed one.
        MarkViewedAndNext,
        /// Goes to the next file without marking the current one viewed.
        ReviewNextFile,
        /// Goes back to the file before the current one.
        ReviewPreviousFile,
        /// Takes back the thread's latest revert.
        UndoRevert,
    ]
);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("alt-down", MarkViewedAndNext, Some(KEY_CONTEXT)),
        KeyBinding::new("shift-alt-down", ReviewNextFile, Some(KEY_CONTEXT)),
        KeyBinding::new("alt-up", ReviewPreviousFile, Some(KEY_CONTEXT)),
        // t3code's thread undo claims cmd+z while its toast shows; a revert's does too.
        KeyBinding::new(
            text_input::secondary!("z"),
            UndoRevert,
            Some("Shell && !Terminal"),
        ),
    ]);
}

pub enum DiffPanelEvent {
    /// A file's View File: show it as a tab of the tabbed panel, at its first change.
    OpenFile {
        path: std::path::PathBuf,
        line: Option<u32>,
    },
    /// A revert or its undo is done, so the thread's changes are others.
    Reverted,
}

impl gpui::EventEmitter<DiffPanelEvent> for DiffPanel {}

pub struct DiffPanel {
    focus_handle: FocusHandle,
    client: Entity<ServerClient>,
    thread_id: ThreadId,
    scope: DiffScope,
    /// The scope was picked, in the menu or by Details' Changes row, so it stays.
    is_scope_picked: bool,
    /// The scope is still to be chosen: nothing has loaded, or a turn has ended since.
    is_scope_due: bool,
    /// The changes against the base are shown because the latest turn changed no files.
    is_latest_turn_empty: bool,
    /// No turn has finished, so there's none to pick.
    has_no_turns: bool,
    /// What the changes were last compared with, to name them in the scope menu.
    base_ref: Option<String>,
    diff: Option<Rc<ThreadDiff>>,
    /// The finished turns last heard of, for the scope menu while a scope loads.
    finished_turns: Vec<agentz_protocol::diff::FinishedTurn>,
    error: Option<SharedString>,
    loading: bool,
    /// What loads was asked for with Refresh, whose ↻ turns until it's in: the reload every
    /// few seconds turns nothing.
    refreshing: bool,
    /// Whether the first diff has arrived; the skeleton is only before it.
    has_loaded: bool,
    /// When the thread last finished a turn, to reload after the next one.
    completed_at: Option<SystemTime>,
    collapsed: HashSet<String>,
    /// Files marked as viewed, with their contents' hash then: a file that changes since comes
    /// back unviewed (t3code).
    viewed: HashMap<String, u64>,
    /// The file the review keys act on, highlighted in the list.
    current_file: Option<String>,
    /// The timed toast offering to undo the latest revert.
    undo_notice: Option<UndoNotice>,
    /// The thread's next turn has started since its last revert, so the server has dropped what
    /// Undo Revert would put back even if a stale diff still says it's there.
    undo_revert_dropped: bool,
    working: bool,
    /// Its thread or its panel is hidden: it keeps its place and doesn't reload.
    is_hidden: bool,
    /// Its tab is the one in front, with no settings over it. Behind another it keeps what it
    /// has, and loads as it comes forward only if that may have changed.
    is_shown: bool,
    /// Something changed what it shows while it wasn't shown.
    is_stale: bool,
    /// Whether the machine was connected when last heard of, to reload once it's back.
    is_online: bool,
    rows: Rc<Vec<Row>>,
    list_state: ListState,
    /// The changed files' list, beside the changes in the thread's place.
    file_list_scroll: UniformListScrollHandle,
    _load: Task<()>,
    /// A revert or its undo is on its way: a load answered meanwhile would show changes it's
    /// taking away, so loads wait for it.
    is_reverting: bool,
    load_after_revert: bool,
    /// The revert's or its undo's answer, and what it asks or tells the user.
    _revert: Task<()>,
    /// Asks again every few seconds while a scope shows the folder as it is.
    _live_refresh: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl DiffPanel {
    pub fn new(client: Entity<ServerClient>, thread_id: ThreadId, cx: &mut Context<Self>) -> Self {
        let store = client.read(cx).projects().clone();
        let completed_at = store
            .read(cx)
            .thread(thread_id)
            .and_then(|thread| thread.completed_at);
        let working = store.read(cx).is_thread_working(thread_id);
        let subscriptions = vec![
            cx.observe(&store, |this, store, cx| {
                let store = store.read(cx);
                let completed_at = store
                    .thread(this.thread_id)
                    .and_then(|thread| thread.completed_at);
                let working = store.is_thread_working(this.thread_id);
                if working && !this.working {
                    this.undo_revert_dropped = true;
                    this.undo_notice = None;
                }
                this.working = working;
                if completed_at != this.completed_at && !this.is_hidden {
                    this.completed_at = completed_at;
                    this.is_scope_due = true;
                    this.changed(cx);
                } else {
                    cx.notify();
                }
            }),
            // A load fails at once while the machine is away.
            cx.observe(&client, |this, client, cx| {
                let was_online =
                    std::mem::replace(&mut this.is_online, client.read(cx).is_online());
                if this.is_online && !was_online && !this.is_hidden {
                    this.changed(cx);
                }
            }),
        ];
        let mut this = Self {
            is_hidden: false,
            is_shown: true,
            is_stale: false,
            is_online: client.read(cx).is_online(),
            focus_handle: cx.focus_handle(),
            client,
            thread_id,
            scope: DiffScope::LatestTurn,
            is_scope_picked: false,
            is_scope_due: true,
            is_latest_turn_empty: false,
            has_no_turns: false,
            base_ref: None,
            diff: None,
            finished_turns: Vec::new(),
            error: None,
            loading: false,
            refreshing: false,
            has_loaded: false,
            completed_at,
            collapsed: HashSet::default(),
            viewed: HashMap::default(),
            current_file: None,
            undo_notice: None,
            undo_revert_dropped: false,
            working,
            rows: Rc::new(Vec::new()),
            list_state: ListState::new(0, ListAlignment::Top, px(400.)),
            file_list_scroll: UniformListScrollHandle::new(),
            _load: Task::ready(()),
            is_reverting: false,
            load_after_revert: false,
            _revert: Task::ready(()),
            _live_refresh: None,
            _subscriptions: subscriptions,
        };
        this.reload(cx);
        this
    }

    pub fn thread_id(&self) -> ThreadId {
        self.thread_id
    }

    pub fn client(&self) -> &Entity<ServerClient> {
        &self.client
    }

    /// Hidden, it stops reloading; shown again, it loads what changed meanwhile.
    pub fn set_hidden(&mut self, is_hidden: bool, cx: &mut Context<Self>) {
        if self.is_hidden == is_hidden {
            return;
        }
        self.is_hidden = is_hidden;
        if !is_hidden {
            let completed_at = self
                .client
                .read(cx)
                .projects()
                .read(cx)
                .thread(self.thread_id)
                .and_then(|thread| thread.completed_at);
            if completed_at != self.completed_at {
                self.completed_at = completed_at;
                self.is_scope_due = true;
            }
            self.changed(cx);
        }
        self.sync_live_refresh(cx);
    }

    /// Its tab comes to the front, or goes behind another or under Settings, where nobody
    /// looks: it asks for nothing until it's back. A finished turn's changes are the same then.
    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        // What's on its way, as a scope just picked for it, is as fresh.
        let may_differ = !self.loading && (self.error.is_some() || !self.scope.is_turns());
        if is_shown && !self.is_hidden && (self.is_stale || may_differ) {
            self.reload(cx);
        }
        self.sync_live_refresh(cx);
    }

    /// What it shows changed: loaded now, or as it's next shown.
    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.is_shown {
            self.reload(cx);
        } else {
            self.is_stale = true;
            cx.notify();
        }
    }

    /// Loads the changes again, choosing the scope first where that's due.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        if self.is_scope_due && !self.is_scope_picked {
            self.choose_scope(cx);
        } else {
            self.load_scope(cx);
        }
    }

    /// Whether to ask what changed now: not while a revert runs, which loads again once it's
    /// done.
    fn can_load(&mut self, cx: &mut Context<Self>) -> bool {
        if self.is_reverting {
            self.load_after_revert = true;
            // Another scope can have been picked, whose name the header shows meanwhile.
            cx.notify();
            return false;
        }
        true
    }

    /// Asks for the scope's changes; `None` while they're still those of the version `known`.
    fn request_diff_unless(
        &self,
        scope: DiffScope,
        known: Option<u64>,
        cx: &App,
    ) -> impl Future<Output = Result<Option<ThreadDiff>>> + use<> {
        let response = self.client.read(cx).request(Request::ThreadDiff {
            thread_id: self.thread_id,
            scope,
            known,
        });
        async move {
            match response.await? {
                Response::ThreadDiff(diff) => Ok(Some(diff)),
                Response::ThreadDiffUnchanged => Ok(None),
                response => {
                    log::error!("expected a diff, got {response:?}");
                    bail!("The server sent something unexpected.")
                }
            }
        }
    }

    fn request_diff(
        &self,
        scope: DiffScope,
        cx: &App,
    ) -> impl Future<Output = Result<ThreadDiff>> + use<> {
        let diff = self.request_diff_unless(scope, None, cx);
        async move { diff.await?.context("The server sent something unexpected.") }
    }

    /// Loads the scope shown, whatever it has.
    fn load_scope(&mut self, cx: &mut Context<Self>) {
        if !self.can_load(cx) {
            return;
        }
        let known = self.diff.as_ref().and_then(|diff| diff.version);
        let request = self.request_diff_unless(self.scope, known, cx);
        self.loading = true;
        // Replacing the task drops a load still on its way, which would be stale.
        self._load = cx.spawn(async move |this, cx| {
            let diff = request.await;
            this.update(cx, |this, cx| {
                this.loaded();
                match diff {
                    Ok(diff) => {
                        this.error = None;
                        if let Some(diff) = diff {
                            this.set_diff(diff);
                        }
                    }
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    /// Shows the latest turn if it changed files, or else what's different from the base
    /// branch, as t3code does before a turn has finished. What's shown stays until it's known
    /// which, so an empty turn doesn't show for a moment.
    fn choose_scope(&mut self, cx: &mut Context<Self>) {
        if !self.can_load(cx) {
            return;
        }
        let latest_turn = self.request_diff(DiffScope::LatestTurn, cx);
        self.loading = true;
        self._load = cx.spawn(async move |this, cx| {
            let chosen: Result<(DiffScope, ThreadDiff)> = async {
                let latest_turn = latest_turn.await?;
                let against_base = this.read_with(cx, |this, cx| {
                    this.leaves_latest_turn(&latest_turn)
                        .then(|| this.request_diff(DiffScope::AgainstBase, cx))
                })?;
                let Some(against_base) = against_base else {
                    return Ok((DiffScope::LatestTurn, latest_turn));
                };
                let against_base = against_base.await?;
                // With no base there's nothing more to see there than at the empty turn.
                if against_base.base_ref.is_none() && latest_turn.status == DiffStatus::Ready {
                    return Ok((DiffScope::LatestTurn, latest_turn));
                }
                Ok((DiffScope::AgainstBase, against_base))
            }
            .await;
            this.update(cx, |this, cx| {
                this.loaded();
                match chosen {
                    Ok((scope, diff)) => {
                        this.error = None;
                        this.is_scope_due = false;
                        if this.scope != scope {
                            this.scope = scope;
                            this.diff = None;
                        }
                        this.set_diff(diff);
                        this.is_latest_turn_empty =
                            scope == DiffScope::AgainstBase && !this.has_no_turns;
                        this.sync_live_refresh(cx);
                    }
                    Err(error) => this.error = Some(format!("{error:#}").into()),
                }
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    /// Whether the latest turn has nothing to show, and no revert to undo, which only the
    /// turns' scopes offer.
    fn leaves_latest_turn(&self, latest_turn: &ThreadDiff) -> bool {
        match latest_turn.status {
            DiffStatus::Ready if !latest_turn.files.is_empty() => false,
            DiffStatus::Ready | DiffStatus::NoTurns => {
                !latest_turn.undo_revert || self.undo_revert_dropped
            }
            DiffStatus::NotRepository => false,
        }
    }

    /// Refresh. What's loading already, a revert's answer included, is as fresh.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.loading {
            self.reload(cx);
        }
        self.refreshing = self.loading;
        cx.notify();
    }

    fn loaded(&mut self) {
        self.loading = false;
        self.refreshing = false;
    }

    pub fn scope(&self) -> DiffScope {
        self.scope
    }

    /// Shows the scope picked, which stays from then on.
    pub fn set_scope(&mut self, scope: DiffScope, cx: &mut Context<Self>) {
        // A choice still on its way is dropped, and what was picked loads in its place.
        let was_due = !self.is_scope_picked && self.is_scope_due;
        self.is_scope_picked = true;
        self.is_latest_turn_empty = false;
        if self.scope == scope {
            if was_due {
                self.load_scope(cx);
            }
            cx.notify();
            return;
        }
        // The turns to pick from stay while the new scope loads.
        let finished_turns = self
            .diff
            .as_ref()
            .map(|diff| diff.finished_turns.clone())
            .unwrap_or_default();
        self.scope = scope;
        self.diff = None;
        self.finished_turns = finished_turns;
        self.update_rows(true);
        self.load_scope(cx);
        self.sync_live_refresh(cx);
    }

    /// t3code asks again for the working tree and branch changes once they're 5 seconds old;
    /// here they're asked for every 5 seconds while shown. That never changes the scope, under
    /// who reads it.
    fn sync_live_refresh(&mut self, cx: &mut Context<Self>) {
        if self.scope.is_turns() || self.is_hidden || !self.is_shown {
            self._live_refresh = None;
            return;
        }
        if self._live_refresh.is_some() {
            return;
        }
        self._live_refresh = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LIVE_REFRESH_INTERVAL).await;
                let refreshed = this.update(cx, |this, cx| {
                    if !this.loading {
                        this.load_scope(cx);
                    }
                });
                if refreshed.is_err() {
                    break;
                }
            }
        }));
    }

    fn set_diff(&mut self, diff: ThreadDiff) {
        let unchanged: HashMap<String, u64> = diff
            .files
            .iter()
            .filter_map(|file| {
                let hash = content_hash(file);
                (self.viewed.get(&file.path) == Some(&hash)).then(|| (file.path.clone(), hash))
            })
            .collect();
        // A viewed file that changed opens again.
        for (path, _) in &self.viewed {
            if !unchanged.contains_key(path) {
                self.collapsed.remove(path);
            }
        }
        self.viewed = unchanged;
        self.has_loaded = true;
        self.has_no_turns =
            diff.turns == 0 && matches!(diff.status, DiffStatus::Ready | DiffStatus::NoTurns);
        if self.scope == DiffScope::AgainstBase {
            self.base_ref = diff.base_ref.clone();
        }
        if !self.working {
            self.undo_revert_dropped = false;
        }
        let is_new_scope = self.diff.is_none();
        self.diff = Some(Rc::new(diff));
        self.update_rows(is_new_scope);
    }

    fn update_rows(&mut self, scroll_to_top: bool) {
        let rows = match &self.diff {
            Some(diff) => build_rows(diff, &self.collapsed),
            None => Vec::new(),
        };
        if scroll_to_top {
            self.list_state.reset(rows.len());
        } else {
            // Only what changed is measured again, so the scroll position stays put.
            let old = &self.rows;
            let prefix = old
                .iter()
                .zip(&rows)
                .take_while(|(old, new)| old == new)
                .count();
            let suffix = old[prefix..]
                .iter()
                .rev()
                .zip(rows[prefix..].iter().rev())
                .take_while(|(old, new)| old == new)
                .count();
            self.list_state
                .splice(prefix..old.len() - suffix, rows.len() - prefix - suffix);
        }
        self.rows = Rc::new(rows);
    }
}

impl Focusable for DiffPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for DiffPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let notice = match (&self.diff, &self.error) {
            (_, Some(error)) => Some(error.clone()),
            (None, None) if self.has_loaded => Some("Loading…".into()),
            (None, None) => None,
            (Some(diff), None) => match &diff.status {
                DiffStatus::NotRepository => Some(
                    "This project isn't a git repository, so agentZ can't track its changes."
                        .into(),
                ),
                // The only turn was reverted: before one finishes, no turn is shown.
                DiffStatus::NoTurns => Some("No changes yet.".into()),
                DiffStatus::Ready if diff.files.is_empty() => Some(match self.scope {
                    DiffScope::LatestTurn => "The latest turn changed no files.".into(),
                    DiffScope::Turn(turn) => format!("Turn {turn} changed no files.").into(),
                    DiffScope::All => "No changes yet.".into(),
                    DiffScope::WorkingTree => "No uncommitted changes.".into(),
                    DiffScope::Branch | DiffScope::AgainstBase => match &diff.base_ref {
                        Some(base) => format!("No changes against {base}.").into(),
                        None => "This branch has no base branch to compare with.".into(),
                    },
                }),
                DiffStatus::Ready => None,
            },
        };
        let summary = self
            .diff
            .as_ref()
            .filter(|_| notice.is_none())
            .and_then(|diff| self.render_summary(diff, cx));

        let body = match (notice, self.diff.clone()) {
            (None, Some(diff)) => {
                let rows = self.rows.clone();
                let viewed = Rc::new(self.viewed.clone());
                let collapsed = Rc::new(self.collapsed.clone());
                let current_file = Rc::new(self.current_file.clone());
                let panel = cx.entity().downgrade();
                // The editor the header's Open in Editor would open, for each file's button.
                let editor = Choices::of(self.client.read(cx).machine(), cx).preferred();
                list(self.list_state.clone(), move |index, _, cx| {
                    let Some(row) = rows.get(index) else {
                        return div().into_any_element();
                    };
                    render_row(
                        *row,
                        &diff,
                        &viewed,
                        &collapsed,
                        &current_file,
                        editor,
                        &panel,
                        cx,
                    )
                })
                .flex_1()
                .min_h_0()
                .into_any_element()
            }
            (None, None) => div()
                .flex_1()
                .min_h_0()
                .child(shown_once_slow(
                    "diff-skeleton",
                    "diff-skeleton",
                    loading::render_loading_placeholder(cx),
                ))
                .into_any_element(),
            (Some(notice), None) if self.error.is_none() => centered(shown_once_slow(
                "diff-loading",
                "diff-loading",
                loading_line(notice).label_size(LabelSize::Default),
            )),
            (notice, _) => centered(Label::new(notice.unwrap_or_default()).color(Color::Muted)),
        };

        v_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::mark_viewed_and_next))
            .on_action(cx.listener(Self::review_next_file))
            .on_action(cx.listener(Self::review_previous_file))
            .on_action(cx.listener(|this, _: &UndoRevert, window, cx| {
                if this.undo_revert(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .relative()
            .size_full()
            .bg(colors.editor_background)
            .child(self.render_header(window, cx))
            .children(summary)
            .child(body)
            .children(self.render_undo_notice(window, cx))
    }
}

/// In place of the changes, in the middle of the panel.
fn centered(notice: impl IntoElement) -> AnyElement {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .p_4()
        .child(notice)
        .into_any_element()
}

#[cfg(test)]
mod tests;
