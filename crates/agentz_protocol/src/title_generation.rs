//! Generated thread titles (t3code's text generation): a machine's server can title threads
//! whose agent gives them none from their first message, with a coding agent's CLI installed
//! there. Off unless the user turns it on, and kept per machine in `title-generation.json`.

use serde::{Deserialize, Serialize};

/// A CLI that can write a title, run as t3code runs it for its text generation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TitleProvider {
    /// t3code's default text generation provider.
    #[default]
    Codex,
    Claude,
    /// From a newer version, or one removed (Antigravity, on the user's word of December 16,
    /// 2026: Codex and Claude are enough).
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

impl TitleProvider {
    pub const ALL: [TitleProvider; 2] = [TitleProvider::Codex, TitleProvider::Claude];

    pub fn label(&self) -> &'static str {
        match self {
            TitleProvider::Codex => "Codex",
            TitleProvider::Claude => "Claude",
            TitleProvider::Unknown(_) => "Unknown",
        }
    }

    /// The program looked for on the machine's `PATH`.
    pub fn program(&self) -> Option<&'static str> {
        match self {
            TitleProvider::Codex => Some("codex"),
            TitleProvider::Claude => Some("claude"),
            TitleProvider::Unknown(_) => None,
        }
    }

    /// t3code's text generation model for it (`DEFAULT_TEXT_GENERATION_MODEL_BY_PROVIDER`).
    pub fn default_model(&self) -> &'static str {
        match self {
            TitleProvider::Codex => "gpt-6-luna",
            TitleProvider::Claude => "claude-haiku-5-5",
            TitleProvider::Unknown(_) => "",
        }
    }

    /// The reasoning effort used when none is chosen: t3code's `low` for Codex, and the same
    /// for Claude's models that take one.
    pub fn default_effort(&self) -> Option<&'static str> {
        match self {
            TitleProvider::Codex | TitleProvider::Claude => Some("low"),
            TitleProvider::Unknown(_) => None,
        }
    }
}

/// What the user chose, as the machine's server keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleGeneration {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub provider: TitleProvider,
    /// `None` is the provider's [`TitleProvider::default_model`].
    #[serde(default)]
    pub model: Option<String>,
    /// `None` is the provider's [`TitleProvider::default_effort`].
    #[serde(default)]
    pub effort: Option<String>,
}

impl TitleGeneration {
    pub fn model(&self) -> &str {
        self.model
            .as_deref()
            .unwrap_or_else(|| self.provider.default_model())
    }

    pub fn effort(&self) -> Option<&str> {
        self.effort
            .as_deref()
            .or_else(|| self.provider.default_effort())
    }
}

/// A model a provider offers for titles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleModel {
    pub id: String,
    pub name: String,
    /// The reasoning efforts it takes, in order; empty when it takes none.
    #[serde(default)]
    pub efforts: Vec<String>,
}

/// A provider as the machine has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleProviderInfo {
    pub provider: TitleProvider,
    /// Its CLI is on the machine's `PATH`.
    pub installed: bool,
    pub models: Vec<TitleModel>,
}

/// A partial title-generation change (`SharedCall::SetTitleGeneration`): a field left out
/// keeps what the destination has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitleGenerationPatch {
    pub enabled: Option<bool>,
    pub provider: Option<TitleProvider>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl TitleGenerationPatch {
    /// `base` with the fields the patch sets. Another provider starts from its own defaults:
    /// it hasn't the model and effort chosen for the one before.
    pub fn applied_to(&self, base: &TitleGeneration) -> TitleGeneration {
        let provider = self.provider.as_ref().unwrap_or(&base.provider);
        let kept = (*provider == base.provider).then_some(base);
        TitleGeneration {
            enabled: self.enabled.unwrap_or(base.enabled),
            provider: provider.clone(),
            model: self
                .model
                .clone()
                .or_else(|| kept.and_then(|base| base.model.clone())),
            effort: self
                .effort
                .clone()
                .or_else(|| kept.and_then(|base| base.effort.clone())),
        }
    }
}

/// The machine's setting, with the providers it has, for Settings › Thread titles.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TitleGenerationState {
    #[serde(default)]
    pub settings: TitleGeneration,
    /// Every provider, installed or not; empty until the server has looked.
    #[serde(default)]
    pub providers: Vec<TitleProviderInfo>,
}

/// t3code's names for reasoning efforts (`REASONING_EFFORT_LABELS`).
pub fn effort_label(effort: &str) -> String {
    match effort {
        "none" => "None".to_string(),
        "minimal" => "Minimal".to_string(),
        "low" => "Low".to_string(),
        "medium" => "Medium".to_string(),
        "high" => "High".to_string(),
        "xhigh" => "Extra High".to_string(),
        "max" => "Max".to_string(),
        "ultra" => "Ultra".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_provider_doesnt_get_the_old_ones_model() {
        let base = TitleGeneration {
            enabled: true,
            provider: TitleProvider::Codex,
            model: Some("gpt-6-luna".into()),
            effort: Some("high".into()),
        };
        let claude = TitleGenerationPatch {
            provider: Some(TitleProvider::Claude),
            ..Default::default()
        };
        assert_eq!(
            claude.applied_to(&base),
            TitleGeneration {
                enabled: true,
                provider: TitleProvider::Claude,
                model: None,
                effort: None,
            }
        );
        let with_model = TitleGenerationPatch {
            model: Some("claude-haiku-4-5".into()),
            ..claude
        };
        assert_eq!(with_model.applied_to(&base).model(), "claude-haiku-4-5");

        let same = TitleGenerationPatch {
            provider: Some(TitleProvider::Codex),
            effort: Some("low".into()),
            ..Default::default()
        };
        let same = same.applied_to(&base);
        assert_eq!((same.model(), same.effort()), ("gpt-6-luna", Some("low")));
    }
}
