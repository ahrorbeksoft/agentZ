//! What heads an open subthread (`design/small-and-wide`, topic 42 A): the breadcrumb line of
//! one in a tab or a pane, with its state, its time and Stop; its task on a line that opens;
//! and, once it's done, its result with the files it changed, over the work that led to it.

use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::diff::{DiffFile, DiffScope};
use agentz_protocol::thread::{Entry, without_handoff};
use agentz_protocol::{CAPABILITY_THREAD_DIFF, Request, Response};
use gpui::{AnyElement, App, ClickEvent, Context, ListOffset, Task, Window};
use markdown::{MarkdownFont, MarkdownStyle};
use projects::TaskChanges;
use ui::{ButtonLike, CopyButton, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::animated_height::animated_height;
use crate::machines::ThreadKey;
use crate::markdown_text::markdown_text;
use crate::sidebar::{SUBTHREADS_INITIAL_COUNT, SUBTHREADS_PAGE_COUNT};
use crate::subthread_rows::{result_line, thread_agent_icon};
use crate::subthread_state::{SubthreadMark, SubthreadState, render_state_words, state_time};
use crate::tool_calls::file_icon;

use super::format::{diff_stat, format_duration};
use super::rendered_markdown::reply_style;
use super::{AgentView, AgentViewEvent, MarkdownKey, OpenParentThread};

/// A breadcrumb line narrower than this, in a small workspace pane, keeps little of the
/// titles, or Stop at its end is cut off.
const NARROW_CRUMB_LINE: Pixels = px(380.);
/// A breadcrumb line in a tab or a pane, which has no header of its own.
const CRUMB_LINE_HEIGHT: Pixels = px(34.);
const TASK_LINE_HEIGHT: Pixels = px(32.);
/// The most of an open task that shows at once; the rest scrolls, as another agent's message
/// does in the conversation.
const TASK_BODY_MAX_HEIGHT: Pixels = px(384.);
/// A conversation wider than this has the changed files beside the result, and otherwise
/// under it.
const WIDE_RESULT_WIDTH: Pixels = px(600.);
const FILES_COLUMN_WIDTH: Pixels = px(250.);
const FILE_ROW_HEIGHT: Pixels = px(24.);

/// The markdown of the task, while the message that brought it isn't fetched, and of the
/// result: no entry has parts of these numbers.
const TASK_KEY: MarkdownKey = (0, usize::MAX / 2);
const RESULT_KEY: MarkdownKey = (0, usize::MAX / 2 - 1);

const TASK_MOTION: &str = "open-subthread-task";
const RESULT_MOTION: &str = "open-subthread-result";

/// What an open subthread's head keeps.
#[derive(Default)]
pub(super) struct SubthreadHead {
    is_task_open: bool,
    /// The task the result shown is of, by when it ended. `None` while it works.
    ended_at: Option<SystemTime>,
    /// The files it changed, once the server has said.
    files: Option<Rc<Vec<ChangedFile>>>,
    files_of: Option<SystemTime>,
    /// How many of the files show, once more were asked for.
    shown_files: Option<usize>,
    /// Whether the conversation has been put where it opens: at the result, once ended.
    is_placed: bool,
    _load_files: Option<Task<()>>,
}

struct ChangedFile {
    path: SharedString,
    additions: usize,
    deletions: usize,
}

impl From<&DiffFile> for ChangedFile {
    fn from(file: &DiffFile) -> Self {
        Self {
            path: file.path.clone().into(),
            additions: file.additions as usize,
            deletions: file.deletions as usize,
        }
    }
}

/// Whether the markdown is the head's, which no entry keeps.
pub(super) fn is_head_markdown(key: &MarkdownKey) -> bool {
    *key == TASK_KEY || *key == RESULT_KEY
}

/// What a result says when its subthread left none.
pub(super) fn no_result_line(state: SubthreadState) -> SharedString {
    match state {
        SubthreadState::Failed => "It failed without saying why.",
        SubthreadState::Stopped => "It was stopped before it finished.",
        _ => "It finished without a message.",
    }
    .into()
}

/// The task's line: its first, as plain text.
fn task_line(task: &str) -> SharedString {
    markdown_text(task)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
        .into()
}

impl AgentView {
    /// How this thread stands as a subthread, or `None` when it isn't one.
    pub(super) fn subthread_state(&self, cx: &App) -> Option<SubthreadState> {
        let store = self.store.read(cx);
        SubthreadState::of(store, store.thread(self.thread_id)?)
    }

    /// The message that brought the subthread its task: its first. The task's line has it, so
    /// the conversation doesn't.
    pub(super) fn task_entry(&self, cx: &App) -> Option<usize> {
        if !self.is_subthread(cx) {
            return None;
        }
        self.thread
            .read(cx)
            .entries()
            .iter()
            // Not fetched, the first entry is the task.
            .position(|entry| matches!(entry, Entry::UserMessage(_) | Entry::Unloaded))
    }

    fn task_text<'a>(&self, cx: &'a App) -> Option<&'a str> {
        let entry = self.task_entry(cx);
        match entry.and_then(|entry| self.thread.read(cx).entries().get(entry)) {
            Some(Entry::UserMessage(text)) => Some(without_handoff(text)),
            _ => self.store.read(cx).task_prompt(self.thread_id),
        }
    }

    /// Whether its result shows over its work: it has ended, and wasn't sent more work since.
    pub(super) fn shows_result(&self) -> bool {
        self.subthread_head.ended_at.is_some()
    }

    /// Follows the subthread as it works and ends: its task, its result and the files it
    /// changed, each asked for once.
    pub(super) fn sync_subthread_head(&mut self, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let Some(thread) = store.thread(self.thread_id) else {
            return;
        };
        let (Some(task), Some(state)) = (&thread.task, SubthreadState::of(store, thread)) else {
            return;
        };
        let ended_at = task
            .outcome
            .as_ref()
            .filter(|_| state.has_ended())
            .map(|outcome| outcome.ended_at);
        let is_own = task.is_agents_own();
        let result = ended_at
            .and_then(|_| store.task_summary(self.thread_id))
            .map(str::to_string);
        let is_task_held = self.task_entry(cx).is_some_and(|entry| {
            matches!(
                self.thread.read(cx).entries().get(entry),
                Some(Entry::UserMessage(_))
            )
        });
        let prompt = (!is_task_held)
            .then(|| self.store.read(cx).task_prompt(self.thread_id))
            .flatten()
            .map(str::to_string);
        let thread_id = self.thread_id;
        self.store.update(cx, |store, cx| {
            if ended_at.is_some() {
                store.fetch_task_summaries([thread_id], cx);
            }
            if !is_task_held {
                store.fetch_task_prompt(thread_id, cx);
            }
        });
        if let Some(prompt) = prompt {
            self.sync_markdown(TASK_KEY, &prompt, cx);
        }
        if let Some(result) = result {
            self.sync_markdown(RESULT_KEY, &result, cx);
        }
        if ended_at != self.subthread_head.ended_at {
            self.subthread_head.ended_at = ended_at;
            self.subthread_head.shown_files = None;
            // Ended as the user watches with the top in view, the result comes in smoothly;
            // from further down nothing moves.
            let watched = self.subthread_head.is_placed
                && self.list_state.item_is_above_viewport(0) == Some(false);
            if watched {
                self.note_toggle(RESULT_MOTION.into(), ended_at.is_none(), None, cx);
            }
        }
        // An agent's own subagent changes files in its parent's thread, which counts them.
        if let Some(ended_at) = ended_at
            && !is_own
        {
            self.load_changed_files(ended_at, cx);
        }
        self.remeasure_head();
        cx.notify();
    }

    fn load_changed_files(&mut self, ended_at: SystemTime, cx: &mut Context<Self>) {
        if self.subthread_head.files_of == Some(ended_at)
            || !self.client.read(cx).has_capability(CAPABILITY_THREAD_DIFF)
        {
            return;
        }
        self.subthread_head.files_of = Some(ended_at);
        self.subthread_head.files = None;
        let request = self.client.read(cx).request(Request::ThreadDiff {
            thread_id: self.thread_id,
            scope: DiffScope::All,
        });
        self.subthread_head._load_files = Some(cx.spawn(async move |this, cx| {
            let response = request.await;
            this.update(cx, |this, cx| {
                let files = match response {
                    Ok(Response::ThreadDiff(diff)) => {
                        diff.files.iter().map(ChangedFile::from).collect()
                    }
                    Ok(response) => {
                        log::error!("expected a diff, got {response:?}");
                        Vec::new()
                    }
                    Err(error) => {
                        log::warn!("couldn't load what the subthread changed: {error:#}");
                        // Asked again as the machine is back.
                        this.subthread_head.files_of = None;
                        return;
                    }
                };
                this.subthread_head.files = Some(Rc::new(files));
                this.remeasure_head();
                cx.notify();
            })
            .log_err();
        }));
    }

    /// Has the list measure the row over the first entry again.
    pub(super) fn remeasure_head(&self) {
        if !self.rows.is_empty() {
            self.list_state.remeasure_items(0..1);
        }
    }

    /// Puts the conversation where it opens, as its entries first come: an ended subthread at
    /// its result, unless it was opened at a message; any other at its end, as every thread.
    pub(super) fn place_opened_subthread(&mut self, cx: &mut Context<Self>) {
        if self.subthread_head.is_placed || self.thread.read(cx).entries().is_empty() {
            return;
        }
        self.subthread_head.is_placed = true;
        let has_ended = self
            .subthread_state(cx)
            .is_some_and(SubthreadState::has_ended);
        if !has_ended || self.find.is_some() || self.turn_to_reveal.is_some() {
            return;
        }
        self.list_state.scroll_to(ListOffset::default());
        // Its work is read from the start, so all of it is fetched at once rather than a page
        // at a time under the result.
        self.thread.update(cx, |thread, cx| thread.load_from(0, cx));
    }

    /// Whether the conversation is scrolled to its result, which stays put as what's under it
    /// is fetched.
    pub(super) fn is_at_result(&self) -> bool {
        self.shows_result() && self.list_state.logical_scroll_top().item_ix == 0
    }

    /// The state, how long it has worked and Stop, at the end of a subthread's breadcrumb.
    pub(super) fn render_subthread_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let store = self.store.read(cx);
        let thread = store.thread(self.thread_id)?;
        let state = SubthreadState::of(store, thread)?;
        let task = thread.task.as_ref()?;
        let time = state_time(state, thread).map(format_duration);
        // An agent's own subagent only when its agent lets it be stopped.
        let can_stop = state.is_live() && (!task.is_agents_own() || task.can_stop());
        Some(
            h_flex()
                .debug_selector(|| "subthread-status".into())
                .flex_none()
                .gap_2()
                .child(render_state_words(state, state.words(thread), time))
                .when(can_stop, |status| {
                    status.child(
                        div().debug_selector(|| "subthread-stop".into()).child(
                            Button::new("stop-subthread", "Stop")
                                .style(ButtonStyle::Outlined)
                                .size(ButtonSize::Compact)
                                .label_size(LabelSize::Small)
                                .start_icon(
                                    Icon::new(IconName::Stop)
                                        .size(IconSize::XSmall)
                                        .color(Color::Muted),
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.stop_turn(cx))),
                        ),
                    )
                })
                .into_any_element(),
        )
    }

    /// The breadcrumb line of a subthread in the panel's tab or a workspace pane, whose tab or
    /// pane header has only its mark and title: its parent, which a click goes to, its own
    /// title, how it stands and Stop.
    pub(super) fn render_crumb_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.is_in_pane || self.in_mobile_shell || !self.is_subthread(cx) {
            return None;
        }
        let parent = self.parent(cx)?;
        let colors = cx.theme().colors();
        Some(
            h_flex()
                .debug_selector(|| "subthread-crumb-line".into())
                .w_full()
                .h(CRUMB_LINE_HEIGHT)
                .flex_none()
                .pl_2()
                .pr_2()
                .gap_1()
                .border_b_1()
                .border_color(colors.border)
                .child(self.render_parent_crumb(parent, true, cx))
                .child(
                    Label::new("/")
                        .size(LabelSize::Small)
                        .color(Color::Placeholder),
                )
                .child(
                    div()
                        .debug_selector(|| "thread-header-child-title".into())
                        .min_w(if self.is_narrower_than(NARROW_CRUMB_LINE) {
                            px(60.)
                        } else {
                            px(90.)
                        })
                        .px_1()
                        .child(
                            Label::new(self.title.clone())
                                .size(LabelSize::Custom(rems_from_px(13_f32)))
                                .weight(gpui::FontWeight::MEDIUM)
                                .truncate(),
                        ),
                )
                .child(div().flex_1())
                .children(self.render_subthread_status(cx))
                .into_any_element(),
        )
    }

    /// The parent in a subthread's breadcrumb: a click goes to it.
    pub(super) fn render_parent_crumb(
        &self,
        parent: ThreadKey,
        in_line: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = cx.theme().colors().ghost_element_hover;
        let focus_handle = self.focus_handle.clone();
        let is_narrow = self.is_narrower_than(NARROW_CRUMB_LINE);
        h_flex()
            .id("thread-header-parent")
            .debug_selector(|| "thread-header-parent".into())
            .map(|crumb| {
                if in_line {
                    // The parent's title gives way first: the subthread's own says more.
                    let min_width = if is_narrow { px(44.) } else { px(92.) };
                    let mut crumb = crumb.min_w(min_width).gap_1();
                    crumb.style().flex_shrink = Some(1000.);
                    crumb.child(
                        Icon::new(IconName::ChevronLeft)
                            .size(IconSize::Small)
                            .color(Color::Muted),
                    )
                } else {
                    crumb.min_w(px(48.)).max_w(px(240.))
                }
            })
            .px_1()
            .py_0p5()
            .rounded_sm()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(
                div()
                    .debug_selector(|| "thread-header-parent-label".into())
                    .min_w_0()
                    .child(
                        Label::new(self.parent_title(cx))
                            .size(LabelSize::Small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .tooltip(move |_, cx| {
                Tooltip::for_action_in("Open Parent Thread", &OpenParentThread, &focus_handle, cx)
            })
            .on_click(cx.listener(move |this, _, _, cx| this.open_thread(parent, cx)))
            .into_any_element()
    }

    pub(super) fn subthread_mark(&self, background: gpui::Hsla, cx: &App) -> Option<SubthreadMark> {
        let store = self.store.read(cx);
        SubthreadMark::of(store, store.thread(self.thread_id)?, background, cx)
    }

    /// What the subthread was asked, on a line over its conversation that opens to the whole
    /// of it.
    pub(super) fn render_task_line(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.is_subthread(cx) {
            return None;
        }
        let text = self.task_text(cx);
        // An agent may start a subagent of its own without saying what for.
        if text.is_some_and(|text| text.trim().is_empty()) {
            return None;
        }
        let line = text.map(task_line);
        let is_open = self.subthread_head.is_task_open;
        let shows_body = is_open || self.is_closing(TASK_MOTION);
        let style = MarkdownStyle::themed(MarkdownFont::Agent, window, cx);
        let entry = self.task_entry(cx);
        let body = shows_body
            .then(|| {
                entry
                    .and_then(|entry| self.markdown((entry, 0), style.clone(), cx))
                    .or_else(|| self.markdown(TASK_KEY, style, cx))
            })
            .flatten();
        let colors = cx.theme().colors();
        let hover = colors.ghost_element_hover;
        Some(
            v_flex()
                .debug_selector(|| "subthread-task".into())
                .w_full()
                .flex_none()
                .border_b_1()
                .border_color(colors.border)
                .child(
                    h_flex()
                        .id("subthread-task-line")
                        .debug_selector(|| "subthread-task-line".into())
                        .group("subthread-task-line")
                        .h(TASK_LINE_HEIGHT)
                        .pl(px(14.))
                        .pr_3()
                        .gap_2()
                        .cursor_pointer()
                        .hover(move |style| style.bg(hover))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.set_task_open(!this.subthread_head.is_task_open, cx)
                        }))
                        .child(
                            Icon::new(if is_open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .size(IconSize::XSmall)
                            .color(Color::Muted),
                        )
                        .child(
                            Label::new("Task")
                                .size(LabelSize::Custom(rems_from_px(13_f32)))
                                .color(Color::Muted),
                        )
                        .child(
                            div()
                                .debug_selector(|| "subthread-task-text".into())
                                .flex_1()
                                .min_w_0()
                                // Open, the whole task says it.
                                .when(is_open, |line| line.invisible())
                                .children(line.map(|line| {
                                    Label::new(line)
                                        .size(LabelSize::Custom(rems_from_px(13_f32)))
                                        .truncate()
                                })),
                        )
                        .when(!self.is_touch(), |line| {
                            let view = cx.weak_entity();
                            line.child(
                                div()
                                    .debug_selector(|| "copy-subthread-task".into())
                                    .flex_none()
                                    .visible_on_hover("subthread-task-line")
                                    .child(
                                        CopyButton::new("copy-subthread-task", "")
                                            .icon_size(IconSize::XSmall)
                                            .tooltip_label("Copy Task")
                                            .custom_on_click(move |_, cx| {
                                                view.update(cx, |this, cx| {
                                                    let Some(text) = this.task_text(cx) else {
                                                        return;
                                                    };
                                                    let text = text.to_string();
                                                    let item = this.copied_message(&text, cx);
                                                    cx.write_to_clipboard(item);
                                                })
                                                .log_err();
                                            }),
                                    ),
                            )
                        }),
                )
                .child(animated_height(
                    "subthread-task-motion",
                    self.content_motion(TASK_MOTION, is_open),
                    div().children(body.map(|body| {
                        div()
                            .id("subthread-task-body")
                            .debug_selector(|| "subthread-task-body".into())
                            .max_h(TASK_BODY_MAX_HEIGHT)
                            .overflow_y_scroll()
                            .pl(px(34.))
                            .pr(px(14.))
                            .pb(px(10.))
                            .text_ui(cx)
                            .child(body)
                    })),
                ))
                .into_any_element(),
        )
    }

    pub(super) fn set_task_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.subthread_head.is_task_open == open {
            return;
        }
        self.subthread_head.is_task_open = open;
        self.note_toggle(TASK_MOTION.into(), !open, None, cx);
        cx.notify();
    }

    /// Whether the conversation has the width for the changed files beside the result.
    fn is_result_wide(&self, conversation_width: Pixels) -> bool {
        conversation_width > WIDE_RESULT_WIDTH
    }

    /// Takes the conversation's width as it was laid out: past the width the result's files
    /// move at, its row's height changes.
    pub(super) fn set_conversation_width(&mut self, width: Pixels) {
        let moves = self.is_result_wide(width) != self.is_result_wide(self.conversation_width);
        self.conversation_width = width;
        if moves && self.shows_result() {
            self.remeasure_head();
        }
    }

    /// The result over the work, once the subthread is done.
    pub(super) fn render_open_result(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.is_subthread(cx) {
            return None;
        }
        let is_shown = self.shows_result();
        let card = is_shown
            .then(|| self.render_result_card(window, cx))
            .flatten();
        Some(
            animated_height(
                RESULT_MOTION,
                self.content_motion(RESULT_MOTION, is_shown),
                div().children(card),
            )
            .into_any_element(),
        )
    }

    fn render_result_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let store = self.store.read(cx);
        let thread = store.thread(self.thread_id)?;
        let task = thread.task.as_ref()?;
        // How the task ended, whatever a later turn came to.
        let state = SubthreadState::ended(task.outcome.as_ref()?.end);
        let logo = thread_agent_icon(thread, cx);
        let first_line = result_line(task);
        let stored = task.changes.filter(|_| !task.is_agents_own());
        let colors = cx.theme().colors();
        let (background, divider) = (colors.panel_background, colors.border);
        // The state's color round it, but for a stop, which says nothing by its color.
        let border = match state {
            SubthreadState::Stopped => colors.border,
            _ => state.color().color(cx).opacity(0.45),
        };
        let mark = SubthreadMark::new(state, logo, background);
        let files = self.subthread_head.files.clone();
        let changes = match &files {
            Some(files) => TaskChanges {
                files: files.len() as u32,
                additions: files.iter().map(|file| file.additions as u32).sum(),
                deletions: files.iter().map(|file| file.deletions as u32).sum(),
            },
            None => stored.unwrap_or_default(),
        };
        let opens_changes = changes.files > 0;
        let text = match first_line {
            Some(line) => self
                .markdown(
                    RESULT_KEY,
                    self.message_style(reply_style(window, cx), false),
                    cx,
                )
                .map(IntoElement::into_any_element)
                // The rest of it is on its way.
                .unwrap_or_else(|| Label::new(line).into_any_element()),
            None => Label::new(no_result_line(state))
                .color(Color::Muted)
                .into_any_element(),
        };
        let is_wide = self.is_result_wide(self.conversation_width);
        let files = (changes.files > 0)
            .then(|| self.render_changed_files(files.as_deref(), changes.files as usize, cx));
        let header = h_flex()
            .h(px(34.))
            .pl_3()
            .pr(px(10.))
            .gap(px(9.))
            .border_b_1()
            .border_color(divider)
            .child(mark)
            .child(
                Label::new("Result")
                    .size(LabelSize::Custom(rems_from_px(13_f32)))
                    .weight(gpui::FontWeight::MEDIUM),
            )
            .child(div().flex_1())
            .when(changes.files > 0, |header| {
                header.child(
                    div()
                        .debug_selector(|| "subthread-result-stat".into())
                        .child(diff_stat(
                            changes.additions as usize,
                            changes.deletions as usize,
                        )),
                )
            })
            .when(opens_changes, |header| {
                header.child(
                    div()
                        .debug_selector(|| "subthread-result-changes".into())
                        .child(
                            Button::new("subthread-result-changes", "Changes")
                                .style(ButtonStyle::Outlined)
                                .size(ButtonSize::Compact)
                                .label_size(LabelSize::Small)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(AgentViewEvent::OpenChanges)
                                })),
                        ),
                )
            });
        let body = div()
            .px_3()
            .pt(px(9.))
            .pb_2()
            .flex()
            .map(|body| {
                if is_wide {
                    body.flex_row().gap(px(20.))
                } else {
                    body.flex_col().gap(px(7.))
                }
            })
            .child(
                div()
                    .debug_selector(|| "subthread-result-text".into())
                    .min_w_0()
                    .when(is_wide, |text| text.flex_1())
                    .text_ui(cx)
                    .child(text),
            )
            .children(files.map(|files| {
                div()
                    .debug_selector(move || {
                        let place = if is_wide { "beside" } else { "under" };
                        format!("subthread-result-files-{place}")
                    })
                    .min_w_0()
                    .border_color(divider)
                    .map(|column| {
                        if is_wide {
                            column.w(FILES_COLUMN_WIDTH).flex_none().border_l_1().pl_4()
                        } else {
                            column.border_t_1().pt(px(5.))
                        }
                    })
                    .child(files)
            }));
        Some(
            div()
                .px_5()
                .pt_3()
                .pb_1()
                .child(
                    v_flex()
                        .debug_selector(move || format!("subthread-result-{state:?}"))
                        .rounded_lg()
                        .border_1()
                        .border_color(border)
                        .bg(background)
                        .overflow_hidden()
                        .child(header)
                        .child(body),
                )
                .into_any_element(),
        )
    }

    /// The files the subthread changed, the first few and then more a click. Until the server
    /// says which, `count` rows hold their place, so nothing moves as they come.
    fn render_changed_files(
        &self,
        files: Option<&Vec<ChangedFile>>,
        count: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shown = self
            .subthread_head
            .shown_files
            .unwrap_or(SUBTHREADS_INITIAL_COUNT)
            .min(count);
        let hidden = count - shown;
        let rows = (0..shown).map(|index| {
            let file = files.and_then(|files| files.get(index));
            h_flex()
                .debug_selector(move || format!("subthread-result-file-{index}"))
                .h(FILE_ROW_HEIGHT)
                .gap(px(7.))
                .children(file.map(|file| {
                    let icon = file_icon(Path::new(file.path.as_ref()), cx)
                        .map(Icon::from_path)
                        .unwrap_or_else(|| Icon::new(IconName::File));
                    icon.size(IconSize::Small).color(Color::Muted)
                }))
                .children(file.map(|file| {
                    div()
                        .flex_1()
                        .min_w_0()
                        // The file's name is at the path's end, which stays in view.
                        .child(
                            Label::new(file.path.clone())
                                .size(LabelSize::Small)
                                .buffer_font(cx)
                                .truncate_start(),
                        )
                }))
                .children(file.map(|file| diff_stat(file.additions, file.deletions)))
        });
        v_flex()
            .children(rows)
            .when(hidden > 0, |column| {
                column.child(
                    h_flex()
                        .h(FILE_ROW_HEIGHT)
                        .debug_selector(|| "subthread-result-more-files".into())
                        .child(
                            ButtonLike::new("subthread-result-more-files")
                                .size(ButtonSize::Compact)
                                .child(
                                    Label::new(format!(
                                        "Show {} more",
                                        hidden.min(SUBTHREADS_PAGE_COUNT)
                                    ))
                                    .size(LabelSize::Small)
                                    .color(Color::Muted),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.subthread_head.shown_files =
                                        Some(shown + SUBTHREADS_PAGE_COUNT);
                                    this.hold_scroll_for_toggle();
                                    this.remeasure_head();
                                    cx.notify();
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
impl AgentView {
    pub(crate) fn changed_files_for_test(&mut self, paths: &[&str], cx: &mut Context<Self>) {
        let files = paths
            .iter()
            .map(|path| ChangedFile {
                path: SharedString::from(path.to_string()),
                additions: 3,
                deletions: 1,
            })
            .collect();
        self.subthread_head.files = Some(Rc::new(files));
        self.remeasure_head();
        cx.notify();
    }
}
