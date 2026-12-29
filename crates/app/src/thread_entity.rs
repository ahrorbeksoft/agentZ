//! The app's copy of a thread on the server, or of an agent connection opened from settings to
//! log in or out. It reads like the server's `AgentThread`; its actions are requests.

use std::ops::Deref;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::AccountId;
use agentz_protocol::agents::AgentId;
use agentz_protocol::thread::{
    ConnectionStatus, SecretAnswer, SecretValue, StateChange, ThreadState, ThreadUpdate,
    ThreadView, secret_answer_error,
};
use agentz_protocol::{ConnectionId, Request, Response};
use anyhow::anyhow;
use gpui::{App, AppContext as _, Context, Entity, SharedString, Task};
use projects::ThreadId;

use crate::server_client::ServerClient;

mod pending;
mod resume;
pub(crate) mod unsent;
mod window;

pub use pending::Delivery;
#[cfg(test)]
pub(crate) use pending::SENDING_AFTER;

pub struct AgentThread {
    /// The server of the thread's machine.
    client: Entity<ServerClient>,
    /// `None` until the server has opened a login session.
    connection: Option<ConnectionId>,
    /// The login session is this copy's to close: false for a setup card's, which the
    /// server keeps with its card.
    owns_login_session: bool,
    view: ThreadView,
    /// What of a long thread's conversation is held here ([`window`]).
    held: window::Held,
    /// The messages this app sent that the thread doesn't show yet ([`pending`]).
    local: pending::Local,
    /// The server's copy of the thread this one is, to resume from ([`resume`]).
    copy: Option<resume::ServerCopy>,
    /// A revision for each entry, raised when it changes, so views redo only what changed.
    entry_revisions: Vec<u64>,
    next_revision: u64,
    /// Raised when the session's settings change, so views derived from them (the model
    /// picker) aren't redone for every streamed chunk.
    config_revision: u64,
    /// Updates that arrived while the snapshot they follow was on its way.
    queued_updates: Option<Vec<ThreadUpdate>>,
    /// Kept to unsubscribe on drop, when there's no context to look it up.
    server: Option<agentz_client::Connection>,
    /// The views showing the thread, and those kept hidden to show it again at once
    /// ([`Self::set_view_kept`]).
    shown_views: usize,
    kept_views: usize,
    /// The server was told the thread is only kept here (`Request::UnwatchThread`).
    is_unwatched: bool,
    /// The server lost the subscription while the thread was only kept (it restarted, or the
    /// connection dropped): showing it again subscribes anew.
    needs_subscription: bool,
    /// The server's status while a failure only this app saw (a request that failed) shows
    /// in its place: the local copy keeps the server's, and resuming brings it back, since
    /// the server sends a status only when its own changes.
    server_status: Option<ConnectionStatus>,
    _subscribe: Task<()>,
}

impl Deref for AgentThread {
    type Target = ThreadView;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

impl Drop for AgentThread {
    fn drop(&mut self) {
        let (Some(server), Some(connection)) = (&self.server, self.connection) else {
            return;
        };
        // Sent now; nobody waits for the answers.
        drop(server.request(Request::UnsubscribeThread(connection)));
        if let ConnectionId::LoginSession(login_session_id) = connection
            && self.owns_login_session
        {
            drop(server.request(Request::CloseLoginSession(login_session_id)));
        }
    }
}

impl AgentThread {
    fn new(client: Entity<ServerClient>, agent_name: SharedString) -> Self {
        Self {
            client,
            connection: None,
            owns_login_session: true,
            view: ThreadView {
                state: ThreadState {
                    agent_name,
                    ..ThreadState::default()
                },
                entries: Vec::new(),
            },
            held: window::Held::default(),
            local: pending::Local::default(),
            copy: None,
            entry_revisions: Vec::new(),
            next_revision: 0,
            config_revision: 0,
            queued_updates: None,
            server: None,
            shown_views: 0,
            kept_views: 0,
            is_unwatched: false,
            needs_subscription: false,
            server_status: None,
            _subscribe: Task::ready(()),
        }
    }

    /// Follows the thread's conversation. The server starts its agent if it isn't running.
    pub fn open(
        client: Entity<ServerClient>,
        thread_id: ThreadId,
        agent_name: SharedString,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(client, agent_name);
        let connection = ConnectionId::Thread(thread_id);
        // Drawn at once from the copy kept here, then brought up to date.
        if let Some(copy) = this.client.read(cx).local_thread_copy(connection) {
            this.restore_copy(copy);
        }
        this.connection = Some(connection);
        this.restore_unsent(cx);
        this.attach(connection, cx);
        this
    }

    /// The app's one copy of the thread, shared by every view showing it: the server sends a
    /// client each thread's updates once.
    pub fn shared(
        client: &Entity<ServerClient>,
        thread_id: ThreadId,
        cx: &mut App,
    ) -> Entity<Self> {
        if let Some(thread) = client.read(cx).thread(ConnectionId::Thread(thread_id)) {
            return thread;
        }
        let agent_id = client
            .read(cx)
            .projects()
            .read(cx)
            .thread(thread_id)
            .and_then(|thread| thread.agent_id.clone())
            .map(AgentId::new);
        let agent_name = agent_id
            .as_ref()
            .and_then(|agent_id| {
                client
                    .read(cx)
                    .registry()
                    .read(cx)
                    .agent(agent_id)
                    .map(|agent| agent.name().clone())
            })
            .or_else(|| agent_id.as_ref().map(|agent_id| agent_id.0.clone()))
            .unwrap_or_else(|| "Agent".into());
        let client = client.clone();
        cx.new(|cx| Self::open(client, thread_id, agent_name, cx))
    }

    /// Starts the agent only to log the account in or out, `None` being the External account.
    /// It stops when this is dropped.
    pub fn open_login_session(
        client: Entity<ServerClient>,
        agent_id: AgentId,
        account: Option<AccountId>,
        agent_name: SharedString,
        cx: &mut Context<Self>,
    ) -> Self {
        let response = client
            .read(cx)
            .request(Request::OpenLoginSession { agent_id, account });
        let server = client.read(cx).connection().cloned();
        // Detached, as the server starts the agent as it's asked: when the page that asked is
        // gone by the answer, the session is closed on the connection it belongs to, or its
        // agent would run for as long as the app stays connected.
        cx.spawn(async move |this, cx| {
            let result = match response.await {
                Ok(Response::LoginSessionOpened(login_session_id)) => Ok(login_session_id),
                Ok(response) => Err(anyhow::anyhow!("unexpected response: {response:?}")),
                Err(error) => Err(error),
            };
            let opened = result.as_ref().ok().copied();
            let shown = this.update(cx, |this, cx| match result {
                Ok(login_session_id) => {
                    this.attach(ConnectionId::LoginSession(login_session_id), cx)
                }
                Err(error) => this.fail(format!("{error:#}"), cx),
            });
            if shown.is_err()
                && let (Some(server), Some(login_session_id)) = (server, opened)
            {
                drop(server.request(Request::CloseLoginSession(login_session_id)));
            }
        })
        .detach();
        Self::new(client, agent_name)
    }

    /// Follows the login session a setup card opened on Sign In
    /// (`design/agent-control-everything` topic 2 A). The card owns it: it stays when this
    /// is dropped, and every app showing the card follows the same one.
    pub fn follow_card_login(
        client: Entity<ServerClient>,
        login_session_id: u64,
        agent_name: SharedString,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(client, agent_name);
        this.owns_login_session = false;
        this.attach(ConnectionId::LoginSession(login_session_id), cx);
        this
    }

    /// Answers one of the server's setup cards on this thread; the response carries what
    /// only the answering app sees (a pairing's code).
    pub fn answer_setup_card(
        &self,
        id: u64,
        answer: agentz_protocol::thread::SetupAnswer,
        cx: &App,
    ) -> Option<futures::future::BoxFuture<'static, anyhow::Result<Response>>> {
        let Some(ConnectionId::Thread(thread_id)) = self.connection else {
            return None;
        };
        Some(self.client.read(cx).request(Request::AnswerSetupCard {
            thread_id,
            id,
            answer,
        }))
    }

    /// A login card's paste-back: the address the browser ended on, for the server to replay
    /// on the agent's machine.
    pub fn complete_setup_login(
        &self,
        id: u64,
        address: String,
        cx: &App,
    ) -> Option<futures::future::BoxFuture<'static, anyhow::Result<Response>>> {
        let Some(ConnectionId::Thread(thread_id)) = self.connection else {
            return None;
        };
        Some(self.client.read(cx).request(Request::CompleteSetupLogin {
            thread_id,
            id,
            address,
        }))
    }

    fn attach(&mut self, connection: ConnectionId, cx: &mut Context<Self>) {
        self.connection = Some(connection);
        let this = cx.weak_entity();
        self.client
            .update(cx, |client, _| client.register_thread(connection, this));
        self.subscribe(cx);
    }

    fn subscribe(&mut self, cx: &mut Context<Self>) {
        let Some(connection) = self.connection else {
            return;
        };
        let client = self.client.clone();
        self.server = client.read(cx).connection().cloned();
        // The connection may have subscribed already, as it opened.
        let resume = self.resume_point();
        let (response, updates) =
            client.update(cx, |client, _| client.subscribe_thread(connection, resume));
        self.queued_updates = Some(updates);
        self._subscribe = cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| match response {
                Ok(Response::Thread(window)) => {
                    // Subscribing again (the server came back, or a kept thread is shown
                    // again), the entries that didn't change keep their revisions, so views
                    // don't build them again.
                    this.strip_local();
                    let previous = this.take_window(window, cx);
                    if previous.config_options() != this.view.config_options()
                        || previous.modes() != this.view.modes()
                    {
                        this.config_revision += 1;
                    }
                    this.entry_revisions.truncate(this.view.entries.len());
                    let changed: Vec<usize> = (0..this.view.entries.len())
                        .filter(|index| {
                            *index >= this.entry_revisions.len()
                                || previous.entries.get(*index) != this.view.entries.get(*index)
                        })
                        .collect();
                    for index in changed {
                        this.note_changed(index..index + 1);
                    }
                    let queued = this.queued_updates.take().unwrap_or_default();
                    for update in queued {
                        this.apply_server_update(update);
                    }
                    this.place_local();
                    this.resend_cut_off(cx);
                    this.save_unsent(cx);
                    this.copy_changed(cx);
                    cx.notify();
                }
                Ok(Response::ThreadResumed { copy }) => this.take_resumed(copy, cx),
                Ok(response) => this.fail(format!("unexpected response: {response:?}"), cx),
                // Not connected yet (a thread drawn from the local copy as the app starts), or
                // no longer: the connection subscribes it again as it opens
                // (`reconnected`), so this isn't the agent failing. Marking it failed kept
                // "couldn't start" over the thread after the connection came up.
                Err(error) if this.client.read(cx).connection().is_none() => {
                    log::info!("thread subscription waits for the connection: {error:#}");
                    this.queued_updates = None;
                }
                Err(error) => this.fail(format!("{error:#}"), cx),
            })
            .ok();
        });
    }

    pub fn client(&self) -> &Entity<ServerClient> {
        &self.client
    }

    /// Whether it subscribes again as soon as the server is back, so the connection asks for
    /// it as it opens ([`ServerClient::subscribe_thread`]).
    pub(crate) fn subscribes_when_connected(&self) -> bool {
        matches!(self.connection, Some(ConnectionId::Thread(_))) && !self.is_unwatched
    }

    /// The server is back. Threads pick up where they are; login sessions ended with the
    /// old connection.
    pub(crate) fn reconnected(&mut self, cx: &mut Context<Self>) {
        match self.connection {
            // A thread only kept here waits to be shown: subscribing would count it as open,
            // keeping its agent running.
            Some(ConnectionId::Thread(_)) if self.is_unwatched => self.needs_subscription = true,
            Some(ConnectionId::Thread(_)) => self.subscribe(cx),
            // A card's session outlives the connection; the app's own ended with it.
            Some(ConnectionId::LoginSession(_)) if !self.owns_login_session => self.subscribe(cx),
            Some(ConnectionId::LoginSession(_)) => self.closed(cx),
            None => {}
        }
    }

    pub(crate) fn apply_update(&mut self, update: ThreadUpdate, cx: &mut Context<Self>) {
        match &mut self.queued_updates {
            Some(queued) => queued.push(update),
            None => {
                self.apply(update);
                self.save_unsent(cx);
                cx.notify();
            }
        }
    }

    fn apply(&mut self, update: ThreadUpdate) {
        self.strip_local();
        self.apply_server_update(update);
        self.place_local();
    }

    /// Applies an update to the thread as the server sent it, this app's own taken out.
    fn apply_server_update(&mut self, update: ThreadUpdate) {
        self.note_revision(update.revision);
        if update
            .state
            .iter()
            .any(|change| matches!(change, StateChange::Status(_)))
        {
            self.server_status = None;
        }
        let shortened = self.hold_update(&update);
        // The server sends a field only when it changed.
        if update.changes_settings() {
            self.config_revision += 1;
        }
        let changed: Vec<usize> = update.changed_entries().collect();
        self.view.apply(update);
        self.held_update(shortened);
        self.entry_revisions.truncate(self.view.entries.len());
        for index in changed {
            self.note_changed(index..index + 1);
        }
    }

    fn note_changed(&mut self, range: std::ops::Range<usize>) {
        for index in range {
            if index >= self.view.entries.len() {
                break;
            }
            self.next_revision += 1;
            if index < self.entry_revisions.len() {
                self.entry_revisions[index] = self.next_revision;
            } else {
                self.entry_revisions.resize(index, 0);
                self.entry_revisions.push(self.next_revision);
            }
        }
    }

    /// Raised whenever [`ThreadView::config_options`] change.
    pub fn config_revision(&self) -> u64 {
        self.config_revision
    }

    /// A view of the thread opened, shown or kept hidden.
    pub(crate) fn add_view(&mut self, kept: bool, cx: &mut Context<Self>) {
        *self.views_mut(kept) += 1;
        self.sync_watching(cx);
    }

    pub(crate) fn remove_view(&mut self, kept: bool, cx: &mut Context<Self>) {
        let views = self.views_mut(kept);
        *views = views.saturating_sub(1);
        self.sync_watching(cx);
    }

    /// A view stops showing the thread but is kept, to show it again at once, or is shown
    /// again. While only kept views have it, the server doesn't count it as open: its agent
    /// stops once idle, and an empty draft is removed. Its changes still come.
    pub(crate) fn set_view_kept(&mut self, kept: bool, cx: &mut Context<Self>) {
        let views = self.views_mut(!kept);
        *views = views.saturating_sub(1);
        *self.views_mut(kept) += 1;
        self.sync_watching(cx);
    }

    fn views_mut(&mut self, kept: bool) -> &mut usize {
        if kept {
            &mut self.kept_views
        } else {
            &mut self.shown_views
        }
    }

    /// Tells the server whether the thread is open here. Held without any view ever (a
    /// subthread's row), it counts as open, as it always has. Once only kept, it's open again
    /// only when a view shows it: the last kept view closing mustn't start a stopped agent
    /// just before the subscription ends.
    fn sync_watching(&mut self, cx: &mut Context<Self>) {
        let Some(connection @ ConnectionId::Thread(_)) = self.connection else {
            return;
        };
        let unwatched = self.shown_views == 0 && (self.kept_views > 0 || self.is_unwatched);
        if unwatched == self.is_unwatched {
            return;
        }
        self.is_unwatched = unwatched;
        if self.needs_subscription {
            if !unwatched {
                self.needs_subscription = false;
                self.subscribe(cx);
            }
            return;
        }
        let request = if unwatched {
            Request::UnwatchThread(connection)
        } else {
            Request::WatchThread(connection)
        };
        self.client.read(cx).send(request, cx);
    }

    /// Each entry's revision: a view has an entry as it is when it has its revision.
    pub fn entry_revisions(&self) -> &[u64] {
        &self.entry_revisions
    }

    pub(crate) fn closed(&mut self, cx: &mut Context<Self>) {
        self.fail("The agent's connection closed.".to_string(), cx);
    }

    #[cfg(test)]
    pub(crate) fn set_entries_for_test(
        &mut self,
        entries: Vec<agentz_protocol::thread::Entry>,
        cx: &mut Context<Self>,
    ) {
        self.view.entries = entries;
        self.local.server_entries = self.view.entries.len();
        self.held = window::Held::default();
        self.entry_revisions.clear();
        self.note_changed(0..self.view.entries.len());
        // This app's own go after them again.
        self.settle_local(cx);
    }

    /// Adds an entry as one streaming in would: the others keep their revisions.
    #[cfg(test)]
    pub(crate) fn push_entry_for_test(
        &mut self,
        entry: agentz_protocol::thread::Entry,
        cx: &mut Context<Self>,
    ) {
        self.view.entries.push(entry);
        self.local.server_entries = self.view.entries.len();
        let index = self.view.entries.len() - 1;
        self.note_changed(index..index + 1);
        cx.notify();
    }

    /// Changes an entry as one streaming in would: the others keep their revisions.
    #[cfg(test)]
    pub(crate) fn replace_entry_for_test(
        &mut self,
        index: usize,
        entry: agentz_protocol::thread::Entry,
        cx: &mut Context<Self>,
    ) {
        self.view.entries[index] = entry;
        self.note_changed(index..index + 1);
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_working_for_test(&mut self, working: bool, cx: &mut Context<Self>) {
        self.view.state.turn_started_at = working.then(crate::clock::now);
        self.view.state.turn_started_entries = self.view.entries.len();
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_turn_error_for_test(&mut self, error: &str, cx: &mut Context<Self>) {
        self.fail_turn_for_test(projects::TurnFailure::Other, error, cx);
    }

    /// Ends a turn that began after the user's last message with a failure, as the server
    /// tells it.
    #[cfg(test)]
    pub(crate) fn fail_turn_for_test(
        &mut self,
        kind: projects::TurnFailure,
        error: &str,
        cx: &mut Context<Self>,
    ) {
        use agentz_protocol::thread::{Entry, FailedMessage, FailedTurn, TurnOutcome, TurnTime};

        let entries = &self.view.entries;
        let entries_end = entries.len();
        let entries_start = self
            .view
            .state
            .finished_turns
            .last()
            .map_or(0, |turn| turn.entries_end)
            .max(
                entries
                    .iter()
                    .rposition(|entry| matches!(entry, Entry::UserMessage(_)))
                    .map_or(0, |message| message + 1),
            );
        let state = &mut self.view.state;
        state.turn_started_at = None;
        state.turn_error = Some(error.to_string().into());
        state.failed_message = Some(FailedMessage::TurnFailed);
        state.finished_turns.push(TurnTime {
            entries_start,
            entries_end,
            duration: std::time::Duration::from_secs(48),
            agent: None,
            model: None,
            effort: None,
            model_changes: Vec::new(),
            outcome: TurnOutcome::Failed,
            ended_at: Some(crate::clock::now()),
            failure: Some(FailedTurn {
                kind,
                message: error.to_string(),
                verification_url: None,
            }),
        });
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn update_state_for_test(
        &mut self,
        update: impl FnOnce(&mut agentz_protocol::thread::ThreadState),
        cx: &mut Context<Self>,
    ) {
        update(&mut self.view.state);
        self.config_revision += 1;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_status_for_test(&mut self, status: ConnectionStatus, cx: &mut Context<Self>) {
        self.view.state.status = status;
        cx.notify();
    }

    /// Sets the permission requests as a state update would: no entry changes with them.
    #[cfg(test)]
    pub(crate) fn set_permission_requests_for_test(
        &mut self,
        requests: Vec<agentz_protocol::thread::PermissionRequest>,
        cx: &mut Context<Self>,
    ) {
        self.view.state.permission_requests = requests;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_queued_messages_for_test(
        &mut self,
        messages: Vec<agentz_protocol::thread::QueuedMessage>,
        steering: bool,
        cx: &mut Context<Self>,
    ) {
        self.view.state.queued_messages = messages;
        self.view.state.steering_queued = steering;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn set_steering_messages_for_test(
        &mut self,
        messages: Vec<agentz_protocol::thread::QueuedMessage>,
        cx: &mut Context<Self>,
    ) {
        self.view.state.steering_messages = messages;
        cx.notify();
    }

    fn fail(&mut self, error: String, cx: &mut Context<Self>) {
        self.queued_updates = None;
        if self.server_status.is_none() {
            self.server_status = Some(self.view.state.status.clone());
        }
        self.view.state.status = ConnectionStatus::Failed(error.into());
        self.view.state.turn_started_at = None;
        cx.notify();
    }

    fn request(&self, request: impl FnOnce(ConnectionId) -> Request, cx: &App) {
        match self.connection {
            Some(connection) => self.client.read(cx).send(request(connection), cx),
            None => log::warn!("the agent's connection hasn't opened yet"),
        }
    }

    /// A request whose answer the caller waits for: `Ok` once the server did it.
    fn request_with_answer(
        &self,
        request: impl FnOnce(ConnectionId) -> Request,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, anyhow::Result<()>> {
        use futures::FutureExt as _;
        let Some(connection) = self.connection else {
            return futures::future::ready(Err(anyhow!(
                "the agent's connection hasn't opened yet"
            )))
            .boxed();
        };
        let response = self.client.read(cx).request(request(connection));
        async move {
            match response.await? {
                Response::Ok => Ok(()),
                response => Err(anyhow!("unexpected response: {response:?}")),
            }
        }
        .boxed()
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.request(Request::Reload, cx)
    }

    pub fn reauthenticate(&mut self, cx: &mut Context<Self>) {
        self.request(Request::Reauthenticate, cx)
    }

    pub fn logout(&mut self, cx: &mut Context<Self>) {
        self.request(Request::Logout, cx)
    }

    /// The answer says whether the login started, not how it went: that's the thread's state.
    pub fn authenticate(
        &self,
        method_id: acp::AuthMethodId,
        meta: Option<acp::Meta>,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, anyhow::Result<()>> {
        self.request_with_answer(
            |connection| Request::Authenticate {
                connection,
                method_id,
                meta,
            },
            cx,
        )
    }

    pub fn cancel_authentication(&mut self, cx: &mut Context<Self>) {
        self.request(Request::CancelAuthentication, cx)
    }

    pub fn respond_to_elicitation(
        &mut self,
        elicitation: u64,
        action: acp::ElicitationAction,
        cx: &mut Context<Self>,
    ) {
        self.request(
            |connection| Request::RespondToElicitation {
                connection,
                elicitation,
                action,
            },
            cx,
        )
    }

    /// Answers a secret card on the thread's own server. Its error is only ever one of the
    /// known `SECRET_*` messages ([`secret_answer_error`]), never what was typed.
    pub fn answer_secret_request(
        &mut self,
        request: u64,
        answer: SecretAnswer,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), &'static str>> {
        let response = self.request_with_answer(
            |connection| Request::AnswerSecretRequest {
                connection,
                request,
                answer,
            },
            cx,
        );
        cx.background_spawn(async move {
            response
                .await
                .map_err(|error| secret_answer_error(&format!("{error:#}")))
        })
    }

    /// Saves a secret the user adds to a message to a private file on the thread's machine
    /// (`design/upstream-features`, topic 5 A), answering its path. Errors are only the known
    /// `SECRET_*` messages ([`secret_answer_error`]), never what was typed.
    pub fn save_message_secret(
        &mut self,
        value: SecretValue,
        cx: &mut Context<Self>,
    ) -> Task<Result<std::path::PathBuf, &'static str>> {
        let Some(connection) = self.connection else {
            return Task::ready(Err(secret_answer_error("")));
        };
        let response = self
            .client
            .read(cx)
            .request(Request::SaveMessageSecret { connection, value });
        cx.background_spawn(async move {
            match response.await {
                Ok(Response::SecretFile { path }) => Ok(path),
                Ok(_) => Err(secret_answer_error("")),
                Err(error) => Err(secret_answer_error(&format!("{error:#}"))),
            }
        })
    }

    /// Deletes a saved secret's files at once (its row's Delete Now).
    pub fn delete_secret_files(&mut self, request: u64, cx: &mut Context<Self>) -> Task<()> {
        let response = self.request_with_answer(
            |connection| Request::DeleteSecretFiles {
                connection,
                request,
            },
            cx,
        );
        cx.background_spawn(async move {
            if let Err(error) = response.await {
                log::error!("deleting a secret's files failed: {error:#}");
            }
        })
    }

    pub fn dismiss_elicitation(&mut self, elicitation: u64, cx: &mut Context<Self>) {
        self.request(
            |connection| Request::DismissElicitation {
                connection,
                elicitation,
            },
            cx,
        )
    }

    pub fn dismiss_notice(&mut self, notice: u64, cx: &mut Context<Self>) {
        self.request(
            |connection| Request::DismissNotice { connection, notice },
            cx,
        )
    }

    /// The server's id for the connection, once it's open.
    pub fn connection(&self) -> Option<ConnectionId> {
        self.connection
    }

    /// Runs a terminal login method on the agent's machine, in [`TerminalKey::Login`].
    ///
    /// [`TerminalKey::Login`]: agentz_protocol::terminal::TerminalKey::Login
    pub fn terminal_login(
        &self,
        method_id: acp::AuthMethodId,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, anyhow::Result<()>> {
        self.request_with_answer(
            |connection| Request::TerminalLogin {
                connection,
                method_id,
            },
            cx,
        )
    }

    pub fn retry_session(&mut self, cx: &mut Context<Self>) {
        self.request(Request::RetrySession, cx)
    }

    /// Sends the message that didn't get through again.
    pub fn retry_message(&mut self, cx: &mut Context<Self>) {
        self.request(Request::RetryMessage, cx)
    }

    /// Makes the thread's new worktree or pasture again, from the step that failed.
    pub fn retry_workspace_setup(&mut self, cx: &mut Context<Self>) {
        self.thread_request(Request::RetryWorkspaceSetup, cx)
    }

    /// Gives up on the thread's new worktree or pasture: its first message goes to the agent
    /// in the folder it's in.
    pub fn use_local(&mut self, cx: &mut Context<Self>) {
        self.thread_request(Request::UseLocal, cx)
    }

    /// A request about the thread itself, which a login session has none of.
    fn thread_request(&self, request: impl FnOnce(ThreadId) -> Request, cx: &App) {
        if let Some(ConnectionId::Thread(thread_id)) = self.connection {
            self.client.read(cx).send(request(thread_id), cx);
        }
    }

    /// Goes on without a conversation the next message would have brought: the one made at
    /// `made_at`.
    pub fn drop_handoff(&mut self, made_at: std::time::SystemTime, cx: &mut Context<Self>) {
        self.request(
            |connection| Request::DropHandoff {
                connection,
                made_at,
            },
            cx,
        )
    }

    /// Asks the agent to stop work it lets be stopped, such as a command it left running in
    /// the background, without stopping its turn.
    pub fn cancel_tool_call(&mut self, tool_call_id: acp::ToolCallId, cx: &mut Context<Self>) {
        self.request(
            |connection| Request::CancelToolCall {
                connection,
                tool_call_id,
            },
            cx,
        )
    }

    pub fn clear_plan(&mut self, cx: &mut Context<Self>) {
        self.request(Request::ClearPlan, cx)
    }

    pub fn set_config_option(
        &mut self,
        config_id: acp::SessionConfigId,
        value: acp::SessionConfigOptionValue,
        cx: &mut Context<Self>,
    ) {
        self.request(
            |connection| Request::SetConfigOption {
                connection,
                config_id,
                value,
            },
            cx,
        )
    }

    pub fn set_mode(&mut self, mode_id: acp::SessionModeId, cx: &mut Context<Self>) {
        self.request(
            |connection| Request::SetMode {
                connection,
                mode_id,
            },
            cx,
        )
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.request(Request::Cancel, cx)
    }

    /// Stops the turn and every subthread the thread delegated that hasn't ended.
    pub fn cancel_with_subthreads(&mut self, cx: &mut Context<Self>) {
        self.request(Request::CancelWithSubthreads, cx)
    }

    pub fn remove_queued_message(&mut self, id: u64, cx: &mut Context<Self>) {
        self.request(
            |connection| Request::RemoveQueuedMessage { connection, id },
            cx,
        )
    }

    /// Replaces a queued message's prompt, keeping its place in the queue.
    /// Changes the queued message, unless it was sent meanwhile.
    pub fn update_queued_message(
        &self,
        id: u64,
        prompt: Vec<agentz_protocol::PromptPart>,
        cx: &App,
    ) -> futures::future::BoxFuture<'static, anyhow::Result<()>> {
        self.request_with_answer(
            |connection| Request::UpdateQueuedMessage {
                connection,
                id,
                prompt,
            },
            cx,
        )
    }

    pub fn send_queued_message_now(&mut self, id: u64, cx: &mut Context<Self>) {
        self.request(
            |connection| Request::SendQueuedMessageNow { connection, id },
            cx,
        )
    }

    pub fn clear_queue(&mut self, cx: &mut Context<Self>) {
        self.request(Request::ClearQueue, cx)
    }

    pub fn respond_to_permission(
        &mut self,
        tool_call_id: &acp::ToolCallId,
        option_id: acp::PermissionOptionId,
        cx: &mut Context<Self>,
    ) {
        let tool_call_id = tool_call_id.clone();
        self.request(
            |connection| Request::RespondToPermission {
                connection,
                tool_call_id,
                option_id,
            },
            cx,
        )
    }
}
