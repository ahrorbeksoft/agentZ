//! What a subthread's rows show wherever they are (the parent's card, the panel's tree and the
//! side panel's header; `design/composer-subthreads`, topics 6 to 8): its agent's logo with a
//! dot while it runs, its latest line or its result, how long it ran, and where a click opens it.

use std::time::{Duration, SystemTime};

use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::Entry;
use gpui::{App, ClickEvent, Entity, px};
use projects::{TaskEnd, ThreadId};
use ui::prelude::*;

use crate::agent_icons::agent_logo_or;
use crate::app_settings::{AppSettingsStore, SubthreadOpenTarget};
use crate::machines::Machines;
use crate::markdown_text::markdown_text;
use crate::server_client::ServerClient;

/// The latest line of a subthread at work, t3code's `subagentCardPreview` of its progress:
/// the last line of its agent's latest message, or the title of the step it's on, whichever
/// came last. Its prompt and its thoughts don't count.
pub(crate) fn latest_line(entries: &[Entry]) -> Option<SharedString> {
    entries.iter().rev().find_map(|entry| match entry {
        Entry::AgentMessage(text) => last_line(&markdown_text(text)),
        Entry::ToolCall(tool_call) => {
            let title = one_line(&tool_call.title);
            (!title.is_empty()).then(|| title.into())
        }
        _ => None,
    })
}

/// A finished subthread's line, t3code's `subagentCardDetail` of its result: the first line
/// of its summary.
pub(crate) fn result_line(task: &projects::Task) -> Option<SharedString> {
    let summary = task.outcome.as_ref()?.summary.as_deref()?;
    markdown_text(summary)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| SharedString::from(line.to_string()))
}

fn last_line(text: &str) -> Option<SharedString> {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(|line| SharedString::from(line.to_string()))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How long a subthread has worked, or worked in all once it ended, from when it started (after
/// its wait in the queue).
pub(crate) fn subthread_ran(thread: &projects::Thread, now: SystemTime) -> Option<Duration> {
    let task = thread.task.as_ref()?;
    let until = task
        .outcome
        .as_ref()
        .map_or(now, |outcome| outcome.ended_at);
    let ran = until
        .duration_since(task.started_at(thread.created_at)?)
        .ok()?;
    Some(ran.max(Duration::from_secs(1)))
}

/// Whether a subthread is at work: delegated and neither queued nor ended.
pub(crate) fn is_running(task: &projects::Task) -> bool {
    task.outcome.is_none() && !task.is_queued()
}

/// Whether it failed, for its time's color.
pub(crate) fn has_failed(task: &projects::Task) -> bool {
    task.outcome
        .as_ref()
        .is_some_and(|outcome| outcome.end == TaskEnd::Failed)
}

/// The thread's agent's logo, in its own color where agentZ ships one (the agent's, not the
/// account's: these rows show which agent runs the work).
pub(crate) fn thread_agent_icon(thread: &projects::Thread, cx: &App) -> Icon {
    match thread.agent_id.as_ref() {
        Some(agent_id) => agent_logo_or(
            &AgentId::new(agent_id.clone()),
            IconName::Bot,
            Color::Muted,
            cx,
        ),
        None => Icon::new(IconName::Bot).color(Color::Muted),
    }
}

/// t3code's subagent avatar: the agent's logo, with the accent's dot at its corner while it
/// runs.
pub(crate) fn render_agent_avatar(icon: Icon, is_running: bool, size: IconSize, cx: &App) -> Div {
    let colors = cx.theme().colors();
    div()
        .relative()
        .flex_none()
        .size(size.rems())
        .child(icon.size(size))
        .when(is_running, |avatar| {
            avatar.child(
                div()
                    .absolute()
                    .right(px(-3.))
                    .bottom(px(-3.))
                    .size(px(8.))
                    .rounded_full()
                    .border_2()
                    .border_color(colors.panel_background)
                    .bg(colors.text_accent),
            )
        })
}

/// Whether a click asks for the other place than Settings › Subthreads › Where they open:
/// ⌘-click (Ctrl-click off macOS) or a middle click, as t3code's `sideThreadOpenIntentOf`.
pub(crate) fn wants_other_place(event: &ClickEvent, cx: &App) -> bool {
    event.is_middle_click() || event.modifiers().secondary(cx)
}

/// Where a click opens a subthread or a subchat, t3code's `resolveSideThreadOpenTarget`: the
/// setting's place, ⌘-click the other.
pub(crate) fn open_target(other_place: bool, cx: &App) -> SubthreadOpenTarget {
    let target = AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .subthread_open_target;
    if other_place { target.other() } else { target }
}

/// The client of the machine a subthread's task was delegated to and its thread there, or
/// `client` and the subthread itself.
pub(crate) fn working_thread(
    client: &Entity<ServerClient>,
    subthread: &projects::Thread,
    cx: &App,
) -> (Entity<ServerClient>, ThreadId) {
    subthread
        .runs_on()
        .and_then(|runs_on| {
            let machines = Machines::global(cx);
            let machines = machines.read(cx);
            let key = machines.remote_thread(runs_on, cx)?;
            Some((machines.client(key.machine, cx)?, key.thread))
        })
        .unwrap_or_else(|| (client.clone(), subthread.id))
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema as acp;
    use agentz_protocol::thread::ToolCall;

    use super::*;

    #[test]
    fn the_latest_line_is_the_last_message_or_step() {
        assert_eq!(latest_line(&[]), None);
        let prompt = Entry::UserMessage("Split the bundle".into());
        assert_eq!(latest_line(std::slice::from_ref(&prompt)), None);
        let message =
            Entry::AgentMessage("Looking at the build.\n\n**Moving** the chunk…\n".into());
        assert_eq!(
            latest_line(&[prompt.clone(), message.clone()]).as_deref(),
            Some("Moving the chunk…")
        );
        let step = Entry::ToolCall(ToolCall::new(
            acp::ToolCallId::new("1"),
            "Run   npm run build\n--profile".into(),
            acp::ToolKind::Execute,
            acp::ToolCallStatus::InProgress,
        ));
        assert_eq!(
            latest_line(&[prompt, message, step, Entry::AgentThought("Hmm".into())]).as_deref(),
            Some("Run npm run build --profile")
        );
    }
}
