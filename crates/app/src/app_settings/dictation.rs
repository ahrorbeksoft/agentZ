//! Settings › Dictation (`design/dictation-2`, topics 5 to 11): the languages and their packs,
//! the shortcut and its mode, what finishing does, the tones, the microphone and clean-up.

use std::collections::BTreeMap;

use agentz_protocol::title_generation::TitleProvider;
use serde::{Deserialize, Serialize};

use crate::dictation::vocabulary::Vocabulary;
use crate::machines::MachineId;

/// What finishing a dictation does with its transcript (`design/dictation`, topic 4 C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictationFinish {
    /// Leaves it in the composer to read and edit.
    #[default]
    Keep,
    /// Sends it as soon as the final words are in.
    Send,
}

impl DictationFinish {
    pub const ALL: [Self; 2] = [Self::Keep, Self::Send];

    pub fn label(self) -> &'static str {
        match self {
            Self::Keep => "Keep the text",
            Self::Send => "Send it",
        }
    }
}

/// How the shortcut starts and finishes, as t3code's dictation shortcut mode (topic 8 B).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictationShortcutMode {
    /// A tap toggles; held 300 ms or more, it talks until it's let go.
    #[default]
    Auto,
    /// Talks while it's held.
    Hold,
    /// Each press starts or finishes.
    Toggle,
}

impl DictationShortcutMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Hold, Self::Toggle];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Hold => "Hold",
            Self::Toggle => "Toggle",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Auto => "Tap to start and stop, or hold to talk.",
            Self::Hold => "Talk while the keys are held.",
            Self::Toggle => "Press once to start, again to stop.",
        }
    }
}

/// t3code's shortcut, ⌘⇧D on a Mac and Ctrl+Shift+D elsewhere.
pub const DEFAULT_DICTATION_SHORTCUT: &str = "secondary-shift-d";

/// Which instructions clean-up gives the CLI (topic 11, t3code's Instructions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupInstructions {
    #[default]
    BuiltIn,
    Custom,
}

/// Clean-up (topics 9 to 11): a coding agent's CLI rewrites a finished dictation, as thread
/// titles are written. Its own provider, model and effort, starting on thread titles' defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DictationCleanup {
    pub enabled: bool,
    pub provider: TitleProvider,
    /// `None` is the provider's default model.
    pub model: Option<String>,
    /// `None` is the provider's default effort.
    pub effort: Option<String>,
    pub instructions: CleanupInstructions,
    /// Custom instructions; empty until the user writes their own.
    pub custom_instructions: String,
    /// In the web app, the machine whose CLI cleans up; `None` is the thread's. The desktop
    /// app always uses its own machine's.
    pub machine: Option<MachineId>,
}

impl Default for DictationCleanup {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: TitleProvider::Codex,
            model: None,
            effort: None,
            instructions: CleanupInstructions::BuiltIn,
            custom_instructions: String::new(),
            machine: None,
        }
    }
}

/// A word dictation should spell the user's way (`design/upstream-features`, topic 9 B), as
/// Dictator's `DictationTerm`: how it's written, and how it may be heard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictationTerm {
    pub written: String,
    /// The spellings recognition may give for it, replaced by `written`; none for a word
    /// recognition and clean-up are only told of.
    #[serde(default)]
    pub heard: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DictationSettings {
    /// The user's languages (base codes, "uz"); only their packs are downloaded
    /// ([`DictationSettings::packs`]).
    pub languages: Vec<String>,
    /// Telegram's Auto-Detect: tinylid moves between the user's languages and the keyboard's.
    pub auto_detect: bool,
    /// With Auto-Detect off, the languages to recognize in; one means no tinylid at all.
    pub ticked: Vec<String>,
    /// The writing system per language: base code to the pack's variant code ("uz" to
    /// "uz-Cyrl"). A language not here gets the pack's first.
    pub writing_systems: BTreeMap<String, String>,
    /// A GPUI keystroke, as `secondary-shift-d`.
    pub shortcut: String,
    pub shortcut_mode: DictationShortcutMode,
    /// Holding 🌐 (fn) alone dictates while it's held, and a double-tap goes hands-free. Only
    /// macOS reports the key.
    pub fn_key: bool,
    pub finish: DictationFinish,
    /// The soft rising start and falling finish tones.
    pub sounds: bool,
    /// The input device's CoreAudio UID, or `None` for the automatic choice.
    pub microphone: Option<String>,
    /// Its name, to say which it is while it isn't connected. Nothing without `microphone`.
    pub microphone_name: Option<String>,
    pub cleanup: DictationCleanup,
    /// Settings › Dictation › Vocabulary's terms, in order.
    pub vocabulary: Vec<DictationTerm>,
}

impl Default for DictationSettings {
    fn default() -> Self {
        Self {
            languages: Vec::new(),
            auto_detect: true,
            ticked: Vec::new(),
            writing_systems: BTreeMap::new(),
            shortcut: DEFAULT_DICTATION_SHORTCUT.to_string(),
            shortcut_mode: DictationShortcutMode::Auto,
            fn_key: true,
            finish: DictationFinish::Keep,
            sounds: true,
            microphone: None,
            microphone_name: None,
            cleanup: DictationCleanup::default(),
            vocabulary: Vec::new(),
        }
    }
}

impl DictationSettings {
    /// The packs the user's languages need, by id: for each language a pack already needed
    /// that has it, else the first pack with it. English goes last, as most packs have it.
    pub fn packs(&self) -> Vec<String> {
        let mut languages: Vec<&str> = self.languages.iter().map(String::as_str).collect();
        languages.sort_by_key(|language| *language == "en");
        let mut packs: Vec<&'static speech::Pack> = Vec::new();
        for language in languages {
            if packs.iter().any(|pack| pack.has(language)) {
                continue;
            }
            if let Some(pack) = speech::PACKS.iter().find(|pack| pack.has(language)) {
                packs.push(pack);
            }
        }
        packs.iter().map(|pack| pack.id.to_string()).collect()
    }

    /// The languages a dictation is in with Auto-Detect off: none when the user has none.
    pub fn fixed_languages(&self) -> Option<Vec<String>> {
        let ticked = self.ticked_languages();
        (!self.auto_detect && !ticked.is_empty()).then_some(ticked)
    }

    /// The user's languages that are ticked, which is all of them while none is: with
    /// Auto-Detect off a dictation is in one of them, and nothing ticked would mean any.
    pub fn ticked_languages(&self) -> Vec<String> {
        let ticked: Vec<String> = self
            .ticked
            .iter()
            .filter(|language| self.languages.contains(language))
            .cloned()
            .collect();
        if ticked.is_empty() {
            self.languages.clone()
        } else {
            ticked
        }
    }

    /// Ticks one of the user's languages, or unticks it unless it's the last one ticked.
    pub fn tick(&mut self, language: &str, on: bool) {
        let mut ticked = self.ticked_languages();
        ticked.retain(|ticked| ticked != language);
        if on {
            ticked.push(language.to_string());
        }
        if !ticked.is_empty() {
            self.ticked = ticked;
        }
    }

    /// The writing system each of `packs`' languages is recognized in.
    pub fn writing_systems_for(&self, packs: &[&'static speech::Pack]) -> BTreeMap<String, String> {
        packs
            .iter()
            .flat_map(|pack| pack.languages.iter())
            .filter_map(|language| {
                let picked = self.writing_systems.get(*language).map(String::as_str);
                let variant = speech::variants::current(language, picked)?;
                Some((language.to_string(), variant.code.to_string()))
            })
            .collect()
    }

    /// How a dictation recognizes beyond its languages: with one language ticked it needs no
    /// tinylid at all, and the vocabulary's words are ones to expect.
    pub fn speech_options(&self, packs: &[&'static speech::Pack]) -> speech::Options {
        speech::Options {
            writing_systems: self.writing_systems_for(packs),
            detect: self.auto_detect
                || self
                    .fixed_languages()
                    .is_some_and(|languages| languages.len() > 1),
            phrases: Vocabulary::new(&self.vocabulary).hints,
        }
    }

    /// The languages a dictation is heard in: the ticked ones with Auto-Detect off, else the
    /// keyboard's with the user's own after them.
    pub fn candidates(&self, keyboard: &[String]) -> Vec<String> {
        match self.fixed_languages() {
            Some(languages) => languages,
            None => keyboard.iter().chain(&self.languages).cloned().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_takes_a_pack_already_needed() {
        let settings = DictationSettings {
            languages: vec!["en".into(), "ru".into(), "uk".into()],
            ..DictationSettings::default()
        };
        assert_eq!(settings.packs().len(), 1);
    }

    #[test]
    fn ticked_languages_count_only_with_auto_detect_off() {
        let mut settings = DictationSettings {
            languages: vec!["uz".into(), "en".into()],
            ticked: vec!["uz".into()],
            ..DictationSettings::default()
        };
        assert_eq!(settings.fixed_languages(), None);
        assert_eq!(
            settings.candidates(&["ru".into()]),
            vec!["ru".to_string(), "uz".into(), "en".into()]
        );
        settings.auto_detect = false;
        assert_eq!(settings.fixed_languages(), Some(vec!["uz".to_string()]));
        assert!(!settings.speech_options(&[]).detect);
    }

    #[test]
    fn recognition_leans_to_the_vocabularys_written_words() {
        let term = |written: &str, heard: &[&str]| DictationTerm {
            written: written.into(),
            heard: heard.iter().map(|heard| heard.to_string()).collect(),
        };
        let mut settings = DictationSettings::default();
        assert!(settings.speech_options(&[]).phrases.is_empty());
        settings.vocabulary = vec![
            term("agentZ", &["agent z", "agents e"]),
            // Repeated, so nothing of it applies.
            term("agent zero", &["agent z"]),
            term("Lanivor", &[]),
        ];
        assert_eq!(
            settings.speech_options(&[]).phrases,
            ["Lanivor", "agentZ"],
            "each once, as it's written and never as it's heard"
        );
    }
}
