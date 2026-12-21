//! Up and Down at the composer's edges: in an empty composer Up edits the last queued message
//! (Zed's), and otherwise steps back through the thread's sent prompts, their mentions as chips
//! again, which Down steps forward through, back to the draft (t3code's prompt history).

use agentz_protocol::PromptPart;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{Entry, trim_message_text, without_handoff};
use gpui::{App, Context, SharedString, Window};
use projects::ThreadId;

use super::AgentView;

/// Where Up has taken the composer among the thread's prompts.
pub(super) struct PromptHistoryPosition {
    /// The prompt shown, by its place among [`AgentView::sent_prompts`], oldest first.
    index: usize,
    /// How many prompts there were then: older ones fetched since come before it.
    count: usize,
    /// The composer's text as the prompt left it: once it's edited, Up and Down are the
    /// text's own again.
    recalled: SharedString,
    /// What the composer had before the first Up, which Down past the newest prompt brings
    /// back.
    draft: Vec<PromptPart>,
}

impl AgentView {
    /// Up from the composer's first row. In an empty composer, the last queued message comes
    /// back to edit, as Zed's `handle_message_editor_move_up`; otherwise, from the very start
    /// of the text or from a prompt Up brought, the prompt before. Elsewhere Up moves the
    /// cursor.
    pub(super) fn recall_previous_prompt(
        &mut self,
        _: &text_input::Up,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.recalls_prompts(cx) || !self.composer.read(cx).cursor_on_first_row() {
            return;
        }
        let composer = self.composer.read(cx);
        if composer.text().is_empty()
            && let Some(last) = self.thread.read(cx).state.queued_messages.last()
        {
            let id = last.id;
            cx.stop_propagation();
            self.edit_queued_message(id, window, cx);
            return;
        }
        let browsing = self.browsed_prompt(cx);
        let index = match browsing {
            Some(index) => index.checked_sub(1),
            // Up from inside the text moves the cursor to its start first.
            None if composer.cursor_offset() == 0 => self.sent_prompts(cx).len().checked_sub(1),
            None => None,
        };
        let Some(index) = index else {
            return;
        };
        let draft = match self.prompt_history.take() {
            Some(position) if browsing.is_some() => position.draft,
            _ => self.composer_prompt(cx),
        };
        cx.stop_propagation();
        self.show_sent_prompt(index, draft, cx);
    }

    /// Down from the last row of a prompt Up brought: the next prompt, or past the newest, the
    /// draft Up started from.
    pub(super) fn recall_next_prompt(
        &mut self,
        _: &text_input::Down,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.recalls_prompts(cx) || !self.composer.read(cx).cursor_on_last_row() {
            return;
        }
        let Some(index) = self.browsed_prompt(cx) else {
            return;
        };
        let Some(position) = self.prompt_history.take() else {
            return;
        };
        cx.stop_propagation();
        if index + 1 < self.sent_prompts(cx).len() {
            self.show_sent_prompt(index + 1, position.draft, cx);
        } else {
            self.restore_prompt(&position.draft, cx);
            cx.notify();
        }
    }

    /// Whether Up and Down can be the history's: never while a menu is open for the composer,
    /// whose rows they move through, nor while chips are still being made or marked up, which
    /// putting a prompt in their place would lose.
    fn recalls_prompts(&self, cx: &App) -> bool {
        !self.is_archived
            && self.mention_query.is_none()
            && self.matching_commands(cx).is_empty()
            && self.uploads.is_empty()
            && self.marked_chips.is_empty()
    }

    /// The prompt Up brought, while the composer still shows it as it came.
    fn browsed_prompt(&self, cx: &App) -> Option<usize> {
        let position = self
            .prompt_history
            .as_ref()
            .filter(|position| position.recalled == *self.composer.read(cx).text())?;
        let fetched_since = self.sent_prompts(cx).len().saturating_sub(position.count);
        Some(position.index + fetched_since)
    }

    fn show_sent_prompt(&mut self, index: usize, draft: Vec<PromptPart>, cx: &mut Context<Self>) {
        let Some(prompt) = self.sent_prompts(cx).into_iter().nth(index) else {
            return;
        };
        self.restore_prompt(&prompt, cx);
        let recalled = self.composer.read(cx).text().clone();
        // A prompt that was a command doesn't open the command menu, whose keys Up and Down
        // would become.
        self.command_menu_dismissed_for = Some(recalled.clone());
        let count = self.sent_prompts(cx).len();
        // Near the oldest prompt held, the older ones are fetched.
        if index < 2 {
            self.thread.update(cx, |thread, cx| thread.load_older(cx));
        }
        self.prompt_history = Some(PromptHistoryPosition {
            index,
            count,
            recalled,
            draft,
        });
        cx.notify();
    }

    /// What the user sent in this thread, oldest first, as the composer holds a message: not
    /// another agent's or the CLI's messages, nor a subthread's task, and a prompt sent again
    /// right after itself once (t3code's `buildComposerPromptHistoryEntries`).
    pub(super) fn sent_prompts(&self, cx: &App) -> Vec<Vec<PromptPart>> {
        let mut prompts: Vec<Vec<PromptPart>> = Vec::new();
        for (index, entry) in self.thread.read(cx).entries().iter().enumerate() {
            let Entry::UserMessage(message) = entry else {
                continue;
            };
            if self.message_sender(index, cx).is_some() {
                continue;
            }
            let prompt = sent_prompt(without_handoff(message));
            if prompt.is_empty() || prompts.last() == Some(&prompt) {
                continue;
            }
            prompts.push(prompt);
        }
        prompts
    }
}

/// A sent message's text as its parts again: each mention Zed's way, `[@name](uri)`, as the
/// file, folder, thread or image it was. A thread of another machine went as its
/// conversation, which the message doesn't hold, so it comes back as its name.
pub(super) fn sent_prompt(message: &str) -> Vec<PromptPart> {
    let mut parts = Vec::new();
    let mut text = String::new();
    // Its first line keeps its indentation (t3code's `trimMessageText`).
    let mut rest = trim_message_text(message);
    while let Some(start) = rest.find("[@") {
        let after = &rest[start + 2..];
        let Some((name, uri)) = after.split_once("](").and_then(|(name, after_name)| {
            let end = after_name.find(')')?;
            Some((name, &after_name[..end]))
        }) else {
            break;
        };
        text.push_str(&rest[..start]);
        rest = &after[name.len() + 2 + uri.len() + 1..];
        match mentioned_part(uri) {
            Some(part) => {
                if !text.is_empty() {
                    parts.push(PromptPart::Text(std::mem::take(&mut text)));
                }
                parts.push(part);
            }
            None => {
                text.push('@');
                text.push_str(name);
            }
        }
    }
    text.push_str(rest);
    if !text.is_empty() {
        parts.push(PromptPart::Text(text));
    }
    parts
}

fn mentioned_part(uri: &str) -> Option<PromptPart> {
    if let Some(id) = AttachmentId::from_uri(uri) {
        return Some(PromptPart::Image(id));
    }
    if let Some(id) = uri.strip_prefix("agentz://thread/") {
        return id.parse().ok().map(|id| PromptPart::Thread(ThreadId(id)));
    }
    if let Some((name, path)) = agentz_protocol::parse_secret_uri(uri) {
        return Some(PromptPart::Secret { name, path });
    }
    let path = crate::file_urls::to_path(&url::Url::parse(uri).ok()?)?;
    Some(PromptPart::Path(path))
}
