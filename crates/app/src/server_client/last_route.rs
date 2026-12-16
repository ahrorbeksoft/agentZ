//! The route each machine was last reached over (`last-routes.json`, by machine id, or the
//! page's storage in a browser), tried first the next time, with the others started after
//! a head start (`agentz_client::routes::connect_first`): back in the café, a reload goes
//! straight to Cloud Relay instead of waiting on this network and Tailscale first. Kept on
//! this device only, apart from the machine's profile, which syncs to the others.

use std::collections::BTreeMap;
use std::path::PathBuf;

use agentz_client::routes::{Route, RouteKind};
use anyhow::{Context as _, Result};
#[cfg(not(target_family = "wasm"))]
use gpui::AppContext as _;
use gpui::Context;
use util::ResultExt as _;

use super::ServerClient;
use crate::app_settings::SavedRoute;

fn path() -> PathBuf {
    paths::data_dir().join("last-routes.json")
}

fn load_all() -> Result<BTreeMap<String, SavedRoute>> {
    let path = path();
    match crate::storage::read(&path)? {
        Some(bytes) => {
            serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))
        }
        None => Ok(BTreeMap::new()),
    }
}

fn save(machine_id: &str, route: SavedRoute) -> Result<()> {
    let mut routes = load_all().unwrap_or_default();
    if routes.get(machine_id) == Some(&route) {
        return Ok(());
    }
    routes.insert(machine_id.to_string(), route);
    let json = serde_json::to_vec_pretty(&routes).context("encoding the last routes")?;
    crate::storage::write(&path(), &json)
}

impl ServerClient {
    /// Where in `routes` the route the machine was last reached over is.
    pub(super) fn last_route_index(&mut self, routes: &[Route]) -> Option<usize> {
        if self.routes.last_used.is_none() {
            let machine_id = self.machine_id()?;
            self.routes.last_used = Some(
                load_all()
                    .log_err()
                    .and_then(|mut routes| routes.remove(&machine_id)),
            );
        }
        let last_used = self.routes.last_used.as_ref()?.as_ref()?;
        routes.iter().position(|route| last_used.is(route))
    }

    /// Notes the route the machine was reached over, for the next time.
    pub(super) fn remember_route(
        &mut self,
        route: &Route,
        #[cfg_attr(target_family = "wasm", allow(unused_variables))] cx: &mut Context<Self>,
    ) {
        if route.kind == RouteKind::Local {
            return;
        }
        let Some(machine_id) = self.machine_id() else {
            return;
        };
        let route = SavedRoute::of(route);
        if self.routes.last_used.as_ref().and_then(Option::as_ref) == Some(&route) {
            return;
        }
        self.routes.last_used = Some(Some(route.clone()));
        #[cfg(not(target_family = "wasm"))]
        cx.background_spawn(async move { save(&machine_id, route).log_err() })
            .detach();
        // A browser's storage is the page's, and quick.
        #[cfg(target_family = "wasm")]
        save(&machine_id, route).log_err();
    }
}
