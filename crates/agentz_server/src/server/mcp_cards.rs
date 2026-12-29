//! The sign-in cards a thread shows while an agent's call waits on the user's answer
//! (design/mcp-auth topics 3+4): `agentz_mcp_server_sign_in` holds its call on one
//! ([`Server::wait_for_mcp_sign_in`]). `mcp_sign_in.rs` asks the rest of it: waits resolve
//! when a sign-in finishes, end on the card's "Not Now" or once a call has waited as long as
//! on any of agentZ's cards ([`Server::card_wait`]), and go with the server or the thread
//! that held them. A wait that ended without the sign-in marks its card
//! `notify_on_sign_in` — persisted with it, so the promise survives a restart — and the
//! sign-in landing later sends the call's agent one message, as a delegated task's result
//! goes.

use agentz_protocol::ConnectionId;
use agentz_protocol::mcp_sign_in::{McpSignInState, display_url};
use anyhow::{Context, Result, anyhow};
use futures::channel::oneshot;
use projects::{ThreadCreator, ThreadId};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::tools::MCP_SIGN_IN_TOOL;
use super::{FollowUp, Server};
use crate::mcp_auth;

/// A tool call holding on a sign-in's card.
pub(super) struct McpSignInWait {
    pub thread_id: ThreadId,
    /// The card's `requested_by` — the wait ends when that card's user answers it.
    pub tool_call_id: String,
    pub server: String,
    /// The server's address as the wait was taken — a wait doesn't outlive the
    /// configuration it was made on.
    pub url: String,
    /// Set when the wait was made, so a late timer ends only its own.
    pub generation: u64,
    pub reply: oneshot::Sender<serde_json::Value>,
}

/// The signed-in answer every wait on `server` gets.
fn signed_in(server: &str) -> serde_json::Value {
    json!({
        "server": server,
        "signedIn": true,
        "note": format!("{server} is signed in"),
    })
}

/// How a wait ended without the sign-in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ended {
    NotNow,
    /// The call can't wait longer; the user still may sign in.
    TimedOut,
}

/// What a card holds of the server's address: sha256 hex of it exactly — a query-only
/// change is still a change — while the raw URL never leaves the server.
pub(super) fn url_fingerprint(url: &str) -> String {
    crate::network::hex(&Sha256::digest(url.as_bytes()))
}

/// Whether `name` still names a sign-in with `fingerprint`'s address: `Some` whether
/// it's signed in, `None` once there's no such server (deleted, another address, or a
/// configured `Authorization` header — it signs nothing in).
fn sign_in_check(
    mcp_servers: &[agentz_protocol::mcp_servers::McpServer],
    mcp_auth: &mcp_auth::SignIns,
    name: &str,
    fingerprint: &str,
) -> Option<bool> {
    let server = mcp_servers.iter().find(|server| server.name == name)?;
    if !mcp_auth::can_sign_in(server) {
        return None;
    }
    let url = mcp_auth::sign_in_url(server)?;
    if !fingerprint.is_empty() && url_fingerprint(url) != fingerprint {
        return None;
    }
    Some(
        mcp_auth
            .status_for(server)
            .is_some_and(|status| status.state == McpSignInState::SignedIn),
    )
}

impl Server {
    /// Holds a tool call on `server`'s sign-in: the card shows under the call — the
    /// thread waits on it as on a pending question — and `reply` gets the call's
    /// answer once the sign-in lands, the user says Not Now, or [`Server::card_wait`]
    /// passes. A server already signed in answers at once, with no card.
    pub(crate) fn wait_for_mcp_sign_in(
        &mut self,
        thread_id: ThreadId,
        tool_call_id: String,
        server: String,
        reply: oneshot::Sender<serde_json::Value>,
    ) -> Result<()> {
        let mcp_server = self
            .mcp_servers
            .iter()
            .find(|mcp_server| mcp_server.name == server)
            .cloned()
            .with_context(|| format!("no MCP server named \"{server}\""))?;
        if !mcp_auth::can_sign_in(&mcp_server) {
            return Err(anyhow!("\"{server}\" can't take a sign-in"));
        }
        let url = mcp_auth::sign_in_url(&mcp_server)
            .with_context(|| format!("\"{server}\" can't take a sign-in"))?
            .to_string();
        if self
            .mcp_auth
            .status_for(&mcp_server)
            .is_some_and(|status| status.state == McpSignInState::SignedIn)
        {
            if reply.send(signed_in(&server)).is_err() {
                log::debug!("a sign-in wait's call went away before its answer");
            }
            return Ok(());
        }
        let Some(thread) = self.threads.get_mut(&thread_id) else {
            return Err(anyhow!("the thread isn't running"));
        };
        thread.add_mcp_sign_in_card(
            &server,
            display_url(&url),
            url_fingerprint(&url),
            Some(tool_call_id.clone()),
            true,
        );
        self.thread_changed(ConnectionId::Thread(thread_id));

        self.mcp_sign_in_wait_generation += 1;
        let generation = self.mcp_sign_in_wait_generation;
        self.mcp_sign_in_waits.push(McpSignInWait {
            thread_id,
            tool_call_id: tool_call_id.clone(),
            server,
            url,
            generation,
            reply,
        });
        let longest = self.card_wait();
        self.spawn_then(
            async move {
                tokio::time::sleep(longest).await;
                generation
            },
            move |server, generation| {
                server.mcp_sign_in_wait_expired(thread_id, &tool_call_id, generation);
            },
        );
        Ok(())
    }

    /// The wait's timer went off: it ends as Not Now ends it — only its own, a newer
    /// wait on the same call outlives its timer.
    fn mcp_sign_in_wait_expired(
        &mut self,
        thread_id: ThreadId,
        tool_call_id: &str,
        generation: u64,
    ) {
        let Some(position) = self.mcp_sign_in_waits.iter().position(|wait| {
            wait.thread_id == thread_id
                && wait.tool_call_id == tool_call_id
                && wait.generation == generation
        }) else {
            return;
        };
        let wait = self.mcp_sign_in_waits.remove(position);
        self.mcp_sign_in_wait_dropped(wait, Ended::TimedOut);
    }

    /// A test expires the wait on `(thread, call)` — through the timer's own path,
    /// generation check included, without sleeping its wait out.
    #[cfg(test)]
    pub(crate) fn mcp_sign_in_wait_gone(&mut self, thread_id: ThreadId, tool_call_id: &str) {
        if let Some(generation) = self
            .mcp_sign_in_waits
            .iter()
            .find(|wait| wait.thread_id == thread_id && wait.tool_call_id == tool_call_id)
            .map(|wait| wait.generation)
        {
            self.mcp_sign_in_wait_expired(thread_id, tool_call_id, generation);
        }
    }

    /// The card's "Not Now" (`McpSignInRequest::NotNow`): the call's wait ends like a
    /// timeout's does. With the wait already gone the card just loses its attention.
    pub(super) fn mcp_sign_in_not_now(
        &mut self,
        thread_id: ThreadId,
        server: &str,
        tool_call_id: &str,
    ) {
        if let Some(position) = self.mcp_sign_in_waits.iter().position(|wait| {
            wait.thread_id == thread_id
                && wait.server == server
                && wait.tool_call_id == tool_call_id
        }) {
            let wait = self.mcp_sign_in_waits.remove(position);
            // Not asked again until the user's next message, as on agentZ's other cards.
            self.refuse_target(thread_id, MCP_SIGN_IN_TOOL, wait.server.clone());
            self.mcp_sign_in_wait_dropped(wait, Ended::NotNow);
        } else if let Some(thread) = self.threads.get_mut(&thread_id)
            && thread.mcp_sign_in_wait_ended(tool_call_id, true)
        {
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
    }

    /// A wait ended without the sign-in: the call answers unsigned-in, the card stays
    /// (its Sign in still works) without its attention, marked to get the agent the
    /// message the answer promised.
    fn mcp_sign_in_wait_dropped(&mut self, wait: McpSignInWait, ended: Ended) {
        let mut answer = json!({
            "server": wait.server,
            "signedIn": false,
            "note": "The user hasn't signed in yet; agentZ will tell you when they do.",
        });
        if ended == Ended::TimedOut {
            answer["status"] = json!("waiting_for_user");
        }
        if wait.reply.send(answer).is_err() {
            log::debug!("a sign-in wait's call went away before its answer");
        }
        if let Some(thread) = self.threads.get_mut(&wait.thread_id)
            && thread.mcp_sign_in_wait_ended(&wait.tool_call_id, true)
        {
            self.thread_changed(ConnectionId::Thread(wait.thread_id));
        }
    }

    /// `name`'s sign-in finished (`refresh_sign_in_statuses` calls this on the
    /// transition): every wait on it answers signed in, its cards settle, and each
    /// card that was promised it gets the agent one message — as a delegated task's
    /// result goes, into a running turn or as the next prompt.
    pub(super) fn mcp_signed_in(&mut self, name: &str) {
        let mut waits = Vec::new();
        let mut kept = Vec::new();
        for wait in std::mem::take(&mut self.mcp_sign_in_waits) {
            if wait.server == name {
                waits.push(wait);
            } else {
                kept.push(wait);
            }
        }
        self.mcp_sign_in_waits = kept;
        for wait in waits {
            if wait.reply.send(signed_in(&wait.server)).is_err() {
                log::debug!("a sign-in wait's call went away before its answer");
            }
        }

        let mut changed_threads = Vec::new();
        let mut notify_threads = Vec::new();
        for (thread_id, thread) in self.threads.iter_mut() {
            let (changed, notify) = thread.settle_mcp_sign_in_cards(name);
            if changed {
                changed_threads.push(*thread_id);
            }
            if notify {
                notify_threads.push(*thread_id);
            }
        }
        for thread_id in changed_threads {
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
        for thread_id in notify_threads {
            self.mcp_sign_in_notify(thread_id, name);
        }
    }

    /// The message a declined wait was promised: "agentZ will tell you when they do" —
    /// sent like a delegated task's result, once per card that owed it.
    fn mcp_sign_in_notify(&mut self, thread_id: ThreadId, name: &str) {
        self.follow_ups
            .entry(thread_id)
            .or_default()
            .push_back(FollowUp {
                text: format!(
                    "The sign-in to \"{name}\" finished — the MCP server is ready to use."
                ),
                from: ThreadCreator::Server,
                task: None,
                question: None,
                mcp_notice: true,
            });
    }

    /// `name` went — deleted, or a save gave it another address or a configured
    /// `Authorization` header: its waits answer unsigned-in and its cards go with it.
    /// `keep_fingerprint` is [`url_fingerprint`] of the server's address after the
    /// change (`None` once there is none to sign in to): a wait or card made on
    /// exactly it — a save that changed nothing the sign-in sees — survives.
    pub(super) fn mcp_sign_in_server_gone(&mut self, name: &str, keep_url: Option<&str>) {
        let keep_fingerprint = keep_url.map(url_fingerprint);
        self.mcp_sign_in_release_waits(name, keep_url);
        for thread_id in self
            .threads
            .iter_mut()
            .filter_map(|(thread_id, thread)| {
                thread
                    .remove_mcp_sign_in_cards(name, keep_fingerprint.as_deref())
                    .then_some(*thread_id)
            })
            .collect::<Vec<_>>()
        {
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
    }

    /// `name`'s waits answer unsigned-in — the server went, its address changed, or its
    /// reach did (disabled or kept off); the calls still get an answer. Waits made on
    /// `keep_url` hold.
    pub(super) fn mcp_sign_in_release_waits(&mut self, name: &str, keep_url: Option<&str>) {
        let mut gone = Vec::new();
        let mut kept = Vec::new();
        for wait in std::mem::take(&mut self.mcp_sign_in_waits) {
            if wait.server == name && keep_url != Some(wait.url.as_str()) {
                gone.push(wait);
            } else {
                kept.push(wait);
            }
        }
        self.mcp_sign_in_waits = kept;
        for wait in gone {
            if wait
                .reply
                .send(json!({
                    "server": wait.server,
                    "signedIn": false,
                    "note": format!("\"{}\" changed or was removed before the sign-in finished.", wait.server),
                }))
                .is_err()
            {
                log::debug!("a sign-in wait's call went away before its answer");
            }
            // The card stays, but the released call was promised no message.
            if let Some(thread) = self.threads.get_mut(&wait.thread_id)
                && thread.mcp_sign_in_wait_ended(&wait.tool_call_id, false)
            {
                self.thread_changed(ConnectionId::Thread(wait.thread_id));
            }
        }
    }

    /// Whether one of the thread's calls waits on `name`'s sign-in.
    pub(super) fn waits_for_mcp_sign_in(&self, thread_id: ThreadId, name: &str) -> bool {
        self.mcp_sign_in_waits
            .iter()
            .any(|wait| wait.thread_id == thread_id && wait.server == name)
    }

    /// Whether the thread still holds a sign-in's message to send (tests).
    #[cfg(test)]
    pub(crate) fn mcp_sign_in_notice_pending(&self, thread_id: ThreadId) -> bool {
        self.follow_ups
            .get(&thread_id)
            .is_some_and(|follow_ups| follow_ups.iter().any(|follow_up| follow_up.mcp_notice))
    }

    /// Whether the thread holds a sign-in card (tests).
    #[cfg(test)]
    pub(crate) fn has_mcp_sign_in_card(&self, thread_id: ThreadId) -> bool {
        self.threads
            .get(&thread_id)
            .is_some_and(|thread| !thread.state.mcp_sign_in_cards.is_empty())
    }

    /// The cards a thread's transcript brought back meet the grants the machine has
    /// (`agent_threads` calls this once the file is in): a sign-in that finished while
    /// the thread was away settles its card — and delivers the message its wait was
    /// promised — and a server's end takes its cards with it. Only the thread the
    /// user opened is reconciled; nothing is started for this.
    pub(super) fn reconcile_mcp_sign_in_cards(&mut self, thread_id: ThreadId) {
        let Some(thread) = self.threads.get_mut(&thread_id) else {
            return;
        };
        let (changed, notify) = thread.reconcile_mcp_sign_in_cards(|server, fingerprint| {
            sign_in_check(&self.mcp_servers, &self.mcp_auth, server, fingerprint)
        });
        if changed {
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
        for name in notify {
            self.mcp_sign_in_notify(thread_id, &name);
        }
    }
}
