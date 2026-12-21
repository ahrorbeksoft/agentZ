//! The handoff for an agent coming back to a thread another agent compacted since it left
//! (t3code 2d59394e6; `design/upstream-features/`, topic 13 B): its session from before is
//! retired, so a new one starts from the thread as it stands after the compaction, its summary
//! and what came after, not the history the compaction dropped.

use super::super::{Entry, ThreadAgent, ThreadView, TurnOutcome};
use super::{
    HANDOFF_CLOSING, HANDOFF_OPENING, HandoffItem, HandoffItemKind, HandoffSource, PendingHandoff,
    attribute, conversation_count, handoff_body, handoff_guidance, handoff_items,
};

/// The summary the finished compaction at entry `compaction` kept, then the entries after it,
/// for `to`'s new session, within `budget` bytes. `None` when `compaction` isn't a compaction
/// or there's nothing to tell.
pub fn compacted_handoff(
    view: &ThreadView,
    thread: projects::ThreadId,
    title: &str,
    from: ThreadAgent,
    to: ThreadAgent,
    compaction: usize,
    budget: usize,
) -> Option<PendingHandoff> {
    let Some(Entry::Compaction(compacted)) = view.entries.get(compaction) else {
        return None;
    };
    let compacted_by = view.answered_by(compaction, &from.name).to_string();
    let summary = compacted.summary.trim();
    let mut items = Vec::new();
    if !summary.is_empty() {
        items.push(HandoffItem {
            kind: HandoffItemKind::Summary,
            agent: Some(compacted_by.clone()),
            turn: view.entries[..compaction]
                .iter()
                .filter(|entry| matches!(entry, Entry::UserMessage(_)))
                .count(),
            position: compaction,
            text: summary.to_string(),
            outcome: TurnOutcome::Completed,
            status: None,
        });
    }
    items.extend(handoff_items(view, compaction + 1, &from.name));
    if items.is_empty() {
        return None;
    }
    let body = handoff_body(view, &items, title, budget);
    let id = thread.0;
    let told = &body.told;
    let kept = if summary.is_empty() {
        "what came after it"
    } else {
        "the summary it kept and what came after"
    };
    let intro = format!(
        "Context handoff: you worked on agentZ thread {id}, “{title}”, earlier. Since then \
         {compacted_by} compacted the conversation (position {compaction}), so you go on in a \
         new session from {kept}, oldest first ({told})."
    );
    let text = format!(
        "{HANDOFF_OPENING} thread=\"{id}\" from=\"{from}\">\n{intro} {}\n\n{}\n{HANDOFF_CLOSING}",
        handoff_guidance(thread, body.left_out),
        body.text,
        from = attribute(&from.name),
    );
    Some(PendingHandoff {
        messages: conversation_count(&items),
        source: HandoffSource::Agent {
            from,
            to,
            since: compaction,
        },
        text,
        made_at: projects::clock::now(),
    })
}
