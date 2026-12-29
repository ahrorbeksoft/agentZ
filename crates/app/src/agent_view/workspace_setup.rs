//! A new thread's workspace while it's made: the steps of making a worktree or pasture
//! before the first message, and making a removed one again.

use agentz_protocol::workspace::{SetupStepKind, SetupStepState, WorkspaceSetup, remote_branch};
use gpui::{AnyElement, AnyView, ClickEvent, Context, FontWeight, Window};
use projects::WorkspaceKind;
use ui::{Tooltip, prelude::*};

use crate::project_info::workspace_icon;
use crate::quick_loading::loading_line;
use crate::status_marks::{StepState, render_step_icon};
use crate::times::format_duration;

use super::entries::WrittenBy;
use super::format::one_line;
use super::rendered_markdown::chat_style;
use super::{AgentView, MarkdownKey};

impl AgentView {
    /// The markdown of the message waiting for its workspace: the one its entry will have,
    /// which then goes on with it, parsed already.
    fn setup_message_key(&self, cx: &App) -> MarkdownKey {
        (self.thread.read(cx).entries().len(), 0)
    }

    /// Keeps the waiting message's markdown, and returns its key while there's one.
    pub(super) fn sync_setup_message(&mut self, cx: &mut Context<Self>) -> Option<MarkdownKey> {
        let message = self.thread.read(cx).workspace_setup()?.message.clone();
        let key = self.setup_message_key(cx);
        self.sync_markdown_as(key, &message, WrittenBy::User, cx);
        Some(key)
    }

    /// A first message waiting for the thread's new worktree or pasture: the message, then
    /// the steps making it (t3code's thread setup), with Retry and Use Local once one
    /// fails or the user stopped it.
    pub(super) fn render_workspace_setup(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(setup) = self.thread.read(cx).workspace_setup().cloned() else {
            return Vec::new();
        };
        // As its entry draws it, so nothing moves once that takes its place.
        let key = self.setup_message_key(cx);
        let style = self.message_style(chat_style(window, cx), true);
        let text = div().children(self.markdown(key, style.clone(), cx));
        let message = v_flex()
            .when(self.is_phone(), |this| this.py(px(6.)))
            .when(!self.is_phone(), |this| this.pt_3().pb_1())
            .px_5()
            .w_full()
            .items_end()
            .child(self.own_bubble(key.0, text, style, window, cx));
        if setup.remake {
            return vec![
                message.into_any_element(),
                self.render_workspace_remake(&setup, cx),
            ];
        }
        // Sent where the draft was, it's only still being read.
        if setup.steps.is_empty() {
            return vec![message.into_any_element()];
        }
        let steps = setup.steps.iter().enumerate().map(|(index, step)| {
            let (state, color) = match step.state {
                SetupStepState::Done => (StepState::Done, Color::Muted),
                SetupStepState::Running => (StepState::Working, Color::Default),
                SetupStepState::Waiting => (StepState::NotStarted, Color::Placeholder),
                SetupStepState::Failed => (StepState::Failed, Color::Error),
            };
            h_flex()
                .id(("workspace-setup-step", index))
                .h(px(22.))
                .gap_2()
                .child(div().flex_none().child(render_step_icon(state)))
                .child(
                    div()
                        .debug_selector(move || format!("workspace-setup-step-label-{index}"))
                        .min_w_0()
                        .child(
                            Label::new(setup_step_label(&setup, &step.kind, step.state))
                                .size(LabelSize::Small)
                                .color(color)
                                .truncate(),
                        ),
                )
                .children(step.took.map(|took| {
                    div().flex_none().child(
                        Label::new(format_duration(took))
                            .size(LabelSize::Small)
                            .color(Color::Placeholder),
                    )
                }))
                .when_some(step_command(&step.kind), |this, command| {
                    this.tooltip(command_tooltip(command))
                })
        });
        let failure = setup.error.clone().map(|error| {
            v_flex()
                .pt_1()
                .gap_1p5()
                .child(Label::new(error).size(LabelSize::Small).color(Color::Muted))
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            div()
                                .debug_selector(|| "workspace-setup-retry".into())
                                .child(
                                    Button::new("workspace-setup-retry", "Retry")
                                        .style(ButtonStyle::Outlined)
                                        .label_size(LabelSize::Small)
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.thread.update(cx, |thread, cx| {
                                                thread.retry_workspace_setup(cx)
                                            });
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .debug_selector(|| "workspace-setup-use-local".into())
                                .child(
                                    Button::new("workspace-setup-use-local", "Use Local")
                                        .style(ButtonStyle::Subtle)
                                        .label_size(LabelSize::Small)
                                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.thread
                                                .update(cx, |thread, cx| thread.use_local(cx));
                                        })),
                                ),
                        ),
                )
        });
        let card = div().px_5().py_1p5().child(
            v_flex()
                .debug_selector(|| "workspace-setup".into())
                .w(px(360.))
                .max_w_full()
                .px_3()
                .py_2p5()
                .gap_0p5()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().colors().border)
                .bg(cx.theme().colors().editor_background)
                .child(
                    h_flex()
                        .mb_1()
                        .gap_1p5()
                        .child(
                            Icon::new(workspace_icon(setup.kind))
                                .size(IconSize::XSmall)
                                .color(Color::Muted),
                        )
                        .child(
                            Label::new(new_workspace_label(setup.kind))
                                .size(LabelSize::Small)
                                .weight(FontWeight::MEDIUM),
                        )
                        .child(
                            Label::new(format!("from {}", setup.base))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                )
                .children(steps)
                .children(failure),
        );
        vec![message.into_any_element(), card.into_any_element()]
    }

    /// A workspace a cleanup removed, made again before the message goes (design/archive-cleanup,
    /// topic 7): the activity row says so. A failure offers Retry; the thread's folder is its
    /// workspace's, so there's no Use Local.
    fn render_workspace_remake(
        &self,
        setup: &WorkspaceSetup,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(error) = setup.error.clone() {
            let failed = setup
                .steps
                .iter()
                .find(|step| step.state == SetupStepState::Failed)
                .map(|step| {
                    (
                        setup_step_label(setup, &step.kind, step.state),
                        step_command(&step.kind),
                    )
                });
            return v_flex()
                .debug_selector(|| "workspace-remake".into())
                .py_2()
                .px(rems_from_px(22_f32))
                .gap_1p5()
                .children(failed.map(|(failed, command)| {
                    h_flex()
                        .id("workspace-remake-failed")
                        .gap_2()
                        .child(div().flex_none().child(render_step_icon(StepState::Failed)))
                        .child(
                            div().min_w_0().child(
                                Label::new(failed)
                                    .size(LabelSize::Small)
                                    .color(Color::Error)
                                    .truncate(),
                            ),
                        )
                        .when_some(command, |this, command| {
                            this.tooltip(command_tooltip(command))
                        })
                }))
                .child(Label::new(error).size(LabelSize::Small).color(Color::Muted))
                .child(
                    div()
                        .debug_selector(|| "workspace-setup-retry".into())
                        .child(
                            Button::new("workspace-setup-retry", "Retry")
                                .style(ButtonStyle::Outlined)
                                .label_size(LabelSize::Small)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.thread
                                        .update(cx, |thread, cx| thread.retry_workspace_setup(cx));
                                })),
                        ),
                )
                .into_any_element();
        }
        let step = setup
            .steps
            .iter()
            .find(|step| step.state == SetupStepState::Running)
            .or_else(|| {
                setup
                    .steps
                    .iter()
                    .find(|step| step.state == SetupStepState::Waiting)
            });
        let label = match step {
            Some(step) => format!(
                "{}…",
                setup_step_label(setup, &step.kind, SetupStepState::Running)
            ),
            None => format!("Making the {} again…", setup.kind.label().to_lowercase()),
        };
        h_flex()
            .id("workspace-remake")
            .debug_selector(|| "workspace-remake".into())
            .py_2()
            .px(rems_from_px(22_f32))
            .truncate()
            .child(loading_line(label))
            .when_some(
                step.and_then(|step| step_command(&step.kind)),
                |this, command| this.tooltip(command_tooltip(command)),
            )
            .into_any_element()
    }
}

/// The project's own command a step runs.
fn step_command(kind: &SetupStepKind) -> Option<SharedString> {
    match kind {
        SetupStepKind::Command(command) => Some(command.clone().into()),
        _ => None,
    }
}

/// A command longer than its row ends in an ellipsis, and shows whole here, as a plan's steps do.
fn command_tooltip(command: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView {
    Tooltip::element(move |_, _| {
        div()
            .debug_selector(|| "workspace-setup-command".into())
            .child(command.clone())
            .into_any_element()
    })
}

/// A setup step as it stands: "Fetch main from origin", "Fetching…", "Fetched…".
pub(super) fn setup_step_label(
    setup: &WorkspaceSetup,
    kind: &SetupStepKind,
    state: SetupStepState,
) -> String {
    let base = remote_branch(&setup.base).unwrap_or(&setup.base);
    let (waiting, running, done, failed) = match (kind, setup.kind) {
        (SetupStepKind::Fetch, _) => (
            format!("Fetch {base} from origin"),
            format!("Fetching {base} from origin"),
            format!("Fetched {base} from origin"),
            format!("Couldn't fetch {base} from origin"),
        ),
        // A removed worktree is made again on its branch.
        (SetupStepKind::CheckOut, WorkspaceKind::Worktree) if setup.remake => (
            format!("Check out {base}"),
            format!("Checking out {base}"),
            format!("Checked out {base}"),
            format!("Couldn't check out {base}"),
        ),
        (SetupStepKind::CheckOut, WorkspaceKind::Worktree) => (
            "Check out".to_string(),
            "Checking out".to_string(),
            "Checked out".to_string(),
            "Couldn't check out".to_string(),
        ),
        (SetupStepKind::CheckOut, WorkspaceKind::Pasture) => (
            "Copy the project".to_string(),
            "Copying the project".to_string(),
            "Copied the project".to_string(),
            "Couldn't copy the project".to_string(),
        ),
        (SetupStepKind::Command(command), _) => {
            let command = one_line(command);
            (
                format!("Run {command}"),
                format!("Running {command}"),
                format!("Ran {command}"),
                format!("Couldn't run {command}"),
            )
        }
        (SetupStepKind::Submodules, _) => (
            "Submodules".to_string(),
            "Updating submodules".to_string(),
            "Updated submodules".to_string(),
            "Couldn't update submodules".to_string(),
        ),
    };
    match state {
        SetupStepState::Waiting => waiting,
        SetupStepState::Running => running,
        SetupStepState::Done => done,
        SetupStepState::Failed => failed,
    }
}

pub(super) fn new_workspace_label(kind: WorkspaceKind) -> &'static str {
    match kind {
        WorkspaceKind::Worktree => "New worktree",
        WorkspaceKind::Pasture => "New pasture",
    }
}
