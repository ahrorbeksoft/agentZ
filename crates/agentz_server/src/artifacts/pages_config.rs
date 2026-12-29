//! What the pages server keeps in the artifacts folder across restarts: its port and token,
//! and the theme the app last sent.

use std::path::Path;

use anyhow::{Context as _, Result};

use super::{key, write};

/// The folder's server file: the port and token pages are served with, kept across restarts
/// and handed-off servers so open pages and links keep working.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct PagesConfig {
    #[serde(default)]
    pub port: u16,
    #[serde(default = "key")]
    pub token: String,
}

impl PagesConfig {
    pub fn load(data_dir: &Path) -> Result<Self> {
        let path = data_dir.join("artifacts").join("server.json");
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let config = Self {
                    port: 0,
                    token: key(),
                };
                config.save(data_dir)?;
                Ok(config)
            }
            Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
        }
    }

    pub fn save(&self, data_dir: &Path) -> Result<()> {
        let bytes = serde_json::to_vec(self).context("encoding the pages server file")?;
        write(&data_dir.join("artifacts"), "server.json", &bytes)
    }
}

/// The theme the app last sent, kept so pages opened while no app is connected still open in
/// it (`artifacts/theme.json`).
pub(crate) fn load_theme(data_dir: &Path) -> agentz_protocol::artifacts::PageTheme {
    let path = data_dir.join("artifacts").join("theme.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}
