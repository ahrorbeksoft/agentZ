//! Whether agents on this machine are told agentZ takes their predictions of the user's next
//! prompt (`Request::SetPromptSuggestions`), an experimental setting that's off by default, as
//! t3code's Labs switch is: each prediction is a request on the user's plan. Kept in
//! `prompt-suggestions.json`.

use std::path::{Path, PathBuf};

use agentz_protocol::Event;

use anyhow::Result;

use super::Server;
use crate::agent_settings::{read_json, write_json};

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("prompt-suggestions.json")
}

pub(crate) fn load(data_dir: &Path) -> Result<bool> {
    Ok(read_json::<bool>(&path(data_dir))?.unwrap_or(false))
}

impl Server {
    pub(super) fn set_prompt_suggestions(&mut self, prompt_suggestions: bool) -> Result<()> {
        if prompt_suggestions == self.prompt_suggestions {
            return Ok(());
        }
        write_json(&path(&self.data_dir), &prompt_suggestions)?;
        self.prompt_suggestions = prompt_suggestions;
        self.broadcast(Event::PromptSuggestions(prompt_suggestions));
        Ok(())
    }
}
