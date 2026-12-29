//! t3code's thread undo (`SidebarThreadUndoNotice.tsx`, `showThreadUndoNotice.ts`): a notice
//! over the sidebar's footer for the threads just snoozed, archived or unpinned from this app,
//! "Archived 2 threads, Undo", until 5 seconds after the last. Undo, or Cmd-Z, takes back the
//! latest run of one kind, and the notice then shows the run before it, while it lasts.

use std::time::Duration;

use gpui::{AnyElement, App, Context, Task};
use ui::prelude::*;

use super::{Sidebar, SidebarEvent};
use crate::machines::ThreadKey;
use crate::project_store::ThreadUndo;

/// How long t3code's undo notice stays after the last thread action.
pub(super) const UNDO_DURATION: Duration = Duration::from_secs(5);

/// The threads acted on from this app, oldest first, until a while after the last.
pub(super) struct UndoNotice {
    actions: Vec<UndoAction>,
    /// Whether Cmd-Z is the notice's even in a text field: from the action until another key
    /// is pressed, as t3code's `threadUndoClaimsShortcut`, since archiving the open thread
    /// puts the cursor in the new draft's composer.
    claims_shortcut: bool,
    _expiry: Task<()>,
}

struct UndoAction {
    thread: ThreadKey,
    undo: ThreadUndo,
    /// It was the open thread, which Undo opens again.
    was_open: bool,
}

/// t3code's actions: the run the notice counts is the latest of one kind.
fn same_kind(a: &ThreadUndo, b: &ThreadUndo) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

/// That a change was refused, as the machine named isn't connected, or that a copy was made.
pub(super) struct RefusalNotice {
    words: SharedString,
    _expiry: Task<()>,
}

impl Sidebar {
    /// Says for a moment, above the undo notice's place, why what was asked for wasn't done, or
    /// that it was where nothing else shows it.
    pub(crate) fn show_note(&mut self, words: impl Into<SharedString>, cx: &mut Context<Self>) {
        let expiry = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_DURATION).await;
            this.update(cx, |this, cx| {
                this.refusal_notice = None;
                cx.notify();
            })
            .ok();
        });
        self.refusal_notice = Some(RefusalNotice {
            words: words.into(),
            _expiry: expiry,
        });
        cx.notify();
    }

    /// A thread acted on from this app joins the notice, which stays a while longer, as
    /// t3code's groups the same action done in a row. An earlier action on the same thread
    /// can't be undone after this one.
    pub(super) fn offer_undo(
        &mut self,
        thread: ThreadKey,
        undo: ThreadUndo,
        cx: &mut Context<Self>,
    ) {
        let mut actions = self
            .undo_notice
            .take()
            .map(|notice| notice.actions)
            .unwrap_or_default();
        actions.retain(|action| action.thread != thread);
        actions.push(UndoAction {
            thread,
            undo,
            was_open: self.active_thread == Some(thread),
        });
        let expiry = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UNDO_DURATION).await;
            this.update(cx, |this, cx| {
                this.undo_notice = None;
                cx.notify();
            })
            .ok();
        });
        self.undo_notice = Some(UndoNotice {
            actions,
            claims_shortcut: true,
            _expiry: expiry,
        });
        cx.notify();
    }

    pub fn has_undo_notice(&self) -> bool {
        self.undo_notice.is_some()
    }

    /// Whether Cmd-Z in a text field undoes the notice's actions rather than the typing.
    pub fn undo_claims_shortcut(&self) -> bool {
        self.undo_notice
            .as_ref()
            .is_some_and(|notice| notice.claims_shortcut)
    }

    /// Another key was pressed: Cmd-Z in a text field is the field's again.
    pub fn release_undo_shortcut(&mut self) {
        if let Some(notice) = &mut self.undo_notice {
            notice.claims_shortcut = false;
        }
    }

    /// The latest run of one kind, as many as the notice counts.
    fn undo_run(&self) -> Option<(&ThreadUndo, usize)> {
        let actions = &self.undo_notice.as_ref()?.actions;
        let latest = &actions.last()?.undo;
        let count = actions
            .iter()
            .rev()
            .take_while(|action| same_kind(&action.undo, latest))
            .count();
        Some((latest, count))
    }

    /// The notice's Undo: the latest run of one kind taken back, a snooze woken and an
    /// archived or unpinned thread put back where it was. An archived thread that was open
    /// opens again, as t3code's does.
    pub fn undo_thread_actions(&mut self, cx: &mut Context<Self>) {
        let Some(count) = self.undo_run().map(|(_, count)| count) else {
            return;
        };
        let Some(notice) = &mut self.undo_notice else {
            return;
        };
        let run = notice.actions.split_off(notice.actions.len() - count);
        // One whose machine went away meanwhile can't be undone now: it stays in the notice, to
        // try again while that lasts.
        let (run, refused): (Vec<_>, Vec<_>) = run.into_iter().partition(|action| {
            self.store(action.thread.machine, cx)
                .is_none_or(|store| store.update(cx, |store, cx| store.take_change(cx)))
        });
        if let Some(notice) = &mut self.undo_notice {
            notice.actions.extend(refused);
            if notice.actions.is_empty() {
                self.undo_notice = None;
            }
        }
        for action in run {
            let Some(store) = self.store(action.thread.machine, cx) else {
                continue;
            };
            let thread = action.thread.thread;
            match &action.undo {
                ThreadUndo::Snoozed => store.update(cx, |store, cx| store.wake_thread(thread, cx)),
                ThreadUndo::Archived(placement) | ThreadUndo::Unpinned(placement) => store
                    .update(cx, |store, cx| {
                        store.restore_placement(thread, placement, cx)
                    }),
            }
            if action.was_open && matches!(action.undo, ThreadUndo::Archived(_)) {
                cx.emit(SidebarEvent::OpenThread(action.thread));
            }
        }
        cx.notify();
    }

    /// Such as "devbox is offline, so nothing changed", which the shell draws while the sidebar is out
    /// of sight.
    pub(crate) fn render_refusal_notice(&self, cx: &App) -> Option<AnyElement> {
        let refusal = self.refusal_notice.as_ref()?;
        Some(
            notice_frame(cx)
                .debug_selector(|| "refusal-notice".into())
                .pr_2()
                .py_1()
                .child(
                    Label::new(refusal.words.clone())
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .map(in_notice_place),
        )
    }

    /// t3code's notice: "Snoozed 2 threads, Undo", over the sidebar's footer.
    pub(super) fn render_undo_notice(
        &self,
        cx: &mut Context<Self>,
        touch: bool,
    ) -> Option<AnyElement> {
        let (undo, count) = self.undo_run()?;
        let done = match undo {
            ThreadUndo::Snoozed => "Snoozed",
            ThreadUndo::Archived(_) => "Archived",
            ThreadUndo::Unpinned(_) => "Unpinned",
        };
        let label_size = if touch {
            LabelSize::Large
        } else {
            LabelSize::Small
        };
        Some(
            notice_frame(cx)
                .debug_selector(|| "undo-notice".into())
                .pr_1()
                .py_0p5()
                .gap_0p5()
                .when(touch, |notice| notice.pl_4())
                .child(
                    Label::new(format!(
                        "{done} {count} {},",
                        if count == 1 { "thread" } else { "threads" }
                    ))
                    .size(label_size)
                    .color(Color::Muted),
                )
                .child(if touch {
                    // The phone's finger needs the HIG's 44 px hit area, which the
                    // small desktop button doesn't have.
                    div()
                        .id("undo-thread-actions")
                        .debug_selector(|| "undo-thread-actions".into())
                        .min_h(crate::responsive::TOUCH_TARGET_MIN)
                        .px_3()
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.undo_thread_actions(cx)))
                        .child(Label::new("Undo").size(label_size).color(Color::Accent))
                        .into_any_element()
                } else {
                    div()
                        .debug_selector(|| "undo-thread-actions".into())
                        .child(
                            Button::new("undo-thread-actions", "Undo")
                                .label_size(LabelSize::Small)
                                .color(Color::Accent)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.undo_thread_actions(cx)),
                                ),
                        )
                        .into_any_element()
                })
                .map(in_notice_place),
        )
    }
}

fn notice_frame(cx: &App) -> Div {
    let colors = cx.theme().colors();
    h_flex()
        // On a phone it's over the list, whose row it would press too.
        .occlude()
        .pl_2()
        .rounded_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.elevated_surface_background)
}

/// Over the sidebar's footer, or the phone's list.
fn in_notice_place(notice: Div) -> AnyElement {
    div()
        .flex_none()
        .px_2()
        .pb_2()
        // What's under it is a row, which a press on it isn't for.
        .occlude()
        .child(notice)
        .into_any_element()
}
