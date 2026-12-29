//! Each agent's settings, kept by the server in `agents/settings.json` so every client sees the
//! same ones.

use std::collections::BTreeMap;
use std::path::PathBuf;

use agentz_protocol::agents::{AgentId, AgentSettings};
use projects::load_state;
use util::ResultExt as _;

/// The names most of the server's settings files are read and written by.
pub(crate) use projects::{read_state as read_json, write_state as write_json};

pub struct AgentSettingsStore {
    settings: BTreeMap<AgentId, AgentSettings>,
    /// `None` keeps the settings in memory only.
    path: Option<PathBuf>,
    revision: u64,
}

impl AgentSettingsStore {
    pub fn load(path: Option<PathBuf>) -> Self {
        Self {
            settings: path
                .as_deref()
                .map(|path| load_state(path).state)
                .unwrap_or_default(),
            path,
            revision: 0,
        }
    }

    pub fn all(&self) -> &BTreeMap<AgentId, AgentSettings> {
        &self.settings
    }

    pub fn get(&self, agent_id: &AgentId) -> AgentSettings {
        self.settings.get(agent_id).cloned().unwrap_or_default()
    }

    /// Bumped by every change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn update(&mut self, agent_id: &AgentId, change: impl FnOnce(&mut AgentSettings)) {
        let settings = self.settings.entry(agent_id.clone()).or_default();
        let previous = settings.clone();
        change(settings);
        if *settings != previous {
            self.revision += 1;
            self.save();
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        write_json(path, &self.settings).log_err();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_kept_and_counted_when_they_change() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("agents").join("settings.json");
        let claude = AgentId::new("claude");
        let log_in = |settings: &mut AgentSettings| settings.login_method = Some("oauth".into());

        let mut store = AgentSettingsStore::load(Some(path.clone()));
        let revision = store.revision();
        store.update(&claude, log_in);
        assert_eq!(store.revision(), revision + 1);
        store.update(&claude, log_in);
        assert_eq!(store.revision(), revision + 1, "nothing changed");

        let store = AgentSettingsStore::load(Some(path));
        assert_eq!(store.get(&claude).login_method.as_deref(), Some("oauth"));
    }
}
