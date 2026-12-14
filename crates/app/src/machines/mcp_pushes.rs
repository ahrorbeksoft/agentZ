//! MCP sign-in sync's push (design/mcp-auth topic 10): while the app is open, a machine that
//! holds a server's sign-in shares its copy with the other machines that have the same server —
//! the source's server exports a copy for that machine (`McpSyncRequest::Export`), the target's
//! stores it (`Store`). A copy that can't reach its owner — no listener it can pull a fresh one
//! from — says `renewal_requested` on its row, and the app's push is what answers it.
//!
//! The push also unwinds — but only on what can be known for sure: `SourceStopped` to a target
//! whose connected owner definitely has no grant (it's still looking or mid-sign-in is not
//! that), `RemoveTarget` to an owner still listing a machine whose sign-in there is definitely
//! not this owner's copy (config moved or gone, a static `Authorization`, its own sign-in or
//! another's). An intermediate `Needs`/`Authenticating`/`Expired` or a status that hasn't
//! arrived yet never unwinds — `used_by` shows on the owner before the target's `Store` lands,
//! so a hair trigger would revoke the very pull token the push just made.
//!
//! With the app closed, a target's server pulls the copy itself over the owner's listener
//! (`agentz_server`'s mcp sync).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use agentz_protocol::mcp_servers::{McpServer, McpTransport};
use agentz_protocol::mcp_sign_in::{McpSignInState, McpSignInStatus};
use agentz_protocol::mcp_sync::McpSyncRequest;
use agentz_protocol::{Request, Response};
use anyhow::{Result, anyhow};
use collections::HashMap;
use gpui::{App, Context, Entity, Task};
use util::ResultExt as _;

use super::Machines;
use crate::server_client::ServerClient;

/// A server's sign-in copy on its way from one machine to another.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct McpPushKey {
    source: String,
    target: String,
    server: String,
}

/// What the last push (or the one in flight) for that copy was for: a failed push waits for
/// the copy's next change or a reconnection rather than repeating with every update.
pub(super) struct McpPush {
    /// The owner's revision it delivered.
    revision: SystemTime,
    /// The refused copy revision it answered, when it answered one.
    rejected: Option<SystemTime>,
    /// The target's address it delivered to — a config change makes it stale.
    url: String,
    /// Set when the task ends — an in-flight push isn't replaced by a newer revision (its
    /// `Store` may still be landing; the next update takes the newer one).
    done: Arc<AtomicBool>,
    /// The target showed the copy after this push — losing it means the push didn't last.
    delivered: bool,
    _task: Task<()>,
}

/// Which kind of unwind a `SourceStopped` or `RemoveTarget` is — a key's push is one
/// of each, not one total.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum McpStopKind {
    SourceStopped,
    RemoveTarget,
}

/// A `SourceStopped` or `RemoveTarget` in flight — sent once for as long as what asked for it
/// stands; the next `Machines` update sends another only if it still stands.
pub(super) struct McpStop {
    _task: Task<()>,
}

/// The address a remote MCP server is signed in at — nothing else takes a sign-in.
fn sign_in_url(server: &McpServer) -> Option<&str> {
    match &server.transport {
        McpTransport::Remote { url, .. } => Some(url),
        McpTransport::Local { .. } | McpTransport::Agentz => None,
    }
}

/// A server that could be synced: remote, taking a sign-in, without a static
/// `Authorization` of its own (which the machine already sends — a copy adds nothing).
fn syncable(server: &McpServer) -> Option<&str> {
    if server.has_static_authorization() {
        return None;
    }
    sign_in_url(server)
}

/// The revision a sign-in's status names: what a copy is renewed at, or signed in at.
fn revision(status: &McpSignInStatus) -> Option<SystemTime> {
    status
        .renewed_at
        .or(status.signed_in_at)
        .filter(|_| status.state == McpSignInState::SignedIn)
}

impl Machines {
    /// Pushes every sign-in copy its machines need — and the stops and cleanups the
    /// same change implies. Connected machines only, and only once each one's
    /// `mcp_servers` actually arrived — a list carried over a reconnect would unwind
    /// grants that still stand. An offline owner's grant on a target stands until it
    /// comes back (the copy keeps working while it can pull).
    pub(super) fn sync_mcp_sign_ins(&mut self, cx: &mut Context<Self>) {
        let mut connected: Vec<(String, Entity<ServerClient>)> = self
            .clients
            .iter()
            .filter(|client| client.read(cx).mcp_servers_received())
            .filter_map(|client| Some((client.read(cx).machine_id()?, client.clone())))
            .collect();
        // Sorted by machine id, so where two machines could own the copy the choice is
        // always the same one — no ping-pong between them.
        connected.sort_by(|a, b| a.0.cmp(&b.0));
        self.mcp_pushes.retain(|key, _| {
            connected.iter().any(|(id, _)| *id == key.target)
                && connected.iter().any(|(id, _)| *id == key.source)
        });
        self.mcp_stops.retain(|(key, _), _| {
            connected.iter().any(|(id, _)| *id == key.target)
                && connected.iter().any(|(id, _)| *id == key.source)
        });

        // Each syncable server's identity plus its status, cloned out of the reads.
        let servers_of = |client: &Entity<ServerClient>, cx: &App| {
            client
                .read(cx)
                .mcp_servers()
                .iter()
                .filter_map(|server| {
                    let url = syncable(server)?.to_string();
                    Some((server.name.clone(), url, server.sign_in.clone()))
                })
                .collect::<Vec<(String, String, Option<McpSignInStatus>)>>()
        };
        // The server `name` on `client`, however it's configured: its syncable address
        // (None when it moved, went local or took a static `Authorization`) and status.
        let server_on = |client: &Entity<ServerClient>, name: &str, cx: &App| {
            client
                .read(cx)
                .mcp_servers()
                .iter()
                .find(|server| server.name == name)
                .map(|server| (syncable(server).map(str::to_string), server.sign_in.clone()))
        };
        // The machine's own sign-in to (`name`, `url`) — a status without `via_id` is
        // this machine's; it can own a copy for others, a copy never lands on it.
        let own_sign_in = |client: &Entity<ServerClient>, name: &str, url: &str, cx: &App| {
            client
                .read(cx)
                .mcp_servers()
                .iter()
                .find(|server| server.name == name && sign_in_url(server) == Some(url))
                .and_then(|server| server.sign_in.clone())
                .filter(|status| {
                    status.state == McpSignInState::SignedIn && status.via_id.is_none()
                })
        };
        // The copy (`name`, `url`) holds, with its owner's id.
        let copy_on = |client: &Entity<ServerClient>, name: &str, url: &str, cx: &App| {
            client
                .read(cx)
                .mcp_servers()
                .iter()
                .find(|server| server.name == name && sign_in_url(server) == Some(url))
                .and_then(|server| server.sign_in.clone())
                .filter(|status| status.state == McpSignInState::SignedIn)
                .and_then(|status| status.via_id.clone().map(|owner| (status, owner)))
        };
        // Whether the last push for `key` already covers `revision`/`rejected` — an
        // in-flight push covers whatever it was started for, however much the owner
        // moved on meanwhile.
        let covered = |pushes: &HashMap<McpPushKey, McpPush>,
                       key: &McpPushKey,
                       url: &str,
                       revision: SystemTime,
                       rejected: Option<SystemTime>| {
            pushes.get(key).is_some_and(|push| {
                push.url == url
                    && (!push.done.load(Ordering::Relaxed)
                        || (push.revision >= revision && push.rejected == rejected))
            })
        };

        // Pushes, from the targets' side; stops and cleanups alongside.
        let mut pushes: Vec<(
            McpPushKey,
            String,
            SystemTime,
            Option<SystemTime>,
            Entity<ServerClient>,
            Entity<ServerClient>,
        )> = Vec::new();
        let mut stops: Vec<(
            (McpPushKey, McpStopKind),
            McpSyncRequest,
            Entity<ServerClient>,
        )> = Vec::new();
        for (target_id, target) in &connected {
            for (name, url, status) in servers_of(target, cx) {
                // A copy — or the expired husk of one — names its owner: a fresh push or
                // a `SourceStopped` comes from where it points, nowhere else.
                if let Some(owner_id) = status
                    .as_ref()
                    .filter(|status| {
                        matches!(
                            status.state,
                            McpSignInState::SignedIn | McpSignInState::Expired
                        )
                    })
                    .and_then(|status| status.via_id.clone())
                {
                    if owner_id == *target_id {
                        continue;
                    }
                    let Some((_, owner)) = connected.iter().find(|(id, _)| id == &owner_id) else {
                        // The owner isn't here — its grant stands, the copy keeps pulling.
                        continue;
                    };
                    let key = McpPushKey {
                        source: owner_id.clone(),
                        target: target_id.clone(),
                        server: name.clone(),
                    };
                    if status
                        .as_ref()
                        .is_some_and(|s| s.state == McpSignInState::SignedIn)
                        && let Some(push) = self.mcp_pushes.get_mut(&key)
                    {
                        push.delivered = true;
                    }
                    let Some(owner_status) = (match server_on(owner, &name, cx) {
                        // The owner's server is gone, moved, or took a static
                        // `Authorization` — its grant definitely went with it.
                        None => None,
                        Some((sync_url, _)) if sync_url.as_deref() != Some(url.as_str()) => None,
                        Some((_, status)) => Some(status),
                    }) else {
                        stops.push((
                            (key, McpStopKind::SourceStopped),
                            McpSyncRequest::SourceStopped {
                                server: name,
                                url: url.clone(),
                                machine_id: owner_id.clone(),
                            },
                            target.clone(),
                        ));
                        continue;
                    };
                    let Some(owner_status) = owner_status else {
                        // The owner's probe hasn't landed — nothing is known yet.
                        continue;
                    };
                    let owner_owns = owner_status.state == McpSignInState::SignedIn
                        && owner_status.via_id.is_none();
                    if owner_status.state == McpSignInState::Authenticating {
                        // Mid sign-in: the grant may stand, may be coming — wait for it.
                        continue;
                    }
                    if !owner_owns {
                        // Signed-in-via (a copy itself), Needs, Expired: no grant to
                        // pull from — the copy's line ends.
                        stops.push((
                            (key, McpStopKind::SourceStopped),
                            McpSyncRequest::SourceStopped {
                                server: name,
                                url: url.clone(),
                                machine_id: owner_id.clone(),
                            },
                            target.clone(),
                        ));
                        continue;
                    }
                    let copy_revision = status
                        .as_ref()
                        .and_then(|status| status.renewed_at.or(status.signed_in_at));
                    let owner_revision = revision(&owner_status);
                    let rejected = status
                        .as_ref()
                        .and_then(|status| {
                            status
                                .renewal_requested
                                .then_some(status.renewed_at.or(status.signed_in_at))
                        })
                        .flatten();
                    let owner_revision = owner_revision.unwrap_or(SystemTime::UNIX_EPOCH);
                    if owner_revision <= copy_revision.unwrap_or(SystemTime::UNIX_EPOCH)
                        && rejected.is_none()
                    {
                        continue;
                    }
                    if push_stale(&self.mcp_pushes, &key, &url) {
                        self.mcp_pushes.remove(&key);
                    }
                    if covered(&self.mcp_pushes, &key, &url, owner_revision, rejected) {
                        continue;
                    }
                    pushes.push((
                        key,
                        url,
                        owner_revision,
                        rejected,
                        owner.clone(),
                        target.clone(),
                    ));
                    continue;
                }
                match status.as_ref().map(|status| &status.state) {
                    // Its own sign-in or attempt stands — a copy never lands over either.
                    // (`None` — the probe hasn't said yet — still takes one: `Store`
                    // refuses a real own grant server-side, so guessing is safe.)
                    Some(McpSignInState::SignedIn | McpSignInState::Authenticating) => continue,
                    _ => {}
                }
                // No sign-in of its own: the first connected machine holding one owns it.
                let Some((owner_id, owner)) = connected
                    .iter()
                    .find(|(id, client)| {
                        *id != *target_id && own_sign_in(client, &name, &url, cx).is_some()
                    })
                    .map(|(id, client)| (id.clone(), client.clone()))
                else {
                    continue;
                };
                let owner_revision = own_sign_in(&owner, &name, &url, cx)
                    .and_then(|status| revision(&status))
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                let key = McpPushKey {
                    source: owner_id.clone(),
                    target: target_id.clone(),
                    server: name.clone(),
                };
                // The push that landed got un-landed — the target had the copy and lost
                // it: the cache's `revision` can't stand in for one it doesn't have.
                let copy_lost = self.mcp_pushes.get(&key).is_some_and(|push| {
                    push.done.load(Ordering::Relaxed)
                        && push.delivered
                        && copy_on(target, &name, &url, cx)
                            .is_none_or(|(_, owner)| owner != key.source)
                });
                if copy_lost || push_stale(&self.mcp_pushes, &key, &url) {
                    self.mcp_pushes.remove(&key);
                }
                if covered(&self.mcp_pushes, &key, &url, owner_revision, None) {
                    continue;
                }
                pushes.push((key, url, owner_revision, None, owner, target.clone()));
            }
        }

        // Cleanups, from the owners' side: a target an owner still lists whose copy is
        // *definitely* not standing — config moved or gone, a static `Authorization`, an
        // own sign-in, another's copy — loses its pull token. Anything short of that
        // (the target's `Store` may simply not have landed yet) keeps it.
        for (source_id, source) in &connected {
            for (name, url, status) in servers_of(source, cx) {
                let Some(status) = status else {
                    continue;
                };
                if status.state != McpSignInState::SignedIn || status.via_id.is_some() {
                    continue;
                }
                for target_id in &status.used_by_ids {
                    let Some((_, target)) = connected.iter().find(|(id, _)| id == target_id) else {
                        continue;
                    };
                    let absent = match server_on(target, &name, cx) {
                        None => true,
                        Some((sync_url, _)) if sync_url.as_deref() != Some(url.as_str()) => true,
                        Some((_, target_status)) => match target_status
                            .as_ref()
                            .map(|status| (&status.state, status.via_id.clone()))
                        {
                            Some((McpSignInState::SignedIn, Some(owner))) => owner != *source_id,
                            Some((McpSignInState::SignedIn, None)) => true,
                            // Unprobed, mid-attempt, Needs, Expired: the copy may be a
                            // `Store` still landing — not definitive, nothing to revoke.
                            _ => false,
                        },
                    };
                    if !absent {
                        continue;
                    }
                    stops.push((
                        (
                            McpPushKey {
                                source: source_id.clone(),
                                target: target_id.clone(),
                                server: name.clone(),
                            },
                            McpStopKind::RemoveTarget,
                        ),
                        McpSyncRequest::RemoveTarget {
                            server: name.clone(),
                            url: url.clone(),
                            target_id: target_id.clone(),
                        },
                        source.clone(),
                    ));
                }
            }
        }

        for (key, url, rev, rejected, source, target) in pushes {
            self.start_mcp_push(key, url, rev, rejected, source, target, cx);
        }
        for (key, request, on) in stops {
            self.start_mcp_stop(key, request, on, cx);
        }
    }

    /// An `Export` on the source, then `Store` of the copy it answered on the target.
    fn start_mcp_push(
        &mut self,
        key: McpPushKey,
        url: String,
        revision: SystemTime,
        rejected: Option<SystemTime>,
        source: Entity<ServerClient>,
        target: Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) {
        let target_name = target.read(cx).label().to_string();
        let server = key.server.clone();
        let export = source
            .read(cx)
            .request(Request::McpSync(McpSyncRequest::Export {
                server: server.clone(),
                url: url.clone(),
                target_id: key.target.clone(),
                target_name,
                rejected_revision: rejected,
            }));
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        let task = cx.spawn(async move |_, cx| {
            let pushed: Result<()> = async {
                let copy = match export.await? {
                    Response::McpCopy(copy) => copy,
                    _ => return Err(anyhow!("the source answered unexpectedly")),
                };
                let store = target.read_with(cx, |target, _| {
                    target.request(Request::McpSync(McpSyncRequest::Store(copy)))
                });
                match store.await? {
                    Response::Ok => Ok(()),
                    _ => Err(anyhow!("the target answered unexpectedly")),
                }
            }
            .await;
            flag.store(true, Ordering::Relaxed);
            if let Err(error) = pushed {
                log::info!("sharing \"{server}\"'s sign-in: {error:#}");
            }
        });
        self.mcp_pushes.insert(
            key,
            McpPush {
                revision,
                rejected,
                url,
                done,
                delivered: false,
                _task: task,
            },
        );
    }

    /// A `SourceStopped` (on the target) or `RemoveTarget` (on the owner): once, while
    /// what asked for it stands.
    fn start_mcp_stop(
        &mut self,
        key: (McpPushKey, McpStopKind),
        request: McpSyncRequest,
        on: Entity<ServerClient>,
        cx: &mut Context<Self>,
    ) {
        if self.mcp_stops.contains_key(&key) {
            return;
        }
        let server = key.0.server.clone();
        let request = on.read(cx).request(Request::McpSync(request));
        let remove = key.clone();
        let task = cx.spawn(async move |this, cx| {
            if let Err(error) = request.await.and_then(|response| match response {
                Response::Ok => Ok(()),
                _ => Err(anyhow!("the machine answered unexpectedly")),
            }) {
                log::info!("unsharing \"{server}\"'s sign-in: {error:#}");
            }
            // Answered: if what asked for it still stands, the next update sends again;
            // a fresh cycle after it clears isn't held off by this one.
            this.update(cx, |machines, _| {
                machines.mcp_stops.remove(&remove);
            })
            .log_err();
        });
        self.mcp_stops.insert(key, McpStop { _task: task });
    }
}

/// A cached push that's out of date: its target's address changed (a `Store` to the
/// old one wouldn't be the server's sign-in anymore).
fn push_stale(pushes: &HashMap<McpPushKey, McpPush>, key: &McpPushKey, url: &str) -> bool {
    pushes.get(key).is_some_and(|push| push.url != url)
}
