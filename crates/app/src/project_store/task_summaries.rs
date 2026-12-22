//! Subthreads' whole results. The server's projects carry only the first line of each
//! (`projects::Task::make_lean`), which the rows of a subthread show, so its parent's cards
//! ask for the rest of those they show ([`Request::TaskDetails`]), and an open one for its own.

use std::time::SystemTime;

use agentz_protocol::{Request, Response};
use collections::{HashMap, HashSet};
use gpui::Context;
use projects::ThreadId;
use util::ResultExt as _;

use super::ProjectStore;

/// The results asked for, by the task's thread and when it ended: a task sent more work ends
/// again with another.
#[derive(Default)]
pub(super) struct TaskSummaries {
    fetched: HashMap<(ThreadId, SystemTime), String>,
    asked: HashSet<(ThreadId, SystemTime)>,
    /// What each subthread was asked to do, for those opened without their first message.
    prompts: HashMap<ThreadId, String>,
    asked_prompts: HashSet<ThreadId>,
}

impl ProjectStore {
    /// A subthread's whole result, as markdown, once its task ended with one: `None` while
    /// it's asked for ([`Self::fetch_task_summaries`]).
    pub fn task_summary(&self, thread_id: ThreadId) -> Option<&str> {
        let outcome = self.thread(thread_id)?.task.as_ref()?.outcome.as_ref()?;
        let summary = outcome.summary.as_deref()?;
        if !outcome.summary_cut {
            return Some(summary);
        }
        self.task_summaries
            .fetched
            .get(&(thread_id, outcome.ended_at))
            .map(String::as_str)
    }

    /// What a subthread was asked to do, once the server said ([`Self::fetch_task_prompt`]).
    pub fn task_prompt(&self, thread_id: ThreadId) -> Option<&str> {
        self.task_summaries
            .prompts
            .get(&thread_id)
            .map(String::as_str)
    }

    /// Asks the server what a subthread was asked to do, unless it was asked for already: its
    /// line shows it while the message that brought it isn't fetched.
    pub fn fetch_task_prompt(&mut self, thread_id: ThreadId, cx: &mut Context<Self>) {
        if !self.task_summaries.asked_prompts.insert(thread_id) {
            return;
        }
        let request = self.request(
            Request::TaskDetails(vec![thread_id]),
            |response| match response {
                Response::TaskDetails(details) => Some(details),
                _ => None,
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let details = request.await;
            this.update(cx, |this, cx| {
                let Some(details) = details.log_err() else {
                    // Asked again the next time it's shown.
                    this.task_summaries.asked_prompts.remove(&thread_id);
                    return;
                };
                for (thread_id, details) in details {
                    this.task_summaries
                        .prompts
                        .insert(thread_id, details.prompt);
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }

    /// Asks the server for the whole results of those subthreads it sent only the start of,
    /// and not asked for yet.
    pub fn fetch_task_summaries(
        &mut self,
        thread_ids: impl IntoIterator<Item = ThreadId>,
        cx: &mut Context<Self>,
    ) {
        let cut: Vec<(ThreadId, SystemTime)> = thread_ids
            .into_iter()
            .filter_map(|thread_id| {
                let outcome = self.thread(thread_id)?.task.as_ref()?.outcome.as_ref()?;
                outcome.summary_cut.then_some((thread_id, outcome.ended_at))
            })
            .collect();
        let wanted: Vec<(ThreadId, SystemTime)> = cut
            .into_iter()
            .filter(|key| self.task_summaries.asked.insert(*key))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let request = self.request(
            Request::TaskDetails(wanted.iter().map(|(thread_id, _)| *thread_id).collect()),
            |response| match response {
                Response::TaskDetails(details) => Some(details),
                _ => None,
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let summaries = request.await;
            this.update(cx, |this, cx| {
                let Some(summaries) = summaries.log_err() else {
                    // Asked again the next time they're shown.
                    for key in &wanted {
                        this.task_summaries.asked.remove(key);
                    }
                    return;
                };
                for (thread_id, details) in summaries {
                    let Some(summary) = details.summary else {
                        continue;
                    };
                    if let Some((_, ended_at)) = wanted.iter().find(|(id, _)| *id == thread_id) {
                        this.task_summaries
                            .fetched
                            .insert((thread_id, *ended_at), summary);
                    }
                }
                cx.notify();
            })
            .log_err();
        })
        .detach();
    }
}
