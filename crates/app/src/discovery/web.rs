//! Finding servers from a browser (decision 13 B): it can't run `tailscale`, so it asks each
//! machine it's connected to for the tailnet's servers that serve browsers
//! ([`NetworkRequest::BrowserServers`]), every minute and as Add Machine opens. Each is found
//! at its `tailscale serve` name, the one address a browser pairs at (decisions 11 D, 12 A).

use std::time::Duration;

use agentz_client::routes::{Route, RouteKind};
use agentz_protocol::Response;
use agentz_protocol::network::{BrowserServer, NetworkRequest, NetworkResponse};
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, AppContext as _, Context, Entity, Global, Task};

use super::FoundMachine;
use crate::machines::Machines;

/// How often the machines are asked again.
const ASK_INTERVAL: Duration = Duration::from_secs(60);

/// What the browser's machines found on their tailnets.
pub struct Discovery {
    found: Vec<FoundMachine>,
    /// Has the machines asked again now.
    ask_now: Option<mpsc::UnboundedSender<()>>,
    _task: Option<Task<()>>,
}

struct GlobalDiscovery(Entity<Discovery>);

impl Global for GlobalDiscovery {}

impl Discovery {
    pub fn init(cx: &mut App) {
        let discovery = cx.new(|cx| {
            let mut this = Self {
                found: Vec::new(),
                ask_now: None,
                _task: None,
            };
            this.watch(cx);
            this
        });
        cx.set_global(GlobalDiscovery(discovery));
    }

    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalDiscovery>()
            .map(|global| global.0.clone())
    }

    pub fn found(&self) -> Vec<FoundMachine> {
        self.found.clone()
    }

    /// Asks the machines again now, as Add Machine opens.
    pub fn ask_again(cx: &App) {
        if let Some(discovery) = Self::try_global(cx)
            && let Some(ask_now) = &discovery.read(cx).ask_now
        {
            ask_now.unbounded_send(()).ok();
        }
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        let (ask_now, mut asked) = mpsc::unbounded();
        self.ask_now = Some(ask_now);
        self._task = Some(cx.spawn(async move |this, cx| {
            loop {
                let answers = cx.update(|cx| {
                    Machines::global(cx)
                        .read(cx)
                        .clients()
                        .iter()
                        .filter(|client| client.read(cx).is_online())
                        .map(|client| {
                            client.read(cx).request(agentz_protocol::Request::Network(
                                NetworkRequest::BrowserServers,
                            ))
                        })
                        .collect::<Vec<_>>()
                });
                let mut servers = Vec::new();
                for answer in futures::future::join_all(answers).await {
                    match answer {
                        Ok(Response::Network(NetworkResponse::BrowserServers(found))) => {
                            servers.extend(found)
                        }
                        Ok(response) => log::error!("expected the tailnet's servers: {response:?}"),
                        Err(error) => log::debug!("asking for the tailnet's servers: {error:#}"),
                    }
                }
                let found = found_machines(servers);
                let applied = this.update(cx, |this, cx| {
                    if this.found != found {
                        this.found = found;
                        cx.notify();
                    }
                });
                if applied.is_err() {
                    return;
                }
                let timer = cx.background_executor().timer(ASK_INTERVAL);
                futures::select_biased! {
                    _ = asked.next() => {}
                    _ = futures::FutureExt::fuse(timer) => {}
                }
            }
        }));
    }
}

/// One entry per machine id, each at its `tailscale serve` name.
fn found_machines(servers: Vec<BrowserServer>) -> Vec<FoundMachine> {
    let mut found: Vec<FoundMachine> = Vec::new();
    for server in servers {
        let route = Route::new(RouteKind::Tailscale, &server.address, &server.address);
        match found
            .iter_mut()
            .find(|machine| machine.identity.machine_id == server.identity.machine_id)
        {
            Some(machine) => {
                if !machine.routes.contains(&route) {
                    machine.routes.push(route);
                }
            }
            None => found.push(FoundMachine {
                identity: server.identity,
                // A browser pins nothing: `tailscale serve`'s certificate is a public one.
                fingerprint: String::new(),
                routes: vec![route],
            }),
        }
    }
    found
}
