//! The agent CLIs agent detection names. The list and executables are herdr's
//! (`interactive_agent_executable` in `src/detect/mod.rs`).

/// Each CLI's command and its name.
const AGENT_CLIS: &[(&str, &str)] = &[
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("gemini", "Gemini CLI"),
    ("opencode", "OpenCode"),
    ("droid", "Droid"),
    ("amp", "Amp"),
    ("cursor-agent", "Cursor Agent"),
    ("copilot", "GitHub Copilot"),
    ("devin", "Devin"),
    ("agy", "Antigravity"),
    ("cline", "Cline"),
    ("kimi", "Kimi Code"),
    ("kiro-cli", "Kiro"),
    ("grok", "Grok"),
    ("hermes", "Hermes"),
    ("kilo", "Kilo Code"),
    ("qodercli", "Qoder"),
    ("qwen", "Qwen Code"),
    ("letta", "Letta Code"),
    ("pi", "Pi"),
    ("maki", "Maki"),
    ("muse", "Muse"),
];

/// The name of an agent CLI, such as "Claude Code" for `claude`.
pub(crate) fn label(command: &str) -> Option<&'static str> {
    AGENT_CLIS
        .iter()
        .find(|(name, _)| *name == command)
        .map(|(_, label)| *label)
}
