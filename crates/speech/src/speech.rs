//! Dictation's speech recognition, in the app and in the browser: tinyasr (`crates/tinyasr`,
//! vendored from github.com/dkaraush/tinyasr, GPL-3.0-or-later) hears the microphone, and its
//! tinylid (`tinyasr::lid`) tells which language it is hearing. It runs them as Telegram's Android
//! app does for its dictation (13.4.6, `org.telegram.ui.Dictation`): [`packs`] are tinyasr's model
//! files, [`store`] downloads the ones the user picks, [`route`] chooses the pack and languages a
//! dictation runs in, [`lid`] is tinylid's verdicts, [`variants`] the writing systems a language
//! can be written in, and [`dictation`] runs a live dictation on threads of its own; [`step`] runs
//! one on the calling thread alone, for the browser's worker, which has no threads.

#[cfg(feature = "native")]
pub mod dictation;
pub mod languages;
pub mod lid;
pub mod packs;
pub mod route;
pub mod step;
#[cfg(feature = "native")]
pub mod store;
mod text;
pub mod variants;
mod words;

#[cfg(feature = "native")]
pub use dictation::{Dictation, Engine};
pub use packs::{PACKS, Pack};
#[cfg(feature = "native")]
pub use store::ModelStore;
pub use text::base;

/// What a dictation tells as it goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    /// The words so far: those settled, and those after them that may still change; with the
    /// language they're in. None come once the dictation is stopping.
    Text {
        committed: String,
        tentative: String,
        language: String,
    },
    /// The final words (empty when none were heard), and their language.
    Done {
        text: String,
        language: String,
    },
    Failed(String),
}

/// How a dictation recognizes, beyond its languages.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// The writing system per language, as Telegram's `asr_variant_<lang>`: a base code to one
    /// of [`crate::variants`]' codes ("uz" to "uz-Cyrl").
    pub writing_systems: std::collections::BTreeMap<String, String>,
    /// Telegram's Auto-Detect: tinylid hears which language it is and moves the dictation to
    /// it. Off, the dictation stays in the candidates, as tinyasr picks among them.
    pub detect: bool,
    /// Words the user expects to say, as they're written, for the full-context passes to lean
    /// to (tinyasr's context biasing); none leaves recognition as it is without them.
    pub phrases: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            writing_systems: Default::default(),
            detect: true,
            phrases: Vec::new(),
        }
    }
}
