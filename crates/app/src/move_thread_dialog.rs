//! Move to Another Machine… (`design/december-29`, topic 14.1 A): the user picks the machine
//! and is told what stays and what stops before anything happens. The move itself runs in
//! [`Machines::move_thread`], and shows in the thread.

use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyBinding, Pixels,
    Subscription, Window,
};
use ui::prelude::*;

use crate::dialog_layout::{
    DialogFrame, FooterRole, dialog_body, dialog_error, dialog_footer, dialog_heading,
    dialog_surface, footer_button,
};
use crate::form_fields::{self, FocusNextField, FocusPreviousField};
use crate::machines::ThreadKey;
use crate::machines::thread_moves::NewMove;
use crate::move_thread_form::{MoveThreadForm, Picks};

/// The keys of the form, in an agent's card too.
pub(crate) const KEY_CONTEXT: &str = "MoveThreadDialog";
const DIALOG_WIDTH: Pixels = px(480.);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", menu::SelectPrevious, Some(KEY_CONTEXT)),
        KeyBinding::new("down", menu::SelectNext, Some(KEY_CONTEXT)),
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
    form_fields::bind_keys(KEY_CONTEXT, cx);
}

/// The words under the dialog's title, and the card's an agent asks with.
pub(crate) fn what_goes(is_chat: bool) -> &'static str {
    if is_chat {
        "Its conversation and files go along. Nothing is deleted here."
    } else {
        "Its conversation, branch and unsaved changes go into a folder of its own there. Nothing \
         is deleted here."
    }
}

pub(crate) enum MoveThreadDialogEvent {
    Move(NewMove),
}

pub(crate) struct MoveThreadDialog {
    form: Entity<MoveThreadForm>,
    is_chat: bool,
    focus_handle: FocusHandle,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for MoveThreadDialog {}
impl EventEmitter<MoveThreadDialogEvent> for MoveThreadDialog {}

impl Focusable for MoveThreadDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MoveThreadDialog {
    pub(crate) fn new(
        key: ThreadKey,
        picks: Picks,
        is_chat: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let form = cx.new(|cx| MoveThreadForm::new(key, picks, cx));
        let subscription = cx.observe(&form, |_, _, cx| cx.notify());
        window.focus(&form.focus_handle(cx), cx);
        Self {
            form,
            is_chat,
            focus_handle: cx.focus_handle(),
            _subscription: subscription,
        }
    }

    #[cfg(test)]
    pub(crate) fn form_for_test(&self) -> Entity<MoveThreadForm> {
        self.form.clone()
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(new) = self.form.read(cx).new_move(cx) {
            cx.emit(MoveThreadDialogEvent::Move(new));
        }
    }
}

impl Render for MoveThreadDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.form.read(cx);
        let (label, can_move) = (form.confirm_label(cx), form.can_move(cx));
        let reason = form.reason(cx);
        dialog_surface(DialogFrame::Card, DIALOG_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .debug_selector(|| "move-thread-dialog".into())
            .on_action(cx.listener(|_, _: &menu::Cancel, _, cx| cx.emit(DismissEvent)))
            .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| {
                // Enter on a focused button presses that button.
                if this.focus_handle.is_focused(window) || this.form.read(cx).has_focus(window, cx)
                {
                    this.confirm(cx)
                } else {
                    cx.propagate()
                }
            }))
            .on_action(cx.listener(|this, _: &FocusNextField, window, cx| {
                this.form
                    .update(cx, |form, cx| form.focus_next_field(true, window, cx))
            }))
            .on_action(cx.listener(|this, _: &FocusPreviousField, window, cx| {
                this.form
                    .update(cx, |form, cx| form.focus_next_field(false, window, cx))
            }))
            .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| {
                this.form.update(cx, |form, cx| form.select_next(cx))
            }))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| {
                this.form.update(cx, |form, cx| form.select_previous(cx))
            }))
            .text_ui(cx)
            .child(
                dialog_body(window)
                    .child(dialog_heading(
                        "Move to another machine",
                        what_goes(self.is_chat),
                        window,
                        cx,
                    ))
                    .child(self.form.clone()),
            )
            .children(reason.map(|reason| dialog_error(reason, window)))
            .child(dialog_footer(
                None,
                vec![
                    footer_button(
                        "move-thread-cancel",
                        "Cancel",
                        FooterRole::Cancel,
                        false,
                        cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
                        window,
                    ),
                    footer_button(
                        "move-thread-confirm",
                        label,
                        FooterRole::Primary,
                        !can_move,
                        cx.listener(|this, _, _, cx| this.confirm(cx)),
                        window,
                    ),
                ],
                window,
                cx,
            ))
    }
}
