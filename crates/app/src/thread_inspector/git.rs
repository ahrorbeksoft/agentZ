//! The thread's checkout: its changes against the base branch, the branch it's on with the
//! branches to switch to, and a commit of its changes.

use agentz_protocol::diff::DiffScope;
use agentz_protocol::{CAPABILITY_THREAD_DIFF, Request, Response};
use gpui::{AnyElement, App, Context, Focusable as _, Window, px};
use ui::{CommonAnimationExt as _, Tooltip, prelude::*};
use util::ResultExt as _;

use super::{
    BRANCH_LIST_HEIGHT, BaseChanges, Branches, GitOutcome, InspectorMenu, KEY_CONTEXT,
    ThreadInspector, ThreadInspectorEvent,
};
use crate::ToggleDiff;
use crate::agent_view::diff_stat;
use crate::project_info::workspace_icon;

impl ThreadInspector {
    /// Asks what the checkout changed against its base, once and again after each turn.
    pub(super) fn load_base_changes(&mut self, cx: &mut Context<Self>) {
        if self.is_chat(cx) {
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
        let request = client.request(Request::ThreadDiff {
            thread_id: self.thread_id,
            scope: DiffScope::AgainstBase,
        });
        self._base_changes_load = cx.spawn(async move |this, cx| {
            let changes = match request.await {
                Ok(Response::ThreadDiff(diff)) => BaseChanges {
                    base_ref: diff.base_ref,
                    additions: diff.files.iter().map(|file| file.additions as usize).sum(),
                    deletions: diff.files.iter().map(|file| file.deletions as usize).sum(),
                },
                Ok(response) => {
                    log::error!("expected a diff, got {response:?}");
                    return;
                }
                Err(error) => {
                    log::warn!("couldn't load the changes against the base: {error:#}");
                    return;
                }
            };
            this.update(cx, |this, cx| {
                if this.base_changes.as_ref() != Some(&changes) {
                    this.base_changes = Some(changes);
                    cx.notify();
                }
            })
            .log_err();
        });
    }

    /// The changes are asked for again: after a commit or a switch of branch.
    fn reload_base_changes(&mut self, cx: &mut Context<Self>) {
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
                    }) => this.branches = Some(Branches { current, branches }),
                    Ok(response) => {
                        log::error!("expected branches, got {response:?}");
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
        });
    }

    fn toggle_menu(&mut self, menu: InspectorMenu, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_menu == Some(menu) {
            self.open_menu = None;
        } else {
            self.open_menu = Some(menu);
            self.outcome = None;
            match menu {
                InspectorMenu::Branches => {
                    self.load_branches(cx);
                }
                InspectorMenu::Commit => {
                    window.focus(&self.commit_input.focus_handle(cx), cx);
                }
            }
        }
        cx.notify();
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
        let request = self.client.read(cx).request(Request::GitCommit {
            thread_id: self.thread_id,
            message: message.trim().to_string(),
            push,
        });
        self.busy = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.busy = None;
                let outcome = match result {
                    Ok(Response::GitCommitted { sha, pushed }) => {
                        this.commit_input
                            .update(cx, |input, cx| input.set_text("", cx));
                        this.reload_base_changes(cx);
                        let short: String = sha.chars().take(7).collect();
                        GitOutcome::Done(if pushed {
                            format!("Committed and pushed {short}").into()
                        } else {
                            format!("Committed {short}").into()
                        })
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
    fn branch(&self, cx: &App) -> Option<(SharedString, IconName)> {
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

    fn render_outcome(&self, menu: InspectorMenu) -> Option<AnyElement> {
        let (outcome_menu, outcome) = self.outcome.as_ref()?;
        if *outcome_menu != menu {
            return None;
        }
        let (text, color) = match outcome {
            GitOutcome::Done(text) => (text.clone(), Color::Muted),
            GitOutcome::Failed(text) => (text.clone(), Color::Error),
        };
        Some(
            div()
                .debug_selector(|| "inspector-git-outcome".into())
                .px_2()
                .pb_1()
                .child(Label::new(text).size(LabelSize::XSmall).color(color))
                .into_any_element(),
        )
    }

    fn render_branch_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let branches = self.branches.clone();
        v_flex()
            .debug_selector(|| "inspector-branch-menu".into())
            .mx_1()
            .mb_1()
            .p_1()
            .gap_1()
            .rounded_md()
            .bg(colors.element_background)
            .map(|menu| match branches {
                None => menu.child(
                    h_flex()
                        .px_1()
                        .gap_1()
                        .child(
                            Icon::new(IconName::LoadCircle)
                                .size(IconSize::XSmall)
                                .color(Color::Muted)
                                .with_rotate_animation(2),
                        )
                        .child(
                            Label::new("Loading branches…")
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                ),
                Some(branches) => menu.child(
                    v_flex()
                        .id("inspector-branch-list")
                        .max_h(BRANCH_LIST_HEIGHT)
                        .overflow_y_scroll()
                        .children(branches.branches.into_iter().enumerate().map(
                            |(index, branch)| {
                                let is_current = branches.current.as_deref() == Some(&*branch);
                                h_flex()
                                    .id(("inspector-branch", index))
                                    .debug_selector(move || format!("inspector-branch-{index}"))
                                    .h(px(24.))
                                    .px_1()
                                    .gap_1p5()
                                    .rounded_sm()
                                    .cursor_pointer()
                                    .hover(|style| style.bg(colors.ghost_element_hover))
                                    .child(div().w_3().flex_none().when(is_current, |this| {
                                        this.child(
                                            Icon::new(IconName::Check)
                                                .size(IconSize::XSmall)
                                                .color(Color::Accent),
                                        )
                                    }))
                                    .child(
                                        div().min_w_0().child(
                                            Label::new(branch.clone())
                                                .size(LabelSize::Small)
                                                .truncate(),
                                        ),
                                    )
                                    .when(!is_current, |row| {
                                        row.on_click(cx.listener(move |this, _, _, cx| {
                                            this.switch_branch(branch.clone(), false, cx)
                                        }))
                                    })
                            },
                        )),
                ),
            })
            .child(
                h_flex()
                    .key_context(KEY_CONTEXT)
                    .on_action(cx.listener(Self::confirm))
                    .on_action(cx.listener(Self::cancel))
                    .debug_selector(|| "inspector-new-branch".into())
                    .px_1()
                    .gap_1p5()
                    .border_t_1()
                    .border_color(colors.border)
                    .pt_1()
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

    fn render_commit_menu(&self, cx: &mut Context<Self>) -> AnyElement {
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
                div()
                    .px_1()
                    .py_0p5()
                    .rounded_sm()
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor_background)
                    .text_ui_sm(cx)
                    .child(self.commit_input.clone()),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_1()
                    .child(
                        Button::new("inspector-commit-push", "Commit & Push")
                            .style(ButtonStyle::Subtle)
                            .label_size(LabelSize::Small)
                            .disabled(is_busy || is_empty)
                            .on_click(cx.listener(|this, _, _, cx| this.commit(true, cx))),
                    )
                    .child(
                        div()
                            .debug_selector(|| "inspector-commit-confirm".into())
                            .child(
                                Button::new("inspector-commit-confirm", "Commit")
                                    .style(ButtonStyle::Filled)
                                    .label_size(LabelSize::Small)
                                    .disabled(is_busy || is_empty)
                                    .on_click(cx.listener(|this, _, _, cx| this.commit(false, cx))),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// The branch, Commit and the changes against the base. With the Changes panel open, the
    /// changes row hides it, as the header's changes button did.
    pub(crate) fn render_git_section(
        &self,
        is_diff_open: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_chat(cx) {
            return None;
        }
        let (branch, branch_icon) = self.branch(cx)?;
        let is_busy = self.busy.is_some();
        let chevron = |open: bool| {
            Icon::new(if open {
                IconName::ChevronUp
            } else {
                IconName::ChevronDown
            })
            .size(IconSize::XSmall)
            .color(Color::Muted)
        };
        let branches_open = self.open_menu == Some(InspectorMenu::Branches);
        let commit_open = self.open_menu == Some(InspectorMenu::Commit);
        let changes = self.base_changes.clone();
        let base = changes
            .as_ref()
            .and_then(|changes| changes.base_ref.clone())
            .unwrap_or_else(|| "base".to_string());
        let show_changes: SharedString = format!("Show Changes vs {base}").into();
        Some(
            Self::render_section(cx)
                .child(
                    Self::render_row("inspector-branch", cx)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_menu(InspectorMenu::Branches, window, cx)
                        }))
                        .child(
                            Icon::new(branch_icon)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Label::new(branch).truncate()),
                        )
                        .when(is_busy && branches_open, |row| {
                            row.child(
                                Icon::new(IconName::LoadCircle)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted)
                                    .with_rotate_animation(2),
                            )
                        })
                        .child(chevron(branches_open)),
                )
                .when(branches_open, |section| {
                    section.child(self.render_branch_menu(cx))
                })
                .children(self.render_outcome(InspectorMenu::Branches))
                .child(
                    Self::render_row("inspector-commit", cx)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_menu(InspectorMenu::Commit, window, cx)
                        }))
                        .child(
                            Icon::new(IconName::GitCommit)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(Label::new("Commit").color(Color::Muted)),
                        )
                        .when(is_busy && commit_open, |row| {
                            row.child(
                                Icon::new(IconName::LoadCircle)
                                    .size(IconSize::XSmall)
                                    .color(Color::Muted)
                                    .with_rotate_animation(2),
                            )
                        })
                        .child(chevron(commit_open)),
                )
                .when(commit_open, |section| {
                    section.child(self.render_commit_menu(cx))
                })
                .children(self.render_outcome(InspectorMenu::Commit))
                .child(
                    Self::render_row("inspector-changes", cx)
                        .cursor_pointer()
                        .when(is_diff_open, |row| {
                            row.bg(cx.theme().colors().ghost_element_selected)
                        })
                        .tooltip(move |_, cx| {
                            if is_diff_open {
                                Tooltip::for_action("Hide Changes", &ToggleDiff, cx)
                            } else {
                                Tooltip::simple(show_changes.clone(), cx)
                            }
                        })
                        .on_click(cx.listener(move |_, _, window, cx| {
                            if is_diff_open {
                                window.dispatch_action(Box::new(ToggleDiff), cx)
                            } else {
                                cx.emit(ThreadInspectorEvent::OpenChangesAgainstBase)
                            }
                        }))
                        .child(
                            Icon::new(IconName::FileDiff)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(
                            h_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(Label::new("Changes"))
                                .child(
                                    div().min_w_0().child(
                                        Label::new(format!("vs {base}"))
                                            .color(Color::Muted)
                                            .truncate(),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .debug_selector(|| "inspector-changes-stat".into())
                                .flex_none()
                                .child(diff_stat(
                                    changes.as_ref().map_or(0, |changes| changes.additions),
                                    changes.as_ref().map_or(0, |changes| changes.deletions),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}
