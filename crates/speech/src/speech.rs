//! Dictation's speech recognition, on this Mac only: tinyasr (`crates/tinyasr`, vendored from
//! github.com/dkaraush/tinyasr, GPL-3.0-or-later) hears the microphone, and tinylid
//! (`crates/tinylid`, github.com/dkaraush/tinylid, GPL-3.0-or-later) tells which language it is
//! hearing. It runs them as Telegram's Android app does for its dictation (13.4.6,
//! `org.telegram.ui.Dictation`): [`packs`] are tinyasr's model files, [`store`] downloads the ones
//! the user picks, [`route`] chooses the pack and languages a dictation runs in, [`lid`] is
//! tinylid's verdicts, and [`dictation`] runs a live dictation on threads of its own.

pub mod dictation;
pub mod lid;
pub mod packs;
pub mod route;
pub mod store;
mod text;

pub use dictation::{Dictation, Engine, Update};
pub use packs::{PACKS, Pack};
pub use store::ModelStore;
