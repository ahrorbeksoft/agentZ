//! The instructions a session's prompts bring, as t3code's `t3AcpPromptWithInstructions`
//! brings them, since ACP has no system prompt: wrapped around the session's first prompt
//! (`<agentz_instructions>…</agentz_instructions><user_request>…</user_request>`), and again
//! once a compaction may have dropped them, in a new session, or when they change. Only the
//! agent sees them: the conversation shows the message as the user typed it, and what the
//! agent replays of them is dropped ([`without_instructions`]).

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::is_slash_command;
use serde::{Deserialize, Serialize};

use crate::AgentThread;
use crate::message_parts::MessagePart;

const INSTRUCTIONS_START: &str = "<agentz_instructions>\n";
const INSTRUCTIONS_END: &str = "\n</agentz_instructions>\n\n<user_request>\n";
const REQUEST_END: &str = "\n</user_request>";

/// The instructions the agent has in a session, kept with the thread's transcript so a session
/// loaded after a restart isn't told them again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveredInstructions {
    pub session: String,
    pub text: String,
}

impl AgentThread {
    /// What the thread's sessions are told with their first prompt: how to use agentZ's
    /// tools, for an agent that has them. A change goes with the next prompt.
    pub fn set_instructions(&mut self, instructions: Option<String>) {
        self.instructions = instructions;
    }

    /// Wraps the prompt in the instructions when the session doesn't have them yet. A slash
    /// command must stay at the start of the prompt for the agent to run it, so it goes as
    /// typed, and the next prompt brings them.
    pub(crate) fn wrap_in_instructions(
        &mut self,
        parts: &[MessagePart],
        prompt: &mut Vec<acp::ContentBlock>,
    ) {
        let (Some(instructions), Some(session)) = (&self.instructions, &self.session) else {
            return;
        };
        let is_slash_command = matches!(
            parts.first(),
            Some(MessagePart::Text(text)) if is_slash_command(text.trim_start())
        );
        let session = session.session_id.0.to_string();
        if is_slash_command
            || self
                .instructions_delivered
                .as_ref()
                .is_some_and(|delivered| {
                    delivered.session == session && &delivered.text == instructions
                })
        {
            return;
        }
        prompt.insert(
            0,
            acp::ContentBlock::Text(acp::TextContent::new(format!(
                "{INSTRUCTIONS_START}{instructions}{INSTRUCTIONS_END}"
            ))),
        );
        prompt.push(acp::ContentBlock::Text(acp::TextContent::new(REQUEST_END)));
        self.instructions_delivered = Some(DeliveredInstructions {
            session,
            text: instructions.clone(),
        });
        self.conversation_revision += 1;
    }

    /// The agent may no longer have the instructions: its context was compacted, or the
    /// prompt that brought them failed. The next prompt brings them again.
    pub(crate) fn forget_instructions(&mut self) {
        if self.instructions_delivered.take().is_some() {
            self.conversation_revision += 1;
        }
    }
}

/// A piece of a message the agent replays, without the instructions it was wrapped in, or
/// `None` when it was nothing else. Agents replay a prompt's blocks one at a time, or as one.
pub(crate) fn without_instructions(content: acp::ContentBlock) -> Option<acp::ContentBlock> {
    let acp::ContentBlock::Text(mut text) = content else {
        return Some(content);
    };
    if text.text == REQUEST_END {
        return None;
    }
    let Some(wrapped) = text.text.strip_prefix(INSTRUCTIONS_START) else {
        return Some(acp::ContentBlock::Text(text));
    };
    let request = wrapped
        .split_once(INSTRUCTIONS_END)
        .map_or("", |(_, request)| request);
    let request = request.strip_suffix(REQUEST_END).unwrap_or(request);
    if request.is_empty() {
        return None;
    }
    text.text = request.to_string();
    Some(acp::ContentBlock::Text(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> acp::ContentBlock {
        acp::ContentBlock::Text(acp::TextContent::new(text))
    }

    /// Replayed one block at a time or all in one, the message is the user's alone.
    #[test]
    fn replays_drop_the_instructions() {
        let start = format!("{INSTRUCTIONS_START}Use agentz_subthread_start.{INSTRUCTIONS_END}");
        assert_eq!(without_instructions(text(&start)), None);
        assert_eq!(without_instructions(text(REQUEST_END)), None);
        assert_eq!(
            without_instructions(text(&format!("{start}hello{REQUEST_END}"))),
            Some(text("hello"))
        );
        assert_eq!(without_instructions(text("hello")), Some(text("hello")));
    }

    /// Only a command's name counts: a path has a second slash.
    #[test]
    fn slash_commands_are_names_without_a_second_slash() {
        assert!(is_slash_command("/compact"));
        assert!(is_slash_command("/review\nthe diff"));
        assert!(!is_slash_command("/Users/me/foo.rs fix this"));
        assert!(!is_slash_command("/tmp/build.log shows a failure."));
        assert!(!is_slash_command("/ alone"));
        assert!(!is_slash_command("/"));
        assert!(!is_slash_command("fix /compact"));
    }
}
