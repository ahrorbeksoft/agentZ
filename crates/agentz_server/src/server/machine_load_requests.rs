//! The machine's load for the clients that subscribe to it (t3code's `liveHostResources`):
//! sampled every 5 seconds while any does, and not at all otherwise.

use agentz_protocol::machine_load::MachineLoad;
use agentz_protocol::{Event, Response, ServerMessage};
use anyhow::Result;

use super::client_updates::send_to;
use super::{ClientId, Input, Server};
use crate::machine_load::{SAMPLE_INTERVAL, Sampler};

#[derive(Default)]
pub(super) struct MachineLoadReads {
    /// The sampling task, while a client subscribes.
    sampler: Option<tokio::task::AbortHandle>,
    /// Each sampling task's, so a sample sent before one stopped isn't taken for the next's.
    generation: u64,
    /// The last sample, for a client that subscribes while others already do.
    latest: Option<MachineLoad>,
}

impl Server {
    pub(super) fn subscribe_machine_load(&mut self, client: ClientId) -> Result<Response> {
        let latest = self.machine_load.latest.clone();
        let subscriber = self.client(client)?;
        subscriber.machine_load = true;
        if let Some(load) = latest {
            send_to(
                &subscriber.outgoing,
                ServerMessage::Event(Event::MachineLoad(load)),
            );
        }
        self.start_sampling_machine_load();
        Ok(Response::Ok)
    }

    pub(super) fn unsubscribe_machine_load(&mut self, client: ClientId) -> Result<Response> {
        if let Some(subscriber) = self.clients.get_mut(&client) {
            subscriber.machine_load = false;
        }
        self.stop_unwatched_machine_load();
        Ok(Response::Ok)
    }

    /// Stops sampling once no client subscribes, as when the last one disconnected.
    pub(super) fn stop_unwatched_machine_load(&mut self) {
        if self.clients.values().any(|client| client.machine_load) {
            return;
        }
        if let Some(sampler) = self.machine_load.sampler.take() {
            sampler.abort();
        }
        // Old by the time anyone subscribes again.
        self.machine_load.latest = None;
    }

    fn start_sampling_machine_load(&mut self) {
        if self.machine_load.sampler.is_some() {
            return;
        }
        self.machine_load.generation += 1;
        let generation = self.machine_load.generation;
        let inputs = self.inputs.clone();
        let data_dir = self.data_dir.clone();
        let task = self.runtime.spawn(async move {
            let mut sampler = Sampler::new(&data_dir);
            loop {
                // Off the runtime's threads: reading a disk can block.
                let sampled = tokio::task::spawn_blocking(move || {
                    let load = sampler.sample();
                    (sampler, load)
                })
                .await;
                let load;
                (sampler, load) = match sampled {
                    Ok(sampled) => sampled,
                    Err(error) => {
                        log::error!("sampling the machine's load failed: {error}");
                        return;
                    }
                };
                let sampled = Input::Run(Box::new(move |server: &mut Server| {
                    server.machine_load_sampled(generation, load)
                }));
                if inputs.unbounded_send(sampled).is_err() {
                    return;
                }
                tokio::time::sleep(SAMPLE_INTERVAL).await;
            }
        });
        self.machine_load.sampler = Some(task.abort_handle());
    }

    fn machine_load_sampled(&mut self, generation: u64, load: MachineLoad) {
        if generation != self.machine_load.generation || self.machine_load.sampler.is_none() {
            return;
        }
        for client in self.clients.values().filter(|client| client.machine_load) {
            send_to(
                &client.outgoing,
                ServerMessage::Event(Event::MachineLoad(load.clone())),
            );
        }
        self.machine_load.latest = Some(load);
    }
}
