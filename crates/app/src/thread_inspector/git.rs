//! The thread's checkout: its changes against the base branch, the branch it's on with the
//! branches to switch to, and a commit of its changes.

use std::ops::Range;

use agentz_protocol::diff::DiffScope;
use agentz_protocol::{CAPABILITY_THREAD_DIFF, Request, Response};
use gpui::{AnyElement, App, Context, Focusable as _, ScrollStrategy, Window, uniform_list};
use ui::{
    Tooltip,
    prelude::*,
    utils::{TOUCH_HEIGHT, has_touch_sizes},
};
use util::ResultExt as _;

use super::{
    BRANCH_LIST_HEIGHT, BRANCH_ROW_HEIGHT, Branches, GitOutcome, InspectorMenu, KEY_CONTEXT,
    ThreadInspector, ThreadInspectorEvent, rows,
};
use crate::ToggleDiff;
use crate::agent_view::diff_stat;
use crate::controls::field_frame;
use crate::project_info::workspace_icon;
use crate::project_store::BaseChanges;
use crate::quick_loading::{loading_line, loading_ring};
use crate::status_marks::render_failed_icon;

/// Why git refused, as the app's other errors look. It can say a page: its first line shows,
/// and pointing at it the rest.
fn git_error(id: &'static str, text: &SharedString) -> impl IntoElement {
    let first: SharedString = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
        .into();
    let says_more = first != *text;
    h_flex()
        .id(id)
        .debug_selector(move || id.into())
        .min_w_0()
        .items_start()
        .gap_1p5()
        .child(render_failed_icon().size(IconSize::XSmall))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Label::new(first).size(LabelSize::Small).color(Color::Error)),
        )
        .when(says_more, |row| row.tooltip(Tooltip::text(text.clone())))
}

fn branch_row_height(cx: &App) -> Pixels {
    if has_touch_sizes(cx) {
        TOUCH_HEIGHT
    } else {
        BRANCH_ROW_HEIGHT
    }
}

impl ThreadInspector {
    /// Its Changes row is drawn, or isn't any more: hidden, or its thread's view kept while
    /// another shows. Counting the changes reads the whole checkout, so only a row that's seen
    /// asks for them.
    pub(crate) fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown != is_shown {
            self.is_shown = is_shown;
            self.load_base_changes(cx);
        }
    }

    /// Asks what the checkout changed against its base, once and again after each turn.
    pub(super) fn load_base_changes(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown || self.is_chat(cx) {
            return;
        }
        let completed_at = self
            .store
            .read(cx)
            .thread(self.thread_id)
            .and_then(|thread| thread.completed_at);
        if self.base_changes_asked_for == Some(completed_at) {
            return;
        }
        let client = self.client.read(cx);
        if !client.has_capability(CAPABILITY_THREAD_DIFF) {
            return;
        }
        self.base_changes_asked_for = Some(completed_at);
        let request = client.request(Request::ThreadChanges {
            thread_id: self.thread_id,
            scope: DiffScope::AgainstBase,
        });
        self._base_changes_load = cx.spawn(async move |this, cx| {
            let changes = match request.await {
                Ok(Response::ThreadChanges { changes, base_ref }) => Some(BaseChanges {
                    base_ref,
                    additions: changes.additions as usize,
                    deletions: changes.deletions as usize,
                }),
                Ok(response) => {
                    log::error!("expected a thread's changes, got {response:?}");
                    None
                }
                Err(error) => {
                    log::warn!("couldn't load the changes against the base: {error:#}");
                    None
                }
            };
            this.update(cx, |this, cx| {
                let Some(changes) = changes else {
                    // Lost with the connection, they're asked for again once it's back. What
                    // git can't read waits for the next turn.
                    if this.client.read(cx).connection().is_none() {
                        this.base_changes_asked_for = None;
                    }
                    return;
                };
                this.store.update(cx, |store, _| {
                    store.keep_base_changes(this.thread_id, changes.clone())
                });
                if this.base_changes.as_ref() != Some(&changes) {
                    this.base_changes = Some(changes);
                    cx.notify();
                }
            })
            .log_err();
        });
    }

    /// The changes are asked for again: after a commit or a switch of branch, and as a phone
    /// opens its details, since when a revert may have taken some back.
    pub(crate) fn reload_base_changes(&mut self, cx: &mut Context<Self>) {
        self.base_changes_asked_for = None;
        self.load_base_changes(cx);
    }

    fn load_branches(&mut self, cx: &mut Context<Self>) {
        let request = self.client.read(cx).request(Request::ListBranches {
            thread_id: self.thread_id,
        });
        self._branches_load = cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(Response::Branches {
                        current, branches, ..
                    }) => this.branches = Some(Ok(Branches { current, branches })),
                    Ok(response) => {
                        log::error!("expected branches, got {response:?}");
                        this.branches = Some(Err("The branches couldn't be listed".into()));
                    }
                    Err(error) => this.branches = Some(Err(format!("{error:#}").into())),
                }
                cx.notify();
            })
            .log_err();
        });
    }

    pub(super) fn toggle_menu(
        &mut self,
        menu: InspectorMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open_menu == Some(menu) {
            self.open_menu = None;
            // What went wrong in it goes with it, what was done stays on its row.
            if matches!(self.outcome, Some((_, GitOutcome::Failed(_)))) {
                self.outcome = None;
            }
        } else {
            self.open_menu = Some(menu);
            self.outcome = None;
            match menu {
                InspectorMenu::Branches => {
                    self.load_branches(cx);
                    self.highlighted_branch = None;
                    self.branch_scroll.scroll_to_item(0, ScrollStrategy::Top);
                    // On a phone it would bring the on-screen keyboard over the list.
                    if !crate::responsive::has_phone_chrome(window) {
                        window.focus(&self.branch_input.focus_handle(cx), cx);
                    }
                }
                InspectorMenu::Commit => {
                    window.focus(&self.commit_input.focus_handle(cx), cx);
                }
            }
        }
        cx.notify();
    }

    /// The arrows in the branches' menu, going round.
    pub(super) fn highlight_branch(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = match &self.branches {
            Some(Ok(branches)) if self.open_menu == Some(InspectorMenu::Branches) => {
                branches.branches.len()
            }
            _ => 0,
        };
        if count == 0 {
            return;
        }
        let next = match (self.highlighted_branch, down) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        };
        self.highlighted_branch = Some(next);
        self.branch_scroll
            .scroll_to_item(next, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// The branch the arrows are on, which Enter switches to unless a new one's name is typed.
    pub(super) fn highlighted_branch(&self) -> Option<String> {
        let branches = self.branches.as_ref()?.as_ref().ok()?;
        let branch = branches.branches.get(self.highlighted_branch?)?;
        (branches.current.as_ref() != Some(branch)).then(|| branch.clone())
    }

    pub(super) fn switch_branch(&mut self, branch: String, create: bool, cx: &mut Context<Self>) {
        if self.busy.is_some() || branch.trim().is_empty() {
            return;
        }
        let branch = branch.trim().to_string();
        let request = self.client.read(cx).request(Request::SwitchBranch {
            thread_id: self.thread_id,
            branch: branch.clone(),
            create,
        });
        self.busy = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.busy = None;
                match result {
                    Ok(_) => {
                        this.open_menu = None;
                        this.branches = None;
                        this.branch_input
                            .update(cx, |input, cx| input.set_text("", cx));
                        let done = if create {
                            format!("Created {branch}")
                        } else {
                            format!("Switched to {branch}")
                        };
                        this.outcome =
                            Some((InspectorMenu::Branches, GitOutcome::Done(done.into())));
                        this.reload_base_changes(cx);
                    }
                    Err(error) => {
                        this.outcome = Some((
                            InspectorMenu::Branches,
                            GitOutcome::Failed(format!("{error:#}").into()),
                        ));
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    pub(super) fn commit(&mut self, push: bool, cx: &mut Context<Self>) {
        let message = self.commit_input.read(cx).plain_text();
        if self.busy.is_some() || message.trim().is_empty() {
            return;
        }
        // The push goes on its own, after the commit, so it can be stopped (`push`).
        let request = self.client.read(cx).request(Request::GitCommit {
            thread_id: self.thread_id,
            message: message.trim().to_string(),
            push: false,
        });
        self.busy = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.busy = None;
                let outcome = match result {
                    Ok(Response::GitCommitted { sha, .. }) => {
                        this.commit_input
                            .update(cx, |input, cx| input.set_text("", cx));
                        this.reload_base_changes(cx);
                        if push {
                            this.push(sha, cx);
                            return;
                        }
                        let short: String = sha.chars().take(7).collect();
                        GitOutcome::Done(format!("Committed {short}").into())
                    }
                    Ok(response) => {
                        GitOutcome::Failed(format!("Unexpected answer: {response:?}").into())
                    }
                    Err(error) => GitOutcome::Failed(format!("{error:#}").into()),
                };
                this.outcome = Some((InspectorMenu::Commit, outcome));
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
    }

    /// The branch the thread works on and its icon: a worktree's or pasture's mark.
    pub(super) fn branch(&self, cx: &App) -> Option<(SharedString, IconName)> {
        let store = self.store.read(cx);
        let folder = store.thread_folder(self.thread_id)?;
        let workspace = store.thread_workspace(self.thread_id).cloned();
        let branch = store
            .git_head(&folder)
            .map(|head| head.branch.clone())
            .or_else(|| workspace.as_ref()?.branch.clone())?;
        let icon = workspace.as_ref().map_or(IconName::GitBranch, |workspace| {
            workspace_icon(workspace.kind)
        });
        Some((branch.into(), icon))
    }

    pub(super) fn render_outcome(&self, menu: InspectorMenu) -> Option<AnyElement> {
        let (outcome_menu, outcome) = self.outcome.as_ref()?;
        if *outcome_menu != menu {
            return None;
        }
        let line = div()
            .debug_selector(|| "inspector-git-outcome".into())
            .px(rows::ROW_PADDING)
            .pb_1();
        Some(match outcome {
            GitOutcome::Done(text) => line
                .child(
                    Label::new(text.clone())
                        .size(LabelSize::XSmall)
                        .color(Color::Muted),
                )
                .into_any_element(),
            GitOutcome::Failed(text) => line
                .child(git_error("inspector-git-error", text))
                .into_any_element(),
        })
    }

    fn render_branch_row(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let branches = self.branches.as_ref()?.as_ref().ok()?;
        let branch = branches.branches.get(index)?.clone();
        let is_current = branches.current.as_ref() == Some(&branch);
        let hover = rows::row_hover(cx);
        Some(
            h_flex()
                .id(("inspector-branch", index))
                .debug_selector(move || format!("inspector-branch-{index}"))
                .w_full()
                .h(branch_row_height(cx))
                .px_1()
                .gap_1p5()
                .rounded_sm()
                .cursor_pointer()
                .when(self.highlighted_branch == Some(index), |row| row.bg(hover))
                .hover(move |style| style.bg(hover))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Label::new(branch.clone()).size(LabelSize::Small).truncate()),
                )
                .when(is_current, |row| {
                    row.child(
                        Icon::new(IconName::Check)
                            .size(IconSize::XSmall)
                            .color(Color::Accent),
                    )
                })
                .when(!is_current, |row| {
                    row.on_click(cx.listener(move |this, _, _, cx| {
                        this.switch_branch(branch.clone(), false, cx)
                    }))
                })
                .into_any_element(),
        )
    }

    pub(super) fn render_branch_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let is_touch = has_touch_sizes(cx);
        v_flex()
            .debug_selector(|| "inspector-branch-menu".into())
            .mx_1()
            .mb_1()
            .p_1()
            .gap_1()
            .rounded_md()
            .bg(colors.element_background)
            .map(|menu| match &self.branches {
                None => menu.child(crate::quick_loading::shown_once_slow(
                    "inspector-branches-loading",
                    "inspector-branches-loading",
                    div()
                        .px_1()
                        .child(loading_line("Loading branches…").in_panel()),
                )),
                Some(Err(reason)) => menu.child(
                    div()
                        .px_1()
                        .child(git_error("inspector-branches-error", reason)),
                ),
                Some(Ok(branches)) => {
                    let count = branches.branches.len();
                    let row_height = branch_row_height(cx);
                    // As many rows where a finger needs them taller, or nearly.
                    let list_height =
                        BRANCH_LIST_HEIGHT * (row_height / BRANCH_ROW_HEIGHT).min(1.6);
                    menu.child(
                        // Only the rows in view: a repository can have thousands of branches.
                        uniform_list(
                            "inspector-branch-list",
                            count,
                            cx.processor(|this, range: Range<usize>, _, cx| {
                                range
                                    .filter_map(|index| this.render_branch_row(index, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .h((row_height * count as f32).min(list_height))
                        .track_scroll(&self.branch_scroll),
                    )
                }
            })
            .child(
                h_flex()
                    .key_context(KEY_CONTEXT)
                    .on_action(cx.listener(Self::confirm))
                    .on_action(cx.listener(Self::cancel))
                    .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| {
                        this.highlight_branch(true, cx)
                    }))
                    .on_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| {
                        this.highlight_branch(false, cx)
                    }))
                    .debug_selector(|| "inspector-new-branch".into())
                    .px_1()
                    .gap_1p5()
                    .border_t_1()
                    .border_color(colors.border)
                    .pt_1()
                    .when(is_touch, |row| row.h(TOUCH_HEIGHT).pt_0())
                    .child(
                        Icon::new(IconName::GitBranchPlus)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_ui_sm(cx)
                            .child(self.branch_input.clone()),
                    ),
            )
            .into_any_element()
    }

    fn render_commit_menu(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let is_focused = self.commit_input.focus_handle(cx).is_focused(window);
        let colors = cx.theme().colors();
        let is_busy = self.busy.is_some();
        let is_empty = self.commit_input.read(cx).text().trim().is_empty();
        v_flex()
            .debug_selector(|| "inspector-commit-menu".into())
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .mx_1()
            .mb_1()
            .p_1p5()
            .gap_1p5()
            .rounded_md()
            .bg(colors.element_background)
            .child(
                field_frame(is_focused, false, cx)
                    .debug_selector(|| "inspector-commit-message".into())
                    .child(self.commit_input.clone()),
            )
            .children(self.render_pushing(cx))
            .when(self.pushing.is_none(), |menu| {
                menu.child(
                    h_flex()
                        .justify_end()
                        .gap_1()
                        .child(
                            div()
                                .debug_selector(|| "inspector-commit-push".into())
                                .child(
                                    Button::new("inspector-commit-push", "Commit & Push")
                                        .style(ButtonStyle::Subtle)
                                        .label_size(LabelSize::Small)
                                        .disabled(is_busy || is_empty)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.commit(true, cx)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .debug_selector(|| "inspector-commit-confirm".into())
                                .child(
                                    Button::new("inspector-commit-confirm", "Commit")
                                        .style(ButtonStyle::Filled)
                                        .label_size(LabelSize::Small)
                                        .disabled(is_busy || is_empty)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.commit(false, cx)),
                                        ),
                                ),
                        ),
                )
            })
            .into_any_element()
    }

    /// Whether the thread has done nothing yet: no turns of its own and no changes against
    /// its base. t3code hides Push and "+0 −0" then (PR #25251, `quietEmptyDraft`).
    pub(super) fn is_quiet_until_work(&self, has_turns: bool) -> bool {
        !has_turns
            && self
                .base_changes
                .as_ref()
                .is_none_or(|changes| changes.additions == 0 && changes.deletions == 0)
    }

    /// The branch's block: its row, whose menu switches or makes one, and how that went.
    pub(crate) fn render_branch_block(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.is_chat(cx) {
            return None;
        }
        let (branch, branch_icon) = self.branch(cx)?;
        let is_busy = self.busy.is_some();
        let open = self.open_menu == Some(InspectorMenu::Branches);
        Some(
            v_flex()
                .child(
                    Self::render_row("inspector-branch", cx)
                        .cursor_pointer()
                        .when(open, |row| row.bg(rows::row_hover(cx)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_menu(InspectorMenu::Branches, window, cx)
                        }))
                        .child(rows::row_icon(branch_icon))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(rows::row_label(branch, cx).truncate()),
                        )
                        // A branch switch on its way, or a commit.
                        .when(is_busy && open, |row| {
                            row.child(loading_ring(IconSize::XSmall))
                        })
                        .child(rows::fold_chevron(open)),
                )
                .when(open, |block| block.child(self.render_branch_menu(cx)))
                .children(self.render_outcome(InspectorMenu::Branches))
                .into_any_element(),
        )
    }

    /// Commit's block: its row, whose menu commits, or commits and pushes, and how that went.
    /// A thread that has done nothing yet has nothing to commit or push.
    pub(crate) fn render_commit_block(
        &self,
        has_turns: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_chat(cx) {
            return None;
        }
        self.branch(cx)?;
        let open = self.open_menu == Some(InspectorMenu::Commit);
        let has_outcome = self
            .outcome
            .as_ref()
            .is_some_and(|(menu, _)| *menu == InspectorMenu::Commit);
        if !open && !has_outcome && self.is_quiet_until_work(has_turns) {
            return None;
        }
        let is_busy = self.busy.is_some();
        Some(
            v_flex()
                .child(
                    Self::render_row("inspector-commit", cx)
                        .cursor_pointer()
                        .when(open, |row| row.bg(rows::row_hover(cx)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_menu(InspectorMenu::Commit, window, cx)
                        }))
                        .child(rows::row_icon(IconName::GitCommit))
                        .child(div().flex_1().child(rows::row_label("Commit", cx)))
                        .when(is_busy && open && self.pushing.is_none(), |row| {
                            row.child(loading_ring(IconSize::XSmall))
                        })
                        .child(rows::fold_chevron(open)),
                )
                .when(open, |block| {
                    block.child(self.render_commit_menu(window, cx))
                })
                .children(self.render_outcome(InspectorMenu::Commit))
                .into_any_element(),
        )
    }

    /// The changes against the base, with the lines added and removed. The row shows them in the
    /// Changes panel, and with them open there hides it, as the header's changes button did. A
    /// thread that has done nothing yet has no "+0 −0".
    pub(crate) fn render_changes_block(
        &self,
        is_diff_open: bool,
        is_against_base: bool,
        has_turns: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_chat(cx) {
            return None;
        }
        self.branch(cx)?;
        if !is_diff_open && self.is_quiet_until_work(has_turns) {
            return None;
        }
        // Another scope there, as the latest turn, isn't what the row is about.
        let is_shown = is_diff_open && is_against_base;
        // Until they're read, neither the base nor "+0 −0" is claimed.
        let changes = self.base_changes.clone();
        let base = changes.as_ref().map(|changes| {
            changes
                .base_ref
                .clone()
                .unwrap_or_else(|| "base".to_string())
        });
        let show_changes: SharedString = match &base {
            Some(base) => format!("Show Changes vs {base}").into(),
            None => "Show Changes".into(),
        };
        Some(
            Self::render_row("inspector-changes", cx)
                .cursor_pointer()
                .when(is_shown, |row| row.bg(rows::row_hover(cx)))
                .tooltip(move |_, cx| {
                    if is_shown {
                        Tooltip::for_action("Hide Changes", &ToggleDiff, cx)
                    } else {
                        Tooltip::simple(show_changes.clone(), cx)
                    }
                })
                .on_click(cx.listener(move |_, _, window, cx| {
                    if is_shown {
                        window.dispatch_action(Box::new(ToggleDiff), cx)
                    } else {
                        cx.emit(ThreadInspectorEvent::OpenChangesAgainstBase)
                    }
                }))
                .child(rows::row_icon(IconName::Diff))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(rows::row_label("Changes", cx))
                        .children(base.map(|base| {
                            div()
                                .debug_selector(|| "inspector-changes-base".into())
                                .min_w_0()
                                .child(
                                    rows::row_label(format!("vs {base}"), cx)
                                        .color(Color::Muted)
                                        .truncate(),
                                )
                        })),
                )
                .children(changes.map(|changes| {
                    div()
                        .debug_selector(|| "inspector-changes-stat".into())
                        .flex_none()
                        .child(diff_stat(changes.additions, changes.deletions))
                }))
                .into_any_element(),
        )
    }
}
