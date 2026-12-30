//! What the agent streams into the conversation (`session/update`): messages, thoughts, plans,
//! notices, compactions and the images they show, kept as the entries clients see. Tool calls
//! have a module of their own.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{
    Compaction, ContextUsage, Entry, ImageSize, KeyedPlan, PlanContent, PlanItem,
};
use anyhow::Context as _;
use base64::Engine as _;

use crate::AgentThread;
use crate::blocked_actions::BlockedCall;
use crate::instructions::without_instructions;
use crate::modes::chosen_mode;

impl AgentThread {
    /// Keeps an image the agent sent, for a message to link to.
    pub(crate) fn keep_image(&self, mime_type: &str, data: &str) -> Option<AttachmentId> {
        let attachments = self.attachments.as_ref()?;
        match attachments.add_base64(mime_type, data) {
            Ok(id) => Some(id),
            Err(error) => {
                log::error!("failed to keep an image from the agent: {error:#}");
                None
            }
        }
    }

    /// [`Self::keep_image`], with the image's size for its caption.
    pub(crate) fn keep_sized_image(
        &self,
        mime_type: &str,
        data: &str,
    ) -> Option<(AttachmentId, Option<ImageSize>)> {
        let bytes = match base64::engine::general_purpose::STANDARD
            .decode(data)
            .context("decoding the image")
        {
            Ok(bytes) => bytes,
            Err(error) => {
                log::error!("failed to keep an image from the agent: {error:#}");
                return None;
            }
        };
        self.keep_image_bytes(mime_type, &bytes)
    }

    /// Keeps raw image bytes for the thread, with the image's pixel and byte size.
    pub(crate) fn keep_image_bytes(
        &self,
        mime_type: &str,
        bytes: &[u8],
    ) -> Option<(AttachmentId, Option<ImageSize>)> {
        let attachments = self.attachments.as_ref()?;
        match attachments.add(mime_type, bytes) {
            Ok(id) => Some((id, image_size(bytes))),
            Err(error) => {
                log::error!("failed to keep an image from the agent: {error:#}");
                None
            }
        }
    }

    pub fn clear_plan(&mut self) {
        self.view.state.plan.clear();
        self.conversation_revision += 1;
    }

    /// Shows the items of the plan by id the agent changed last that has any, as Zed falls
    /// back to the next most recently changed plan when one is removed.
    fn show_latest_plan(&mut self) {
        let items = self
            .view
            .state
            .plans
            .iter()
            .rev()
            .find_map(|plan| match &plan.content {
                PlanContent::Items(items) if !items.is_empty() => Some(items.clone()),
                _ => None,
            })
            .unwrap_or_default();
        self.show_plan(items);
    }

    pub(crate) fn show_plan(&mut self, items: Vec<PlanItem>) {
        self.view.state.plan = items;
        self.conversation_revision += 1;
        if !self.view.entries.contains(&Entry::Plan) {
            self.push_entry(Entry::Plan);
        }
    }

    pub(crate) fn apply_update(&mut self, update: acp::SessionUpdate) {
        match update {
            acp::SessionUpdate::UserMessageChunk(chunk) => {
                let message_id = chunk_message_id(&chunk);
                let Some(content) = without_instructions(chunk.content) else {
                    return;
                };
                self.append_text(
                    content,
                    message_id,
                    |text| Entry::UserMessage(text),
                    |entry| match entry {
                        Entry::UserMessage(text) => Some(text),
                        _ => None,
                    },
                )
            }
            acp::SessionUpdate::AgentMessageChunk(chunk) => {
                let message_id = chunk_message_id(&chunk);
                self.append_text(
                    chunk.content,
                    message_id,
                    |text| Entry::AgentMessage(text),
                    |entry| match entry {
                        Entry::AgentMessage(text) => Some(text),
                        _ => None,
                    },
                )
            }
            acp::SessionUpdate::AgentThoughtChunk(chunk) => {
                let message_id = chunk_message_id(&chunk);
                self.append_text(
                    chunk.content,
                    message_id,
                    |text| Entry::AgentThought(text),
                    |entry| match entry {
                        Entry::AgentThought(text) => Some(text),
                        _ => None,
                    },
                )
            }
            acp::SessionUpdate::ToolCall(tool_call) => {
                let call = tool_call.tool_call_id.clone();
                self.upsert_tool_call(tool_call);
                self.note_workflow_launch(&call);
            }
            acp::SessionUpdate::ToolCallUpdate(update) => {
                let blocked = BlockedCall::of(&update);
                let call = update.tool_call_id.clone();
                self.apply_tool_call_update(update);
                self.note_workflow_launch(&call);
                if let Some(blocked) = blocked {
                    self.note_blocked_action(blocked);
                }
            }
            acp::SessionUpdate::Plan(plan) => {
                self.show_plan(plan_items(plan.entries));
            }
            acp::SessionUpdate::PlanUpdate(update) => {
                let (id, content) = match update.plan {
                    acp::PlanUpdateContent::Items(plan) => {
                        (plan.plan_id, PlanContent::Items(plan_items(plan.entries)))
                    }
                    acp::PlanUpdateContent::Markdown(plan) => (
                        plan.plan_id,
                        PlanContent::Markdown {
                            content: plan.content,
                            path: plan.path.filter(|path| path.is_absolute()),
                        },
                    ),
                    other => {
                        log::warn!("the agent sent a plan agentZ can't read: {other:?}");
                        return;
                    }
                };
                let id = id.0.to_string();
                let plans = &mut self.view.state.plans;
                plans.retain(|plan| plan.id != id);
                plans.push(KeyedPlan { id, content });
                self.show_latest_plan();
            }
            acp::SessionUpdate::PlanRemoved(removed) => {
                let id = &*removed.plan_id.0;
                let plans = &mut self.view.state.plans;
                let count = plans.len();
                plans.retain(|plan| plan.id != id);
                if plans.len() != count {
                    self.show_latest_plan();
                }
            }
            acp::SessionUpdate::ConfigOptionUpdate(update) => {
                let mode = self.view.mode_name();
                self.view.state.config_options = update.config_options;
                self.mode_confirmed(chosen_mode(&self.view.state.config_options));
                self.model_reported();
                self.mode_option_reported();
                self.note_mode_switch(mode);
                self.remember_choices();
            }
            acp::SessionUpdate::CurrentModeUpdate(update) => {
                let mode = self.view.mode_name();
                let reported = update.current_mode_id.0.to_string();
                if let Some(modes) = &mut self.view.state.modes {
                    modes.current_mode_id = update.current_mode_id;
                }
                self.mode_confirmed(Some(reported.clone()));
                self.agent_mode_reported(Some(reported));
                self.note_mode_switch(mode);
                self.remember_choices();
            }
            acp::SessionUpdate::UsageUpdate(update) => {
                // A window of size 0 is one the agent doesn't know (or, on v2, cleared).
                let usage = (update.size > 0).then_some(ContextUsage {
                    used: update.used,
                    size: update.size,
                });
                if self.view.state.usage != usage {
                    self.view.state.usage = usage;
                    // It's kept with the transcript, to show while the session loads again.
                    self.conversation_revision += 1;
                }
                if update.cost.is_some() {
                    self.view.state.cost = update.cost;
                }
            }
            acp::SessionUpdate::AvailableCommandsUpdate(update) => {
                self.view.state.available_commands = update.available_commands;
            }
            acp::SessionUpdate::SessionInfoUpdate(update) => {
                if let agent_client_protocol::schema::MaybeUndefined::Value(title) = update.title {
                    self.pending_title = Some(title);
                }
            }
            acp::SessionUpdate::Notice(notice) => {
                self.add_notice(notice.severity, notice.title, notice.description);
            }
            acp::SessionUpdate::CompactionUpdate(update) => self.apply_compaction_update(update),
            acp::SessionUpdate::CompactionSummaryChunk(chunk) => {
                self.append_compaction_summary(chunk)
            }
            acp::SessionUpdate::PromptSuggestionsUpdate(update) => {
                self.apply_prompt_suggestions(update)
            }
            _ => {}
        }
    }

    /// Offers the agent's likeliest next prompt, as t3code does one: its text alone, since
    /// accepting it only fills the composer. One that reads as agentZ's notice of ended tasks
    /// only imitates the messages agentZ sends in the user's place (t3code's "Delegated task"
    /// check). It comes right after the turn's result, which may be read after it, so it isn't
    /// turned down while the turn looks unfinished: the next turn's start withdraws it, and
    /// the composer offers it only while the agent is idle.
    fn apply_prompt_suggestions(&mut self, update: acp::PromptSuggestionsUpdate) {
        let text = update.suggestions.into_iter().find_map(|suggestion| {
            let text: String = suggestion
                .prompt
                .iter()
                .filter_map(|block| match block {
                    acp::ContentBlock::Text(text) => Some(text.text.as_str()),
                    _ => None,
                })
                .collect();
            let text = text.trim();
            (!text.is_empty() && !text.starts_with("Delegated task")).then(|| text.to_string())
        });
        self.view.state.prompt_suggestion = text.map(Into::into);
    }

    /// Zed's upsert: the first update places the compaction, later ones patch it. A summary
    /// or error left out stays as it was, and `null` clears it.
    fn apply_compaction_update(&mut self, update: acp::CompactionUpdate) {
        use agent_client_protocol::schema::MaybeUndefined;
        let summary = match update.summary {
            MaybeUndefined::Undefined => None,
            MaybeUndefined::Null => Some(String::new()),
            MaybeUndefined::Value(blocks) => Some(
                blocks
                    .into_iter()
                    .filter_map(|block| self.content_markdown(block))
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            ),
        };
        // The summary the agent goes on from may leave the instructions out.
        if update.status == acp::CompactionStatus::Completed {
            self.forget_instructions();
        }
        let index = self.compaction_index(&update.compaction_id);
        let mut compaction = match index {
            Some(index) => match &self.view.entries[index] {
                Entry::Compaction(compaction) => compaction.clone(),
                _ => return,
            },
            None => Compaction {
                idle: self.is_quiet_work(),
                ..Compaction::new(update.compaction_id)
            },
        };
        compaction.status = update.status;
        if let Some(summary) = summary {
            compaction.summary = summary;
        }
        match update.error {
            MaybeUndefined::Undefined => {}
            MaybeUndefined::Null => compaction.error = None,
            MaybeUndefined::Value(error) => compaction.error = Some(error),
        }
        match index {
            Some(index) => {
                self.view.entries[index] = Entry::Compaction(compaction);
                self.entry_changed(index);
            }
            None => self.push_entry(Entry::Compaction(compaction)),
        }
    }

    /// A piece of a compaction's summary, appended while it runs. An id seen for the first
    /// time starts a compaction there.
    fn append_compaction_summary(&mut self, chunk: acp::CompactionSummaryChunk) {
        let Some(text) = self.content_markdown(chunk.content) else {
            return;
        };
        let Some(index) = self.compaction_index(&chunk.compaction_id) else {
            let mut compaction = Compaction {
                idle: self.is_quiet_work(),
                ..Compaction::new(chunk.compaction_id)
            };
            compaction.summary = text;
            self.push_entry(Entry::Compaction(compaction));
            return;
        };
        if let Entry::Compaction(compaction) = &mut self.view.entries[index]
            && compaction.status == acp::CompactionStatus::InProgress
        {
            compaction.summary.push_str(&text);
            self.entry_changed(index);
        }
    }

    fn compaction_index(&self, id: &acp::CompactionId) -> Option<usize> {
        self.view.entries.iter().rposition(
            |entry| matches!(entry, Entry::Compaction(compaction) if &compaction.id == id),
        )
    }

    /// A stopped turn stops its compaction, as Zed marks it canceled.
    pub(crate) fn cancel_compactions(&mut self) {
        for index in 0..self.view.entries.len() {
            if let Entry::Compaction(compaction) = &mut self.view.entries[index]
                && compaction.status == acp::CompactionStatus::InProgress
            {
                compaction.status = acp::CompactionStatus::Cancelled;
                self.entry_changed(index);
            }
        }
    }

    fn append_text(
        &mut self,
        content: acp::ContentBlock,
        message_id: Option<String>,
        new_entry: impl FnOnce(String) -> Entry,
        existing_text: impl FnOnce(&mut Entry) -> Option<&mut String>,
    ) {
        let Some(text) = self.content_markdown(content) else {
            return;
        };
        let same_message = match (&self.last_chunk_message_id, &message_id) {
            (Some(previous), Some(current)) => previous == current,
            _ => true,
        };
        let continues = !std::mem::take(&mut self.new_message_due) && same_message;
        if let Some(existing) = self
            .view
            .entries
            .last_mut()
            .filter(|_| continues)
            .and_then(existing_text)
        {
            existing.push_str(&text);
            let index = self.view.entries.len() - 1;
            if let Some(id) = message_id {
                self.cursors.record_message_id(index, id.clone());
                self.last_chunk_message_id = Some(id);
            }
            self.entry_changed(index);
        } else {
            let index = self.view.entries.len();
            self.push_entry(new_entry(text));
            if let Some(id) = message_id {
                self.cursors.record_message_id(index, id.clone());
                self.last_chunk_message_id = Some(id);
            }
        }
    }

    pub(crate) fn push_entry(&mut self, entry: Entry) {
        self.last_chunk_message_id = None;
        self.entry_changed(self.view.entries.len());
        if matches!(entry, Entry::UserMessage(_)) {
            self.user_message_revision = self.conversation_revision;
        }
        self.view.entries.push(entry);
    }

    pub(crate) fn entry_changed(&mut self, index: usize) {
        self.conversation_revision += 1;
        self.entries_changed_from = Some(
            self.entries_changed_from
                .map_or(index, |changed_from| changed_from.min(index)),
        );
    }

    /// The first entry that changed since this was last called, if any did.
    pub fn take_entries_changed_from(&mut self) -> Option<usize> {
        self.entries_changed_from.take()
    }
}

/// The streaming message id carried on a chunk: ACP's `messageId` or Devin's
/// `_meta["cognition.ai/streamingMessageId"]` (t3code's `normalizeDevinSessionUpdate`).
fn chunk_message_id(chunk: &acp::ContentChunk) -> Option<String> {
    chunk
        .message_id
        .as_ref()
        .map(|id| id.0.as_ref())
        .or_else(|| {
            chunk
                .meta
                .as_ref()?
                .get("cognition.ai/streamingMessageId")?
                .as_str()
        })
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

fn plan_items(entries: Vec<acp::PlanEntry>) -> Vec<PlanItem> {
    entries
        .into_iter()
        .map(|entry| PlanItem {
            content: entry.content,
            status: entry.status,
        })
        .collect()
}

/// Whether the agent sends `update` only as it works on a prompt, unlike a session's settings
/// (t3code's `ANTIGRAVITY_PROMPT_ACTIVITY`).
pub(crate) fn is_prompt_activity(update: &acp::SessionUpdate) -> bool {
    matches!(
        update,
        acp::SessionUpdate::UserMessageChunk(_)
            | acp::SessionUpdate::AgentMessageChunk(_)
            | acp::SessionUpdate::AgentThoughtChunk(_)
            | acp::SessionUpdate::ToolCall(_)
            | acp::SessionUpdate::ToolCallUpdate(_)
            | acp::SessionUpdate::Plan(_)
            | acp::SessionUpdate::PlanUpdate(_)
    )
}

/// Whether the update is part of the conversation, which a loading session replays, rather
/// than the session's settings or usage.
pub(crate) fn is_conversation_update(update: &acp::SessionUpdate) -> bool {
    matches!(
        update,
        acp::SessionUpdate::UserMessageChunk(_)
            | acp::SessionUpdate::AgentMessageChunk(_)
            | acp::SessionUpdate::AgentThoughtChunk(_)
            | acp::SessionUpdate::ToolCall(_)
            | acp::SessionUpdate::ToolCallUpdate(_)
            | acp::SessionUpdate::Plan(_)
            | acp::SessionUpdate::PlanUpdate(_)
            | acp::SessionUpdate::PlanRemoved(_)
            | acp::SessionUpdate::CompactionUpdate(_)
            | acp::SessionUpdate::CompactionSummaryChunk(_)
    )
}

/// An image's size as it shows, read from its header: a photo's EXIF tag can turn it.
fn image_size(bytes: &[u8]) -> Option<ImageSize> {
    use image::ImageDecoder as _;
    use image::metadata::Orientation;

    let mut decoder = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (mut width, mut height) = decoder.dimensions();
    if matches!(
        decoder.orientation(),
        Ok(Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH)
    ) {
        std::mem::swap(&mut width, &mut height);
    }
    Some(ImageSize {
        width,
        height,
        bytes: bytes.len() as u64,
    })
}
