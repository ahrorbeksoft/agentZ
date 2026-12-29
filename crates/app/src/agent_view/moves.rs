//! A thread that moves between machines, in its view (`design/december-29/move-thread.md`):
//! the bar in the composer's place while it goes and over the copy that stayed, why it
//! couldn't, how it arrived, and the line where it changed machines.

use std::rc::Rc;

use agentz_protocol::Request;
use agentz_protocol::thread_move::{
    BranchTaken, MoveNote, MoveRequest, MoveState, MovedFrom, MovedMachine, Release, ThreadMove,
};
use gpui::{AnyElement, App, ClickEvent, Context, Entity, Window};
use ui::{Severity, Tooltip, prelude::*};
use util::ResultExt as _;

use crate::confirm_dialog::ConfirmRequest;
use crate::machines::thread_moves::{FailedMove, MoveProgress};
use crate::machines::{MachineId, Machines, ThreadKey};
use crate::quick_loading::loading_ring;
use crate::server_client::ServerClient;

use super::composer_notices::{ComposerNotice, composer_place_bar_with, notice_button};
use super::{AgentView, AgentViewEvent};

/// The most files a notice names.
const NAMED_FILES: usize = 5;

impl AgentView {
    pub(crate) fn key(&self, cx: &App) -> ThreadKey {
        ThreadKey {
            machine: self.client.read(cx).machine(),
            thread: self.thread_id,
        }
    }

    pub(super) fn can_move_to_another_machine(&self, cx: &App) -> bool {
        Machines::try_global(cx)
            .is_some_and(|machines| machines.read(cx).offers_move(self.key(cx), cx) == Some(true))
    }

    fn moving_to<'a>(&self, cx: &'a App) -> Option<&'a ThreadMove> {
        self.store
            .read(cx)
            .thread(self.thread_id)?
            .moving_to
            .as_ref()
    }

    /// What's in the composer's place while the thread is on its way, or once it went.
    pub(super) fn render_move_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let key = self.key(cx);
        let machines = Machines::try_global(cx)?;
        let machines = machines.read(cx);
        let running = machines
            .running_move(key)
            // Until its agent is done it's a thread as any other.
            .filter(|running| running.progress != MoveProgress::Waiting);
        if let Some(running) = running {
            let words = format!(
                "Moving to {} · {}",
                machines.label(running.to, cx),
                progress_words(&running.progress)
            );
            let can_cancel = running.progress != MoveProgress::SettingUp;
            return Some(moving_bar(words).when(can_cancel, |bar| {
                bar.child(bar_button(
                    "move-cancel",
                    "Cancel",
                    cx.listener(move |_, _, _, cx| {
                        Machines::global(cx)
                            .update(cx, |machines, cx| machines.cancel_move(key, cx))
                    }),
                ))
            }));
        }
        let moving = self.moving_to(cx)?;
        let label = machines.moved_machine_label(&moving.machine, cx);
        let there = machines.with_machine_id(&moving.machine.id, cx);
        let is_offline = there
            .as_ref()
            .is_none_or(|client| client.read(cx).shows_offline());
        match &moving.state {
            MoveState::Accepted | MoveState::Failed { .. } => None,
            MoveState::Confirming { .. } if is_offline => Some(
                waiting_bar(format!("Waiting to hear from {label}.")).child(bar_button(
                    "move-keep-here",
                    "Keep It Here",
                    self.confirms_release(label, Release::KeptHere, cx),
                )),
            ),
            MoveState::Sending | MoveState::Confirming { .. } => {
                Some(moving_bar(format!("Moving to {label}…")).pr_3())
            }
            MoveState::Moved { .. } => {
                let goes_on = machines.thread_with_move(&moving.id, cx);
                let words = if there.is_some() && is_offline {
                    format!("This thread moved to {label}, which is offline.")
                } else {
                    format!("This thread moved to {label}.")
                };
                let bar = waiting_bar(words);
                Some(match goes_on.filter(|_| !is_offline) {
                    Some(goes_on) => bar.child(bar_button(
                        "move-open-there",
                        format!("Open on {}", machines.label(goes_on.machine, cx)),
                        cx.listener(move |_, _, _, cx| {
                            cx.emit(AgentViewEvent::OpenThreadOn(goes_on))
                        }),
                    )),
                    None => bar.child(bar_button(
                        "move-go-on-here",
                        "Go On Here",
                        self.confirms_release(label, Release::GoesOnHere, cx),
                    )),
                })
            }
        }
    }

    /// Asks first: the other machine may have the thread too.
    fn confirms_release(
        &self,
        machine: SharedString,
        why: Release,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let key = self.key(cx);
        let (title, label) = match why {
            Release::KeptHere => ("Keep it here?", "Keep It Here"),
            _ => ("Go on here?", "Go On Here"),
        };
        let view = cx.weak_entity();
        move |_, _, cx| {
            let why = why.clone();
            let request = AgentViewEvent::Confirm(ConfirmRequest {
                icon: IconName::ArrowRightLeft,
                title: title.into(),
                message: format!(
                    "It may also go on on {machine}. The two won't know of each other."
                )
                .into(),
                detail: None,
                confirm_label: label.into(),
                cancel_label: "Cancel".into(),
                on_confirm: Rc::new(move |_, cx| {
                    let why = why.clone();
                    Machines::global(cx)
                        .update(cx, |machines, cx| machines.release_move(key, why, cx));
                }),
                is_destructive: false,
                check: None,
            });
            view.update(cx, |_, cx| cx.emit(request)).log_err();
        }
    }

    /// The user accepted that the thread moves, and its agent still works.
    pub(super) fn render_accepted_notice(&self, cx: &mut Context<Self>) -> Option<ComposerNotice> {
        let key = self.key(cx);
        let machines = Machines::try_global(cx)?;
        let thread = self.store.read(cx).thread(self.thread_id)?;
        let machine = &thread.accepted_move()?.machine;
        let label = machines.read(cx).moved_machine_label(machine, cx);
        Some(
            ComposerNotice::new(
                "move-accepted",
                Severity::Info,
                format!("Moves to {label} once the agent is done"),
            )
            .button(
                "move-accepted-cancel",
                Button::new("move-accepted-cancel", "Cancel").on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        Machines::global(cx)
                            .update(cx, |machines, cx| machines.cancel_move(key, cx))
                    },
                )),
            ),
        )
    }

    /// Why the thread couldn't go, and the machine Try Again opens the dialog on.
    pub(super) fn failed_move_words(
        &self,
        cx: &App,
    ) -> Option<(String, String, Option<MachineId>)> {
        let key = self.key(cx);
        let machines = Machines::try_global(cx)?;
        let machines = machines.read(cx);
        let own = machines.failed_move(key);
        // The thread's machine may still say why an earlier one failed.
        let told = self
            .moving_to(cx)
            .filter(|_| own.is_none_or(|own| !own.is_untold));
        let (label, reason, to, has_cloned) = match told {
            Some(ThreadMove {
                id,
                machine,
                state: MoveState::Failed { reason },
                ..
            }) => (
                machines.moved_machine_label(machine, cx),
                SharedString::from(reason.clone()),
                machines
                    .with_machine_id(&machine.id, cx)
                    .map(|client| client.read(cx).machine()),
                own.is_some_and(|own| own.id == *id && own.has_cloned),
            ),
            _ => {
                let FailedMove {
                    to,
                    reason,
                    has_cloned,
                    ..
                } = own.filter(|own| own.is_untold)?.clone();
                (machines.label(to, cx), reason, Some(to), has_cloned)
            }
        };
        // Some come from an error, which begins small.
        let mut letters = reason.trim().chars();
        let mut description: String = letters
            .next()
            .into_iter()
            .flat_map(char::to_uppercase)
            .chain(letters)
            .collect();
        if !description.ends_with(['.', '!', '?']) {
            description.push('.');
        }
        if has_cloned {
            description.push_str(&format!(" The project stays on {label}."));
        }
        description.push_str(" Everything is still here.");
        Some((format!("Couldn't move to {label}"), description, to))
    }

    /// Why the thread couldn't go: it's all still here.
    pub(super) fn render_move_failed_notice(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<ComposerNotice> {
        let key = self.key(cx);
        let (title, description, to) = self.failed_move_words(cx)?;
        Some(
            ComposerNotice::new("move-failed", Severity::Error, title)
                .description(
                    Label::new(description)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .button(
                    "move-try-again",
                    Button::new("move-try-again", "Try Again").on_click(cx.listener(
                        move |_, _: &ClickEvent, _, cx| {
                            cx.emit(AgentViewEvent::MoveToMachine { to })
                        },
                    )),
                )
                .dismiss(
                    "move-failed-dismiss",
                    "move-failed-dismiss",
                    "Dismiss",
                    cx.listener(move |_, _: &ClickEvent, _, cx| {
                        Machines::global(cx).update(cx, |machines, cx| {
                            machines.release_move(key, Release::Dismissed, cx)
                        });
                    }),
                ),
        )
    }

    /// What the user may not expect of how the thread arrived, until they close it.
    pub(super) fn render_moved_notice(&self, cx: &mut Context<Self>) -> Option<ComposerNotice> {
        let store = self.store.read(cx);
        let moved = store.thread(self.thread_id)?.moves.last()?;
        if moved.notes.is_empty() {
            return None;
        }
        let machines = Machines::try_global(cx)?;
        let machines = machines.read(cx);
        let from = machines.moved_machine_label(&moved.from, cx);
        let here = self.client.read(cx).label().clone();
        let (title, description) = notes_words(&moved.notes, &from, &here);
        let (client, id) = (self.client.clone(), moved.id.clone());
        Some(
            ComposerNotice::new("moved-notice", Severity::Info, title)
                .description(
                    Label::new(description)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .dismiss(
                    "moved-notice-dismiss",
                    "moved-notice-dismiss",
                    "Dismiss",
                    move |_: &ClickEvent, _, cx| {
                        let request = Request::MoveThread(MoveRequest::Release {
                            id: id.clone(),
                            why: Release::Dismissed,
                        });
                        ServerClient::send_change(&client, request, cx);
                    },
                ),
        )
    }

    /// The copy left on the machine the thread came from last, while its own is offline: Open
    /// on This Mac.
    pub(super) fn copy_elsewhere(&self, cx: &App) -> Option<(ThreadKey, SharedString)> {
        let moved = self
            .store
            .read(cx)
            .thread(self.thread_id)?
            .moves
            .last()?
            .clone();
        let copy = copy_of(&moved, cx)?;
        let machines = Machines::try_global(cx)?;
        let label = machines.read(cx).label(copy.machine, cx);
        Some((copy, label))
    }

    /// "Moved [laptop] This Mac → [server] devbox1", where the thread changed machines.
    pub(super) fn render_moved_divider(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store.read(cx);
        let moves = store
            .thread(self.thread_id)
            .map(|thread| thread.moves.as_slice())
            .unwrap_or_default();
        let Some(moved) = moves.get(index).cloned() else {
            return div().into_any_element();
        };
        let next = moves.get(index + 1).map(|next| next.from.clone());
        let Some(machines) = Machines::try_global(cx) else {
            return div().into_any_element();
        };
        let machines = machines.read(cx);
        let own = self.key(cx);
        let (to_icon, to_label) = match &next {
            Some(next) => machine_look(machines, next, cx),
            None => (
                machines.machine_icon(own.machine, cx),
                machines.label(own.machine, cx),
            ),
        };
        let (from_icon, from_label) = machine_look(machines, &moved.from, cx);
        let copy = copy_of(&moved, cx);
        let border = cx.theme().colors().border;
        let line = || div().flex_1().min_w_4().h_px().bg(border);
        let small = |icon| Icon::new(icon).size(IconSize::XSmall).color(Color::Muted);
        let words =
            |text: SharedString| Label::new(text).size(LabelSize::Small).color(Color::Muted);
        let from = h_flex()
            .id(("moved-from", index))
            .debug_selector(move || format!("moved-from-{index}"))
            .min_w_0()
            .gap_1()
            .child(small(from_icon))
            .map(|from| match copy {
                Some(copy) => {
                    let group = SharedString::from(format!("moved-from-{index}"));
                    from.group(group.clone())
                        .cursor_pointer()
                        .child(
                            div()
                                .min_w_0()
                                .group_hover(group, |style| style.underline())
                                .child(words(from_label.clone()).truncate()),
                        )
                        .tooltip(Tooltip::text(format!("Open the copy on {from_label}")))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(AgentViewEvent::OpenThreadOn(copy))
                        }))
                }
                None => from.child(words(from_label).truncate()),
            });
        h_flex()
            .debug_selector(move || format!("moved-divider-{index}"))
            .w_full()
            .px_5()
            .py_2()
            .gap_3()
            .child(line())
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .child(small(IconName::ArrowRightLeft))
                    .child(words("Moved".into()))
                    .child(from)
                    .child(small(IconName::ArrowRight))
                    .child(
                        h_flex()
                            .min_w_0()
                            .gap_1()
                            .child(small(to_icon))
                            .child(words(to_label).truncate()),
                    ),
            )
            .child(line())
            .into_any_element()
    }

    /// The entries each move's line follows, in order.
    pub(super) fn moved_marks(&self, cx: &App) -> Vec<usize> {
        self.store
            .read(cx)
            .thread(self.thread_id)
            .map(|thread| thread.moves.iter().map(|moved| moved.entries).collect())
            .unwrap_or_default()
    }

    /// The user goes on here: why a move failed needn't show any more, as the thread's server
    /// forgets the ones it knows of.
    pub(super) fn forget_failed_move(&self, cx: &mut Context<Self>) {
        let key = self.key(cx);
        if let Some(machines) = Machines::try_global(cx) {
            machines.update(cx, |machines, cx| machines.forget_failed_move(key, cx));
        }
    }

    /// The store changed: lines come with a move, and words typed here while the thread went
    /// go after it.
    pub(super) fn sync_moves(&mut self, cx: &mut Context<Self>) {
        if self.moved_marks(cx) != self.synced_moves {
            self.lay_out_rows(&[], cx);
        }
        let Some(thread) = self.store.read(cx).thread(self.thread_id) else {
            return;
        };
        if thread.is_moving() {
            if self.sent_unsent.is_none() {
                self.sent_unsent = Some(thread.unsent_text.clone());
            }
            return;
        }
        let has_moved = thread.has_moved();
        // Only the view that saw it go: what's in another's composer is from before.
        let Some(sent) = self.sent_unsent.take() else {
            return;
        };
        if has_moved {
            self.send_words_after(sent, cx);
        }
    }

    /// Adds what was typed here while the thread went to what isn't sent there.
    fn send_words_after(&mut self, sent: Option<String>, cx: &mut Context<Self>) {
        let typed = self.typed_draft(cx).text;
        let Some(typed) =
            typed.filter(|typed| !typed.trim().is_empty() && Some(typed) != sent.as_ref())
        else {
            return;
        };
        let Some(id) = self.moving_to(cx).map(|moving| moving.id.clone()) else {
            return;
        };
        let machines = Machines::global(cx);
        let there = machines.read(cx).thread_with_move(&id, cx).and_then(|key| {
            let store = machines.read(cx).projects(key.machine, cx)?;
            Some((store, key.thread))
        });
        // Without that machine here, the words stay with the copy.
        let Some((store, thread_id)) = there else {
            return;
        };
        let store = store.read(cx);
        let mut text = store
            .thread(thread_id)
            .and_then(|thread| thread.unsent_text.clone())
            .unwrap_or_default();
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&typed);
        let mentions = store
            .thread(thread_id)
            .map(|thread| thread.unsent_mentions.clone())
            .unwrap_or_default();
        store.set_unsent_text(thread_id, Some(text), mentions, cx);
    }
}

/// The copy that stayed of the thread where it came from, if that machine is connected.
fn copy_of(moved: &MovedFrom, cx: &App) -> Option<ThreadKey> {
    let machines = Machines::try_global(cx)?;
    let client: Entity<ServerClient> = machines.read(cx).with_machine_id(&moved.from.id, cx)?;
    let client = client.read(cx);
    if client.shows_offline() {
        return None;
    }
    let thread = client.projects().read(cx).thread(moved.thread_id)?;
    // Taken up again since, or gone on here, it isn't the copy of this move.
    let is_copy = thread.has_moved()
        && thread
            .moving_to
            .as_ref()
            .is_some_and(|moving| moving.id == moved.id);
    is_copy.then_some(ThreadKey {
        machine: client.machine(),
        thread: moved.thread_id,
    })
}

fn machine_look(machines: &Machines, machine: &MovedMachine, cx: &App) -> (IconName, SharedString) {
    let icon = machines
        .with_machine_id(&machine.id, cx)
        .map(|client| client.read(cx).machine())
        .map_or(IconName::Server, |id: MachineId| {
            machines.machine_icon(id, cx)
        });
    (icon, machines.moved_machine_label(machine, cx))
}

fn moving_bar(words: String) -> Div {
    named_bar(loading_ring(IconSize::Small), words)
}

fn waiting_bar(words: String) -> Div {
    let icon = Icon::new(IconName::Info)
        .size(IconSize::Small)
        .color(Color::Muted);
    named_bar(icon, words)
}

/// A bar whose icon tests find by the bar's words.
fn named_bar(icon: impl IntoElement, words: String) -> Div {
    let icon = div()
        .debug_selector({
            let words = words.clone();
            move || words
        })
        .child(icon);
    composer_place_bar_with("move-bar", icon, words)
}

pub(super) fn bar_button(
    id: &'static str,
    label: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex_none()
        .debug_selector(move || id.into())
        .child(notice_button(Button::new(id, label).on_click(on_click)))
}

fn progress_words(progress: &MoveProgress) -> String {
    match progress {
        MoveProgress::Waiting => "Waiting".into(),
        MoveProgress::Cloning(name) => format!("Cloning {name}"),
        MoveProgress::Packing => "Packing".into(),
        MoveProgress::Sending { sent, total } => sending_words(*sent, *total),
        MoveProgress::SettingUp => "Setting it up there".into(),
    }
}

/// "Sending 12 of 48 MB", in the unit the whole has.
fn sending_words(sent: u64, total: u64) -> String {
    const KB: u64 = 1024;
    let (unit, name) = if total < KB * KB {
        (KB, "KB")
    } else {
        (KB * KB, "MB")
    };
    format!("Sending {} of {} {name}", sent / unit, total.div_ceil(unit))
}

/// The notes in one notice: its title and the rest.
fn notes_words(notes: &[MoveNote], from: &str, here: &str) -> (String, String) {
    let mut title = None;
    let mut lines = Vec::new();
    for note in notes {
        let (words, line) = match note {
            MoveNote::OwnBranch { branch, had, why } => {
                let had = had.as_deref().unwrap_or_default();
                let why = match why {
                    BranchTaken::CheckedOut { folder } => format!(
                        "{had} is checked out in {} on {here}.",
                        crate::project_switcher::compact_path(folder)
                    ),
                    BranchTaken::DefaultBranch => {
                        format!("{had} is the default branch, which stays free on {here}.")
                    }
                    BranchTaken::HasOtherCommits => {
                        format!("{had} has other commits on {here}.")
                    }
                    BranchTaken::Detached => format!("It was on no branch on {from}."),
                };
                (format!("It has a branch of its own here: {branch}"), why)
            }
            MoveNote::ChangedMeanwhile { files } => {
                let count = match files.len() {
                    1 => "1 file".to_string(),
                    count => format!("{count} files"),
                };
                let mut named = files
                    .iter()
                    .take(NAMED_FILES)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                if files.len() > NAMED_FILES {
                    named.push_str(", …");
                }
                (
                    format!("{count} changed on {from} while it moved"),
                    format!("What changed stayed there: {named}"),
                )
            }
            MoveNote::NoCheckpoints => (
                "Earlier turns' changes don't show here".to_string(),
                format!("They were too big to send, and stay on {from}."),
            ),
        };
        if title.is_none() {
            title = Some(words);
        } else {
            lines.push(format!("{words}."));
        }
        lines.push(line);
    }
    (title.unwrap_or_default(), lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_much_is_sent_is_in_the_unit_of_the_whole() {
        assert_eq!(sending_words(0, 300_000), "Sending 0 of 293 KB");
        assert_eq!(
            sending_words(12 * 1024 * 1024 + 5, 48 * 1024 * 1024),
            "Sending 12 of 48 MB"
        );
    }

    #[test]
    fn notes_are_one_notice() {
        let branch = MoveNote::OwnBranch {
            branch: "agentz/cart".into(),
            had: Some("main".into()),
            why: BranchTaken::CheckedOut {
                folder: "/srv/shop".into(),
            },
        };
        let changed = MoveNote::ChangedMeanwhile {
            files: vec!["src/a.rs".into(), "src/b.rs".into()],
        };
        assert_eq!(
            notes_words(&[branch, changed.clone()], "This Mac", "devbox1"),
            (
                "It has a branch of its own here: agentz/cart".into(),
                "main is checked out in /srv/shop on devbox1.\n\
                 2 files changed on This Mac while it moved.\n\
                 What changed stayed there: src/a.rs, src/b.rs"
                    .into()
            )
        );
        assert_eq!(
            notes_words(&[changed], "This Mac", "devbox1").0,
            "2 files changed on This Mac while it moved"
        );
    }
}
