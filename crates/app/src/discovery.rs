//! Finding agentZ servers (design/network-access, round topic 2 A, t3code's LAN and Tailscale
//! discovery): Bonjour's `_agentz._tcp` on this network ([`agentz_client::bonjour`]), and the
//! tailnet's machines from this Mac's `tailscale status --json` that answer as agentZ on the
//! listener's port, asked every minute and as the Mac wakes. A server whose machine id is
//! known becomes a route of that machine ([`split_found`]); the rest are Found in Settings ›
//! Machines.
//!
//! A browser can't browse Bonjour nor run `tailscale`; its machines' servers find the tailnet's
//! servers that serve browsers, and it asks them ([`web`]).

#[cfg(not(target_family = "wasm"))]
mod native;
#[cfg(target_family = "wasm")]
mod web;

use agentz_client::routes::Route;
use agentz_protocol::network::ServerIdentity;

use crate::machines::MachineId;
use crate::server_client::FoundRoute;

#[cfg(not(target_family = "wasm"))]
pub use native::Discovery;
#[cfg(target_family = "wasm")]
pub use web::Discovery;

/// A server found, by its machine id, with every route it was found on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundMachine {
    pub identity: ServerIdentity,
    pub fingerprint: String,
    /// This network's first, then the tailnet's.
    pub routes: Vec<Route>,
}

impl FoundMachine {
    /// Its name, without `.local`.
    pub fn name(&self) -> String {
        self.identity.name.trim_end_matches(".local").to_string()
    }
}

/// The routes found for each known machine (by the machine id its server reports), and the
/// machines found that aren't added. This Mac's own server is known and gets none: its socket
/// is always best.
pub fn split_found(
    found: Vec<FoundMachine>,
    known: &[(MachineId, String)],
) -> (Vec<(MachineId, Vec<FoundRoute>)>, Vec<FoundMachine>) {
    let mut routes: Vec<(MachineId, Vec<FoundRoute>)> = Vec::new();
    let mut unknown = Vec::new();
    for machine in found {
        let Some((id, _)) = known
            .iter()
            .find(|(_, machine_id)| *machine_id == machine.identity.machine_id)
        else {
            unknown.push(machine);
            continue;
        };
        if *id == MachineId::Local {
            continue;
        }
        let found_routes = machine.routes.iter().map(|route| FoundRoute {
            route: route.clone(),
            fingerprint: machine.fingerprint.clone(),
        });
        match routes.iter_mut().find(|(machine, _)| machine == id) {
            Some((_, existing)) => existing.extend(found_routes),
            None => routes.push((*id, found_routes.collect())),
        }
    }
    unknown.sort_by_key(FoundMachine::name);
    (routes, unknown)
}
