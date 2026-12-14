//! A copy's renewal on a target (design/mcp-auth topic 10 B): when a hop's request
//! needs a token the copy can't serve — refused upstream, or too near its end — the
//! copy's `source.pull` asks the owner for a fresh one, over the same TLS-pinned
//! listener an account sync's pull uses. One flight per server at a time: the hops
//! that arrive while it runs share its answer, and a flight id keeps a late pull
//! answer or wait timer from touching a newer flight's waiters.
//!
//! When there's no pull to make — the owner listens nowhere the copy knows — the
//! copy's row says `renewal_requested` instead, and the app pushes a fresh copy over
//! `Store`, unblocking the hops that waited (bounded: a request doesn't hang for the
//! app). The same ask answers a pull that failed while a client is connected to push.
//! The sweep on `account_sync_tick` asks the owner (or the app) ahead of expiry, at
//! most every [`SWEEP_EVERY`] per copy.

use std::time::{Duration, Instant, SystemTime};

use agentz_client::network::PulledLogin;
use agentz_protocol::account_sync::SyncPull;
use anyhow::{Result, anyhow};
use futures::channel::oneshot;

use super::Server;
use crate::mcp_auth;
use crate::mcp_proxy::Access;

/// A copy is pulled when its token ends within this of a hop wanting it.
const COPY_PULL_WITHIN: Duration = Duration::from_secs(5 * 60);
/// The sweep pulls — or asks the app for — a copy this near its end.
const SWEEP_WITHIN: Duration = Duration::from_secs(5 * 60);
/// …at most this often per copy, whether it pulled or only asked.
const SWEEP_EVERY: Duration = Duration::from_secs(5 * 60);
/// A hop with no pull to make waits this long for the app to push a copy.
const PUSH_WAIT: Duration = Duration::from_secs(60);

/// One in-flight renewal for a server's copy (`Server::mcp_pulls`): the hops waiting
/// for it, and the identity checks that keep a stale answer from doing harm.
pub(in crate::server) struct McpPullFlight {
    /// Which flight this is — a late pull result or push-wait timer only ever drains
    /// its own.
    id: u64,
    /// The copy's address when it started — waiters never get another URL's token.
    url: String,
    /// The copy's revision when it started — a newer grant means it isn't this
    /// flight's to end.
    revision: SystemTime,
    /// The hops waiting on it.
    pub(super) waiters: Vec<oneshot::Sender<Access>>,
}

/// What `waiters` get, decided once.
enum FlightEnd {
    /// Answer each waiter from the grant that stands now (`rejected` still kept out).
    Current(Option<String>),
    /// Every waiter gets this.
    Access(Access),
}

impl Server {
    /// `mcp_access` for a copy (`grant.source.is_some()`): the token while it still
    /// works; a pull to the owner when the hop's token was refused or the copy is
    /// within [`COPY_PULL_WITHIN`] of its end — a still-valid token serves while the
    /// fresh copy is fetched behind it, a refused or dead one waits on the flight.
    /// A flight already running takes the hop's answer with it.
    pub(in crate::server) fn mcp_copy_access(
        &mut self,
        name: String,
        url: String,
        rejected: Option<String>,
        reply: oneshot::Sender<Access>,
    ) {
        let (revision, pull, rejected_token, waiting) = {
            let Some(grant) = self.mcp_auth.grant(&name, &url) else {
                if reply.send(Access::Anonymous).is_err() {
                    log::debug!("an mcp access answer went nowhere");
                }
                return;
            };
            let rejected_now = rejected.as_deref() == Some(grant.tokens.access_token.as_str());
            let due = grant
                .tokens
                .expires_at
                .is_some_and(|expires_at| expires_at <= SystemTime::now() + COPY_PULL_WITHIN);
            let expired = grant
                .tokens
                .expires_at
                .is_some_and(|expires_at| expires_at <= SystemTime::now());
            if !rejected_now && !due {
                if reply
                    .send(Access::Token(grant.tokens.access_token.clone()))
                    .is_err()
                {
                    log::debug!("an mcp access answer went nowhere");
                }
                return;
            }
            // Not refused and still good: the hop takes it now; the flight runs for
            // what's next, not for this request.
            let waiting = if rejected_now || expired {
                Some(reply)
            } else {
                if reply
                    .send(Access::Token(grant.tokens.access_token.clone()))
                    .is_err()
                {
                    log::debug!("an mcp access answer went nowhere");
                }
                None
            };
            (
                mcp_auth::revision(grant),
                grant.source.as_ref().and_then(|source| source.pull.clone()),
                rejected_now.then(|| grant.tokens.access_token.clone()),
                waiting,
            )
        };
        if let Some(flight) = self.mcp_pulls.get_mut(&name)
            && flight.url == url
        {
            if let Some(reply) = waiting {
                flight.waiters.push(reply);
            }
            return;
        }
        let flight = self.next_mcp_flight();
        self.mcp_pulls.insert(
            name.clone(),
            McpPullFlight {
                id: flight,
                url: url.clone(),
                revision,
                waiters: waiting.into_iter().collect(),
            },
        );
        if pull.as_ref().is_some_and(|pull| !pull.addresses.is_empty()) {
            self.start_mcp_pull(&name, &url, flight, rejected_token);
        } else {
            // No way to ask the owner: the row asks the app to push, and the hops
            // wait for the push's `Store` — bounded, so a request can't hang on it.
            self.mcp_auth.copy_rejected(&name);
            self.hold_for_mcp_push(&name, flight);
        }
    }

    /// The flight number the next pull or push-wait runs as.
    fn next_mcp_flight(&mut self) -> u64 {
        self.mcp_pull_flights = self.mcp_pull_flights.wrapping_add(1);
        self.mcp_pull_flights
    }

    /// The row asks the app to push, and the flight's hops wait on it — bounded, so a
    /// request can't hang on the app being open.
    fn hold_for_mcp_push(&mut self, name: &str, flight: u64) {
        self.refresh_sign_in_statuses();
        self.send_changes();
        let wait_name = name.to_string();
        self.spawn_then(
            async move {
                tokio::time::sleep(PUSH_WAIT).await;
                (wait_name, flight)
            },
            |server, (name, flight)| server.mcp_push_wait_ended(&name, flight),
        );
    }

    /// `flight`'s wait is up (or its pull never started): it ends only if it's still
    /// the flight — a `Store` or a newer flight may have already taken the waiters.
    pub(super) fn mcp_push_wait_ended(&mut self, name: &str, flight: u64) {
        if self.mcp_pulls.get(name).map(|flight| flight.id) != Some(flight) {
            return;
        }
        let Some(flight) = self.mcp_pulls.remove(name) else {
            return;
        };
        for reply in flight.waiters {
            if reply.send(Access::Later).is_err() {
                log::debug!("an mcp access answer went nowhere");
            }
        }
    }

    /// `name`'s copy is being replaced or its server went: the flight's hops answer
    /// from what stands — a local login's fresh grant included — and the flight ends.
    /// Called on local sign-in, server removal and config change. A save that left
    /// the copy standing leaves its flight alone.
    pub(in crate::server) fn release_mcp_pull(&mut self, name: &str) {
        let Some(flight) = self.mcp_pulls.get(name) else {
            return;
        };
        let still_the_copy = self.mcp_auth.grant(name, &flight.url).is_some_and(|grant| {
            grant.source.is_some() && mcp_auth::revision(grant) == flight.revision
        });
        if still_the_copy {
            return;
        }
        let Some(flight) = self.mcp_pulls.remove(name) else {
            return;
        };
        for reply in flight.waiters {
            let answer = self.copy_access_answer(name, &flight.url, None);
            if reply.send(answer).is_err() {
                log::debug!("an mcp access answer went nowhere");
            }
        }
    }

    /// A pull to `name`'s owner for a fresh copy (the flight is already parked in
    /// `mcp_pulls`). `rejected` is the copy token the upstream refused — the owner is
    /// told its revision, and the answer is checked against it: an answer still
    /// carrying it is dead, not stored.
    fn start_mcp_pull(&mut self, name: &str, url: &str, flight: u64, rejected: Option<String>) {
        let Some((source_id, pull, rejected_revision)) =
            self.mcp_auth.grant(name, url).and_then(|grant| {
                let source = grant.source.as_ref()?;
                Some((
                    source.machine_id.clone(),
                    source.pull.clone()?,
                    rejected.as_ref().map(|_| mcp_auth::revision(grant)),
                ))
            })
        else {
            self.mcp_push_wait_ended(name, flight);
            return;
        };
        self.mcp_pulled_at.insert(name.to_string(), Instant::now());
        let pull_request = SyncPull::McpSignIn {
            server: name.to_string(),
            url: url.to_string(),
            rejected_revision,
        };
        let pulled = {
            let machine_id = source_id.clone();
            async move {
                for address in &pull.addresses {
                    // Failures aren't logged here — an unreachable owner is ordinary
                    // (asleep, offline), and the address is its own business.
                    if let Ok(pulled) = agentz_client::network::pull_synced_login(
                        address,
                        &machine_id,
                        &pull.fingerprint,
                        &pull.token,
                        pull_request.clone(),
                    )
                    .await
                    {
                        return Ok(pulled);
                    }
                }
                Err(anyhow!("its owner isn't reachable"))
            }
        };
        let name = name.to_string();
        let url = url.to_string();
        self.spawn_then(pulled, move |server, result: Result<PulledLogin>| {
            server.finish_mcp_pull(&name, &url, flight, source_id, rejected, result);
        });
    }

    /// The pull's answer meets the copy it was for. The flight id keeps a late answer
    /// off a newer flight's waiters; the grant is checked — same owner, same revision,
    /// same address — before the answer does anything, so a copy that was replaced or
    /// a local sign-in that landed while the pull ran is never undone by it.
    fn finish_mcp_pull(
        &mut self,
        name: &str,
        url: &str,
        flight: u64,
        owner_id: String,
        rejected: Option<String>,
        result: Result<PulledLogin>,
    ) {
        if self.mcp_pulls.get(name).map(|flight| flight.id) != Some(flight) {
            return;
        }
        let Some(parked) = self.mcp_pulls.remove(name) else {
            return;
        };
        let still_the_copy = self.mcp_auth.grant(name, url).is_some_and(|grant| {
            mcp_auth::revision(grant) == parked.revision
                && grant
                    .source
                    .as_ref()
                    .is_some_and(|source| source.machine_id == owner_id)
        });
        let mut end = FlightEnd::Current(rejected.clone());
        if !still_the_copy {
            // Something newer stands — a fresh copy, this machine's own sign-in, or
            // nothing: the waiters take what stands, the answer is dropped.
        } else {
            match result {
                Ok(PulledLogin::McpSignIn(copy)) => {
                    let ours = copy.target_id == self.machine.id
                        && copy.server == name
                        && copy.url == url
                        && copy.machine_id == owner_id;
                    let stale = rejected.as_deref() == Some(copy.access_token.as_str());
                    if ours && !stale {
                        if let Err(error) = self.store_mcp_copy(*copy) {
                            log::info!("keeping \"{name}\"'s pulled copy: {error:#}");
                        }
                        // Whether it stored or an own sign-in won the race, the hops
                        // get what stands now — a stale copy never lands on a newer.
                    } else if stale {
                        // The owner sent back the token that was just refused — its
                        // renewal couldn't produce a fresh one, and a transient error
                        // there looks exactly the same. The grant stays: the hops get
                        // a retryable answer and the row asks the app for a copy.
                        self.mcp_auth.copy_rejected(name);
                        self.refresh_sign_in_statuses();
                        self.send_changes();
                        end = FlightEnd::Access(Access::Later);
                    } else {
                        log::info!(
                            "\"{name}\"'s pull answered with a copy that isn't this machine's"
                        );
                    }
                }
                Ok(PulledLogin::Stopped) => {
                    self.mcp_source_stopped(name, url, &owner_id);
                    end = FlightEnd::Access(Access::Gone);
                }
                Ok(_) => {
                    log::info!("\"{name}\"'s pull answered with the wrong kind");
                }
                Err(_) => {
                    // The owner didn't answer: nothing dynamic is logged.
                    if rejected.is_some() && !self.clients.is_empty() {
                        // A refused token and an app that can push: the row asks for
                        // one and the hops keep waiting on it, bounded as usual.
                        self.mcp_auth.copy_rejected(name);
                        self.mcp_pulls.insert(
                            name.to_string(),
                            McpPullFlight {
                                id: flight,
                                url: parked.url.clone(),
                                revision: parked.revision,
                                waiters: parked.waiters,
                            },
                        );
                        self.hold_for_mcp_push(name, flight);
                        return;
                    }
                    log::info!("asking for \"{name}\"'s sign-in copy didn't reach its owner");
                    if rejected.is_none() {
                        // A proactive pull that failed leaves a still-valid copy to
                        // serve — it wasn't a rejection, so nothing is requested.
                        end = FlightEnd::Current(None);
                    }
                }
            }
        }
        let answer = match end {
            FlightEnd::Current(rejected) => self.copy_access_answer(name, url, rejected.as_deref()),
            FlightEnd::Access(access) => access,
        };
        for reply in parked.waiters {
            if reply.send(answer.clone()).is_err() {
                log::debug!("an mcp access answer went nowhere");
            }
        }
    }

    /// The sweep (`account_sync_tick`): copies within [`SWEEP_WITHIN`] of their end
    /// get a fresh one — pulled where the owner can be reached, asked of the app
    /// (`renewal_requested`) where it can't — at most every [`SWEEP_EVERY`] either way.
    pub(in crate::server) fn pull_expiring_mcp_copies(&mut self) {
        let now = SystemTime::now();
        let due: Vec<(String, String)> = self
            .mcp_auth
            .grants()
            .iter()
            .filter(|grant| {
                grant.source.is_some()
                    && grant
                        .tokens
                        .expires_at
                        .is_some_and(|expires_at| expires_at <= now + SWEEP_WITHIN)
            })
            .map(|grant| (grant.name.clone(), grant.url.clone()))
            .collect();
        for (name, url) in due {
            if self.mcp_pulls.contains_key(&name)
                || self
                    .mcp_pulled_at
                    .get(&name)
                    .is_some_and(|at| at.elapsed() < SWEEP_EVERY)
            {
                continue;
            }
            let revision = self.mcp_auth.grant(&name, &url).map(mcp_auth::revision);
            let pullable = self
                .mcp_auth
                .grant(&name, &url)
                .and_then(|grant| grant.source.as_ref())
                .and_then(|source| source.pull.as_ref())
                .is_some_and(|pull| !pull.addresses.is_empty());
            if pullable && let Some(revision) = revision {
                let flight = self.next_mcp_flight();
                self.mcp_pulls.insert(
                    name.clone(),
                    McpPullFlight {
                        id: flight,
                        url: url.clone(),
                        revision,
                        waiters: Vec::new(),
                    },
                );
                self.start_mcp_pull(&name, &url, flight, None);
            } else {
                // No pull to make and the copy is due: the app pushes the fresh one —
                // asked once per revision, throttled like a pull.
                self.mcp_pulled_at.insert(name.clone(), Instant::now());
                self.mcp_auth.copy_rejected(&name);
                self.refresh_sign_in_statuses();
                self.send_changes();
            }
        }
    }
}
