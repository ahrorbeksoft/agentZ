//! The thread's details (t3code's `ThreadDetailsCard`): where the thread works (its machine
//! and folder), its branch, which switches or makes another, Commit, its changes against the
//! base branch, its lineage (its parent, the subthreads it delegated and its subchats, with
//! New Subchat) and how full the agent's context is. The thread's view lays these sections out
//! in its panel, among its own rows (`AgentView::render_thread_panel`).

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use agentz_protocol::agents::AgentId;
use agentz_protocol::diff::DiffScope;
use agentz_protocol::{CAPABILITY_THREAD_DIFF, Request, Response};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, Focusable as _, KeyBinding, Pixels, Stateful,
    Subscription, Task, Window, anchored, deferred, px,
};
use projects::{TaskEnd, ThreadId};
use text_input::TextInput;
use ui::{CommonAnimationExt as _, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::ToggleDiff;
use crate::agent_icons::agent_icon;
use crate::agent_view::{diff_stat, format_elapsed, humanize_token_count};
use crate::machines::{MachineId, Machines};
use crate::project_info::workspace_icon;
use crate::project_store::{ProjectStore, ThreadStatus};
use crate::server_client::ServerClient;
use crate::sidebar::{DETAILS_DELAY, details_card};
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
/// The foot's values' width ("229k / 1M", "63% left"), so its bars end together too.
const METER_VALUE_WIDTH: Pixels = px(72.);
/// t3code's lineage lists: six rows at first, twelve more a click, scrolling past 13.5rem.
const LINEAGE_INITIAL_ROWS: usize = 6;
const LINEAGE_PAGE_ROWS: usize = 12;
const LINEAGE_LIST_HEIGHT: Pixels = px(216.);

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
    /// Whether the lineage's finished subthreads are shown (t3code's "Previous agents",
    /// folded at first).
    previous_expanded: bool,
    /// How many rows each lineage group shows: t3code's six, then twelve more a click.
    shown_rows: HashMap<LineageGroup, usize>,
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
            previous_expanded: false,
            shown_rows: HashMap::default(),
            card_row: None,
            card_delay: None,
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

    /// t3code's lineage (`ThreadRelationshipsControl`): "Lineage · 1 running" over the parent,
    /// then the subthreads still working, then the finished ones folded under "Previous
    /// agents"; and the subchats in a section of their own, "Chats". Each group shows six
    /// rows, then twelve more a click. Nothing when the thread has none of them. Subchats
    /// start from `/btw` in the composer (`design/thread-panel-2`, topic 6 A).
    pub(crate) fn render_lineage_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let project_store = self.store.read(cx);
        let store = project_store;
        let thread = store.thread(self.thread_id);
        let is_subchat = thread.is_some_and(|thread| thread.is_subchat());
        let related: Vec<LineageRow> = thread
            .and_then(|thread| thread.parent())
            .and_then(|parent| store.thread(parent))
            .map(|parent| {
                let state = thread_state(project_store.thread_status(parent.id));
                LineageRow {
                    id: parent.id,
                    kind: LineageKind::Parent { is_subchat },
                    title: parent.title.clone().into(),
                    state,
                    trailing: Some(state.label().into()),
                    card: None,
                    can_stop: false,
                }
            })
            .into_iter()
            .collect();
        let now = SystemTime::now();
        let (mut active, mut previous) = (Vec::new(), Vec::new());
        // Newest first, as t3code orders them.
        for thread in store.subthreads(self.thread_id) {
            let Some(task) = thread.task.as_ref().filter(|task| task.is_listed()) else {
                continue;
            };
            // An ended task the user messaged works again, as t3code's `currentSubagent` has a
            // newer run; it keeps its first result.
            let works_again = task.outcome.is_some()
                && project_store.thread_status(thread.id) == Some(ThreadStatus::Working);
            let outcome = task.outcome.as_ref().filter(|_| !works_again);
            let state = match outcome.map(|outcome| outcome.end) {
                None if task.is_queued() => LineageState::Queued,
                None => LineageState::Running,
                Some(TaskEnd::Completed) => LineageState::Done,
                Some(TaskEnd::Failed) => LineageState::Failed,
                Some(TaskEnd::Cancelled | TaskEnd::Interrupted) => LineageState::Stopped,
            };
            let icon = thread
                .agent_id
                .as_ref()
                .and_then(|agent| agent_icon(&AgentId::new(agent.clone()), cx));
            let detail: Vec<String> = thread
                .model
                .clone()
                .into_iter()
                .chain(task.role.clone())
                .collect();
            let card = SubthreadCard {
                title: thread.title.clone().into(),
                icon: icon.clone(),
                detail: detail.join(" · ").into(),
                state,
                elapsed: thread.created_at.and_then(|started_at| {
                    let until = outcome.map_or(now, |outcome| outcome.ended_at);
                    let elapsed = until.duration_since(started_at).ok()?;
                    Some(format_elapsed(elapsed.max(Duration::from_secs(1))))
                }),
                summary: outcome
                    .and_then(|outcome| outcome.summary.as_deref())
                    .and_then(|summary| summary.lines().find(|line| !line.trim().is_empty()))
                    .map(|line| line.trim().to_string().into()),
            };
            // A failed one says so; the others how long they've worked or took.
            let trailing = match state {
                LineageState::Failed => Some(state.label().into()),
                // Its time is the first run's.
                _ if works_again => Some(state.label().into()),
                _ => subthread_elapsed(thread.created_at, outcome, now),
            };
            let row = LineageRow {
                id: thread.id,
                kind: LineageKind::Subthread { icon },
                title: thread.title.clone().into(),
                state,
                trailing,
                card: Some(card),
                can_stop: task.can_stop() && task.outcome.is_none(),
            };
            if outcome.is_some() {
                previous.push(row);
            } else {
                active.push(row);
            }
        }
        let mut chats: Vec<LineageRow> = store
            .subchats(self.thread_id)
            .map(|subchat| {
                let state = thread_state(project_store.thread_status(subchat.id));
                LineageRow {
                    id: subchat.id,
                    kind: LineageKind::Subchat,
                    title: subchat.title.clone().into(),
                    state,
                    trailing: Some(state.label().into()),
                    card: None,
                    can_stop: false,
                }
            })
            .collect();
        chats.sort_by_key(|row| std::cmp::Reverse(row.id));

        let heading = |label: &str, running: usize| {
            let label: SharedString = match running {
                0 => label.to_string().into(),
                running => format!("{label} · {running} running").into(),
            };
            h_flex().min_h(px(28.)).px_2().child(
                Label::new(label)
                    .size(LabelSize::XSmall)
                    .color(Color::Muted),
            )
        };
        let mut sections = Vec::new();
        if !related.is_empty() || !active.is_empty() || !previous.is_empty() {
            let running = active
                .iter()
                .filter(|row| row.state == LineageState::Running)
                .count();
            // A lone "Previous agents" names itself; the heading comes back with more.
            let shows_heading = running > 0 || !related.is_empty() || !active.is_empty();
            sections.push(
                Self::render_section(cx)
                    .debug_selector(|| "inspector-lineage".into())
                    .when(shows_heading, |section| {
                        section.child(heading("Lineage", running))
                    })
                    .children(self.render_lineage_group(LineageGroup::Related, related, cx))
                    .children(self.render_lineage_group(LineageGroup::Active, active, cx))
                    .children(self.render_previous_group(previous, cx))
                    .into_any_element(),
            );
        }
        let error = self.subchat_error.clone();
        if !chats.is_empty() || error.is_some() {
            let running = chats
                .iter()
                .filter(|row| row.state == LineageState::Running)
                .count();
            sections.push(
                Self::render_section(cx)
                    .debug_selector(|| "inspector-chats".into())
                    .when(!chats.is_empty(), |section| {
                        section.child(heading("Chats", running))
                    })
                    .children(self.render_lineage_group(LineageGroup::Chats, chats, cx))
                    .children(error.map(|error| {
                        div().px_2().pb_1().child(
                            Label::new(error)
                                .size(LabelSize::XSmall)
                                .color(Color::Error),
                        )
                    }))
                    .into_any_element(),
            );
        }
        sections
    }

    /// t3code's "Previous agents": the finished subthreads under a row that folds them, with
    /// how many failed, and how many there are while folded.
    fn render_previous_group(
        &self,
        rows: Vec<LineageRow>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if rows.is_empty() {
            return None;
        }
        let expanded = self.previous_expanded;
        let failed = rows
            .iter()
            .filter(|row| row.state == LineageState::Failed)
            .count();
        let count = rows.len();
        Some(
            v_flex()
                .child(
                    Self::render_row("inspector-previous", cx)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.previous_expanded = !this.previous_expanded;
                            cx.notify();
                        }))
                        .child(
                            Icon::new(IconName::Bot)
                                .size(IconSize::Small)
                                .color(Color::Muted),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Label::new("Previous agents").truncate()),
                        )
                        .when(failed > 0, |row| {
                            row.child(
                                Label::new(format!("{failed} failed"))
                                    .size(LabelSize::XSmall)
                                    .color(Color::Error),
                            )
                        })
                        .when(!expanded, |row| {
                            row.child(
                                Label::new(count.to_string())
                                    .size(LabelSize::XSmall)
                                    .color(Color::Muted),
                            )
                        })
                        .child(
                            Icon::new(if expanded {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .size(IconSize::Small)
                            .color(Color::Muted),
                        ),
                )
                .when(expanded, |group| {
                    group.children(self.render_lineage_group(LineageGroup::Previous, rows, cx))
                })
                .into_any_element(),
        )
    }

    /// A group's rows: the first six, then "Show 12 more", in a list that scrolls past 216 px
    /// (t3code's `ThreadLineageRowList`).
    fn render_lineage_group(
        &self,
        group: LineageGroup,
        rows: Vec<LineageRow>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if rows.is_empty() {
            return None;
        }
        let shown = self
            .shown_rows
            .get(&group)
            .copied()
            .unwrap_or(LINEAGE_INITIAL_ROWS);
        let hidden = rows.len().saturating_sub(shown);
        Some(
            v_flex()
                .child(
                    v_flex()
                        .id(("inspector-lineage-list", group as usize))
                        .max_h(LINEAGE_LIST_HEIGHT)
                        .overflow_y_scroll()
                        .children(
                            rows.into_iter()
                                .take(shown)
                                .map(|row| self.render_lineage_row(row, cx)),
                        ),
                )
                .when(hidden > 0, |list| {
                    list.child(
                        Self::render_row(group.show_more_id(), cx)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                *this.shown_rows.entry(group).or_insert(LINEAGE_INITIAL_ROWS) +=
                                    LINEAGE_PAGE_ROWS;
                                cx.notify();
                            }))
                            .child(
                                Icon::new(IconName::Plus)
                                    .size(IconSize::Small)
                                    .color(Color::Muted),
                            )
                            .child(
                                Label::new(format!("Show {} more", hidden.min(LINEAGE_PAGE_ROWS)))
                                    .color(Color::Muted),
                            ),
                    )
                })
                .into_any_element(),
        )
    }

    /// Shows a lineage row's card once the pointer has stayed on it a moment, as the sidebar
    /// shows its details popover, and hides it as the pointer leaves.
    fn hover_lineage_row(&mut self, id: ThreadId, hovered: bool, cx: &mut Context<Self>) {
        if !hovered {
            // Leaving one row may be reported after entering the next, so only this row's
            // card is cancelled.
            if self
                .card_delay
                .as_ref()
                .is_some_and(|(pending, _)| *pending == id)
            {
                self.card_delay = None;
            }
            if self.card_row == Some(id) {
                self.card_row = None;
                cx.notify();
            }
            return;
        }
        if self.card_row == Some(id) {
            return;
        }
        let delay = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DETAILS_DELAY).await;
            this.update(cx, |this, cx| {
                this.card_delay = None;
                this.card_row = Some(id);
                cx.notify();
            })
            .ok();
        });
        self.card_delay = Some((id, delay));
    }

    /// A thread of the lineage, as t3code's: its kind's icon (a subthread's agent's) with a
    /// dot for how it stands, its title, and at its end how it stands or how long it worked;
    /// a running subthread's Stop shows in its place on hover. A click opens it.
    fn render_lineage_row(&self, row: LineageRow, cx: &mut Context<Self>) -> AnyElement {
        let LineageRow {
            id,
            kind,
            title,
            state,
            trailing,
            card,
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
            LineageState::Running | LineageState::Queued | LineageState::Waiting => status.info,
            LineageState::Done => status.success,
            LineageState::Failed => status.error,
            LineageState::Stopped | LineageState::Idle => colors.text_muted.opacity(0.45),
        };
        // t3code's `relationshipHint`: what a click does.
        let (selector, hint): (String, &str) = match kind {
            LineageKind::Parent { is_subchat: true } => {
                ("inspector-parent".into(), "Open parent thread in this chat")
            }
            LineageKind::Parent { is_subchat: false } => {
                ("inspector-parent".into(), "Open parent agent in this chat")
            }
            LineageKind::Subthread { .. } => (format!("inspector-subthread-{}", id.0), ""),
            LineageKind::Subchat => (format!("inspector-subchat-{}", id.0), "Open chat"),
        };
        let shows_card = self.card_row == Some(id);
        let card = shows_card.then(|| match card {
            Some(card) => render_subthread_card(&card, cx),
            None => details_card(
                title.clone(),
                vec![
                    Label::new(hint)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .into_any_element(),
                ],
                cx,
            ),
        });
        let is_agent = matches!(kind, LineageKind::Subthread { .. });
        let group: SharedString = format!("lineage-row-{}", id.0).into();
        h_flex()
            .id(("inspector-lineage-row", id.0))
            .debug_selector(move || selector)
            .group(group.clone())
            .relative()
            .min_h(px(32.))
            .px_2()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .hover(|style| style.bg(colors.ghost_element_hover))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                this.hover_lineage_row(id, *hovered, cx)
            }))
            .children(card.map(render_card_beside))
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
            // Threads that aren't agents show where a click goes.
            .when(!is_agent, |row| {
                row.child(
                    div().visible_on_hover(group.clone()).child(
                        Icon::new(IconName::ArrowRight)
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                    ),
                )
            })
            .children(trailing.map(|trailing| {
                div()
                    .flex_none()
                    .when(can_stop, |label| {
                        label.group_hover(group.clone(), |style| style.invisible())
                    })
                    .child(Label::new(trailing).size(LabelSize::XSmall).color(
                        if state == LineageState::Failed {
                            Color::Error
                        } else {
                            Color::Muted
                        },
                    ))
            }))
            .when(can_stop, |row| {
                row.child(
                    div()
                        .debug_selector(move || format!("inspector-subthread-stop-{}", id.0))
                        .absolute()
                        .right(px(4.))
                        .visible_on_hover(group.clone())
                        .child(
                            IconButton::new(("inspector-subthread-stop", id.0), IconName::Stop)
                                .icon_size(IconSize::XSmall)
                                .icon_color(Color::Error)
                                .tooltip(Tooltip::text("Stop Subagent"))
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
                    .debug_selector(move || format!("{id}-track"))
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
            .child(
                h_flex()
                    .w(METER_VALUE_WIDTH)
                    .flex_none()
                    .justify_end()
                    .child(Label::new(value).size(LabelSize::Small).truncate()),
            )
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
                // The usage bar under it is a button, padded as buttons are: the same inset
                // lines the two bars up.
                .px(DynamicSpacing::Base04.rems(cx))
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
    /// How it stands, or a subthread's time: working so far, or what it took.
    trailing: Option<String>,
    /// A subthread's card; other rows' say what a click does.
    card: Option<SubthreadCard>,
    can_stop: bool,
}

/// t3code's `SubagentTooltipContent`: the title, the agent and model with the role, how it
/// stands with its full time, and the first line of its result.
#[derive(Clone)]
struct SubthreadCard {
    title: SharedString,
    icon: Option<SharedString>,
    detail: SharedString,
    state: LineageState,
    elapsed: Option<String>,
    summary: Option<SharedString>,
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

/// A subthread's card (t3code's `SubagentTooltipContent`), in the sidebar's details card:
/// its title over the agent and model with the role, how it stands with its full time, and
/// its result's first line.
fn render_subthread_card(card: &SubthreadCard, cx: &App) -> AnyElement {
    let (icon, color) = match card.state {
        LineageState::Done => (IconName::Check, Color::Success),
        LineageState::Failed => (IconName::XCircle, Color::Error),
        LineageState::Running | LineageState::Waiting => (IconName::LoadCircle, Color::Accent),
        LineageState::Queued | LineageState::Stopped | LineageState::Idle => {
            (IconName::Circle, Color::Muted)
        }
    };
    let state_label = match card.state {
        LineageState::Done => "Completed",
        state => state.label(),
    };
    let mut rows = Vec::new();
    if !card.detail.is_empty() {
        rows.push(
            h_flex()
                .gap_1p5()
                .child(
                    match &card.icon {
                        Some(markup) => Icon::from_svg_markup(markup.clone()),
                        None => Icon::new(IconName::Bot),
                    }
                    .size(IconSize::Small)
                    .color(Color::Muted),
                )
                .child(
                    Label::new(card.detail.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                )
                .into_any_element(),
        );
    }
    rows.push(
        h_flex()
            .gap_1p5()
            .child(Icon::new(icon).size(IconSize::Small).color(color))
            .child(
                div()
                    .flex_1()
                    .child(Label::new(state_label).size(LabelSize::Small).color(color)),
            )
            .children(card.elapsed.clone().map(|elapsed| {
                Label::new(elapsed)
                    .size(LabelSize::Small)
                    .color(Color::Muted)
            }))
            .into_any_element(),
    );
    rows.extend(card.summary.clone().map(|summary| {
        h_flex()
            .gap_1p5()
            .child(
                Icon::new(IconName::Terminal)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(
                div().min_w_0().child(
                    Label::new(summary)
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .into_any_element()
    }));
    details_card(card.title.clone(), rows, cx)
}

/// A card at the left of the row it belongs to, top-aligned, as t3code places its lineage
/// cards (`side="left"`), kept inside the window. GPUI's tooltips follow the pointer.
fn render_card_beside(card: AnyElement) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .child(
            deferred(
                anchored()
                    .anchor(gpui::Anchor::TopRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .debug_selector(|| "inspector-lineage-card".into())
                            .mr_1()
                            .child(card),
                    ),
            )
            .with_priority(1),
        )
        .into_any_element()
}

/// The lineage's groups, each showing its own number of rows.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum LineageGroup {
    Related,
    Active,
    Previous,
    Chats,
}

impl LineageGroup {
    fn show_more_id(self) -> &'static str {
        match self {
            Self::Related => "inspector-related-more",
            Self::Active => "inspector-active-more",
            Self::Previous => "inspector-previous-more",
            Self::Chats => "inspector-chats-more",
        }
    }
}

/// How a lineage row's thread stands, t3code's statuses: its dot and words.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LineageState {
    Running,
    Queued,
    Waiting,
    Done,
    Failed,
    Stopped,
    Idle,
}

impl LineageState {
    /// t3code's `threadRelationshipStatusLabel`.
    fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Queued => "Queued",
            Self::Waiting => "Waiting",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
            Self::Idle => "Idle",
        }
    }
}

/// A thread's state from its status.
fn thread_state(status: Option<ThreadStatus>) -> LineageState {
    match status {
        Some(ThreadStatus::Working) => LineageState::Running,
        Some(ThreadStatus::AwaitingInput | ThreadStatus::PendingApproval) => LineageState::Waiting,
        Some(ThreadStatus::Completed) => LineageState::Done,
        None => LineageState::Idle,
    }
}

/// How long a subthread has worked, or took, in t3code's compact form ("45s", "12m", "1.5h").
fn subthread_elapsed(
    started_at: Option<SystemTime>,
    outcome: Option<&projects::TaskOutcome>,
    now: SystemTime,
) -> Option<String> {
    let until = outcome.map_or(now, |outcome| outcome.ended_at);
    let seconds = until.duration_since(started_at?).ok()?.as_secs().max(1);
    Some(compact_elapsed(seconds))
}

/// t3code's `formatCompactElapsedSeconds`.
fn compact_elapsed(seconds: u64) -> String {
    let minutes = seconds / 60;
    if seconds < 60 {
        format!("{seconds}s")
    } else if minutes < 60 {
        format!("{minutes}m")
    } else if minutes >= 600 {
        format!("{}h", minutes / 60)
    } else {
        let tenths = minutes / 6;
        if tenths.is_multiple_of(10) {
            format!("{}h", tenths / 10)
        } else {
            format!("{}.{}h", tenths / 10, tenths % 10)
        }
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
    use super::{compact_elapsed, context_ratio};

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
