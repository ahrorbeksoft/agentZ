//! Session cursors and rewind (Zed's 7de85334), which ACP has on v2 only since schema 1.26: an
//! agent announces `cursor_update` anchors in the transcript, those it can rewind to when the
//! client advertises `session.rewind`. On an edit of an earlier user message, when a rewind
//! cursor sits right before that entry, the thread sends `session/rewind` in the same session,
//! waits for both the matching `session_rewound` notification and the response, and leaves the
//! transcript untouched if the agent refuses or fails to confirm.
//!
//! v1's types have none of it, so these are v2's, which go through the SDK's v1 connection as
//! the agent wrote them.

use agent_client_protocol::UntypedMessage;
use agent_client_protocol::schema::MaybeUndefined;
use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::v2::schema as v2;
use agentz_protocol::thread::Entry;
use anyhow::{Result, anyhow};
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::BoxFuture;

use crate::{AgentThread, MessageKind, error_message};

/// A cursor the agent announced, resolved to its boundary in the thread's entries.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cursor {
    /// Entry the anchor points to.
    entry_index: usize,
    /// `true` when anchored immediately after `entry_index`, `false` when before.
    after: bool,
    /// Whether `session/rewind` is currently advertised for this cursor.
    rewind: bool,
}

impl Cursor {
    /// First entry index removed when rewinding to this cursor.
    fn boundary(&self) -> usize {
        if self.after {
            self.entry_index + 1
        } else {
            self.entry_index
        }
    }
}

/// The agent's announced cursors and ACP message ids for the live session.
#[derive(Default)]
pub(crate) struct SessionCursors {
    /// Kept in announcement order so the newest cursor at a boundary wins.
    by_id: Vec<(v2::CursorId, Cursor)>,
    /// ACP `messageId`s seen on message/thought entries, in entry order.
    message_ids: Vec<(usize, String)>,
}

impl SessionCursors {
    pub(crate) fn clear(&mut self) {
        self.by_id.clear();
        self.message_ids.clear();
    }

    pub(crate) fn truncate(&mut self, len: usize) {
        self.by_id
            .retain(|(_, cursor)| cursor.entry_index < len && cursor.boundary() <= len);
        self.message_ids.retain(|(index, _)| *index < len);
    }

    /// Associates an ACP `messageId` with `entry` (ignoring duplicates for the same pair).
    pub(crate) fn record_message_id(&mut self, entry: usize, message_id: String) {
        if let Some((_, existing)) = self.message_ids.iter_mut().find(|(i, _)| *i == entry) {
            *existing = message_id;
        } else {
            self.message_ids.push((entry, message_id));
        }
    }

    /// Assigns `message_id` to the earliest user message after the last labeled one (used when
    /// ACP v2 echoes a prompt the thread already inserted locally).
    pub(crate) fn record_unlabeled_user_message(&mut self, entries: &[Entry], message_id: String) {
        let start = self
            .message_ids
            .iter()
            .filter(|(index, _)| matches!(entries.get(*index), Some(Entry::UserMessage(_))))
            .map(|(index, _)| *index + 1)
            .max()
            .unwrap_or(0);
        if let Some(offset) = entries[start..]
            .iter()
            .position(|entry| matches!(entry, Entry::UserMessage(_)))
        {
            self.record_message_id(start + offset, message_id);
        }
    }

    /// Applies an incoming `cursor_update`. An unknown cursor without a locatable anchor is
    /// ignored; `capabilities: null` disables rewind while `undefined` keeps it unchanged.
    pub(crate) fn apply(&mut self, update: v2::CursorUpdate, entries: &[Entry]) {
        let position = self
            .by_id
            .iter()
            .position(|(id, _)| *id == update.cursor_id);
        let index = if let Some(index) = position {
            index
        } else {
            let Some(anchor) = update.anchor else {
                return;
            };
            let Some((entry_index, after)) = self.locate(anchor, entries) else {
                return;
            };
            self.by_id.push((
                update.cursor_id,
                Cursor {
                    entry_index,
                    after,
                    rewind: false,
                },
            ));
            self.by_id.len() - 1
        };
        let cursor = &mut self.by_id[index].1;
        match update.capabilities {
            MaybeUndefined::Undefined => {}
            MaybeUndefined::Null => cursor.rewind = false,
            MaybeUndefined::Value(capabilities) => {
                cursor.rewind = capabilities.rewind.is_some();
            }
        }
    }

    /// The newest rewindable cursor whose boundary sits immediately before `entry`.
    pub(crate) fn rewind_cursor_before(&self, entry: usize) -> Option<v2::CursorId> {
        self.by_id
            .iter()
            .rev()
            .find(|(_, cursor)| cursor.rewind && cursor.boundary() == entry)
            .map(|(id, _)| id.clone())
    }

    /// Removes `cursor_id` and returns its boundary entry index, if known.
    pub(crate) fn take(&mut self, cursor_id: &v2::CursorId) -> Option<usize> {
        let index = self.by_id.iter().position(|(id, _)| id == cursor_id)?;
        Some(self.by_id.remove(index).1.boundary())
    }

    fn locate(&self, anchor: v2::CursorAnchor, entries: &[Entry]) -> Option<(usize, bool)> {
        let (entry_index, position) = match anchor {
            v2::CursorAnchor::UserMessage(anchor) => (
                self.find_message(&anchor.message_id.0, entries, |entry| {
                    matches!(entry, Entry::UserMessage(_))
                })?,
                anchor.position,
            ),
            v2::CursorAnchor::AgentMessage(anchor) => (
                self.find_message(&anchor.message_id.0, entries, |entry| {
                    matches!(entry, Entry::AgentMessage(_))
                })?,
                anchor.position,
            ),
            v2::CursorAnchor::AgentThought(anchor) => (
                self.find_message(&anchor.message_id.0, entries, |entry| {
                    matches!(entry, Entry::AgentThought(_))
                })?,
                anchor.position,
            ),
            v2::CursorAnchor::ToolCall(anchor) => {
                let index = entries.iter().rposition(|entry| {
                    matches!(entry, Entry::ToolCall(call) if call.id.0 == anchor.tool_call_id.0)
                })?;
                (index, anchor.position)
            }
            v2::CursorAnchor::Compaction(anchor) => {
                let index = entries.iter().rposition(|entry| {
                    matches!(entry, Entry::Compaction(compaction)
                        if compaction.id.0 == anchor.compaction_id.0)
                })?;
                (index, anchor.position)
            }
            _ => return None,
        };
        let after = match position {
            v2::CursorAnchorPosition::Before => false,
            v2::CursorAnchorPosition::After => true,
            _ => return None,
        };
        Some((entry_index, after))
    }

    fn find_message(
        &self,
        message_id: &str,
        entries: &[Entry],
        matches_kind: impl Fn(&Entry) -> bool,
    ) -> Option<usize> {
        self.message_ids
            .iter()
            .rev()
            .find(|(index, id)| id == message_id && entries.get(*index).is_some_and(&matches_kind))
            .map(|(index, _)| *index)
    }
}

/// What an agent sends about its cursors.
pub(crate) enum CursorNotice {
    Update(Box<v2::CursorUpdate>),
    Rewound(v2::SessionRewound),
}

/// The notification's cursor notice, with the session it came in, if it's one: v1's types,
/// which the SDK reads updates as, can't say that the agent rewinds to a cursor or did.
pub(crate) fn cursor_notice(notification: &UntypedMessage) -> Option<(String, CursorNotice)> {
    if notification.method != "session/update" {
        return None;
    }
    let update = notification.params.get("update")?;
    let notice = match update.get("sessionUpdate")?.as_str()? {
        "cursor_update" => serde_json::from_value(update.clone()).map(CursorNotice::Update),
        "session_rewound" => serde_json::from_value(update.clone()).map(CursorNotice::Rewound),
        _ => return None,
    };
    let session = notification.params.get("sessionId")?.as_str()?.to_string();
    match notice {
        Ok(notice) => Some((session, notice)),
        Err(error) => {
            log::warn!("the agent sent a cursor agentZ can't read: {error}");
            None
        }
    }
}

/// An in-flight `session/rewind` awaiting both its `session_rewound` update and its response.
pub(crate) struct PendingRewind {
    session_id: acp::SessionId,
    cursor_id: v2::CursorId,
    entry: usize,
    rewound: bool,
    done: oneshot::Sender<Result<()>>,
}

impl AgentThread {
    /// A rewind cursor sitting immediately before `entry`, when the thread has a live idle
    /// session and no rewind is already in flight.
    pub fn rewind_cursor(&self, entry: usize) -> Option<v2::CursorId> {
        if self.session.is_none() || self.is_working() || self.pending_rewind.is_some() {
            return None;
        }
        self.cursors.rewind_cursor_before(entry)
    }

    /// Sends `session/rewind` for `cursor_id` (pointing before `entry`) in the live session.
    /// Resolves `Ok(())` only once both the matching `session_rewound` update and a successful
    /// response arrive; otherwise leaves the transcript untouched and resolves with the error.
    pub fn rewind_to(
        &mut self,
        cursor_id: v2::CursorId,
        entry: usize,
    ) -> Option<BoxFuture<'static, Result<()>>> {
        if self.is_working() || self.pending_rewind.is_some() {
            return None;
        }
        let session = self.session.as_ref()?;
        let session_id = session.session_id.clone();
        let connection = session.connection.clone();
        let (done, receiver) = oneshot::channel();
        self.pending_rewind = Some(PendingRewind {
            session_id: session_id.clone(),
            cursor_id: cursor_id.clone(),
            entry,
            rewound: false,
            done,
        });
        let request = v2::RewindSessionRequest::new(session_id.0.clone(), cursor_id);
        let response = connection.send_request(request).block_task();
        self.spawn(async move {
            let result = match response.await {
                Ok(_) => Ok(()),
                Err(error) => Err(anyhow!("{}", error_message(&error))),
            };
            MessageKind::RewindFinished {
                session: session_id,
                result,
            }
        });
        Some(
            async move {
                receiver
                    .await
                    .unwrap_or_else(|_| Err(anyhow!("the rewind ended before the agent answered")))
            }
            .boxed(),
        )
    }

    /// Applies what the agent sent about the cursors of `session`. A subagent's are in its
    /// session, which can't be rewound from here, and those a loading session replays go with
    /// the rest of its replay.
    pub(crate) fn cursor_noticed(&mut self, session: &str, notice: CursorNotice) {
        if self.dropping_replay || self.subagent_sessions.contains_key(session) {
            return;
        }
        match notice {
            CursorNotice::Update(update) => self.cursors.apply(*update, &self.view.entries),
            CursorNotice::Rewound(update) => self.apply_session_rewound(update),
        }
    }

    fn apply_session_rewound(&mut self, update: v2::SessionRewound) {
        if let Some(pending) = self.pending_rewind.as_mut()
            && pending.cursor_id == update.cursor_id
        {
            let entry = pending.entry;
            pending.rewound = true;
            self.cursors.take(&update.cursor_id);
            self.replace_from(entry);
            return;
        }
        // Agent-initiated rewind: drop entries from the cursor's boundary onward.
        if let Some(entry) = self.cursors.take(&update.cursor_id) {
            if matches!(self.view.entries.get(entry), Some(Entry::UserMessage(_))) {
                self.replace_from(entry);
            } else if entry <= self.view.entries.len() {
                self.view.entries.truncate(entry);
                self.cursors.truncate(entry);
                self.entry_changed(entry);
            }
        }
    }

    pub(crate) fn rewind_finished(&mut self, session: acp::SessionId, result: Result<()>) {
        let Some(pending) = self.pending_rewind.take() else {
            return;
        };
        if pending.session_id != session {
            pending
                .done
                .send(Err(anyhow!("the session changed while rewinding")))
                .ok();
            return;
        }
        let outcome = match result {
            Ok(()) if pending.rewound => Ok(()),
            Ok(()) => Err(anyhow!(
                "the agent answered session/rewind without sending session_rewound"
            )),
            Err(error) => Err(error),
        };
        pending.done.send(outcome).ok();
    }

    pub(crate) fn cancel_pending_rewind(&mut self, reason: &str) {
        if let Some(pending) = self.pending_rewind.take() {
            pending.done.send(Err(anyhow!("{reason}"))).ok();
        }
    }

    pub(crate) fn prompt_message_id(&mut self, session: &str, message_id: String) {
        if self
            .session
            .as_ref()
            .is_some_and(|live| live.session_id.0.as_ref() == session)
        {
            self.cursors
                .record_unlabeled_user_message(&self.view.entries, message_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor_update(
        id: &str,
        anchor: Option<v2::CursorAnchor>,
        capabilities: MaybeUndefined<v2::CursorCapabilities>,
    ) -> v2::CursorUpdate {
        let mut update = v2::CursorUpdate::new(id);
        update.anchor = anchor;
        update.capabilities = capabilities;
        update
    }

    #[test]
    fn locates_rewind_cursors_before_and_after_entries() {
        let entries = vec![
            Entry::UserMessage("first".into()),
            Entry::AgentMessage("reply".into()),
            Entry::UserMessage("second".into()),
        ];
        let mut cursors = SessionCursors::default();
        cursors.record_message_id(1, "a1".into());
        cursors.record_message_id(2, "u2".into());

        // Anchored after a1 (index 1) -> boundary 2.
        cursors.apply(
            cursor_update(
                "c1",
                Some(v2::CursorAnchor::AgentMessage(
                    v2::CursorMessageAnchor::new("a1", v2::CursorAnchorPosition::After),
                )),
                MaybeUndefined::Value(
                    v2::CursorCapabilities::new().rewind(v2::CursorRewindCapabilities::new()),
                ),
            ),
            &entries,
        );
        assert_eq!(cursors.rewind_cursor_before(2), Some("c1".into()));

        // Anchored before u2 (index 2) -> also boundary 2; newer cursor wins.
        cursors.apply(
            cursor_update(
                "c2",
                Some(v2::CursorAnchor::UserMessage(v2::CursorMessageAnchor::new(
                    "u2",
                    v2::CursorAnchorPosition::Before,
                ))),
                MaybeUndefined::Value(
                    v2::CursorCapabilities::new().rewind(v2::CursorRewindCapabilities::new()),
                ),
            ),
            &entries,
        );
        assert_eq!(cursors.rewind_cursor_before(2), Some("c2".into()));

        // Null capabilities disable rewind without losing the older cursor.
        cursors.apply(cursor_update("c2", None, MaybeUndefined::Null), &entries);
        assert_eq!(cursors.rewind_cursor_before(2), Some("c1".into()));

        // Undefined keeps rewind intact.
        cursors.apply(
            cursor_update("c1", None, MaybeUndefined::Undefined),
            &entries,
        );
        assert_eq!(cursors.rewind_cursor_before(2), Some("c1".into()));

        // Truncating to 2 keeps c1 (entry 1, boundary 2) and drops u2's message id.
        cursors.truncate(2);
        assert_eq!(cursors.rewind_cursor_before(2), Some("c1".into()));
        // Truncating to 1 drops c1.
        cursors.truncate(1);
        assert_eq!(cursors.rewind_cursor_before(2), None);
    }

    #[test]
    fn assigns_unlabeled_user_messages_in_order() {
        let entries = vec![
            Entry::UserMessage("one".into()),
            Entry::AgentMessage("ok".into()),
            Entry::UserMessage("two".into()),
        ];
        let mut cursors = SessionCursors::default();
        cursors.record_unlabeled_user_message(&entries, "u1".into());
        cursors.record_unlabeled_user_message(&entries, "u2".into());
        cursors.apply(
            cursor_update(
                "c2",
                Some(v2::CursorAnchor::UserMessage(v2::CursorMessageAnchor::new(
                    "u2",
                    v2::CursorAnchorPosition::Before,
                ))),
                MaybeUndefined::Value(
                    v2::CursorCapabilities::new().rewind(v2::CursorRewindCapabilities::new()),
                ),
            ),
            &entries,
        );
        assert_eq!(cursors.rewind_cursor_before(2), Some("c2".into()));
    }
}
