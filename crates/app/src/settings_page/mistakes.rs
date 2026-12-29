//! A form's own mistakes, each under the field it's in (`design/december-29`, topic 6c). What
//! only the server can tell stays over the form's foot.

use gpui::{AnyElement, App, Entity, Window};
use text_input::TextInput;
use ui::prelude::*;

use crate::controls::{error_line, text_field};

/// What's wrong with a field, until what's in it changes.
#[derive(Clone)]
pub(super) struct Mistake {
    input: Entity<TextInput>,
    text: String,
    pub(super) message: SharedString,
}

impl Mistake {
    pub(super) fn new(
        input: &Entity<TextInput>,
        message: impl Into<SharedString>,
        cx: &App,
    ) -> Self {
        Self {
            input: input.clone(),
            text: input.read(cx).text().to_string(),
            message: message.into(),
        }
    }
}

/// The mistake in `input`, if the form's is there.
pub(super) fn mistake_in(
    mistake: Option<&Mistake>,
    input: &Entity<TextInput>,
    cx: &App,
) -> Option<SharedString> {
    mistake
        .filter(|mistake| mistake.input == *input && mistake.text == *input.read(cx).text())
        .map(|mistake| mistake.message.clone())
}

/// A field with its mistake under it, so its row grows.
pub(super) fn with_mistake(field: impl IntoElement, message: Option<SharedString>) -> gpui::Div {
    v_flex().min_w_0().gap(px(5.)).child(field).children(
        message.map(|message| error_line(message).debug_selector(|| "field-mistake".into())),
    )
}

/// The field at the end of a form's row: 320 px, or as wide as a narrow window's row.
pub(super) fn row_field(
    input: &Entity<TextInput>,
    mistake: Option<&Mistake>,
    monospace: bool,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let message = mistake_in(mistake, input, cx);
    let field = text_field(input, message.is_some(), window, cx).when(monospace, |field| {
        field.font_buffer(cx).text_size(rems_from_px(12_f32))
    });
    with_mistake(field, message)
        .w(px(320.))
        .max_w_full()
        .into_any_element()
}
