//! The phases that draw from the copy the app keeps: opening a thread again, and connecting
//! again after a turn ran while the browser was away, each asking only for what changed.

use std::collections::BTreeMap;

use agentz_protocol::network::NetworkRequest;
use agentz_protocol::{ConnectionId, Request, Response, ServerMessage};
use anyhow::{Result, bail};

use super::proxy::{Link, Wire};
use super::{Phase, Seeded, WebClient, connect, welcome};

/// Unsubscribes from the long thread, as closing it does, then opens it again from the
/// server's copy of what this client holds: the copy's id to resume from next.
pub(super) async fn reopen(
    client: &mut WebClient,
    phases: &mut Vec<Phase>,
    wire: &Wire,
    connection: ConnectionId,
    copy: u64,
) -> Result<u64> {
    // Outside every phase: closing the thread isn't what's measured.
    client.phase = usize::MAX;
    let id = client
        .request(Request::UnsubscribeThread(connection))
        .await?;
    client.answer(id, drop).await?;

    client.phase = phases.len();
    let mut phase = Phase::begin("reopen thread from its copy", wire);
    let id = client
        .request(Request::ResumeThread {
            connection,
            copy,
            revision: client.thread_revision,
        })
        .await?;
    let (response, _) = client.answer(id, drop).await?;
    phase.round_trips += 1;
    let copy = match response {
        Response::ThreadResumed { copy } => {
            phase
                .milestones
                .push(("resumed".into(), phase.started.elapsed()));
            copy
        }
        Response::Thread(window) => {
            phase
                .milestones
                .push(("a fresh window".into(), phase.started.elapsed()));
            client.thread_revision = 0;
            window.copy
        }
        other => bail!("expected the thread to resume, got {other:?}"),
    };
    phases.push(phase.end(wire));
    Ok(copy)
}

pub(super) struct Reconnect<'a> {
    pub port: u16,
    pub token: &'a str,
    pub wire: &'a Wire,
    pub link: Link,
    pub simulates_tcp: bool,
    pub seeded: &'a Seeded,
    /// The registry the app has, from the first session.
    pub registry_hash: Option<u64>,
    /// The server's copy of the long thread this client holds.
    pub copy: u64,
}

/// Closes the socket, has a turn run on the long thread meanwhile, then connects again as
/// the app does with its copy: the session resumed from the projects' revision and the
/// registry's hash, and the thread from its copy, in the connection's first flight.
pub(super) async fn reconnect(
    mut client: WebClient,
    phases: &mut Vec<Phase>,
    reconnect: Reconnect<'_>,
) -> Result<WebClient> {
    let Reconnect {
        port,
        token,
        wire,
        link,
        simulates_tcp,
        seeded,
        registry_hash,
        copy,
    } = reconnect;
    client.socket.close(None).await.ok();
    seeded.run_turn("hello").await?;

    let mut phase = Phase::begin("reconnect after a turn ran", wire);
    let thread_revision = client.thread_revision;
    let projects_revision = client.projects_revision;
    let mut client = connect(
        port,
        token,
        &mut phase,
        link,
        simulates_tcp,
        client.records,
        phases.len(),
    )
    .await?;
    client.thread_revision = thread_revision;
    client.projects_revision = projects_revision;
    let session_id = client
        .request(Request::ResubscribeSession {
            registry_hash,
            projects: projects_revision,
        })
        .await?;
    let thread_id = client
        .request(Request::ResumeThread {
            connection: seeded.connection,
            copy,
            revision: thread_revision,
        })
        .await?;
    welcome(&mut client, &mut phase).await?;
    // What the app asks once welcomed, as on the first connect.
    let status_id = client
        .request(Request::Network(NetworkRequest::Status))
        .await?;
    let ping_id = client.request(Request::Ping).await?;
    let mut answered = BTreeMap::new();
    while answered.len() < 4 {
        let (message, _) = client.receive().await?;
        if let ServerMessage::Response { id, result } = message {
            let name = match id {
                id if id == session_id => "Session (what changed)",
                id if id == thread_id => match result {
                    Ok(Response::ThreadResumed { .. }) => "Thread resumed",
                    _ => "Thread (a fresh window)",
                },
                id if id == status_id => "Network status",
                id if id == ping_id => "Ping",
                _ => continue,
            };
            answered.insert(id, ());
            phase
                .milestones
                .push((name.into(), phase.started.elapsed()));
        }
    }
    phases.push(phase.end(wire));
    Ok(client)
}
