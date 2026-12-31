//! Tool calls as the agent reports and updates them: their content, diffs, locations and ends,
//! and cancelling one the agent lets the client cancel.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{
    ConnectionStatus, Entry, FileDiff, ImageSize, PlanItem, ToolAnswer, ToolCall, ToolLink,
    TurnOutcome,
};

use crate::message_parts::{mention_link, path_name};
use crate::secret_requests::{hide_secret_values, is_request_secret};
use crate::{AgentThread, MessageKind};

mod sent;

pub(crate) use sent::tool_name;

/// Maximum tail of `rawOutput` text kept on a tool call so huge outputs stay bounded
/// (mirrors t3code's `boundToolCallRawOutput`).
const RAW_OUTPUT_TEXT_LIMIT: usize = 256 * 1024;
/// Maximum local image file size read for a completed `Read` call that omitted `Image` content.
const READ_IMAGE_MAX_BYTES: u64 = 20 * 1024 * 1024;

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

    /// Ends the turn's own tool calls the agent never said it started, as one it shows only to
    /// ask for permission and says nothing more of: its row would count on for ever under the
    /// finished turn. One it did start may go on past the turn, and what it says of any of them
    /// later still holds.
    pub(crate) fn end_pending_tool_calls(&mut self, outcome: TurnOutcome) {
        let start = self.view.state.turn_started_entries;
        let pending: Vec<usize> = self
            .view
            .entries
            .iter()
            .enumerate()
            .skip(start)
            .filter(|(_, entry)| {
                matches!(entry, Entry::ToolCall(tool_call)
                    if tool_call.status == acp::ToolCallStatus::Pending
                        && !tool_call.stopped
                        && tool_call.subthread.is_none()
                        && !self.runs_in_background(&tool_call.id))
            })
            .map(|(index, _)| index)
            .collect();
        for index in pending {
            self.entry_changed(index);
            if let Entry::ToolCall(tool_call) = &mut self.view.entries[index] {
                // With no duration: how long it took isn't known.
                if tool_call.answer.as_ref().is_some_and(ToolAnswer::is_denied) {
                    tool_call.status = acp::ToolCallStatus::Failed;
                } else if matches!(outcome, TurnOutcome::Stopped | TurnOutcome::Failed) {
                    tool_call.stopped = true;
                } else {
                    tool_call.status = acp::ToolCallStatus::Completed;
                }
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
        let is_request_secret = || {
            is_request_secret(
                self.find_tool_call(&tool_call.tool_call_id),
                Some(&tool_call.title),
                tool_call.meta.as_ref(),
                tool_call.raw_input.as_ref(),
            )
        };
        let message = sent::sent_json("tool_call", &tool_call, &is_request_secret);
        let raw_input = tool_call
            .raw_input
            .as_ref()
            .and_then(|input| raw_input_text(input, &is_request_secret));
        let title = normalized_title(tool_call.title, tool_call.meta.as_ref());
        let mut entry = ToolCall {
            raw_input,
            ..ToolCall::new(
                tool_call.tool_call_id,
                title,
                tool_call.kind,
                tool_call.status,
            )
        };
        set_locations(&mut entry, tool_call.locations);
        self.tool_content(tool_call.content).apply_to(&mut entry);
        apply_raw_output(&mut entry, tool_call.raw_output.as_ref());
        sent::read_meta(
            &mut entry,
            tool_call.meta.as_ref(),
            tool_call.raw_output.as_ref(),
        );
        self.attach_read_image(&mut entry, tool_call.raw_input.as_ref());
        number_diffs(&mut entry);
        let empty_raw_input = tool_call.raw_input.as_ref().is_some_and(is_empty_object);
        let live = self.view.state.status == ConnectionStatus::Ready;
        if let Some(existing) = self.tool_call_mut(&entry.id) {
            if (entry.raw_input.is_none() || empty_raw_input) && existing.raw_input.is_some() {
                entry.raw_input = existing.raw_input.take();
            }
            if is_generic_title(&entry.title) && !existing.title.is_empty() {
                entry.title = std::mem::take(&mut existing.title);
            }
            if entry.images.is_empty() && !existing.images.is_empty() {
                entry.images = std::mem::take(&mut existing.images);
                entry.image_sizes = std::mem::take(&mut existing.image_sizes);
            }
            entry.started_at = existing.started_at;
            entry.duration = existing.duration;
            entry.subthread = existing.subthread;
            entry.answer = existing.answer.take();
            entry.mode_switch = existing.mode_switch.take();
            entry.stopped = existing.stopped;
            entry.can_cancel = existing.can_cancel;
            entry.tool_name = entry.tool_name.or(existing.tool_name.take());
            entry.folder = entry.folder.or(existing.folder.take());
            entry.exit_code = entry.exit_code.or(existing.exit_code);
            entry.task_id = existing.task_id.take().or(entry.task_id);
            entry.sent = std::mem::take(&mut existing.sent);
            sent::keep_sent(&mut entry, message);
            note_end(&mut entry);
            *existing = entry;
        } else {
            entry.started_at = live.then(SystemTime::now);
            sent::keep_sent(&mut entry, message);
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
        let meta_title = inference_tool_name(update.meta.as_ref()).map(str::to_string);
        let is_request_secret = || {
            is_request_secret(
                self.find_tool_call(&update.tool_call_id),
                update.fields.title.as_deref(),
                update.meta.as_ref(),
                update.fields.raw_input.as_ref(),
            )
        };
        let message = sent::sent_json("tool_call_update", &update, &is_request_secret);
        let raw_input = update
            .fields
            .raw_input
            .as_ref()
            .and_then(|input| raw_input_text(input, &is_request_secret));
        let meta = update.meta;
        let fields = update.fields;
        // Read before the tool call is borrowed to change, as it keeps the images.
        let content = fields.content.map(|content| self.tool_content(content));
        let raw_output = fields.raw_output;
        let raw_input_value = fields.raw_input;
        let Some(existing) = self.tool_call_mut(&update.tool_call_id) else {
            let title = normalized_title(fields.title.unwrap_or_default(), meta.as_ref());
            let mut entry = ToolCall {
                raw_input,
                ..ToolCall::new(
                    update.tool_call_id,
                    title,
                    fields.kind.unwrap_or_default(),
                    fields.status.unwrap_or_default(),
                )
            };
            set_locations(&mut entry, fields.locations.unwrap_or_default());
            if let Some(content) = content {
                content.apply_to(&mut entry);
            }
            apply_raw_output(&mut entry, raw_output.as_ref());
            sent::read_meta(&mut entry, meta.as_ref(), raw_output.as_ref());
            sent::keep_sent(&mut entry, message);
            self.attach_read_image(&mut entry, raw_input_value.as_ref());
            entry.can_cancel = can_cancel.unwrap_or(false);
            number_diffs(&mut entry);
            entry.started_at =
                (self.view.state.status == ConnectionStatus::Ready).then(SystemTime::now);
            note_end(&mut entry);
            self.push_entry(Entry::ToolCall(entry));
            return;
        };
        if let Some(title) = fields.title {
            let title = if is_generic_title(&title) {
                meta_title.clone().unwrap_or(title)
            } else {
                title
            };
            if !is_generic_title(&title) || existing.title.is_empty() {
                existing.title = title;
            }
        } else if is_generic_title(&existing.title)
            && let Some(name) = meta_title
        {
            existing.title = name;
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
        // Keep earlier non-empty raw_input when a follow-up update sends `{}` (t3code's
        // `mergeToolActivityData`).
        if let Some(value) = raw_input_value.as_ref()
            && !(is_empty_object(value) && existing.raw_input.is_some())
        {
            existing.raw_input = raw_input;
        }
        apply_raw_output(existing, raw_output.as_ref());
        sent::read_meta(existing, meta.as_ref(), raw_output.as_ref());
        sent::keep_sent(existing, message);
        if let Some(can_cancel) = can_cancel {
            existing.can_cancel = can_cancel;
        }
        number_diffs(existing);
        note_end(existing);
        let needs_image = existing.kind == acp::ToolKind::Read
            && existing.status == acp::ToolCallStatus::Completed
            && existing.images.is_empty();
        let read_image = if needs_image {
            let path = read_image_path(existing, raw_input_value.as_ref());
            path.and_then(|path| self.load_read_image(&path))
        } else {
            None
        };
        if let Some((id, size)) = read_image
            && let Some(existing) = self.tool_call_mut(&update.tool_call_id)
        {
            existing.images.push(id);
            existing.image_sizes.push(size);
            strip_dimension_stub(existing);
        }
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
        let tool_call = tool_call_id.clone();
        self.spawn(async move {
            MessageKind::ToolCallCancelled {
                tool_call,
                result: response.await.map(|_| ()),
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
                        // Where Codex saved a picture it made.
                        if let Some(uri) = image.uri.filter(|uri| Path::new(uri).is_absolute()) {
                            tool_content.links.push(ToolLink {
                                name: path_name(Path::new(&uri)),
                                uri,
                            });
                        }
                    }
                    // Devin's preview of a command (`tool://preview`) is the command again.
                    acp::ContentBlock::ResourceLink(link) if !link.uri.starts_with("tool://") => {
                        tool_content.links.push(ToolLink {
                            name: link.title.clone().unwrap_or(link.name),
                            uri: link.uri,
                        });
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

    /// Attaches the local image file when a completed `Read` call omitted an `Image` block,
    /// as Devin does (it sends only the dimensions as text and the path in `locations`/input;
    /// mirrors t3code's `viewedImagePreviewPath`).
    fn attach_read_image(&self, tool_call: &mut ToolCall, raw_input: Option<&serde_json::Value>) {
        if tool_call.kind != acp::ToolKind::Read
            || tool_call.status != acp::ToolCallStatus::Completed
            || !tool_call.images.is_empty()
        {
            return;
        }
        let Some(path) = read_image_path(tool_call, raw_input) else {
            return;
        };
        if let Some((id, size)) = self.load_read_image(&path) {
            tool_call.images.push(id);
            tool_call.image_sizes.push(size);
            strip_dimension_stub(tool_call);
        }
    }

    fn load_read_image(&self, path: &Path) -> Option<(AttachmentId, Option<ImageSize>)> {
        let mime = image_mime_for_path(path)?;
        let metadata = std::fs::metadata(path).ok()?;
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > READ_IMAGE_MAX_BYTES {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        self.keep_image_bytes(mime, &bytes)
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
fn raw_input_text(
    value: &serde_json::Value,
    is_request_secret: &dyn Fn() -> bool,
) -> Option<String> {
    // A secret passed to `agentz_secret_request` is never kept (design/secrets topic 8 A).
    let hidden = hide_secret_values(value, is_request_secret);
    let value = hidden.as_ref().unwrap_or(value);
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

fn is_empty_object(value: &serde_json::Value) -> bool {
    matches!(value, serde_json::Value::Object(map) if map.is_empty())
}

fn is_generic_title(title: &str) -> bool {
    let trimmed = title.trim();
    trimmed.is_empty() || trimmed == "Tool"
}

/// Devin's `_meta["cognition.ai/inferenceToolName"]`, which replaces empty or `"Tool"` titles
/// (t3code's `normalizeDevinToolCall`).
fn inference_tool_name(meta: Option<&acp::Meta>) -> Option<&str> {
    meta?
        .get("cognition.ai/inferenceToolName")?
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

fn normalized_title(title: String, meta: Option<&acp::Meta>) -> String {
    if is_generic_title(&title)
        && let Some(name) = inference_tool_name(meta)
    {
        return name.to_string();
    }
    title
}

/// Fills `tool_call.text` from ACP `rawOutput` when the agent sent no `content` output (e.g.
/// Devin's `grep` / `get_output` calls) or only a line-count stub while `rawOutput` has richer
/// text.
fn apply_raw_output(tool_call: &mut ToolCall, raw_output: Option<&serde_json::Value>) {
    let Some(raw_output) = raw_output else {
        return;
    };
    if !tool_call.diffs.is_empty()
        || !tool_call.terminals.is_empty()
        || !tool_call.images.is_empty()
    {
        return;
    }
    let replaceable_text = tool_call.text.is_empty()
        || (tool_call.text.len() == 1 && is_line_count_stub(&tool_call.text[0]));
    if !replaceable_text {
        return;
    }
    let Some(mut text) = raw_output_text(raw_output) else {
        return;
    };
    if tool_call.text.len() == 1 && tool_call.text[0].trim() == text.trim() {
        return;
    }
    keep_end(&mut text, RAW_OUTPUT_TEXT_LIMIT);
    // Kept as long as the thread, so without the room of what was cut.
    text.shrink_to_fit();
    tool_call.text = vec![text];
}

/// Extracts readable text from an ACP `rawOutput` payload (t3code's `textFromUnknown`),
/// falling back to pretty-printed JSON for non-empty structured results.
fn raw_output_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => (!text.trim().is_empty()).then(|| text.clone()),
        serde_json::Value::Array(items) => {
            let parts: Vec<String> = items.iter().filter_map(raw_output_text).collect();
            (!parts.is_empty()).then(|| parts.join("\n"))
        }
        serde_json::Value::Object(map) => {
            if map.is_empty() {
                return None;
            }
            for key in [
                "output_for_prompt",
                "stdout",
                "stderr",
                "output",
                "combinedOutput",
                "combined_output",
                "content",
                "text",
                "message",
            ] {
                if let Some(value) = map.get(key)
                    && let Some(text) = raw_output_text(value)
                {
                    if key == "stdout"
                        && let Some(stderr) = map.get("stderr").and_then(raw_output_text)
                    {
                        return Some(if text.ends_with('\n') {
                            format!("{text}{stderr}")
                        } else {
                            format!("{text}\n{stderr}")
                        });
                    }
                    return Some(text);
                }
            }
            for key in ["Result", "result"] {
                if let Some(value) = map.get(key)
                    && let Some(text) = raw_output_text(value)
                {
                    return Some(text);
                }
            }
            serde_json::to_string_pretty(value).ok()
        }
        serde_json::Value::Bool(value) => Some(value.to_string()),
        serde_json::Value::Number(value) => Some(value.to_string()),
    }
}

/// Cuts the start off a text longer than `limit` bytes, at a character's boundary.
pub(crate) fn keep_end(text: &mut String, limit: usize) {
    if text.len() <= limit {
        return;
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text.drain(..start);
}

/// Whether `text` is a bare line-count stub like Devin's `"140 lines"` or `"261 lines (truncated)"`.
fn is_line_count_stub(text: &str) -> bool {
    let trimmed = text.trim();
    let Some((count, rest)) = trimmed.split_once(' ') else {
        return false;
    };
    !count.is_empty()
        && count.bytes().all(|byte| byte.is_ascii_digit())
        && (rest == "line"
            || rest == "lines"
            || rest.starts_with("line ")
            || rest.starts_with("lines "))
}

/// Whether `text` is a bare pixel-dimension stub like Devin's `"1406x594"` or `"1406×594"`.
fn is_dimension_stub(text: &str) -> bool {
    let trimmed = text.trim();
    let Some((width, height)) = trimmed.split_once('x').or_else(|| trimmed.split_once('×')) else {
        return false;
    };
    !width.is_empty()
        && !height.is_empty()
        && width.trim().bytes().all(|byte| byte.is_ascii_digit())
        && height.trim().bytes().all(|byte| byte.is_ascii_digit())
}

fn strip_dimension_stub(tool_call: &mut ToolCall) {
    if tool_call.text.len() == 1 && is_dimension_stub(&tool_call.text[0]) {
        tool_call.text.clear();
    }
}

fn read_image_path(tool_call: &ToolCall, raw_input: Option<&serde_json::Value>) -> Option<PathBuf> {
    if let Some(location) = tool_call.locations.first()
        && image_mime_for_path(location).is_some()
    {
        return Some(location.clone());
    }
    let path_in_object = |object: &serde_json::Map<String, serde_json::Value>| {
        [
            "file_path",
            "filePath",
            "path",
            "AbsolutePath",
            "absolute_path",
        ]
        .iter()
        .find_map(|key| object.get(*key)?.as_str())
        .map(PathBuf::from)
        .filter(|path| image_mime_for_path(path).is_some())
    };
    if let Some(serde_json::Value::Object(map)) = raw_input
        && let Some(path) = path_in_object(map)
    {
        return Some(path);
    }
    let raw = tool_call.raw_input.as_deref()?;
    let trimmed = raw.trim();
    let json_text = match trimmed.strip_prefix("```") {
        Some(fenced) => {
            let (_, body) = fenced.split_once('\n')?;
            body.trim_end().trim_end_matches('`')
        }
        None => trimmed,
    };
    let serde_json::Value::Object(map) =
        serde_json::from_str::<serde_json::Value>(json_text).ok()?
    else {
        return None;
    };
    path_in_object(&map)
}

fn image_mime_for_path(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "bmp" => Some("image/bmp"),
        _ => None,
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
    links: Vec<ToolLink>,
}

impl ToolContent {
    /// Replaces the tool call's content, as ACP's updates do.
    fn apply_to(self, tool_call: &mut ToolCall) {
        tool_call.text = self.text;
        tool_call.diffs = self.diffs;
        tool_call.terminals = self.terminals;
        tool_call.images = self.images;
        tool_call.image_sizes = self.image_sizes;
        tool_call.links = self.links;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_output_keeps_stderr_alongside_stdout() {
        assert_eq!(
            raw_output_text(&serde_json::json!({"stdout": "out", "stderr": "err"})).as_deref(),
            Some("out\nerr")
        );
        assert_eq!(
            raw_output_text(&serde_json::json!({"stdout": "out\n", "stderr": "err\n"})).as_deref(),
            Some("out\nerr\n")
        );
        assert_eq!(
            raw_output_text(&serde_json::json!({"stdout": "out", "stderr": ""})).as_deref(),
            Some("out")
        );
        assert_eq!(
            raw_output_text(&serde_json::json!({"stdout": "", "stderr": "err"})).as_deref(),
            Some("err")
        );
    }
}
