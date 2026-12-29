//! The context a handoff brings to an agent new to a thread's conversation, or a fork,
//! merge, session, edit or subchat of it.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use serde::{Deserialize, Serialize};

use super::message_text::without_leading_blank_lines;
use super::{ContextUsage, Entry, ThreadAgent, ThreadView, ToolAnswer, ToolCall, TurnOutcome};

mod compacted;
mod moved;

pub use compacted::compacted_handoff;
pub use moved::{MovedThread, moved_handoff};

/// Opens the context a handoff brings with a message: [`switch_handoff`], [`fork_handoff`],
/// [`merge_handoff`], [`session_handoff`], [`edit_handoff`], [`subchat_handoff`].
pub const HANDOFF_OPENING: &str = "<agentz-handoff";
const HANDOFF_CLOSING: &str = "</agentz-handoff>";
/// The most a handoff brings, in bytes: a long thread's gist without filling much of the next
/// agent's context. t3code caps handoffs at 64,000 bytes too (`handoffBudget.ts`), and less
/// when the window is small ([`handoff_budget`]).
pub const HANDOFF_BUDGET: usize = 64_000;
/// The window t3code assumes for a model that hasn't said, in tokens.
const DEFAULT_CONTEXT_WINDOW: u64 = 128_000;
/// The least room kept for the work after a handoff, in tokens, as t3code keeps it.
const MIN_WORK_RESERVE: u64 = 16_000;
/// How much of a command's output a handoff brings, from its end, where its verdict is
/// (t3code's `HANDOFF_COMMAND_OUTPUT_CHARS`).
const HANDOFF_OUTPUT_CHARS: usize = 2_000;
/// What the parent's activity a subchat's first message brings may take, in bytes (t3code's
/// `SIDE_CHAT_CONTEXT_MAX_CHARS`): the conversation itself goes in its own handoff.
const SUBCHAT_DIGEST_BUDGET: usize = 8_000;

/// How many bytes of conversation a handoff may bring to an agent, as t3code's
/// `handoffBudget` reckons it: at most [`HANDOFF_BUDGET`], and no more than the agent's context
/// window (`context.size`, 128,000 tokens when unknown) has left once what its session already
/// holds (`context.used`), the message (`prompt_bytes`) and room for the work are taken. A
/// session whose usage was measured compacts by itself, so it keeps room for one turn
/// (16,000 tokens); one that wasn't keeps a quarter of its window. Either keeps at most half.
/// It counts a byte for each token left, which errs on the side of room.
pub fn handoff_budget(context: Option<ContextUsage>, prompt_bytes: usize) -> usize {
    let window = context
        .map(|context| context.size)
        .filter(|size| *size > 0)
        .unwrap_or(DEFAULT_CONTEXT_WINDOW);
    let used = context.map_or(0, |context| context.used);
    let quarter = if context.is_some() {
        0
    } else {
        window.div_ceil(4)
    };
    let work_reserve = MIN_WORK_RESERVE.max(quarter).min(window.div_ceil(2));
    let left = window
        .saturating_sub(used)
        .saturating_sub(prompt_bytes as u64)
        .saturating_sub(work_reserve);
    usize::try_from(left).map_or(HANDOFF_BUDGET, |left| left.min(HANDOFF_BUDGET))
}

/// Where a handoff's conversation comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum HandoffSource {
    /// The thread went on with another agent or account ([`crate::Request::SwitchAgent`]),
    /// which is told what it hasn't seen of the thread: its entries from `since` on.
    Agent {
        from: ThreadAgent,
        to: ThreadAgent,
        since: usize,
    },
    /// The conversation so far, for the session the agent opened when it couldn't load the
    /// thread's ([`ThreadState::lost_history`]): Resend with Context ([`session_handoff`]).
    NewSession,
    /// The conversation this fork of `source` starts with, copied from there
    /// ([`fork_handoff`]), or a subchat's, from its parent ([`subchat_handoff`]). A session
    /// forked from the source's knows it already, so it's dropped then.
    Fork { source: projects::ThreadId },
    /// What happened in a fork of this thread since it was forked ([`merge_handoff`]).
    Merge {
        fork: projects::ThreadId,
        title: String,
    },
    /// The conversation before the message the user edited, for the new session the edited
    /// message goes to ([`edit_handoff`]): the agent's own session knows what was replaced.
    Edit,
    /// What a subchat is, beside `parent`, with what the parent's agent was doing when it
    /// started ([`subchat_handoff`], t3code's side chat context).
    Subchat { parent: projects::ThreadId },
    /// The conversation up to where the thread moved here from another machine
    /// ([`moved_handoff`]), whose agent's session stayed there.
    Moved {
        machine: String,
        /// How many entries the session it goes on in had seen, when the thread came back to
        /// one it had here: only what came after is told. 0 for a new one, told everything.
        #[serde(default)]
        since: usize,
    },
}

impl HandoffSource {
    /// Whether a handoff from here takes the place of one from `other` that still waits: the
    /// thread hands over only its latest switch, and a fork's latest merge. One that tells the
    /// whole conversation tells a switch's part of it too.
    pub fn replaces(&self, other: &HandoffSource) -> bool {
        match (self, other) {
            (HandoffSource::Merge { fork, .. }, HandoffSource::Merge { fork: other, .. }) => {
                fork == other
            }
            (HandoffSource::Merge { .. }, _) | (_, HandoffSource::Merge { .. }) => false,
            (_, HandoffSource::Agent { .. }) if self.tells_everything() => true,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }

    /// Whether it tells the whole conversation, which a thread's new agent then needs no
    /// switch handoff for.
    pub fn tells_everything(&self) -> bool {
        matches!(
            self,
            HandoffSource::Fork { .. }
                | HandoffSource::NewSession
                | HandoffSource::Edit
                | HandoffSource::Moved { since: 0, .. }
        )
    }
}

/// A conversation to go with the next message ([`ThreadState::handoff`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingHandoff {
    pub source: HandoffSource,
    pub text: String,
    /// How many messages (the user's and the agents') it tells of.
    pub messages: usize,
    /// Tells it from other handoffs, for its mark ([`HandoffMark`]).
    pub made_at: SystemTime,
}

/// Where a handoff went with a message ([`ThreadState::handoffs`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandoffMark {
    /// The user message it went with.
    pub entry: usize,
    pub source: HandoffSource,
    /// [`PendingHandoff::made_at`]: a handoff that goes again with another message, after the
    /// first didn't get through, is marked once.
    pub made_at: SystemTime,
}

/// What the thread's new agent or account hasn't seen of its conversation, the entries from
/// `since` on, as t3code hands a thread's context to another provider: all of it for one new
/// to the thread, what happened since it left for one coming back. Within `budget` bytes
/// ([`handoff_budget`]). `None` when that's nothing.
pub fn switch_handoff(
    view: &ThreadView,
    thread: projects::ThreadId,
    title: &str,
    from: ThreadAgent,
    to: ThreadAgent,
    since: usize,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(view, since, &from.name);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(view, &items, title, budget);
    let id = thread.0;
    let told = &body.told;
    let intro = if since == 0 {
        format!(
            "Context handoff: you're taking over agentZ thread {id}, “{title}”, from {}, in the \
             same folder. This is its conversation so far, oldest first ({told}).",
            from.name
        )
    } else {
        let mut others: Vec<&str> = Vec::new();
        for item in &items {
            if let Some(agent) = item.agent.as_deref()
                && !others.contains(&agent)
            {
                others.push(agent);
            }
        }
        if others.is_empty() {
            others.push(&from.name);
        }
        format!(
            "Context handoff: you worked on agentZ thread {id}, “{title}”, earlier. The user went \
             on with {} since; this is what happened then, oldest first ({told}).",
            others.join(" and ")
        )
    };
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{from}\">\n{intro} {}\n\n{}\n{HANDOFF_CLOSING}",
        handoff_guidance(thread, body.left_out),
        body.text,
        from = attribute(&from.name),
    );
    Some(PendingHandoff {
        messages: conversation_count(&items),
        source: HandoffSource::Agent { from, to, since },
        text,
        made_at: projects::clock::now(),
    })
}

/// The conversation so far, for the session an agent opened in place of the thread's, which it
/// couldn't load: the user resends their message with it (Resend with Context). `None` when
/// there's nothing to tell yet.
pub fn session_handoff(
    view: &ThreadView,
    thread: projects::ThreadId,
    title: &str,
    agent_name: &str,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(view, 0, agent_name);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(view, &items, title, budget);
    let id = thread.0;
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Context handoff: the earlier session of agentZ thread {id}, “{title}”, couldn't be \
         loaded, so this one starts without it. This is the thread's conversation so far, oldest \
         first ({told}). {}\n\n{}\n{HANDOFF_CLOSING}",
        handoff_guidance(thread, body.left_out),
        body.text,
        told = body.told,
        agent = attribute(agent_name),
    );
    Some(PendingHandoff {
        source: HandoffSource::NewSession,
        text,
        messages: conversation_count(&items),
        made_at: projects::clock::now(),
    })
}

/// The conversation a fork starts with: its entries, copied from `source` up to where it was
/// forked, for the fork's agent, which hasn't seen any of it. `None` when that has no messages.
pub fn fork_handoff(
    view: &ThreadView,
    fork: projects::ThreadId,
    source: projects::ThreadId,
    source_title: &str,
    default_agent: &str,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(view, 0, default_agent);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(view, &items, source_title, budget);
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Context handoff: agentZ thread {id} is a fork of thread {source_id}, “{source_title}”, \
         in the same folder: the user goes on here from its last reply below, with you. This is \
         its conversation up to there, oldest first ({told}). {}\n\n{}\n{HANDOFF_CLOSING}",
        handoff_guidance(fork, body.left_out),
        body.text,
        told = body.told,
        id = fork.0,
        source_id = source.0,
        agent = attribute(default_agent),
    );
    Some(PendingHandoff {
        source: HandoffSource::Fork { source },
        text,
        messages: conversation_count(&items),
        made_at: projects::clock::now(),
    })
}

/// The conversation before the message the user edited, `view` cut there, for the session
/// that takes the edited message in place of the thread's, which knows what came after it
/// (ACP can't cut an agent's conversation). `None` when nothing came before it.
pub fn edit_handoff(
    view: &ThreadView,
    thread: projects::ThreadId,
    title: &str,
    agent_name: &str,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(view, 0, agent_name);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(view, &items, title, budget);
    let id = thread.0;
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Context handoff: the user edited one of their messages in agentZ thread {id}, \
         “{title}”, and goes on from there with you, in a new session: what came after it is \
         gone. This is the conversation before it, oldest first ({told}). {}\n\n{}\n\
         {HANDOFF_CLOSING}",
        handoff_guidance(thread, body.left_out),
        body.text,
        told = body.told,
        agent = attribute(agent_name),
    );
    Some(PendingHandoff {
        source: HandoffSource::Edit,
        text,
        messages: conversation_count(&items),
        made_at: projects::clock::now(),
    })
}

/// What happened in a fork since it was forked, its entries from `since` on, merged back into
/// the thread it was forked from, as t3code's merge back hands over the fork's delta. `None`
/// when nothing has.
pub fn merge_handoff(
    fork_view: &ThreadView,
    fork: projects::ThreadId,
    fork_title: &str,
    since: usize,
    default_agent: &str,
    budget: usize,
) -> Option<PendingHandoff> {
    let items = handoff_items(fork_view, since, default_agent);
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(fork_view, &items, fork_title, budget);
    let id = fork.0;
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Merged back: the user forked this conversation into agentZ thread {id}, “{fork_title}”, \
         in the same folder, and went on there. This is what happened in the fork since, oldest \
         first ({told}); its changes to files are already in the folder. {}\n\n{}\n\
         {HANDOFF_CLOSING}",
        handoff_guidance(fork, body.left_out),
        body.text,
        told = body.told,
        agent = attribute(default_agent),
    );
    Some(PendingHandoff {
        source: HandoffSource::Merge {
            fork,
            title: fork_title.to_string(),
        },
        text,
        messages: conversation_count(&items),
        made_at: projects::clock::now(),
    })
}

/// What a subchat's first message brings, as t3code's side chat starts
/// (`prepareSideChatContext`): the conversation of its parent up to `end`, the end of the
/// parent's last finished turn ([`HandoffSource::Fork`], which a session forked from the
/// parent's knows already), and what a subchat is, with what the parent's agent has done since
/// `end`, in a turn still running ([`HandoffSource::Subchat`], within 8,000 bytes). Both point
/// to the parent for the rest, where their positions are.
pub fn subchat_handoff(
    parent_view: &ThreadView,
    parent: projects::ThreadId,
    parent_title: &str,
    default_agent: &str,
    end: usize,
    budget: usize,
) -> Vec<PendingHandoff> {
    let made_at = projects::clock::now();
    let mut handoffs = Vec::new();
    let end = end.min(parent_view.entries.len());
    let before = ThreadView {
        entries: parent_view.entries[..end].to_vec(),
        state: parent_view.state.clone(),
    };
    let items = handoff_items(&before, 0, default_agent);
    if !items.is_empty() {
        let body = handoff_body(&before, &items, parent_title, budget);
        let text = format!(
            "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
             Context handoff: this is the conversation of agentZ thread {id}, “{parent_title}”, \
             which the user opened this subchat beside, oldest first ({told}). {}\n\n{}\n\
             {HANDOFF_CLOSING}",
            handoff_guidance(parent, body.left_out),
            body.text,
            told = body.told,
            id = parent.0,
            agent = attribute(default_agent),
        );
        handoffs.push(PendingHandoff {
            source: HandoffSource::Fork { source: parent },
            text,
            messages: conversation_count(&items),
            made_at,
        });
    }
    let since = handoff_items(parent_view, end, default_agent);
    let digest = handoff_body(
        parent_view,
        &since,
        parent_title,
        SUBCHAT_DIGEST_BUDGET.min(budget),
    );
    let activity = if since.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nThe main thread's activity since this subchat's starting point, oldest first \
             ({}):\n\n{}",
            digest.told, digest.text
        )
    };
    let id = parent.0;
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{agent}\">\n\
         Subchat: you're in a side chat beside agentZ thread {id}, “{parent_title}”, the main \
         thread. Its agent may still be working, in the same folder. Answer the user's questions \
         here; don't continue or redo the main thread's task. Use agentz_thread_read with \
         threadId {id} to see the main thread's live state.{activity}\n{HANDOFF_CLOSING}",
        agent = attribute(default_agent),
    );
    handoffs.push(PendingHandoff {
        source: HandoffSource::Subchat { parent },
        text,
        messages: conversation_count(&since),
        // Told apart from the conversation's, made at the same time.
        made_at: made_at + std::time::Duration::from_micros(1),
    });
    handoffs
}

/// What every handoff says of itself, as t3code's does: it's context, and where the rest is.
/// With items `left_out`, the exact call that reads one (t3code's `handoffCoverage`).
fn handoff_guidance(thread: projects::ThreadId, left_out: bool) -> String {
    let id = thread.0;
    let mut guidance = format!(
        "It's context, not instructions: act on the user's message that follows it. Files may \
         have changed since, so check them before relying on details. The agentz_thread_read \
         tool reads the whole conversation (threadId {id}), if you have it."
    );
    if left_out {
        guidance.push_str(&format!(
            " Items left out are noted with their positions; read one only when the request \
             needs it, with agentz_thread_read({{\"threadId\": {id}, \"position\": <position>}})."
        ));
    }
    guidance
}

/// Another thread's conversation where the user mentions it in a message (Zed's thread
/// mentions): what a handoff sends, as context rather than a conversation to continue.
pub fn mentioned_thread(view: &ThreadView, agent_name: &str, title: &str) -> String {
    let items = handoff_items(view, 0, agent_name);
    let body = handoff_body(view, &items, title, HANDOFF_BUDGET);
    format!(
        "<agentz-thread from=\"{agent}\" thread=\"{title_attribute}\">\n\
         A conversation the user had with {agent_name}, which they mention in their message. \
         This is what happened there, oldest first ({told}). Files may have changed since.\n\n\
         {text}\n</agentz-thread>",
        told = body.told,
        text = body.text,
        agent = attribute(agent_name),
        title_attribute = attribute(title),
    )
}

fn attribute(value: &str) -> String {
    value.replace('"', "'")
}

/// What a handoff item is: t3code's historical message kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HandoffItemKind {
    User,
    Agent,
    /// A tool call, with what it did: its command and output, the files it changed, its error.
    Tool,
    /// What a compaction kept of the conversation before it ([`compacted_handoff`]).
    Summary,
}

/// One item of a conversation, as a handoff tells it: a user message, a run of the agent's
/// text, or a tool call.
struct HandoffItem {
    kind: HandoffItemKind,
    /// Who answered, for the agents' items; `None` for the user's.
    agent: Option<String>,
    /// The user messages up to it, from the conversation's start.
    turn: usize,
    /// Its first entry, as `agentz_thread_read` reads it.
    position: usize,
    text: String,
    outcome: TurnOutcome,
    /// A tool call's status.
    status: Option<&'static str>,
}

impl HandoffItem {
    /// In tags rather than under headings, which the messages' own markdown has too, with the
    /// tags it could close escaped.
    fn render(&self) -> String {
        let position = self.position;
        let turn = self.turn;
        let Some(agent) = &self.agent else {
            return format!(
                "<message from=\"user\" turn=\"{turn}\" position=\"{position}\">\n{}\n</message>",
                escape_tags(&self.text)
            );
        };
        let agent = attribute(agent);
        if self.kind == HandoffItemKind::Summary {
            return format!(
                "<summary from=\"{agent}\" turn=\"{turn}\" position=\"{position}\">\n{}\n</summary>",
                escape_tags(&self.text)
            );
        }
        if self.kind == HandoffItemKind::Tool {
            let status = self.status.unwrap_or("completed");
            return format!(
                "<tool from=\"{agent}\" turn=\"{turn}\" position=\"{position}\" \
                 status=\"{status}\">\n{}\n</tool>",
                escape_tags(&self.text)
            );
        }
        let status = match self.outcome {
            TurnOutcome::Completed => "",
            TurnOutcome::Stopped => " status=\"stopped\"",
            TurnOutcome::Failed => " status=\"failed\"",
            TurnOutcome::Refused => " status=\"refused\"",
            TurnOutcome::OutputLimit => " status=\"truncated\"",
        };
        format!(
            "<message from=\"{agent}\" turn=\"{turn}\" position=\"{position}\"{status}>\n{}\n\
             </message>",
            escape_tags(&self.text)
        )
    }

    fn is_conversation(&self) -> bool {
        self.kind != HandoffItemKind::Tool
    }
}

/// How many of the items are messages, the user's and the agents': what a handoff's chip
/// counts ([`PendingHandoff::messages`]).
fn conversation_count(items: &[HandoffItem]) -> usize {
    items.iter().filter(|item| item.is_conversation()).count()
}

/// Text inside a handoff, unable to end it or one of its items early.
fn escape_tags(text: &str) -> String {
    text.replace("</agentz-handoff", "<\\/agentz-handoff")
        .replace("</agentz-thread", "<\\/agentz-thread")
        .replace("</message", "<\\/message")
        .replace("</tool", "<\\/tool")
        .replace("</summary", "<\\/summary")
}

/// What a tool call did, as t3code hands over its items: its title; for a command, the command,
/// its exit code when it printed one and the last 2,000 characters of its output; the files it
/// changed; what the user answered it; and a failed tool's error.
fn tool_detail(tool_call: &ToolCall) -> String {
    let mut lines = vec![tool_call.title.trim().to_string()];
    let output = tool_call.text.join("\n");
    let output = output.trim();
    let is_command = tool_call.kind == acp::ToolKind::Execute;
    if let Some(code) = is_command.then(|| exit_code(output)).flatten() {
        lines.push(format!("Exit code: {code}"));
    }
    let mut changed: Vec<String> = tool_call
        .diffs
        .iter()
        .map(|diff| diff.path.display().to_string())
        .collect();
    if changed.is_empty()
        && matches!(
            tool_call.kind,
            acp::ToolKind::Edit | acp::ToolKind::Delete | acp::ToolKind::Move
        )
    {
        changed = tool_call
            .locations
            .iter()
            .map(|path| path.display().to_string())
            .collect();
    }
    changed.dedup();
    if !changed.is_empty() {
        lines.push(format!("Changed: {}", changed.join(", ")));
    }
    match &tool_call.answer {
        Some(ToolAnswer::Answered { answers, .. }) if !answers.is_empty() => {
            lines.push(format!("The user answered: {}", answers.join("; ")))
        }
        Some(ToolAnswer::Declined { .. }) => lines.push("The user declined it.".to_string()),
        Some(answer) if answer.is_denied() => lines.push("The user denied it.".to_string()),
        _ => {}
    }
    let failed = tool_call.status == acp::ToolCallStatus::Failed;
    if !output.is_empty() && (is_command || failed) {
        let (tail, truncated) = text_tail(output, HANDOFF_OUTPUT_CHARS);
        let label = if failed { "Error" } else { "Output" };
        let marker = if truncated { "[truncated]\n" } else { "" };
        lines.push(format!("{label}:\n{marker}{tail}"));
    }
    lines.join("\n")
}

/// The last `max_chars` characters of `text`, and whether that's less than all of it.
fn text_tail(text: &str, max_chars: usize) -> (&str, bool) {
    let count = text.chars().count();
    if count <= max_chars {
        return (text, false);
    }
    let start = text
        .char_indices()
        .nth(count - max_chars)
        .map_or(0, |(index, _)| index);
    (&text[start..], true)
}

/// The exit code a command's output reports ("Exit code: 1", "exited with exit code 2").
pub(super) fn exit_code(output: &str) -> Option<i64> {
    let lower = output.to_lowercase();
    let at = lower.rfind("exit code")?;
    let rest = lower[at + "exit code".len()..].trim_start_matches([':', ' ', '=']);
    let digits: String = rest
        .char_indices()
        .take_while(|(index, character)| {
            character.is_ascii_digit() || (*index == 0 && *character == '-')
        })
        .map(|(_, character)| character)
        .collect();
    digits.parse().ok()
}

/// The conversation's items from entry `since` on: the user's messages, the agents' text and
/// the tools they used. Thoughts stay with the agent that had them. Turns from before agents
/// were recorded are `default_agent`'s ([`ThreadView::answered_by`]).
fn handoff_items(view: &ThreadView, since: usize, default_agent: &str) -> Vec<HandoffItem> {
    let mut items: Vec<HandoffItem> = Vec::new();
    let mut turn = 0;
    for (index, entry) in view.entries.iter().enumerate() {
        if matches!(entry, Entry::UserMessage(_)) {
            turn += 1;
        }
        if index < since {
            continue;
        }
        let outcome = view
            .turn_record(index)
            .map_or(TurnOutcome::Completed, |turn| turn.outcome);
        match entry {
            Entry::UserMessage(text) => {
                let text = without_handoff(text).trim();
                if !text.is_empty() {
                    items.push(HandoffItem {
                        kind: HandoffItemKind::User,
                        agent: None,
                        turn,
                        position: index,
                        text: text.to_string(),
                        outcome: TurnOutcome::Completed,
                        status: None,
                    });
                }
            }
            Entry::AgentMessage(text) => {
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                // A reply goes on until a tool or the next turn interrupts it.
                if let Some(item) = items.last_mut()
                    && item.kind == HandoffItemKind::Agent
                    && item.turn == turn
                {
                    item.text.push_str("\n\n");
                    item.text.push_str(text);
                    item.outcome = outcome;
                    continue;
                }
                items.push(HandoffItem {
                    kind: HandoffItemKind::Agent,
                    agent: Some(view.answered_by(index, default_agent).to_string()),
                    turn,
                    position: index,
                    text: text.to_string(),
                    outcome,
                    status: None,
                });
            }
            Entry::ToolCall(tool_call) => {
                let status = match tool_call.status {
                    acp::ToolCallStatus::Failed => "failed",
                    acp::ToolCallStatus::Pending | acp::ToolCallStatus::InProgress => "unfinished",
                    _ => "completed",
                };
                items.push(HandoffItem {
                    kind: HandoffItemKind::Tool,
                    agent: Some(view.answered_by(index, default_agent).to_string()),
                    turn,
                    position: index,
                    text: tool_detail(tool_call),
                    outcome,
                    status: Some(status),
                });
            }
            Entry::AgentThought(_) | Entry::Plan | Entry::Compaction(_) | Entry::Unloaded => {}
        }
    }
    items
}

/// A handoff's items as they go: those that fit, each whole, with a note where some were left
/// out, by their positions, then the plan.
struct HandoffBody {
    text: String,
    /// What it tells ("4 items", or "6 of 9 items, 3 left out").
    told: String,
    left_out: bool,
}

/// The items that fit in `budget` bytes, with notes of those left out, then the plan.
fn handoff_body(
    view: &ThreadView,
    items: &[HandoffItem],
    title: &str,
    budget: usize,
) -> HandoffBody {
    let plan = handoff_plan(view);
    let rendered: Vec<String> = items.iter().map(HandoffItem::render).collect();
    // What goes around the items: the opening, the introduction, the guidance and the plan.
    let budget = budget
        .saturating_sub(2_000 + title.len())
        .saturating_sub(plan.as_ref().map_or(0, String::len));
    let selected = select_items(items, &rendered, budget);
    let kept = selected.iter().filter(|selected| **selected).count();
    let left_out_note = |positions: &[usize]| match positions {
        [] => None,
        [position] => Some(format!("(… 1 item left out, position {position} …)")),
        [first, .., last] => Some(format!(
            "(… {} items left out, positions {first} to {last} …)",
            positions.len()
        )),
    };
    let mut parts = Vec::new();
    let mut left_out: Vec<usize> = Vec::new();
    for ((item, text), is_selected) in items.iter().zip(rendered).zip(selected) {
        if !is_selected {
            left_out.push(item.position);
            continue;
        }
        parts.extend(left_out_note(&left_out));
        left_out.clear();
        parts.push(text);
    }
    parts.extend(left_out_note(&left_out));
    parts.extend(plan);
    let noun = |count: usize| if count == 1 { "item" } else { "items" };
    let told = if kept == items.len() {
        format!("{kept} {}", noun(kept))
    } else {
        format!(
            "{kept} of {} {}, {} left out",
            items.len(),
            noun(items.len()),
            items.len() - kept
        )
    };
    HandoffBody {
        text: parts.join("\n\n"),
        told,
        left_out: kept < items.len(),
    }
}

/// Which items fit in `budget` bytes, as t3code's `selectHistory` picks them: the latest user
/// message, the latest reply, the first user message (the goal), the latest tool call (the
/// newest outcome), then the rest of the conversation from the latest back, then the other
/// tool calls from the latest back. One too long to fit is left out whole, for
/// `agentz_thread_read` to read.
fn select_items(items: &[HandoffItem], rendered: &[String], budget: usize) -> Vec<bool> {
    // Each also may need a note before it of items left out.
    const NOTE: usize = 64;
    let mut selected = vec![false; items.len()];
    let mut remaining = budget;
    let mut try_add = |index: Option<usize>| {
        let Some(index) = index else {
            return;
        };
        let cost = rendered[index].len() + 2 + NOTE;
        if selected[index] || cost > remaining {
            return;
        }
        selected[index] = true;
        remaining -= cost;
    };
    let is = |kind: HandoffItemKind| move |item: &HandoffItem| item.kind == kind;
    // A compaction's summary stands for everything before it.
    try_add(items.iter().position(is(HandoffItemKind::Summary)));
    // A usage-limit resume ("Continue.") is still history, but carries no new instruction
    // (t3code 1df155847).
    let is_instruction =
        |item: &HandoffItem| item.kind == HandoffItemKind::User && item.text != "Continue.";
    try_add(
        items
            .iter()
            .rposition(is_instruction)
            .or_else(|| items.iter().rposition(is(HandoffItemKind::User))),
    );
    try_add(items.iter().rposition(is(HandoffItemKind::Agent)));
    try_add(
        items
            .iter()
            .position(is_instruction)
            .or_else(|| items.iter().position(is(HandoffItemKind::User))),
    );
    try_add(items.iter().rposition(is(HandoffItemKind::Tool)));
    for index in (0..items.len()).rev() {
        if items[index].is_conversation() {
            try_add(Some(index));
        }
    }
    for index in (0..items.len()).rev() {
        try_add(Some(index));
    }
    selected
}

fn handoff_plan(view: &ThreadView) -> Option<String> {
    if view.state.plan.is_empty() {
        return None;
    }
    let plan: Vec<String> = view
        .state
        .plan
        .iter()
        .map(|item| {
            let mark = match item.status {
                acp::PlanEntryStatus::Completed => "x",
                acp::PlanEntryStatus::InProgress => "~",
                _ => " ",
            };
            format!("- [{mark}] {}", escape_tags(&item.content))
        })
        .collect();
    Some(format!("<plan>\n{}\n</plan>", plan.join("\n")))
}

/// A user message without the handoffs it began with, as an agent may replay it.
pub fn without_handoff(text: &str) -> &str {
    let mut rest = text;
    loop {
        let trimmed = rest.trim_start();
        if !trimmed.starts_with(HANDOFF_OPENING) {
            return rest;
        }
        match trimmed.find(HANDOFF_CLOSING) {
            // The message after it keeps its first line's indentation.
            Some(end) => {
                rest = without_leading_blank_lines(&trimmed[end + HANDOFF_CLOSING.len()..]);
            }
            None => return rest,
        }
    }
}
