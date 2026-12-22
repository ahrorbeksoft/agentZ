//! The machine's load, as its server samples it while the app subscribes
//! ([`Request::SubscribeMachineLoad`]). One feed for each machine, shared by every view that
//! shows it and dropped with the last of them, which unsubscribes, so the server samples
//! only while a thread panel on screen shows it (t3code's `liveHostResources`).

use agentz_protocol::machine_load::MachineLoad;
use agentz_protocol::{Request, Response};
use gpui::{App, AppContext as _, Context, Entity, Task};

use super::ServerClient;

pub struct MachineLoadFeed {
    client: Entity<ServerClient>,
    /// The last sample this connection, at first the one a feed before this one got: the rows
    /// would otherwise go and come back, pushing the panel's foot, each time the window is
    /// shown again.
    load: Option<MachineLoad>,
    /// Kept to unsubscribe on drop, when there's no context to look it up.
    server: Option<agentz_client::Connection>,
    _subscribe: Task<()>,
}

impl Drop for MachineLoadFeed {
    fn drop(&mut self) {
        if let Some(server) = &self.server {
            // Sent now; nobody waits for the answer.
            drop(server.request(Request::UnsubscribeMachineLoad));
        }
    }
}

impl MachineLoadFeed {
    /// The machine's feed, subscribed while anything holds it.
    pub fn shared(client: &Entity<ServerClient>, cx: &mut App) -> Entity<Self> {
        if let Some(feed) = client
            .read(cx)
            .machine_load
            .as_ref()
            .and_then(|feed| feed.upgrade())
        {
            return feed;
        }
        let client = client.clone();
        cx.new(|cx| {
            let mut this = Self {
                client: client.clone(),
                load: client.read(cx).last_machine_load.clone(),
                server: None,
                _subscribe: Task::ready(()),
            };
            let weak = cx.weak_entity();
            client.update(cx, |client, _| client.machine_load = Some(weak));
            this.subscribe(cx);
            this
        })
    }

    pub fn load(&self) -> Option<&MachineLoad> {
        self.load.as_ref()
    }

    fn subscribe(&mut self, cx: &mut Context<Self>) {
        let client = self.client.read(cx);
        self.server = client.connection().cloned();
        if self.server.is_none() {
            // Subscribed once the machine connects.
            return;
        }
        let response = client.request(Request::SubscribeMachineLoad);
        self._subscribe = cx.spawn(async move |_, _| match response.await {
            Ok(Response::Ok) => {}
            Ok(response) => log::error!("expected Ok to the machine's load, got {response:?}"),
            Err(error) => log::warn!("couldn't follow the machine's load: {error:#}"),
        });
    }

    pub(super) fn apply(&mut self, load: MachineLoad, cx: &mut Context<Self>) {
        self.load = Some(load);
        cx.notify();
    }

    pub(super) fn reconnected(&mut self, cx: &mut Context<Self>) {
        self.subscribe(cx);
    }

    /// The last sample is old once the connection drops: the rows hide until a new one comes,
    /// as t3code's do.
    pub(super) fn disconnected(&mut self, cx: &mut Context<Self>) {
        self.server = None;
        if self.load.take().is_some() {
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn set_load_for_test(&mut self, load: MachineLoad, cx: &mut Context<Self>) {
        self.client.update(cx, |client, _| {
            client.last_machine_load = Some(load.clone())
        });
        self.apply(load, cx);
    }
}

impl ServerClient {
    /// The machine's feed, while something holds it.
    #[cfg(test)]
    pub(crate) fn machine_load_feed_for_test(&self) -> Option<gpui::WeakEntity<MachineLoadFeed>> {
        self.machine_load
            .as_ref()
            .filter(|feed| feed.upgrade().is_some())
            .cloned()
    }
}
