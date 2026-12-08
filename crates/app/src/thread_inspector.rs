//! The thread's details (t3code's `ThreadDetailsCard`): where the thread works (its machine
//! and folder), its branch, which switches or makes another, Commit, its changes against the
//! base branch, its lineage (its parent, the subthreads it delegated and its subchats, with
//! New Subchat) and how full the agent's context is. The thread's view lays these sections out
//! in its panel, among its own rows (`AgentView::render_thread_panel`).

use std::time::{Duration, SystemTime};

use agentz_protocol::agents::AgentId;
use agentz_protocol::diff::DiffScope;
use agentz_protocol::{CAPABILITY_THREAD_DIFF, Request, Response};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, Focusable as _, KeyBinding, Pixels, Stateful,
    Subscription, Task, Window, px,
};
use projects::{TaskEnd, ThreadId};
use text_input::TextInput;
use ui::{CommonAnimationExt as _, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::ToggleDiff;
use crate::agent_icons::agent_icon;
use crate::agent_view::{diff_stat, format_elapsed, humanize_token_count, subthread_status};
use crate::machines::{MachineId, Machines};
use crate::project_info::workspace_icon;
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::server_client::ServerClient;
use crate::thread_entity::AgentThread;

/// The panel docked at the thread's right (`design/thread-panel`, topic 1 A).
pub(crate) const INSPECTOR_WIDTH: Pixels = px(280.);
/// Between the floating panel and the view's edges, where the view is too narrow for it
/// beside the conversation.
pub(crate) const INSPECTOR_GAP: Pixels = px(12.);

const KEY_CONTEXT: &str = "ThreadInspector";

/// The branches the menu lists at most before it scrolls.
const BRANCH_LIST_HEIGHT: Pixels = px(176.);
/// The lineage's rows scroll past this height, as t3code's lineage panel does.
/// The foot's labels' width, so its bars line up.
const METER_LABEL_WIDTH: Pixels = px(56.);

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
    /// Show a thread of the lineage full screen: the parent, a subthread or a subchat.
    OpenThread(ThreadId),
    /// The subthread's Stop.
    StopSubthread(ThreadId),
    /// The changes row: show the diff panel against the base branch.
    OpenChangesAgainstBase,
    /// The context bar, with the agent's own compact command: compact the context.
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
            _base_changes_load: Task::ready(()),
            _branches_load: Task::ready(()),
            _subscriptions: subscriptions,
        };
        this.load_base_changes(cx);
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

    /// Asks what the checkout changed against its base, once and again after each turn.
    fn load_base_changes(&mut self, cx: &mut Context<Self>) {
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

    fn switch_branch(&mut self, branch: String, create: bool, cx: &mut Context<Self>) {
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

    fn commit(&mut self, push: bool, cx: &mut Context<Self>) {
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

    /// A subchat (t3code's side chat): a conversation beside this thread, which opens full
    /// screen, as a subthread does. `/btw` gives it its first message, which it sends.
    pub fn new_subchat(&mut self, prompt: Option<String>, cx: &mut Context<Self>) {
        if self.creating_subchat.is_some() {
            return;
        }
        self.subchat_error = None;
        let request = self.client.read(cx).request(Request::ForkSubchat {
            thread_id: self.thread_id,
            prompt,
            draft: None,
        });
        self.creating_subchat = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.creating_subchat = None;
                match result {
                    Ok(Response::ThreadCreated(subchat)) => {
                        cx.emit(ThreadInspectorEvent::OpenThread(subchat))
                    }
                    Ok(response) => {
                        log::error!("unexpected answer to a subchat: {response:?}");
                        this.subchat_error = Some("Couldn't start a subchat".into());
                    }
                    Err(error) => {
                        this.subchat_error =
                            Some(format!("Couldn't start a subchat: {error:#}").into());
                    }
                }
                cx.notify();
            })
            .log_err();
        }));
        cx.notify();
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

    /// A row of the panel. The thread's view draws its own rows with it too.
    pub(crate) fn render_row(id: &'static str, cx: &App) -> Stateful<Div> {
        h_flex()
            .id(id)
            .debug_selector(move || id.into())
            .min_h(px(30.))
            .px_2()
            .gap_2()
            .rounded_md()
            .hover(|style| style.bg(cx.theme().colors().ghost_element_hover))
    }

    /// A section of the panel, with a rule above it.
    pub(crate) fn render_section(cx: &App) -> Div {
        v_flex()
            .p_1()
            .border_t_1()
            // Zed's dividers between a panel's parts are `border`; some themes (One Dark Pro
            // Night Flat) make `border_variant` darker than the panel, a groove.
            .border_color(cx.theme().colors().border)
    }

    pub(crate) fn render_machine_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let machine = self.machine(cx);
        let machines = Machines::global(cx).read(cx);
        let label = machines.label(machine, cx);
        let icon = machines.machine_icon(machine, cx);
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        let is_local = machine == MachineId::Local;
        h_flex()
            .debug_selector(|| "inspector-machine".into())
            .min_h(px(30.))
            .pl_2()
            .pr_0p5()
            .gap_2()
            .child(Icon::new(icon).size(IconSize::Small).color(Color::Muted))
            .child(div().flex_1().min_w_0().child(Label::new(label).truncate()))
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

    /// t3code's lineage (`ThreadRelationshipsControl`): the parent, the subthreads this thread
    /// delegated, and its subchats, each with its kind's icon and a dot for how it stands.
    /// Nothing when the thread has none. Subchats start from `/btw` in the composer
    /// (`design/thread-panel-2`, topic 6 A).
    pub(crate) fn render_lineage_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let project_store = self.store.read(cx);
        let store = project_store;
        let thread = store.thread(self.thread_id);
        let is_subchat = thread.is_some_and(|thread| thread.is_subchat());
        let parent = thread
            .and_then(|thread| thread.parent())
            .and_then(|parent| store.thread(parent))
            .map(|parent| LineageRow {
                id: parent.id,
                kind: LineageKind::Parent { is_subchat },
                title: parent.title.clone().into(),
                state: thread_state(project_store.thread_status(parent.id)),
                elapsed: None,
                tooltip: None,
                can_stop: false,
            });
        let now = SystemTime::now();
        let subthreads: Vec<LineageRow> = store
            .subthreads(self.thread_id)
            .into_iter()
            .filter_map(|thread| {
                let task = thread.task.as_ref()?;
                task.is_listed().then(|| {
                    let outcome = task.outcome.as_ref();
                    let mut detail: Vec<String> = Vec::new();
                    detail.extend(task.role.clone());
                    detail.extend(thread.model.clone());
                    detail.push(subthread_status(thread.created_at, outcome, now));
                    LineageRow {
                        id: thread.id,
                        kind: LineageKind::Subthread {
                            icon: thread
                                .agent_id
                                .as_ref()
                                .and_then(|agent| agent_icon(&AgentId::new(agent.clone()), cx)),
                        },
                        title: thread.title.clone().into(),
                        state: match outcome.map(|outcome| outcome.end) {
                            None if task.is_queued() => LineageState::Idle,
                            None => LineageState::Running,
                            Some(TaskEnd::Completed) => LineageState::Done,
                            Some(TaskEnd::Failed) => LineageState::Failed,
                            Some(TaskEnd::Cancelled | TaskEnd::Interrupted) => LineageState::Idle,
                        },
                        elapsed: subthread_elapsed(thread.created_at, outcome, now),
                        tooltip: Some(detail.join(" · ").into()),
                        can_stop: task.can_stop() && outcome.is_none(),
                    }
                })
            })
            .collect();
        let subchats: Vec<LineageRow> = store
            .subchats(self.thread_id)
            .map(|subchat| LineageRow {
                id: subchat.id,
                kind: LineageKind::Subchat,
                title: subchat.title.clone().into(),
                state: thread_state(project_store.thread_status(subchat.id)),
                elapsed: None,
                tooltip: None,
                can_stop: false,
            })
            .collect();
        let error = self.subchat_error.clone();
        if parent.is_none() && subthreads.is_empty() && subchats.is_empty() && error.is_none() {
            return None;
        }
        let running = |rows: &[LineageRow]| {
            rows.iter()
                .filter(|row| row.state == LineageState::Running)
                .count()
        };
        let running_subthreads = running(&subthreads);
        let running_subchats = running(&subchats);
        let heading = |label: &str, running: usize| {
            let label: SharedString = match running {
                0 => label.to_string().into(),
                running => format!("{label} · {running} running").into(),
            };
            div().px_2().pt_1().pb_0p5().child(
                Label::new(label)
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
        };
        let has_lineage = parent.is_some() || !subthreads.is_empty();
        let has_subchats = !subchats.is_empty();
        Some(
            Self::render_section(cx)
                .debug_selector(|| "inspector-lineage".into())
                .when(has_lineage, |section| {
                    section.child(heading("Lineage", running_subthreads))
                })
                .children(parent.map(|row| self.render_lineage_row(row, cx)))
                .child(
                    v_flex()
                        .debug_selector(|| "inspector-lineage-list".into())
                        .children(
                            subthreads
                                .into_iter()
                                .map(|row| self.render_lineage_row(row, cx)),
                        )
                        .when(has_subchats, |list| {
                            list.child(heading("Subchats", running_subchats))
                        })
                        .children(
                            subchats
                                .into_iter()
                                .map(|row| self.render_lineage_row(row, cx)),
                        ),
                )
                .children(error.map(|error| {
                    div().px_2().pb_1().child(
                        Label::new(error)
                            .size(LabelSize::XSmall)
                            .color(Color::Error),
                    )
                }))
                .into_any_element(),
        )
    }

    /// A thread of the lineage, as t3code's: its kind's icon (a subthread's agent's) with a
    /// dot for how it stands, its title, and a subthread's time and Stop. A click opens it.
    fn render_lineage_row(&self, row: LineageRow, cx: &mut Context<Self>) -> AnyElement {
        let LineageRow {
            id,
            kind,
            title,
            state,
            elapsed,
            tooltip,
            can_stop,
        } = row;
        let colors = cx.theme().colors();
        let status = cx.theme().status();
        let icon = match &kind {
            LineageKind::Parent { .. } => Icon::new(IconName::CornerLeftUp),
            LineageKind::Subthread { icon: Some(markup) } => Icon::from_svg_markup(markup.clone()),
            LineageKind::Subthread { icon: None } => Icon::new(IconName::Bot),
            LineageKind::Subchat => Icon::new(IconName::MessagesSquare),
        };
        let dot = match state {
            LineageState::Running => status.info,
            LineageState::Done => status.success,
            LineageState::Failed => status.error,
            LineageState::Idle => colors.text_muted.opacity(0.45),
        };
        let (selector, tooltip): (String, SharedString) = match kind {
            LineageKind::Parent { is_subchat } => (
                "inspector-parent".into(),
                if is_subchat {
                    "Back to the Thread This Subchat Is Beside".into()
                } else {
                    "Open Parent Thread".into()
                },
            ),
            LineageKind::Subthread { .. } => (
                format!("inspector-subthread-{}", id.0),
                tooltip.unwrap_or_else(|| title.clone()),
            ),
            LineageKind::Subchat => (format!("inspector-subchat-{}", id.0), title.clone()),
        };
        let group: SharedString = format!("lineage-row-{}", id.0).into();
        h_flex()
            .id(("inspector-lineage-row", id.0))
            .debug_selector(move || selector)
            .group(group.clone())
            .min_h(px(28.))
            .px_2()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(colors.ghost_element_hover))
            .tooltip(Tooltip::text(tooltip))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(ThreadInspectorEvent::OpenThread(id))))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(IconSize::Small.rems())
                    .child(icon.size(IconSize::Small).color(Color::Muted))
                    .child(
                        div()
                            .absolute()
                            .right(px(-3.))
                            .bottom(px(-3.))
                            .size(px(8.))
                            .rounded_full()
                            .border_2()
                            .border_color(colors.panel_background)
                            .bg(dot),
                    ),
            )
            .child(div().flex_1().min_w_0().child(Label::new(title).truncate()))
            .children(elapsed.map(|elapsed| {
                Label::new(elapsed)
                    .size(LabelSize::XSmall)
                    .color(Color::Muted)
                    .into_any_element()
            }))
            .when(
                !can_stop && matches!(kind, LineageKind::Parent { .. } | LineageKind::Subchat),
                |row| {
                    row.child(
                        div().visible_on_hover(group.clone()).child(
                            Icon::new(IconName::ArrowRight)
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        ),
                    )
                },
            )
            .when(can_stop, |row| {
                row.child(
                    div()
                        .debug_selector(move || format!("inspector-subthread-stop-{}", id.0))
                        .child(
                            IconButton::new(("inspector-subthread-stop", id.0), IconName::Stop)
                                .icon_size(IconSize::XSmall)
                                .icon_color(Color::Error)
                                .tooltip(Tooltip::text("Stop Subthread"))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(ThreadInspectorEvent::StopSubthread(id))
                                })),
                        ),
                )
            })
            .into_any_element()
    }

    /// A bar of the panel's foot (t3code's context bar): a label, how full, and a value.
    pub(crate) fn render_meter(
        id: &'static str,
        label: SharedString,
        ratio: f32,
        fill: gpui::Hsla,
        value: SharedString,
        cx: &App,
    ) -> Div {
        h_flex()
            .w_full()
            .min_w_0()
            .gap_3()
            .child(
                div().w(METER_LABEL_WIDTH).flex_none().child(
                    Label::new(label)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .child(
                div()
                    .flex_1()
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
            .child(Label::new(value).size(LabelSize::Small))
    }

    /// t3code's context bar: how much of the agent's context the thread fills. With the
    /// agent's own compact command, a click compacts it.
    pub(crate) fn render_context_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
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
        let label = format!(
            "{} / {}",
            humanize_token_count(usage.used),
            humanize_token_count(usage.size)
        );
        Some(
            div()
                .id("inspector-context")
                .debug_selector(|| "inspector-context".into())
                .mx_1()
                .h(px(28.))
                .px_2()
                .flex()
                .items_center()
                .rounded_md()
                .tooltip(Tooltip::text(format!(
                    "Context: {}% used{}",
                    (ratio * 100.).round() as u32,
                    if can_compact {
                        " · Click to Compact"
                    } else {
                        ""
                    }
                )))
                .when(can_compact, |row| {
                    row.cursor_pointer()
                        .hover(|style| style.bg(colors.ghost_element_hover))
                        .on_click(
                            cx.listener(|_, _, _, cx| {
                                cx.emit(ThreadInspectorEvent::CompactContext)
                            }),
                        )
                })
                .child(Self::render_meter(
                    "inspector-context",
                    "Context".into(),
                    ratio,
                    fill,
                    label.into(),
                    cx,
                ))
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

struct LineageRow {
    id: ThreadId,
    kind: LineageKind,
    title: SharedString,
    state: LineageState,
    /// A subthread's time: working so far, or what it took.
    elapsed: Option<String>,
    tooltip: Option<SharedString>,
    can_stop: bool,
}

#[derive(Clone)]
enum LineageKind {
    Parent {
        is_subchat: bool,
    },
    /// With its agent's icon.
    Subthread {
        icon: Option<SharedString>,
    },
    Subchat,
}

/// The dot on a lineage row's icon, t3code's: running, done, failed, or idle.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineageState {
    Running,
    Done,
    Failed,
    Idle,
}

/// A thread's dot from its status: working or waiting on the user counts as running.
fn thread_state(status: Option<ThreadStatus>) -> LineageState {
    match status {
        Some(
            ThreadStatus::Working | ThreadStatus::AwaitingInput | ThreadStatus::PendingApproval,
        ) => LineageState::Running,
        Some(ThreadStatus::Completed) => LineageState::Done,
        None => LineageState::Idle,
    }
}

/// How long a subthread has worked, or took to finish; nothing once it failed or stopped.
fn subthread_elapsed(
    started_at: Option<SystemTime>,
    outcome: Option<&projects::TaskOutcome>,
    now: SystemTime,
) -> Option<String> {
    let until = match outcome {
        None => now,
        Some(outcome) if outcome.end == TaskEnd::Completed => outcome.ended_at,
        Some(_) => return None,
    };
    let duration = until.duration_since(started_at?).ok()?;
    Some(format_elapsed(duration.max(Duration::from_secs(1))))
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

    #[test]
    fn the_context_ratio_stays_between_empty_and_full() {
        assert_eq!(context_ratio(0, 0), 0.);
        assert_eq!(context_ratio(170_000, 1_000_000), 0.17);
        assert_eq!(context_ratio(2, 1), 1.);
    }
}
