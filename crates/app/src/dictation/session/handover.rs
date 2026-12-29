//! A dictation goes on in the thread made in its own's place: picking another agent, project,
//! machine or account for a new thread makes the thread again with the draft carried over
//! (`AgentViewEvent::Replaced`), and the words still coming belong in that draft.

use std::ops::Range;

use gpui::{App, Entity};
use text_input::TextInput;

use crate::agent_view::AgentView;
use crate::machines::ThreadKey;

use super::{DictationPhase, DictationSession, ThreadDictationTarget};

/// Where a dictation goes on: another thread's composer, which holds its draft already.
pub(crate) struct NewPlace {
    pub(crate) key: ThreadKey,
    pub(crate) view: Entity<AgentView>,
    pub(crate) composer: Entity<TextInput>,
    /// The dictation's words in that composer, or where they'll go; none when the user had
    /// edited them.
    pub(crate) words: Option<Range<usize>>,
}

impl DictationSession {
    /// Whether `key`'s dictation has something to go on with elsewhere: words still coming or
    /// being cleaned up, or a notice.
    pub(crate) fn can_move_from(&self, key: ThreadKey) -> bool {
        self.is_target(key) && self.phase != DictationPhase::Idle
    }

    /// Where the dictation's words are in `text`, its composer's now.
    pub(crate) fn words_in(&self, text: &str) -> Option<Range<usize>> {
        let placement = match (&self.active, &self.cleanup) {
            (Some(active), _) => &active.placement,
            (None, Some(cleanup)) => &cleanup.placement,
            (None, None) => return None,
        };
        placement.clone().words(text).ok()
    }

    /// Goes on with the dictation of `from` at `place`. The microphone stays on, and Send
    /// pressed before still sends.
    pub(crate) fn move_to(from: ThreadKey, place: NewPlace, cx: &mut App) {
        Self::global(cx).update(cx, |session, cx| {
            if !session.can_move_from(from) {
                return;
            }
            let NewPlace {
                key,
                view,
                composer,
                words,
            } = place;
            session.target = Some(ThreadDictationTarget {
                key,
                view: view.downgrade(),
                composer: composer.downgrade(),
            });
            let text = composer.read(cx).text().to_string();
            let is_dimmed = match (&mut session.active, &mut session.cleanup) {
                (Some(active), _) => {
                    active._view = view;
                    if let Some(words) = words.clone() {
                        active.placement.move_to(&text, words);
                    }
                    // The next words dim what's still a guess.
                    false
                }
                (None, Some(cleanup)) => {
                    cleanup.view = view;
                    cleanup.composer = composer.clone();
                    if let Some(words) = words.clone() {
                        cleanup.placement.move_to(&text, words);
                    }
                    session.phase == DictationPhase::CleaningUp
                }
                (None, None) => return cx.notify(),
            };
            match words {
                Some(words) if is_dimmed => composer.update(cx, |composer, cx| {
                    composer.set_dimmed_range(Some(words), cx)
                }),
                Some(_) => {}
                None if session.is_active() => session.fail_as_edited(cx),
                None => session.skip_cleanup(false, cx),
            }
            cx.notify();
        });
    }
}
