//! Calls with a `clientRequestId`, which an agent reuses to try one again: the retry gets the
//! first call's answer instead of doing the work a second time. An agent whose client gives up
//! on a call first (while a worktree is made, say) may retry while the first goes on, so the
//! retry then waits for it.

use std::sync::{Arc, Weak};

use futures::FutureExt as _;
use serde_json::Value;

use super::{
    Arguments, Caller, Continuation, Failure, KeptResult, MAX_TASK_WAIT, Outcome, Server, Step,
    failure, invalid, sent_message,
};

/// A call that named its `clientRequestId`.
pub(super) struct KeyedCall {
    key: String,
    /// The message it sends, and to which thread ([`sent_message`]).
    sent: Option<(Value, Value)>,
    /// Whether its answer is kept for a retry. A delegation's isn't: it finds its own earlier
    /// tasks, whose status may have changed since.
    keeps_answer: bool,
}

/// A keyed call at work in the background.
pub(super) struct UnderWay {
    /// Held by the work, so a call whose work panicked isn't waited for.
    work: Weak<()>,
    sent: Option<(Value, Value)>,
}

impl KeyedCall {
    pub(super) fn new(
        caller: Caller,
        name: &str,
        arguments: &Arguments,
    ) -> Result<Option<Self>, Failure> {
        let Some(request_id) = arguments.string("clientRequestId", 256)? else {
            return Ok(None);
        };
        let argument = |name: &str| arguments.0.get(name).map(Value::to_string);
        Ok(Some(Self {
            // A task delegated from another machine comes with no thread but its parent there,
            // and two parents' keys may be the same.
            key: format!(
                "{:?}:{:?}:{:?}:{:?}:{name}:{request_id}",
                caller.project_id.map(|project_id| project_id.0),
                caller.thread_id.map(|thread_id| thread_id.0),
                argument("parentMachine"),
                argument("parentThreadId"),
            ),
            sent: sent_message(name, arguments),
            keeps_answer: !matches!(
                name,
                "agentz_subthread_start" | "agentz_subthread_start_many"
            ),
        }))
    }
}

impl Server {
    /// What a call gets from an earlier one with its key: that one's answer, or a wait while
    /// it's still at work. The call is made again after the wait, so it does the work itself if
    /// the earlier one failed.
    pub(super) fn earlier_answer(&self, call: &KeyedCall, timed_out: bool) -> Option<Outcome> {
        let kept = self.tool_results.get(&call.key);
        let under_way = self
            .tool_results
            .under_way
            .get(&call.key)
            .filter(|earlier| earlier.work.strong_count() > 0);
        let sent = match (kept, under_way) {
            (Some(kept), _) => &kept.sent,
            (None, Some(under_way)) => &under_way.sent,
            (None, None) => return None,
        };
        // The first answer would drop another message unseen (t3code's 13ddcf369).
        if *sent != call.sent {
            return Some(Err(invalid(
                "This clientRequestId was already used for a different message, so this \
                 message was not sent. Use a new clientRequestId.",
            )));
        }
        Some(match kept {
            Some(kept) => Ok(Step::Done(kept.value.clone())),
            None if timed_out => Err(failure(
                "orchestration_error",
                "The first call with this clientRequestId is still at work. Try again later \
                 with the same clientRequestId.",
            )),
            None => Ok(Step::Wait(MAX_TASK_WAIT)),
        })
    }

    /// Keeps the call's answer for a retry once it has one, and notes that it's under way
    /// until then.
    pub(super) fn keep_answer(&mut self, call: KeyedCall, step: Step) -> Step {
        match step {
            Step::Done(value) => {
                if call.keeps_answer {
                    let result = KeptResult {
                        sent: call.sent,
                        value: value.clone(),
                    };
                    self.tool_results.insert(call.key, result);
                }
                Step::Done(value)
            }
            Step::Then(work) => {
                let working = Arc::new(());
                let under_way = &mut self.tool_results.under_way;
                under_way.retain(|_, earlier| earlier.work.strong_count() > 0);
                under_way.insert(
                    call.key.clone(),
                    UnderWay {
                        work: Arc::downgrade(&working),
                        sent: call.sent.clone(),
                    },
                );
                Step::Then(
                    async move {
                        let then = work.await;
                        Box::new(move |server: &mut Server| {
                            // One step may lead to another, which goes on under the same key.
                            let step = then(server)?;
                            let step = server.keep_answer(call, step);
                            drop(working);
                            Ok(step)
                        }) as Continuation
                    }
                    .boxed(),
                )
            }
            step => step,
        }
    }
}
