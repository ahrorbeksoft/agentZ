//! The user's own instructions, which every agent loads in agentZ threads
//! (design/skills-sharing topic 5 C): a text kept on each machine as `instructions.md` in its
//! data directory, carried into every account's instructions file. Shared carries it as it
//! does thread titles.

use serde::{Deserialize, Serialize};

/// Settings › Instructions.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Instructions {
    /// The text of `instructions.md`.
    pub text: String,
    /// "Also load each agent's own instructions": the agent's own file (Claude's
    /// `~/.claude/CLAUDE.md`) follows agentZ's text in each account.
    pub also_agents_own: bool,
}
