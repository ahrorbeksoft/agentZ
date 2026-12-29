//! An agent's ask to move its thread to another machine (`design/december-29`, topic 14.4 A):
//! the move dialog's form in the card, and the yes, after which this app moves the thread once
//! the agent is done ([`crate::machines::Machines::accept_move`]).

use agentz_protocol::ConnectionId;
use agentz_protocol::thread::SetupKind;
use gpui::{AnyElement, App, AppContext as _, Context, Entity, SharedString};
use ui::prelude::*;

use crate::controls::{ActionButton, ActionStyle};
use crate::form_fields::{FocusNextField, FocusPreviousField};
use crate::machines::{Machines, ThreadKey};
use crate::move_thread_dialog::{CARD_KEY_CONTEXT, what_goes};
use crate::move_thread_form::{MoveThreadForm, Picks};

use super::SetupCardView;
use super::kinds::plain_line;

impl SetupCardView {
    /// The form of a card that asks to move the thread, with the agent's machine picked.
    pub(super) fn make_move_form(&mut self, cx: &mut Context<Self>) {
        let SetupKind::Move { machine, prompt } = &self.card.kind else {
            return;
        };
        let Some(key) = self.moved_thread(cx) else {
            return;
        };
        if Machines::try_global(cx).is_none() {
            return;
        }
        let picks = Picks::Card {
            machine: machine.clone(),
            prompt: prompt.clone(),
        };
        let form = cx.new(|cx| MoveThreadForm::new(key, picks, cx));
        cx.observe(&form, |_, _, cx| cx.notify()).detach();
        self.move_form = Some(form);
    }

    fn moved_thread(&self, cx: &App) -> Option<ThreadKey> {
        let thread = self.thread.read(cx);
        let ConnectionId::Thread(thread_id) = thread.connection()? else {
            return None;
        };
        Some(ThreadKey {
            machine: thread.client().read(cx).machine(),
            thread: thread_id,
        })
    }

    /// The form, when this app has a machine to pick.
    fn form_with_machines(&self, cx: &App) -> Option<&Entity<MoveThreadForm>> {
        self.move_form
            .as_ref()
            .filter(|form| form.read(cx).has_machines())
    }

    pub(super) fn render_move_body(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(form) = self.form_with_machines(cx) else {
            return vec![
                plain_line(
                    "This app isn't connected to your other machines. Answer it in one that is.",
                )
                .into_any_element(),
            ];
        };
        let is_chat = form.read(cx).is_chat(cx);
        vec![
            plain_line(what_goes(is_chat)).into_any_element(),
            // The keys are the form's only once the user clicked or tabbed into it.
            div()
                .key_context(CARD_KEY_CONTEXT)
                .on_action(cx.listener(|this, _: &menu::Confirm, _, cx| this.accept_move(cx)))
                .on_action(cx.listener(|this, _: &menu::SelectNext, _, cx| {
                    this.update_move_form(cx, |form, cx| form.select_next(cx))
                }))
                .on_action(cx.listener(|this, _: &menu::SelectPrevious, _, cx| {
                    this.update_move_form(cx, |form, cx| form.select_previous(cx))
                }))
                .on_action(cx.listener(|this, _: &FocusNextField, window, cx| {
                    this.update_move_form(cx, |form, cx| form.focus_other_field(window, cx))
                }))
                .on_action(cx.listener(|this, _: &FocusPreviousField, window, cx| {
                    this.update_move_form(cx, |form, cx| form.focus_other_field(window, cx))
                }))
                .child(form.clone())
                .into_any_element(),
        ]
    }

    fn update_move_form(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut MoveThreadForm, &mut Context<MoveThreadForm>),
    ) {
        if let Some(form) = &self.move_form {
            form.update(cx, change)
        }
    }

    /// Why the thread can't go as it's picked.
    pub(super) fn move_reason(&self, cx: &App) -> Option<SharedString> {
        self.form_with_machines(cx)?.read(cx).reason(cx)
    }

    pub(super) fn render_move_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let form = self.form_with_machines(cx)?.read(cx);
        let id = self.card.id;
        Some(
            div()
                .debug_selector(move || format!("setup-card-move-{id}"))
                .child(
                    ActionButton::new(("setup-card-move", id), form.confirm_label(cx))
                        .style(ActionStyle::Primary)
                        .disabled(self.answering || !form.can_move(cx))
                        .on_click(cx.listener(|this, _, _, cx| this.accept_move(cx))),
                )
                .into_any_element(),
        )
    }

    /// The yes: the machine and what the card says goes on there, as this app shows them now.
    pub(super) fn accept_move(&mut self, cx: &mut Context<Self>) {
        let Some(new) = self
            .form_with_machines(cx)
            .and_then(|form| form.read(cx).new_move(cx))
        else {
            return;
        };
        if self.answering {
            return;
        }
        let card = self.card.id;
        let accepted =
            Machines::global(cx).update(cx, |machines, cx| machines.accept_move(new, card, cx));
        self.answering = true;
        self.answer_error = None;
        cx.notify();
        self._answer = cx.spawn(async move |this, cx| {
            let result = accepted.await;
            this.update(cx, |this, cx| {
                this.answering = false;
                if let Err(error) = result {
                    this.answer_error = Some(format!("{error:#}").into());
                }
                cx.notify();
            })
            .ok();
        });
    }
}
