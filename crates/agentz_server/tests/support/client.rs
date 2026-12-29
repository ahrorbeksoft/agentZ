//! An app connected to a server the integration tests run as a process. Included by each test
//! binary that needs it (`#[path]`), as tests share no crate.

use std::path::Path;
use std::time::Duration;

use agentz_client::Connection;
use agentz_protocol::thread::ThreadView;
use agentz_protocol::{ClientKind, ConnectionId, Event};
use futures::StreamExt as _;

const TIMEOUT: Duration = Duration::from_secs(30);

/// Connects as the app does, with the events (and so the answers) passed on.
pub async fn connect_app(
    socket: &Path,
) -> anyhow::Result<(Connection, futures::channel::mpsc::UnboundedReceiver<Event>)> {
    let (connection, mut client_events) = agentz_client::connect_local(
        &tokio::runtime::Handle::current(),
        socket,
        ClientKind::App,
        "0.0.0-test".into(),
    )
    .await?;
    let (sender, events) = futures::channel::mpsc::unbounded();
    tokio::spawn(async move {
        while let Some(event) = client_events.next().await {
            sender.unbounded_send(event).ok();
        }
    });
    Ok((connection, events))
}

/// Applies the thread's updates until `done`.
pub async fn wait_for_thread(
    events: &mut futures::channel::mpsc::UnboundedReceiver<Event>,
    thread: ConnectionId,
    view: &mut ThreadView,
    done: impl Fn(&ThreadView) -> bool,
) {
    tokio::time::timeout(TIMEOUT, async {
        while !done(view) {
            match events.next().await {
                Some(Event::Thread { connection, update }) if connection == thread => {
                    view.apply(update)
                }
                Some(_) => {}
                None => panic!("the server closed the connection"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out; the thread shows {:?}", view.entries()));
}
