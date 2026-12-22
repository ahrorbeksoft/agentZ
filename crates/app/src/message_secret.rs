//! Adding a secret to a message (`design/upstream-features`, topic 5 A, after t3code's
//! `AddSecretDialog`): Secret… in the composer's paperclip menu and `/secret` open "Add a
//! secret", with the value (masked, with Show) and a name filled in from a known key shape
//! ([`key_shapes`]). Add to Message sends the value once to the thread's server, which writes
//! it to an owner-only file as a `request_secret` answer's (`secret_files.rs`), and the
//! message gets a key chip naming the secret and its file. The agent is told only those.
//!
//! The dialog keeps nothing it was given: Add to Message reads the value, puts an empty field
//! in its place at once (an emptied field's undo would bring the value back), and sends it.
//! [`secret_chip`] draws the secret's link in a sent message as the composer's chip.

mod key_shapes;

use std::path::PathBuf;

use agentz_protocol::thread::SecretValue;
use gpui::{
    App, AppContext as _, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, SharedString, Subscription, Task, Window, div,
};
use text_input::{TextInput, TextInputEvent};
use ui::{Tooltip, prelude::*};
use util::ResultExt as _;

use crate::controls::{ActionButton, ActionSize, ActionStyle, field_label, text_field};
use crate::dialog_layout::{DialogFrame, dialog_surface, in_sheet, sheet_title};
use crate::theme_colors::dialog_footer_fill;
use key_shapes::{NameProblem, detect_key, name_problem};

const KEY_CONTEXT: &str = "AddSecretDialog";
/// The mock's.
const DIALOG_WIDTH: Pixels = px(400.);
/// t3code's example name.
const NAME_PLACEHOLDER: &str = "API_KEY";
const VALUE_PLACEHOLDER: &str = "Paste the secret";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
}

/// Saves a value on the thread's server, answering the file it went to or one of the
/// server's known messages.
pub(crate) type SaveSecret =
    Box<dyn Fn(SecretValue, &mut App) -> Task<Result<PathBuf, &'static str>>>;

/// The secret went to its file: the composer puts its chip in.
pub(crate) struct SecretAdded {
    pub name: String,
    pub path: PathBuf,
}

pub(crate) struct AddSecretDialog {
    value: Entity<TextInput>,
    name: Entity<TextInput>,
    /// The name the value's shape filled in last; a name the user typed is theirs to keep.
    filled_name: String,
    /// The names of the secrets already in the message.
    taken_names: Vec<String>,
    save: SaveSecret,
    saving: bool,
    error: Option<SharedString>,
    focus_handle: FocusHandle,
    _save: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SecretAdded> for AddSecretDialog {}
impl EventEmitter<DismissEvent> for AddSecretDialog {}

impl AddSecretDialog {
    pub(crate) fn new(taken_names: Vec<String>, save: SaveSecret, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| TextInput::new(NAME_PLACEHOLDER, cx).tab_stop());
        let name_subscription = cx.subscribe(&name, |_, _, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Changed) {
                cx.notify();
            }
        });
        let mut dialog = Self {
            value: Self::new_value_input(cx),
            name,
            filled_name: String::new(),
            taken_names,
            save,
            saving: false,
            error: None,
            focus_handle: cx.focus_handle(),
            _save: Task::ready(()),
            _subscriptions: vec![name_subscription],
        };
        dialog.subscribe_to_value(cx);
        dialog
    }

    fn new_value_input(cx: &mut Context<Self>) -> Entity<TextInput> {
        cx.new(|cx| TextInput::new(VALUE_PLACEHOLDER, cx).masked().tab_stop())
    }

    fn subscribe_to_value(&mut self, cx: &mut Context<Self>) {
        let subscription = cx.subscribe(&self.value, |this, _, event: &TextInputEvent, cx| {
            if matches!(event, TextInputEvent::Changed) {
                this.error = None;
                this.fill_name(cx);
                cx.notify();
            }
        });
        self._subscriptions.truncate(1);
        self._subscriptions.push(subscription);
    }

    /// As t3code's: until the user types a name of their own, the value's shape names it.
    fn fill_name(&mut self, cx: &mut Context<Self>) {
        let current = self.name.read(cx).text().to_string();
        if current != self.filled_name {
            return;
        }
        let detected = detect_key(self.value.read(cx).text())
            .map(|key| key.name.to_string())
            .unwrap_or_default();
        if detected == current {
            return;
        }
        self.filled_name = detected.clone();
        self.name.update(cx, |name, cx| name.set_text(detected, cx));
    }

    fn name_problem(&self, cx: &App) -> Option<NameProblem> {
        let name = self.name.read(cx).text().trim();
        if name.is_empty() {
            return None;
        }
        name_problem(name, &self.taken_names)
    }

    fn can_add(&self, cx: &App) -> bool {
        !self.saving
            && !self.value.read(cx).text().trim().is_empty()
            && !self.name.read(cx).text().trim().is_empty()
            && self.name_problem(cx).is_none()
    }

    /// Add to Message: reads the value, empties its field at once and sends the value.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_add(cx) {
            return;
        }
        let typed = self.value.read(cx).text().to_string();
        // A pasted `NAME=value` line saves only the key.
        let value = detect_key(&typed).map_or(typed.trim(), |key| key.value);
        let value = SecretValue::new(value.to_string());
        let name = self.name.read(cx).text().trim().to_string();
        // A new field in place of the typed one, whose undo would bring the value back.
        let was_focused = self.value.focus_handle(cx).is_focused(window);
        self.value = Self::new_value_input(cx);
        self.subscribe_to_value(cx);
        if was_focused {
            window.focus(&self.value.focus_handle(cx), cx);
        }
        self.saving = true;
        self.error = None;
        cx.notify();
        let saved = (self.save)(value, cx);
        self._save = cx.spawn(async move |this, cx| {
            let result = saved.await;
            this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    Ok(path) => {
                        cx.emit(SecretAdded { name, path });
                        cx.emit(DismissEvent);
                    }
                    Err(error) => this.error = Some(error.into()),
                }
                cx.notify();
            })
            .log_err();
        });
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn render_value(&self, window: &Window, cx: &App) -> impl IntoElement {
        let input = self.value.clone();
        let is_masked = input.read(cx).is_masked();
        v_flex().gap_1p5().child(field_label("Value")).child(
            text_field(&input, self.error.is_some(), window, cx)
                .debug_selector(|| "add-secret-value".into())
                .pr_1()
                .child(
                    div().debug_selector(|| "add-secret-reveal".into()).child(
                        IconButton::new(
                            "add-secret-reveal",
                            if is_masked {
                                IconName::Eye
                            } else {
                                IconName::EyeOff
                            },
                        )
                        .icon_size(IconSize::XSmall)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text(if is_masked { "Show" } else { "Hide" }))
                        .on_click(move |_, _, cx| {
                            input.update(cx, |input, cx| input.set_masked(!is_masked, cx))
                        }),
                    ),
                ),
        )
    }

    fn render_name(&self, window: &Window, cx: &App) -> impl IntoElement {
        let problem = self.name_problem(cx);
        v_flex()
            .gap_1p5()
            .child(field_label("Name"))
            .child(
                text_field(&self.name, problem.is_some(), window, cx)
                    .debug_selector(|| "add-secret-name".into())
                    .font_buffer(cx),
            )
            .children(problem.map(|problem| {
                let (text, color) = match problem {
                    NameProblem::Taken => (
                        "This message already has a key with that name.",
                        Color::Warning,
                    ),
                    NameProblem::Invalid => (
                        "Use letters, digits and underscores, starting with a letter or \
                         underscore.",
                        Color::Muted,
                    ),
                };
                div()
                    .debug_selector(|| "add-secret-name-problem".into())
                    .child(Label::new(text).size(LabelSize::Small).color(color))
            }))
    }
}

#[cfg(test)]
impl AddSecretDialog {
    pub(crate) fn inputs_for_test(&self) -> (Entity<TextInput>, Entity<TextInput>) {
        (self.value.clone(), self.name.clone())
    }

    pub(crate) fn taken_names_for_test(&self) -> Vec<String> {
        self.taken_names.clone()
    }

    pub(crate) fn add_for_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.add(window, cx);
    }
}

impl Focusable for AddSecretDialog {
    /// The value's field, where typing goes as the dialog opens.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.value.focus_handle(cx)
    }
}

impl Render for AddSecretDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let border = cx.theme().colors().border;
        let sheet = in_sheet(window);
        let can_add = self.can_add(cx);
        let cancel = ActionButton::new("add-secret-cancel", "Cancel")
            .style(ActionStyle::Ghost)
            .when(sheet, |button| {
                button.style(ActionStyle::Outline).size(ActionSize::Sheet)
            })
            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)));
        let add = ActionButton::new("add-secret-add", "Add to Message")
            .style(ActionStyle::Primary)
            .disabled(!can_add)
            .when(sheet, |button| button.size(ActionSize::Sheet))
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        dialog_surface(DialogFrame::Card, DIALOG_WIDTH, window, cx)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .debug_selector(|| "add-secret-dialog".into())
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.cancel(cx)))
            .on_action(cx.listener(|this, _: &menu::Confirm, window, cx| this.add(window, cx)))
            .text_ui(cx)
            .child(
                h_flex()
                    .h(px(42.))
                    .px(px(14.))
                    .gap_2()
                    .border_b_1()
                    .border_color(border)
                    .child(div().flex_1().min_w_0().map(|title| {
                        if sheet {
                            title.child(sheet_title("Add a secret", cx))
                        } else {
                            title
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child("Add a secret")
                        }
                    }))
                    .child(
                        IconButton::new("add-secret-close", IconName::Close)
                            .tooltip(Tooltip::text("Close"))
                            .icon_size(IconSize::Small)
                            .icon_color(Color::Muted)
                            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                    ),
            )
            .child(
                v_flex()
                    .p(px(14.))
                    .gap_3()
                    .child(self.render_value(window, cx))
                    .child(self.render_name(window, cx))
                    .child(match &self.error {
                        Some(error) => div().debug_selector(|| "add-secret-error".into()).child(
                            Label::new(error.clone())
                                .size(LabelSize::Small)
                                .color(Color::Error),
                        ),
                        None => div().child(
                            Label::new(
                                "Kept out of chat, in a private file this agent's commands can \
                                 read for 24 hours.",
                            )
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                        ),
                    }),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .px(px(14.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(border)
                    .bg(dialog_footer_fill(cx))
                    .child(
                        div()
                            .debug_selector(|| "add-secret-cancel".into())
                            .when(sheet, |cell| cell.flex_1().min_w_0())
                            .child(cancel),
                    )
                    .child(
                        div()
                            .debug_selector(|| "add-secret-add".into())
                            .when(sheet, |cell| cell.flex_1().min_w_0())
                            .child(add),
                    ),
            )
    }
}

/// A secret's link in a sent message (`agentz://secret/<name>?file=…`) drawn as the chip the
/// composer drew for it: the key and its name.
pub(crate) fn secret_chip(url: &str) -> Option<markdown::LinkChip> {
    let (name, _) = agentz_protocol::parse_secret_uri(url)?;
    Some(markdown::LinkChip {
        icon: IconName::Key.path().into(),
        copy_text: format!("@{name}").into(),
        label: name.into(),
        detail: None,
        look: Default::default(),
    })
}

#[cfg(test)]
mod tests;
