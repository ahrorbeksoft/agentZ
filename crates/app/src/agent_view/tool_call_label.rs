//! How a tool call reads in a line: its kind and the sentence that names what it does, with
//! what's styled in it.

use std::ops::Range;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::{ToolAnswer, ToolCall};
use gpui::{AnyElement, App, canvas};
use projects::ThreadId;
use ui::prelude::*;

use crate::thread_find::FindTarget;
use crate::tool_calls::{
    self, ActionLabel, CallState, LabelPart, Sentence, SubjectStyle, ToolCallKind, commands,
};

use super::AgentView;
use super::find::{found_text, scroll_bounds_at_top};
use super::format::one_line;
use super::tool_call::command_text;
use super::work_groups::work_row_color;

impl AgentView {
    /// What the tool call is, and for one of agentZ's tools, what it did, naming the threads it
    /// acted on by their titles now.
    pub(super) fn tool_call_kind(
        &self,
        tool_call: &ToolCall,
        cx: &App,
    ) -> (ToolCallKind, Option<Sentence>) {
        let kind = ToolCallKind::of(tool_call);
        let sentence = match &kind {
            ToolCallKind::Own {
                tool,
                arguments,
                output,
            } => {
                let store = self.store.read(cx);
                let title_of = |thread_id: ThreadId| {
                    store.thread(thread_id).map(|thread| thread.title.clone())
                };
                Some(tool.sentence(
                    arguments,
                    output.as_ref(),
                    CallState::of(&tool_call.status),
                    &title_of,
                ))
            }
            _ => None,
        };
        (kind, sentence)
    }

    /// What the tool call did: "Ran" and the command in the code font, "Edited" and the file,
    /// agentZ's own tools as what they did ("Started a subthread:" and its title); otherwise
    /// the agent's own ACP title, as Zed shows it.
    /// Paths in the thread's folder read relative to it. Find's matches in the line of the
    /// conversation's `entry` are painted in it.
    pub(super) fn render_tool_call_label(
        &self,
        entry: Option<usize>,
        tool_call: &ToolCall,
        kind: &ToolCallKind,
        sentence: Option<&Sentence>,
        cx: &App,
    ) -> AnyElement {
        // One dim gray for the whole row, so rows read apart from the agent's messages; the
        // command keeps the code font.
        let label = h_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .text_size(self.work_text_size())
            .text_color(work_row_color(cx));
        let line = self.tool_call_line(tool_call, kind, sentence, cx);
        let find = entry.and(self.find.as_ref());
        let found = |piece: usize| match (entry, find) {
            (Some(entry), Some(find)) => find.found_in(&FindTarget::Title { entry, piece }),
            _ => Vec::new(),
        };
        // The line of the current match scrolls it into place once it's laid out.
        let scroll = find
            .filter(|find| {
                find.active_match().is_some_and(|found| {
                    matches!(found.target, FindTarget::Title { entry: matched, .. }
                        if Some(matched) == entry)
                })
            })
            .map(|find| find.scroll_to_line.clone());
        let label = match scroll {
            Some(scroll) => label.relative().child(
                canvas(
                    move |bounds, window, _| {
                        if let Some(view_height) = scroll.take() {
                            window.request_autoscroll(scroll_bounds_at_top(
                                bounds.origin,
                                view_height,
                            ));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            ),
            None => label,
        };
        render_action_label(label, line, &found, cx)
    }

    /// The words of a tool call's line, as [`Self::render_tool_call_label`] draws them and find
    /// searches them, each in the text it shows: a command as it ran.
    pub(super) fn tool_call_line(
        &self,
        tool_call: &ToolCall,
        kind: &ToolCallKind,
        sentence: Option<&Sentence>,
        cx: &App,
    ) -> ActionLabel {
        self.tool_call_line_in(tool_call, kind, sentence, false, cx)
    }

    /// The words of a running turn's live line: a command in the words the agent described it
    /// with ("Run the app's tests"), where it gave some; the run opened shows the command.
    pub(super) fn tool_call_live_line(
        &self,
        tool_call: &ToolCall,
        kind: &ToolCallKind,
        sentence: Option<&Sentence>,
        cx: &App,
    ) -> ActionLabel {
        self.tool_call_line_in(tool_call, kind, sentence, true, cx)
    }

    fn tool_call_line_in(
        &self,
        tool_call: &ToolCall,
        kind: &ToolCallKind,
        sentence: Option<&Sentence>,
        described: bool,
        cx: &App,
    ) -> ActionLabel {
        let folder = self.store.read(cx).thread_folder(self.thread_id);
        let line = match (kind, sentence) {
            (ToolCallKind::Own { .. }, Some(sentence)) => {
                let Some(subject) = &sentence.subject else {
                    return ActionLabel {
                        parts: vec![LabelPart::Name(one_line(&sentence.verb))],
                        detail: None,
                        outcome: None,
                    };
                };
                let subject_part = |subject: &tool_calls::Subject| {
                    let text = one_line(&subject.text);
                    match subject.style {
                        SubjectStyle::Title => LabelPart::Title(text),
                        SubjectStyle::Code => LabelPart::Code(text),
                        SubjectStyle::Plain => LabelPart::Name(text),
                    }
                };
                let mut parts = vec![
                    LabelPart::Words(sentence.verb.to_string()),
                    subject_part(subject),
                ];
                if let Some((joint, object)) = &sentence.object {
                    parts.push(LabelPart::Words(joint.to_string()));
                    parts.push(subject_part(object));
                }
                ActionLabel {
                    parts,
                    detail: None,
                    outcome: None,
                }
            }
            _ => {
                if let Some(label) = command_label(tool_call, folder.as_deref(), described) {
                    label
                } else if tool_call.diffs.len() <= 1
                    && let Some(label) = tool_calls::plain_label(tool_call, folder.as_deref())
                {
                    label
                } else {
                    let folder = folder.map(|folder| format!("{}/", folder.display()));
                    let relative = |text: &str| -> String {
                        match &folder {
                            Some(folder) => text.replace(folder.as_str(), ""),
                            None => text.to_string(),
                        }
                    };
                    let denied = tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied);
                    let (verb, subject) = if matches!(tool_call.kind, acp::ToolKind::Execute) {
                        let title = tool_call.title.trim();
                        if has_prose_verb(title) {
                            (None, Some(strip_dot_slash(&relative(title))))
                        } else {
                            let command = command_text(tool_call);
                            // Devin titles its commands itself ("Ran grep", "Ran python3, grep"),
                            // and its title shows as given, as Zed shows one, not under a second
                            // verb.
                            let own_verb = command.split_once(' ').and_then(|(word, rest)| {
                                let verb = COMMAND_VERBS.into_iter().find(|verb| *verb == word)?;
                                Some((verb, rest.to_string()))
                            });
                            match own_verb {
                                Some((verb, rest)) => (Some(verb), Some(rest)),
                                None => {
                                    let verb = if tool_call.is_running() {
                                        "Running"
                                    } else if denied {
                                        "Run"
                                    } else {
                                        "Ran"
                                    };
                                    (Some(verb), Some(command))
                                }
                            }
                        }
                    } else if let [diff] = tool_call.diffs.as_slice() {
                        (
                            Some(if denied { "Edit" } else { "Edited" }),
                            Some(relative(&diff.path.display().to_string())),
                        )
                    } else if tool_call.diffs.len() > 1 {
                        (
                            None,
                            Some(format!(
                                "{} {} files",
                                if denied { "Edit" } else { "Edited" },
                                tool_call.diffs.len()
                            )),
                        )
                    } else {
                        (None, Some(relative(&tool_call.title)))
                    };
                    let subject = one_line(&subject.unwrap_or_default());
                    let mut parts: Vec<LabelPart> = verb
                        .map(|verb| LabelPart::Words(verb.to_string()))
                        .into_iter()
                        .collect();
                    parts.push(match verb {
                        Some(_) => LabelPart::Code(subject),
                        None => LabelPart::Name(subject),
                    });
                    ActionLabel {
                        parts,
                        detail: None,
                        outcome: None,
                    }
                }
            }
        };
        // A search whose results the agent didn't send says so (design/tool-calls-4, topic 7).
        let mut line = line;
        if matches!(tool_call.kind, acp::ToolKind::Search)
            && !tool_call.is_running()
            && tool_call.text.is_empty()
            && tool_call.locations.len() <= 1
        {
            line.detail = Some(match line.detail.take() {
                Some(detail) => format!("{detail} · results not sent"),
                None => "results not sent".to_string(),
            });
        }
        // As drawn: names, paths and titles on one line.
        ActionLabel {
            parts: line
                .parts
                .into_iter()
                .map(|part| match part {
                    LabelPart::Name(text) => LabelPart::Name(one_line(&text)),
                    LabelPart::Code(text) => LabelPart::Code(one_line(&text)),
                    LabelPart::Title(text) => LabelPart::Title(one_line(&text)),
                    part => part,
                })
                .collect(),
            detail: line.detail,
            outcome: None,
        }
    }
}

/// A command's line, the same for every agent (design/tool-calls-3, topics 1 to 3): "Ran" and
/// its first line in the code font, or on the live line what the agent said it does; then
/// dimmer, how many lines more and where it ran. Devin's sed read is a read, and a failed hook says so.
fn command_label(
    tool_call: &ToolCall,
    folder: Option<&std::path::Path>,
    described: bool,
) -> Option<ActionLabel> {
    let running = tool_call.is_running();
    if let Some(event) = commands::hook_event(tool_call) {
        return Some(ActionLabel {
            parts: vec![
                LabelPart::Words("Hook".to_string()),
                LabelPart::Code(event),
                LabelPart::Words(if running { "running" } else { "failed" }.to_string()),
            ],
            detail: None,
            outcome: None,
        });
    }
    if let Some((path, range)) = commands::read_lines(tool_call) {
        return Some(ActionLabel {
            parts: vec![
                LabelPart::Words(if running { "Reading" } else { "Read" }.to_string()),
                LabelPart::Code(tool_calls::display_path(&path, folder)),
            ],
            detail: Some(range),
            outcome: None,
        });
    }
    // A command only in the title keeps the title's own phrasing (`tool_call_line`).
    let command = commands::command(tool_call, folder)
        .filter(|command| command.from_input || (described && command.description.is_some()))?;
    let denied = tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied);
    let description = command.description.as_ref().filter(|_| described);
    let parts = match description {
        Some(description) => vec![LabelPart::Name(description.clone())],
        None => vec![
            LabelPart::Words(
                if running {
                    "Running"
                } else if denied {
                    "Run"
                } else {
                    "Ran"
                }
                .to_string(),
            ),
            LabelPart::Code(command.first_line().to_string()),
        ],
    };
    let more = (command.more_lines() > 0).then(|| format!("+{} lines", command.more_lines()));
    let detail: Vec<String> = more.into_iter().chain(command.place).collect();
    Some(ActionLabel {
        parts,
        detail: (!detail.is_empty()).then(|| detail.join(" ")),
        outcome: None,
    })
}

/// The verbs agentZ puts before a command, which an agent's own title may start with.
const COMMAND_VERBS: [&str; 3] = ["Running", "Ran", "Run"];

/// Non-command prose verbs an agent (such as Devin) may use on an `Execute` tool call so
/// agentZ does not prepend `"Ran "` in front of them (`"Ran Searched for ..."`).
const PROSE_VERBS: [&str; 19] = [
    "Searched",
    "Searching",
    "Read",
    "Reading",
    "Edited",
    "Editing",
    "Wrote",
    "Writing",
    "Listed",
    "Listing",
    "Found",
    "Finding",
    "Checked",
    "Checking",
    "Deleted",
    "Moved",
    "Created",
    "Updated",
    "Fetched",
];

fn has_prose_verb(title: &str) -> bool {
    title
        .split_once(' ')
        .is_some_and(|(word, rest)| !rest.trim().is_empty() && PROSE_VERBS.contains(&word))
}

fn strip_dot_slash(text: &str) -> String {
    let cleaned = text.replace(" ./", " ");
    match cleaned.strip_prefix("./") {
        Some(rest) => rest.to_string(),
        None => cleaned,
    }
}

/// A row's words from `tool_calls::ActionLabel`: words that never shrink, names cut short
/// with "…", paths and patterns in the code font, links that open in the browser, and dim
/// words after them. `found` gives find's matches in each piece, by its place in the line.
fn render_action_label(
    label: Div,
    action_label: ActionLabel,
    found: &dyn Fn(usize) -> Vec<(Range<usize>, bool)>,
    cx: &App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let piece_count = action_label.parts.len();
    let parts = action_label
        .parts
        .into_iter()
        .enumerate()
        .map(|(piece, part)| match part {
            LabelPart::Words(text) => div()
                .flex_none()
                .child(found_text(text, found(piece), cx))
                .into_any_element(),
            LabelPart::Name(text) => div()
                .min_w_0()
                .truncate()
                .child(found_text(one_line(&text), found(piece), cx))
                .into_any_element(),
            LabelPart::Code(text) => div()
                .min_w_0()
                .truncate()
                .font_buffer(cx)
                .text_size(rems_from_px(12_f32))
                .child(found_text(one_line(&text), found(piece), cx))
                .into_any_element(),
            LabelPart::Title(text) => div()
                .min_w_0()
                .truncate()
                .text_color(colors.text_muted)
                .child(found_text(one_line(&text), found(piece), cx))
                .into_any_element(),
        })
        .collect::<Vec<_>>();
    label
        .children(parts)
        .children(action_label.detail.map(|detail| {
            div()
                .flex_none()
                .text_size(rems_from_px(12_f32))
                .text_color(colors.text_placeholder)
                .child(found_text(detail, found(piece_count), cx))
        }))
        .into_any_element()
}

/// The text of each piece of a tool call's line as it's drawn, its parts and then the dim
/// words after them, for find.
pub(super) fn line_pieces(line: &ActionLabel) -> Vec<String> {
    line.parts
        .iter()
        .map(|part| match part {
            LabelPart::Words(text) => text.clone(),
            LabelPart::Name(text) | LabelPart::Code(text) | LabelPart::Title(text) => {
                one_line(text)
            }
        })
        .chain(line.detail.clone())
        .collect()
}
