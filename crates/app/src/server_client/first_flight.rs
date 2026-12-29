//! What a connection asks for in the flight that opens it, with its hello, so none of it
//! waits a round trip of its own (t3code connects in few round trips): the session, the
//! threads open here, and in a browser the thread its address names
//! (`/<machine>/<thread>`), which opens once the session shows it. A thread's answer is kept
//! here, with the updates that follow it, until the thread subscribes and takes them; one
//! nothing takes within [`UNCLAIMED_AFTER`] is let go as a thread only kept here. A thread
//! the app holds a copy of (open here, or kept in the machine's local copy) resumes from it,
//! as the session does from the projects it holds.

use std::collections::HashMap;
use std::time::Duration;

use agentz_client::ResponseFuture;
use agentz_protocol::thread::ThreadUpdate;
use agentz_protocol::{ConnectionId, ProjectsRevision, Request};
use gpui::{App, Context, Task};

use super::ServerClient;

/// How long a thread's answer waits for the thread: as long as a browser waits for the
/// thread its address names to arrive (`shell/browser.rs`).
const UNCLAIMED_AFTER: Duration = Duration::from_secs(30);

/// The threads subscribed to in a connection's first flight, until each is taken.
#[derive(Default)]
pub(super) struct Prefetched {
    threads: HashMap<ConnectionId, PrefetchedThread>,
}

struct PrefetchedThread {
    /// The copy it resumed from, if any.
    resume: Option<(u64, u64)>,
    response: ResponseFuture,
    /// Updates that came after the answer, in order.
    updates: Vec<ThreadUpdate>,
    _unclaimed: Task<()>,
}

/// The requests of a connection's first flight.
#[derive(Clone, Debug, Default)]
pub(super) struct FirstRequests {
    /// The hash of the registry this client has from before, if it has one.
    pub(super) registry_hash: Option<u64>,
    /// The revision of the projects it has from before, if it has them.
    pub(super) projects: Option<ProjectsRevision>,
    /// Each thread with the server's copy it holds and its revision, if it holds one.
    pub(super) threads: Vec<(ConnectionId, Option<(u64, u64)>)>,
}

impl FirstRequests {
    /// The session's subscription: a copy of the registry from before goes by its hash, and
    /// comes again only if it changed; one of the projects by its revision, and only what
    /// changed since comes.
    pub(super) fn session_request(
        registry_hash: Option<u64>,
        projects: Option<ProjectsRevision>,
    ) -> Request {
        if registry_hash.is_none() && projects.is_none() {
            return Request::SubscribeSession;
        }
        Request::ResubscribeSession {
            registry_hash,
            projects,
        }
    }

    /// A thread's subscription: resumed from the copy it holds, if any.
    pub(super) fn thread_request(connection: ConnectionId, resume: Option<(u64, u64)>) -> Request {
        match resume {
            Some((copy, revision)) => Request::ResumeThread {
                connection,
                copy,
                revision,
            },
            None => Request::SubscribeThread(connection),
        }
    }

    /// The session first, then each thread's subscription.
    pub(super) fn requests(&self) -> Vec<Request> {
        std::iter::once(Self::session_request(self.registry_hash, self.projects))
            .chain(
                self.threads
                    .iter()
                    .map(|(connection, resume)| Self::thread_request(*connection, *resume)),
            )
            .collect()
    }

    /// [`Self::requests`]' answers, sorted out.
    pub(super) fn answers(&self, responses: Vec<ResponseFuture>) -> FirstAnswers {
        let mut responses = responses.into_iter();
        let session = responses.next();
        FirstAnswers {
            session,
            threads: self.threads.iter().copied().zip(responses).collect(),
        }
    }
}

/// The answers to a connection's first flight.
#[derive(Default)]
pub(super) struct FirstAnswers {
    /// `None` where nothing was asked as it opened.
    pub(super) session: Option<ResponseFuture>,
    pub(super) threads: Vec<((ConnectionId, Option<(u64, u64)>), ResponseFuture)>,
}

impl ServerClient {
    /// What the next connection asks for as it opens: the threads open here (as they'd
    /// subscribe again once it's up), and in a browser the one its address names.
    pub(super) fn first_requests(&self, cx: &App) -> FirstRequests {
        let mut threads: Vec<(ConnectionId, Option<(u64, u64)>)> = self
            .threads
            .iter()
            .filter(|(connection, _)| matches!(connection, ConnectionId::Thread(_)))
            .filter_map(|(connection, thread)| {
                let thread = thread.upgrade()?;
                let thread = thread.read(cx);
                thread
                    .subscribes_when_connected()
                    .then(|| (*connection, thread.resume_point()))
            })
            .collect();
        if let Some(thread) = self.thread_in_address()
            && !threads.iter().any(|(connection, _)| *connection == thread)
        {
            let resume = self
                .local_thread_copy(thread)
                .map(|copy| (copy.copy, copy.revision));
            threads.push((thread, resume));
        }
        threads.sort_by_key(|(connection, _)| *connection);
        FirstRequests {
            registry_hash: self.registry.read(cx).known_hash(),
            projects: self.resumed_projects_revision(),
            threads,
        }
    }

    #[cfg(target_family = "wasm")]
    fn thread_in_address(&self) -> Option<ConnectionId> {
        let path = web_sys::window()?.location().pathname().ok()?;
        match crate::web_routes::Route::parse(&path) {
            crate::web_routes::Route::Thread(thread) if thread.machine == self.machine => {
                Some(ConnectionId::Thread(thread.thread))
            }
            _ => None,
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn thread_in_address(&self) -> Option<ConnectionId> {
        None
    }

    /// Keeps the first flight's thread answers until their threads take them.
    pub(super) fn keep_prefetched(
        &mut self,
        threads: Vec<((ConnectionId, Option<(u64, u64)>), ResponseFuture)>,
        cx: &mut Context<Self>,
    ) {
        self.prefetched.threads.clear();
        for ((connection, resume), response) in threads {
            let unclaimed = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(UNCLAIMED_AFTER).await;
                this.update(cx, |this, cx| this.let_go_of_prefetched(connection, cx))
                    .ok();
            });
            self.prefetched.threads.insert(
                connection,
                PrefetchedThread {
                    resume,
                    response,
                    updates: Vec::new(),
                    _unclaimed: unclaimed,
                },
            );
        }
    }

    /// Nothing took the thread: the server is told it's only kept here, so it doesn't hold
    /// its agent running for it, and its updates are no longer kept.
    fn let_go_of_prefetched(&mut self, connection: ConnectionId, cx: &mut Context<Self>) {
        if self.prefetched.threads.remove(&connection).is_some() {
            self.send(Request::UnwatchThread(connection), cx);
        }
    }

    /// A thread subscribing, resuming from the server's copy `resume` if it holds one: the
    /// first flight's answer for it and the updates since, or a new subscription.
    pub(crate) fn subscribe_thread(
        &mut self,
        connection: ConnectionId,
        resume: Option<(u64, u64)>,
    ) -> (ResponseFuture, Vec<ThreadUpdate>) {
        match self.prefetched.threads.remove(&connection) {
            Some(prefetched) if prefetched.resume == resume => {
                (prefetched.response, prefetched.updates)
            }
            prefetched => {
                if let Some(prefetched) = prefetched {
                    log::warn!(
                        "the thread holds another copy ({resume:?}) than it was resumed from \
                         ({:?})",
                        prefetched.resume
                    );
                }
                (
                    self.request(FirstRequests::thread_request(connection, resume)),
                    Vec::new(),
                )
            }
        }
    }

    /// Keeps an update for a thread not yet taken; gives it back otherwise.
    pub(super) fn keep_prefetched_update(
        &mut self,
        connection: ConnectionId,
        update: ThreadUpdate,
    ) -> Option<ThreadUpdate> {
        match self.prefetched.threads.get_mut(&connection) {
            Some(prefetched) => {
                prefetched.updates.push(update);
                None
            }
            None => Some(update),
        }
    }

    /// The connection ended: what it fetched ended with it.
    pub(super) fn drop_prefetched(&mut self) {
        self.prefetched.threads.clear();
    }

    #[cfg(test)]
    pub(crate) fn prefetched_threads_for_test(&self) -> Vec<ConnectionId> {
        let mut threads: Vec<ConnectionId> = self.prefetched.threads.keys().copied().collect();
        threads.sort();
        threads
    }
}
