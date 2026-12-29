//! The connected apps that started threads here or wrote in them: Claude Code, claude.ai and
//! other apps the user let in through their account. Their names are kept with the threads,
//! so a thread still says who started it once the app is removed from the account.

use serde::{Deserialize, Serialize};

use crate::{ProjectStore, ThreadCreator};

/// The most apps kept: each time an app is connected again it gets another id.
const MAX_APPS: usize = 200;

/// A connected app's approval, by the id the account's Worker gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ConnectedAppId(pub uuid::Uuid);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectedApp {
    pub id: ConnectedAppId,
    /// The name it gave itself.
    pub name: String,
}

impl ProjectStore {
    /// The name of an app that started a thread or wrote in one.
    pub fn connected_app(&self, id: ConnectedAppId) -> Option<&str> {
        self.connected_apps
            .iter()
            .find(|app| app.id == id)
            .map(|app| app.name.as_str())
    }

    /// Keeps the app's name, for what it starts or writes. The oldest that started no thread
    /// there is goes once there are too many.
    pub fn note_connected_app(&mut self, id: ConnectedAppId, name: &str) {
        if self.connected_app(id) == Some(name) {
            return;
        }
        self.connected_apps.retain(|app| app.id != id);
        self.connected_apps.push(ConnectedApp {
            id,
            name: name.to_string(),
        });
        if self.connected_apps.len() > MAX_APPS {
            let started = |app: &ConnectedApp| {
                let creator = Some(ThreadCreator::App(app.id));
                self.threads
                    .iter()
                    .any(|thread| thread.created_by == creator)
            };
            let oldest = self.connected_apps.iter().position(|app| !started(app));
            self.connected_apps.remove(oldest.unwrap_or(0));
        }
        self.changed();
    }
}
