//! Which of a finished turn's replies stay in view when it folds, besides its last: t3code's
//! `turnFoldReplies.ts` (`selectRetainedTurnFoldAssistantIds`, `selectTurnFoldSteerAnswerIds`)
//! and `looksLikeInterimNarration`. ACP marks no reply as commentary or as delivered apart from
//! its turn, so t3code's rules for those have nothing to act on here.

use std::borrow::Cow;
use std::sync::LazyLock;

use agentz_protocol::thread::{ToolAnswer, ToolCall};
use collections::HashSet;
use util::ResultExt as _;

use crate::tool_calls;

/// One entry of a finished turn, reduced to what decides which replies its fold keeps.
#[derive(Clone, Copy, Debug)]
pub(super) enum Reply<'a> {
    /// The agent's message, by its entry.
    Agent {
        index: usize,
        text: &'a str,
    },
    /// A message the user sent into the turn while it ran.
    Steer,
    /// A tool call that asked the user something, answered.
    QuestionAnswer,
    /// A tool call that waited on the user's permission.
    InteractivePause,
    Reasoning,
    Work(&'a ToolCall),
    /// Work that isn't a tool call: a plan's marker, a compaction, another card.
    OtherWork,
}

impl<'a> Reply<'a> {
    pub(super) fn of_tool_call(tool_call: &'a ToolCall) -> Self {
        match tool_call.answer {
            Some(ToolAnswer::Answered { .. } | ToolAnswer::Declined { .. }) => Self::QuestionAnswer,
            Some(ToolAnswer::Chose(_)) => Self::InteractivePause,
            None => Self::Work(tool_call),
        }
    }
}

struct Patterns {
    rich_structure: regex::Regex,
    list_item: regex::Regex,
    question_tool: regex::Regex,
    interactive_pause_tool: regex::Regex,
    housekeeping_tool: regex::Regex,
    interim_narration_start: regex::Regex,
    answer_opener: regex::Regex,
}

static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| patterns().log_err());

fn patterns() -> anyhow::Result<Patterns> {
    Ok(Patterns {
        rich_structure: regex::Regex::new(r"(?m)(?:^#{1,6}\s+\S|^```|^\|.+\|\s*$)")?,
        list_item: regex::Regex::new(r"(?m)^\s*(?:[-*+]|\d+\.)\s+\S")?,
        question_tool: regex::Regex::new(r"(?i)(?:^|[._:/-])(?:askuserquestion|ask_question)$")?,
        interactive_pause_tool: regex::Regex::new(
            r"(?i)(?:^|[._:/-])(?:askuserquestion|ask_question|agentz_secret_request)$",
        )?,
        // Tools an agent calls to wait or tidy up after it has already answered: t3code's,
        // with agentZ's own tools in place of T3's.
        housekeeping_tool: regex::Regex::new(
            r"(?i)(?:^|[._:/-])(?:agentz_background_wait|taskstop|agentz_thread_organize)$",
        )?,
        interim_narration_start: regex::Regex::new(concat!(
            r"(?i)",
            r"^(?:now )?(?:let me|i(?:['’]ll| will| am|['’]m) (?:now |going to )?(?:check|read|look|inspect|run|search|edit|update|fix|test|verify|start|open|create|write|build|investigate|fetch|pull|push|commit|wait|watch|review|compare|trace|find|grep|scan|query|continue|proceed|try|clean|kill|stop)|i(?:['’]m| am) (?:now |still |currently )?(?:checking|reading|looking|inspecting|running|searching|editing|updating|fixing|testing|verifying|starting|opening|creating|writing|building|investigating|fetching|pulling|pushing|committing|waiting|watching|reviewing|comparing|tracing|finding|grepping|scanning|querying|continuing|proceeding|trying|cleaning|killing|stopping))(?-u:\b)"
        ))?,
        // "Let me" also opens answers and sign-offs, such as "Let me be clear: ..." or "Let me
        // know ...".
        answer_opener: regex::Regex::new(concat!(
            r"(?i)",
            r"^(?:now )?let me\s+(?:just |briefly )?(?:take a (?:moment|second) to )?(?:know|be (?:clear|honest|direct|upfront|explicit)|summarize|explain|clarify|recap|answer|restate|reiterate)(?-u:\b)"
        ))?,
    })
}

const MAX_HOUSEKEEPING_TOOLS: usize = 4;
const MIN_ANSWER_LENGTH: usize = 180;

/// First-person progress notes such as "Let me check" or "I'm running". English only.
pub(super) fn looks_like_interim_narration(text: &str) -> bool {
    let Some(patterns) = PATTERNS.as_ref() else {
        return false;
    };
    let trimmed = text.trim();
    patterns.interim_narration_start.is_match(trimmed) && !patterns.answer_opener.is_match(trimmed)
}

fn length(text: &str) -> usize {
    text.chars().count()
}

fn is_short_interim_narration(patterns: &Patterns, text: &str) -> bool {
    length(text) < 320
        && !text.contains("\n\n")
        && !patterns.rich_structure.is_match(text)
        && !patterns.list_item.is_match(text)
        && looks_like_interim_narration(text)
}

/// A short sign-off with no headings, code, tables, or real list.
fn is_thin_reply(patterns: &Patterns, text: &str) -> bool {
    length(text) <= 260
        && !patterns.rich_structure.is_match(text)
        && patterns.list_item.find_iter(text).count() < 2
}

/// The name a tool call's tool goes by: one of agentZ's own by its name, whatever the agent
/// titled it, and any other by its title, as ACP names no tool.
fn tool_name(tool_call: &ToolCall) -> Cow<'_, str> {
    match tool_calls::own_tool_named_in(tool_call) {
        Some(tool) => Cow::Borrowed(tool.name()),
        None => Cow::Borrowed(tool_call.title.trim()),
    }
}

fn tool_matches(entry: &Reply, pattern: &regex::Regex) -> bool {
    matches!(entry, Reply::Work(tool_call) if pattern.is_match(&tool_name(tool_call)))
}

/// The reply reached by walking back from `index` past reasoning and whatever `skip` accepts.
fn reply_before<'a>(
    entries: &[Reply<'a>],
    index: usize,
    mut skip: impl FnMut(&Reply) -> bool,
) -> Option<(usize, &'a str)> {
    for entry in entries[..index].iter().rev() {
        if matches!(entry, Reply::Reasoning) || skip(entry) {
            continue;
        }
        return match *entry {
            Reply::Agent { index, text } => Some((index, text)),
            _ => None,
        };
    }
    None
}

/// The replies a folded turn keeps in view besides its last one: the reply before an answered
/// question, the reply a steer responded to, the answer a short sign-off followed
/// (`selectRetainedTurnFoldAssistantIds`), and the reply that answered a steer when another
/// came after it ([`steer_answers`]).
pub(super) fn retained_replies(entries: &[Reply]) -> HashSet<usize> {
    let mut retained = steer_answers(entries);
    let Some(patterns) = PATTERNS.as_ref() else {
        return retained;
    };
    for (index, entry) in entries.iter().enumerate() {
        match entry {
            Reply::QuestionAnswer => {
                let reply = reply_before(entries, index, |skipped| {
                    tool_matches(skipped, &patterns.question_tool)
                });
                retained.extend(reply.map(|(reply, _)| reply));
            }
            Reply::Steer => {
                let mut crossed_pause = false;
                let reply = reply_before(entries, index, |skipped| {
                    let pause = matches!(skipped, Reply::InteractivePause | Reply::QuestionAnswer)
                        || tool_matches(skipped, &patterns.interactive_pause_tool);
                    crossed_pause |= pause;
                    pause
                });
                let Some((reply, text)) = reply else {
                    continue;
                };
                let text = text.trim();
                if crossed_pause
                    || (length(text) >= 120 && !is_short_interim_narration(patterns, text))
                {
                    retained.insert(reply);
                }
            }
            _ => {}
        }
    }

    let Some((terminal_index, terminal_text)) =
        entries
            .iter()
            .enumerate()
            .rev()
            .find_map(|(position, entry)| match entry {
                Reply::Agent { text, .. } => Some((position, text.trim())),
                _ => None,
            })
    else {
        return retained;
    };
    if !is_thin_reply(patterns, terminal_text) {
        return retained;
    }
    let mut housekeeping_tools = 0;
    let reply = reply_before(entries, terminal_index, |skipped| {
        if let Reply::Agent { text, .. } = skipped {
            return length(text.trim()) < MIN_ANSWER_LENGTH;
        }
        if !tool_matches(skipped, &patterns.housekeeping_tool) {
            return false;
        }
        housekeeping_tools += 1;
        housekeeping_tools <= MAX_HOUSEKEEPING_TOOLS
    });
    if let Some((reply, text)) = reply {
        let text = text.trim();
        if length(text) as f64 >= length(terminal_text) as f64 * 1.5
            && !is_short_interim_narration(patterns, text)
        {
            retained.insert(reply);
        }
    }
    retained
}

/// Replies that answered a steer, the first after it, when another reply followed: t3code's
/// `selectTurnFoldSteerAnswerIds`, except that work may come between the answer and the reply
/// after it, which t3code's doesn't allow, as an agent answers and then works on before it
/// signs off.
fn steer_answers(entries: &[Reply]) -> HashSet<usize> {
    let mut answers = HashSet::default();
    let mut awaiting_reply = false;
    let mut candidate = None;
    for entry in entries {
        match entry {
            Reply::Steer => awaiting_reply = true,
            Reply::Agent { index, .. } => {
                answers.extend(candidate.take());
                if awaiting_reply {
                    candidate = Some(*index);
                    awaiting_reply = false;
                }
            }
            _ => {}
        }
    }
    answers
}
