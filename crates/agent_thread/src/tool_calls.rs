//! Tool calls as the agent reports and updates them: their content, diffs, locations and ends,
//! and cancelling one the agent lets the client cancel.

use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{ConnectionStatus, Entry, FileDiff, ImageSize, PlanItem, ToolCall};

use crate::message_parts::{mention_link, path_name};
use crate::{AgentThread, error_message};

impl AgentThread {
    /// Ends the tool calls the agent left running when its turn was stopped, as Zed marks them
    /// canceled: an agent may never update them again. A subagent's card ends with its
    /// subthread, and what the agent lists as running in the background goes on (Zed's
    /// `mark_foreground_tool_calls_cancelled`).
    pub(crate) fn stop_running_tool_calls(&mut self) {
        let running: Vec<usize> = self
            .view
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                matches!(entry, Entry::ToolCall(tool_call)
                    if tool_call.is_running() && tool_call.subthread.is_none()
                        && !self.runs_in_background(&tool_call.id))
            })
            .map(|(index, _)| index)
            .collect();
        for index in running {
            self.entry_changed(index);
            if let Entry::ToolCall(tool_call) = &mut self.view.entries[index] {
                tool_call.stopped = true;
                note_end(tool_call);
            }
        }
    }

    pub(crate) fn upsert_tool_call(&mut self, tool_call: acp::ToolCall) {
        if self.handle_update_steps(
            &tool_call.tool_call_id,
            Some(&tool_call.title),
            Some(tool_call.kind),
            tool_call.raw_input.as_ref(),
        ) {
            return;
        }
        let mut entry = ToolCall {
            raw_input: tool_call.raw_input.as_ref().and_then(raw_input_text),
            ..ToolCall::new(
                tool_call.tool_call_id,
                tool_call.title,
                tool_call.kind,
                tool_call.status,
            )
        };
        set_locations(&mut entry, tool_call.locations);
        self.tool_content(tool_call.content).apply_to(&mut entry);
        number_diffs(&mut entry);
        let live = self.view.state.status == ConnectionStatus::Ready;
        if let Some(existing) = self.tool_call_mut(&entry.id) {
            entry.started_at = existing.started_at;
            entry.duration = existing.duration;
            entry.subthread = existing.subthread;
            entry.answer = existing.answer.take();
            entry.mode_switch = existing.mode_switch.take();
            entry.stopped = existing.stopped;
            entry.can_cancel = existing.can_cancel;
            note_end(&mut entry);
            *existing = entry;
        } else {
            entry.started_at = live.then(SystemTime::now);
            note_end(&mut entry);
            self.push_entry(Entry::ToolCall(entry));
        }
    }

    pub(crate) fn apply_tool_call_update(&mut self, update: acp::ToolCallUpdate) {
        if self.handle_update_steps(
            &update.tool_call_id,
            update.fields.title.as_deref(),
            update.fields.kind,
            update.fields.raw_input.as_ref(),
        ) {
            return;
        }
        let can_cancel = cancelable(update.meta.as_ref());
        let fields = update.fields;
        // Read before the tool call is borrowed to change, as it keeps the images.
        let content = fields.content.map(|content| self.tool_content(content));
        let Some(existing) = self.tool_call_mut(&update.tool_call_id) else {
            let mut entry = ToolCall {
                raw_input: fields.raw_input.as_ref().and_then(raw_input_text),
                ..ToolCall::new(
                    update.tool_call_id,
                    fields.title.unwrap_or_default(),
                    fields.kind.unwrap_or_default(),
                    fields.status.unwrap_or_default(),
                )
            };
            set_locations(&mut entry, fields.locations.unwrap_or_default());
            if let Some(content) = content {
                content.apply_to(&mut entry);
            }
            entry.can_cancel = can_cancel.unwrap_or(false);
            number_diffs(&mut entry);
            entry.started_at =
                (self.view.state.status == ConnectionStatus::Ready).then(SystemTime::now);
            note_end(&mut entry);
            self.push_entry(Entry::ToolCall(entry));
            return;
        };
        if let Some(title) = fields.title {
            existing.title = title;
        }
        if let Some(kind) = fields.kind {
            existing.kind = kind;
        }
        if let Some(status) = fields.status {
            existing.status = status;
        }
        if let Some(locations) = fields.locations {
            set_locations(existing, locations);
        }
        if let Some(content) = content {
            content.apply_to(existing);
        }
        if let Some(raw_input) = fields.raw_input.as_ref() {
            existing.raw_input = raw_input_text(raw_input);
        }
        if let Some(can_cancel) = can_cancel {
            existing.can_cancel = can_cancel;
        }
        number_diffs(existing);
        note_end(existing);
    }

    /// Asks the agent to cancel a tool call it lets the client cancel ([`ToolCall::can_cancel`]),
    /// as Zed does on ACP v2: background work such as a watcher, without stopping the turn.
    pub fn cancel_tool_call(&mut self, tool_call_id: &acp::ToolCallId) {
        let Some(session) = self.session.as_ref().filter(|_| self.is_v2()) else {
            return;
        };
        let cancelable = self.view.entries.iter().any(|entry| {
            matches!(entry, Entry::ToolCall(tool_call)
                if tool_call.id == *tool_call_id && tool_call.can_cancel && tool_call.is_running())
        });
        if !cancelable {
            return;
        }
        let request = agent_client_protocol::UntypedMessage::new(
            crate::acp_v2::CANCEL_TOOL_CALL,
            serde_json::json!({
                "sessionId": session.session_id,
                "toolCallId": tool_call_id,
            }),
        );
        let response = match request {
            Ok(request) => session.connection.send_request(request).block_task(),
            Err(error) => {
                log::error!("failed to ask the agent to cancel a tool call: {error:?}");
                return;
            }
        };
        self.background_stopping(tool_call_id);
        self.spawn_task(async move {
            if let Err(error) = response.await {
                log::warn!(
                    "the agent didn't cancel the tool call: {}",
                    error_message(&error)
                );
            }
        });
    }

    /// What a tool call shows of its content: text, diffs, terminals, and images, which are
    /// kept for the thread.
    fn tool_content(&self, content: Vec<acp::ToolCallContent>) -> ToolContent {
        let mut tool_content = ToolContent::default();
        for item in content {
            match item {
                acp::ToolCallContent::Content(content) => match content.content {
                    acp::ContentBlock::Text(text) => tool_content.text.push(text.text),
                    acp::ContentBlock::Image(image) => {
                        if let Some((id, size)) =
                            self.keep_sized_image(&image.mime_type, &image.data)
                        {
                            tool_content.images.push(id);
                            tool_content.image_sizes.push(size);
                        }
                    }
                    _ => {}
                },
                acp::ToolCallContent::Diff(diff) => tool_content.diffs.push(FileDiff {
                    path: diff.path,
                    old_text: diff.old_text,
                    new_text: diff.new_text,
                    start_line: None,
                }),
                acp::ToolCallContent::Terminal(terminal) => tool_content
                    .terminals
                    .push(terminal.terminal_id.0.to_string()),
                _ => {}
            }
        }
        tool_content
    }

    /// A replayed or streamed chunk of a message as its entry shows it, mentions as links. The
    /// handoffs a message brought stay hidden.
    pub(crate) fn content_markdown(&self, content: acp::ContentBlock) -> Option<String> {
        match content {
            acp::ContentBlock::Text(text) => Some(text.text),
            acp::ContentBlock::ResourceLink(link) => Some(mention_link(&link.name, &link.uri)),
            acp::ContentBlock::Resource(resource) => {
                let uri = match resource.resource {
                    acp::EmbeddedResourceResource::TextResourceContents(contents) => contents.uri,
                    acp::EmbeddedResourceResource::BlobResourceContents(contents) => contents.uri,
                    _ => return None,
                };
                if uri == "agentz://handoff" {
                    return None;
                }
                let name = url::Url::parse(&uri)
                    .ok()
                    .and_then(|url| url.to_file_path().ok())
                    .map(|path| path_name(&path))
                    .unwrap_or_else(|| uri.rsplit('/').next().unwrap_or(&uri).to_string());
                Some(mention_link(&name, &uri))
            }
            acp::ContentBlock::Image(image) => Some(
                self.keep_image(&image.mime_type, &image.data)
                    .map_or_else(|| "`@Image`".to_string(), |id| id.markdown_link()),
            ),
            _ => None,
        }
    }

    /// The tool call, noted as changed since the caller changes it.
    pub(crate) fn tool_call_mut(&mut self, id: &acp::ToolCallId) -> Option<&mut ToolCall> {
        let index = self.view.entries.iter().rposition(
            |entry| matches!(entry, Entry::ToolCall(tool_call) if &tool_call.id == id),
        )?;
        self.entry_changed(index);
        match &mut self.view.entries[index] {
            Entry::ToolCall(tool_call) => Some(tool_call),
            _ => None,
        }
    }

    /// Handles Antigravity's `update_steps` checklist, which `agy acp` sends as tool calls
    /// rather than ACP `plan` updates (t3code's `makeAntigravityUpdateStepsPlans`). Recognized
    /// calls update the thread's plan and are dropped instead of appearing as tool call entries.
    fn handle_update_steps(
        &mut self,
        id: &acp::ToolCallId,
        title: Option<&str>,
        kind: Option<acp::ToolKind>,
        raw_input: Option<&serde_json::Value>,
    ) -> bool {
        let recognized = title.is_some_and(is_update_steps_title)
            && kind.is_none_or(|kind| matches!(kind, acp::ToolKind::Other | acp::ToolKind::Think));
        if recognized {
            self.step_plan_tool_calls.insert(id.clone());
        } else if !self.step_plan_tool_calls.contains(id) {
            return false;
        }
        if let Some(items) = raw_input.and_then(update_steps_items)
            && (!items.is_empty() || !self.view.state.plan.is_empty())
        {
            self.show_plan(items);
        }
        true
    }
}

/// Whether `title` names Antigravity's `update_steps` tool ("Run update_steps",
/// "Running update_steps", "Run update_steps?", or bare "update_steps").
fn is_update_steps_title(title: &str) -> bool {
    let title = title.trim();
    let name = ["Running ", "Run "]
        .iter()
        .find_map(|prefix| title.strip_prefix(prefix))
        .unwrap_or(title);
    let name = name.strip_suffix('?').unwrap_or(name).trim();
    name == "update_steps"
}

/// Reads Antigravity's `update_steps` input (`{"steps": [{"title", "status"}, ...]}`) as
/// agentZ's plan items. Returns `None` when the input carries no valid step list (for
/// example before arguments arrive, or on a malformed payload) so an existing plan isn't
/// cleared by mistake.
fn update_steps_items(raw_input: &serde_json::Value) -> Option<Vec<PlanItem>> {
    let parsed;
    let object = match raw_input {
        serde_json::Value::Object(object) => object,
        serde_json::Value::String(text) => {
            parsed = serde_json::from_str::<serde_json::Value>(text).ok()?;
            parsed.as_object()?
        }
        _ => return None,
    };
    let steps = object.get("steps")?.as_array()?;
    let items: Vec<PlanItem> = steps
        .iter()
        .filter_map(|step| {
            let step = step.as_object()?;
            let title = step.get("title")?.as_str()?.trim();
            if title.is_empty() {
                return None;
            }
            let status = update_step_status(step.get("status").and_then(serde_json::Value::as_str));
            Some(PlanItem {
                content: title.to_string(),
                status,
            })
        })
        .collect();
    if !steps.is_empty() && items.is_empty() {
        return None;
    }
    Some(items)
}

fn update_step_status(status: Option<&str>) -> acp::PlanEntryStatus {
    match status
        .map(str::trim)
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "in_progress" | "in-progress" => acp::PlanEntryStatus::InProgress,
        "done" | "completed" | "skipped" => acp::PlanEntryStatus::Completed,
        // `acp::PlanEntryStatus` has only pending, in_progress and completed: a failed
        // step isn't running or done, so it stays unchecked.
        _ => acp::PlanEntryStatus::Pending,
    }
}

/// Whether the update says the client can cancel its tool call, which the v2 translation
/// marks in its `_meta` ([`crate::acp_v2::CANCELABLE_META`]); `None` when it doesn't say.
fn cancelable(meta: Option<&acp::Meta>) -> Option<bool> {
    meta?.get(crate::acp_v2::CANCELABLE_META)?.as_bool()
}

pub(crate) fn set_locations(tool_call: &mut ToolCall, locations: Vec<acp::ToolCallLocation>) {
    (tool_call.locations, tool_call.location_lines) = locations
        .into_iter()
        .map(|location| (location.path, location.line))
        .unzip();
}

/// Numbers each diff's lines from where it starts in its file: Claude Agent sends a location
/// for each hunk, in the same order, at the line the hunk starts. A created file starts at its
/// first line.
pub(crate) fn number_diffs(tool_call: &mut ToolCall) {
    let paired = tool_call.diffs.len() == tool_call.locations.len();
    for (index, diff) in tool_call.diffs.iter_mut().enumerate() {
        let located = paired
            .then(|| tool_call.location_lines.get(index).copied().flatten())
            .flatten()
            .filter(|_| tool_call.locations[index] == diff.path);
        diff.start_line = located.or(diff.old_text.is_none().then_some(1));
    }
}

/// Notes how long the tool call ran, once it ended, if it started here.
pub(crate) fn note_end(tool_call: &mut ToolCall) {
    if tool_call.duration.is_none() && !tool_call.is_running() {
        tool_call.duration = tool_call
            .started_at
            .and_then(|started| started.elapsed().ok());
    }
}

/// Formats a tool's raw input the way Zed does: plain values as text, anything else as a
/// pretty-printed JSON code block.
fn raw_input_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::Bool(value) => Some(value.to_string()),
        serde_json::Value::Number(value) => Some(value.to_string()),
        serde_json::Value::String(value) => Some(value.clone()),
        value => {
            let pretty = serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string());
            Some(format!("```json\n{pretty}\n```"))
        }
    }
}

/// A tool call's content, read by [`AgentThread::tool_content`].
#[derive(Default)]
struct ToolContent {
    text: Vec<String>,
    diffs: Vec<FileDiff>,
    terminals: Vec<String>,
    images: Vec<AttachmentId>,
    image_sizes: Vec<Option<ImageSize>>,
}

impl ToolContent {
    /// Replaces the tool call's content, as ACP's updates do.
    fn apply_to(self, tool_call: &mut ToolCall) {
        tool_call.text = self.text;
        tool_call.diffs = self.diffs;
        tool_call.terminals = self.terminals;
        tool_call.images = self.images;
        tool_call.image_sizes = self.image_sizes;
    }
}
