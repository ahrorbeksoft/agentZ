//! The phone's composer (`design/mobile-view`, topic 8, mock `composer-A`): at rest one line —
//! the `+` circle and a pill with the placeholder, the mic and Send — which a tap grows into
//! the full composer card over the keyboard. The desktop's popovers become the sheets of
//! `phone_sheet` (topic 9): the model chip opens Thread settings, `+` the Add sheet.

use agentz_protocol::thread::ConnectionStatus;
use gpui::{AnyElement, App, Context, Focusable as _, Window, px};
use ui::prelude::*;

use super::agent_picker::PickerFor;
use super::composer::ComposerStyle;
use super::composer_notices::ComposerNotice;
use super::model_settings::is_plan_mode;
use super::phone_sheet::PhoneSheet;
use super::send_button::SendButtonStyle;
use super::{AgentView, MAX_CONTENT_WIDTH};

/// The corners of the full composer card.
const CARD_RADIUS: gpui::Pixels = px(20.);

impl AgentView {
    /// The dock at the bottom of a sent thread on a phone: the composer's card or pill over
    /// the safe area, no strip under it.
    pub(super) fn render_phone_thread_composer(
        &self,
        notices: Vec<ComposerNotice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.is_typing_in_dock(window, cx) {
            return gpui::Empty.into_any_element();
        }
        self.composer_dock(cx)
            .debug_selector(|| "phone-composer-dock".into())
            .child(
                div()
                    .w_full()
                    .max_w(MAX_CONTENT_WIDTH)
                    .child(self.render_phone_message_editor(
                        ComposerStyle::Thread,
                        notices,
                        window,
                        cx,
                    )),
            )
            .into_any_element()
    }

    /// Focuses the composer and asks for the keyboard. The tap that opens the composer lands
    /// on the pill, not the text input, so the keyboard needs the explicit request.
    fn open_phone_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.phone_composer_open = true;
        window.focus(&self.composer.focus_handle(cx), cx);
        window.request_virtual_keyboard();
        cx.notify();
    }

    /// Leaves the message being typed as it is and gives its keyboard's room to the
    /// conversation.
    pub(super) fn put_phone_keyboard_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A message's text tapped has the focus already.
        let is_open = self.phone_composer_open || self.composer.focus_handle(cx).is_focused(window);
        if !self.in_mobile_shell || !is_open {
            return;
        }
        self.phone_composer_open = false;
        window.focus(&self.focus_handle, cx);
        window.dismiss_virtual_keyboard();
        cx.notify();
    }

    pub(super) fn render_phone_message_editor(
        &self,
        style: ComposerStyle,
        notices: Vec<ComposerNotice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let placeholder_color = cx.theme().colors().text_placeholder;
        let fill = crate::theme_colors::composer_background(cx);
        let outline = crate::theme_colors::composer_outline(cx);
        let needs_login = self.thread.read(cx).status() == &ConnectionStatus::AuthRequired;
        let error = self.render_errors(cx);
        let notices = self.render_notice_sections(notices, error, CARD_RADIUS - px(1.), window, cx);
        let edit_chip = self.render_edit_chip(cx);
        let handoff_chips = self.render_handoff_chips(window, cx);
        // The pill has no room for a notice, so with one the composer is its card.
        let has_chips = !notices.is_empty() || edit_chip.is_some() || handoff_chips.is_some();
        // Reading: one line (mock composer-A). Not "the composer isn't focused": the shell
        // focuses the composer as it opens a thread, and a thread still opens on the pill —
        // only a tap on the pill opens the card.
        // Under what waits for the user it's one line too, whatever is typed in it.
        let has_dock = self.has_phone_dock(cx);
        let rests = style == ComposerStyle::Thread
            && !needs_login
            && !self.phone_composer_open
            && (self.composer.read(cx).text().is_empty() || has_dock)
            && self.editing.is_none()
            && self.continue_error.is_none()
            && !has_chips;
        if rests {
            let open = cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                this.open_phone_composer(window, cx);
            });
            let typed = self.composer.read(cx).text().trim().to_string();
            let (line, line_color): (SharedString, _) = if typed.is_empty() {
                let placeholder = self.composer.read(cx).placeholder().clone();
                (placeholder, placeholder_color)
            } else {
                (
                    super::format::one_line(&typed).into(),
                    cx.theme().colors().text,
                )
            };
            return h_flex()
                .debug_selector(|| "phone-composer-rest".into())
                .w_full()
                .gap(px(6.))
                .child(self.render_phone_add_button(px(44.), true, cx))
                .child(
                    h_flex()
                        .id("phone-composer-pill")
                        .debug_selector(|| "phone-composer-pill".into())
                        .flex_1()
                        .min_w_0()
                        .h(px(44.))
                        .rounded_full()
                        .border_1()
                        .border_color(outline)
                        .bg(fill)
                        .pl(px(14.))
                        .pr(px(4.))
                        .gap(px(4.))
                        .items_center()
                        .cursor_pointer()
                        .on_click(open)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(rems_from_px(16_f32))
                                .text_color(line_color)
                                .child(line),
                        )
                        .child(self.render_phone_mic(px(36.), cx))
                        .children(self.render_send_controls_styled(
                            SendButtonStyle {
                                size: px(36.),
                                phone: true,
                            },
                            window,
                            cx,
                        )),
                )
                .into_any_element();
        }

        // Typing: the full composer over the keyboard. Smaller text would have iOS zoom in on it.
        let field_size = rems_from_px(16_f32)
            .to_pixels(window.rem_size())
            .max(px(16.));
        let plan_pill = self
            .current_mode_id_and_name(cx)
            .filter(|(id, name)| is_plan_mode(id, name))
            .map(|(_, name)| self.render_plan_pill(name, cx));
        let focus_editor = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            // A notice opened the card, not a tap: when it goes, the pill would take the text
            // being typed in out of the view, with its focus and the keyboard.
            this.phone_composer_open |= style == ComposerStyle::Thread;
            window.focus(&this.composer.focus_handle(cx), cx);
            window.request_virtual_keyboard();
            cx.notify();
        });
        let contents = self
            .composer_frame(cx)
            .child(
                v_flex()
                    .id("phone-composer-card")
                    .w_full()
                    .min_w_0()
                    .pt(px(10.))
                    .pr(px(8.))
                    .pb(px(6.))
                    .pl(px(14.))
                    .gap(px(6.))
                    // A draft can still be typed, but the composer reads as waiting on the login,
                    // which the notice over it offers.
                    .when(needs_login, |this| this.opacity(0.55))
                    .children(edit_chip)
                    .children(handoff_chips)
                    .child(
                        self.render_composer_input(cx)
                            .min_h(px(24.))
                            .text_size(field_size)
                            .line_height(field_size * 1.375),
                    )
                    .child(
                        h_flex()
                            .debug_selector(|| "phone-composer-footer".into())
                            .w_full()
                            .min_w_0()
                            .ml(px(-6.))
                            .gap(px(4.))
                            .items_center()
                            .child(self.render_phone_add_button(px(40.), false, cx))
                            .child(self.render_phone_model_chip(style, cx))
                            .children(plan_pill)
                            .child(div().flex_1())
                            .child(self.render_phone_mic(px(40.), cx))
                            .children(self.render_send_controls_styled(
                                SendButtonStyle {
                                    size: px(40.),
                                    phone: true,
                                },
                                window,
                                cx,
                            )),
                    )
                    // A tap on the card's padding is meant for the text.
                    .on_click(focus_editor),
            )
            .into_any_element();
        self.phone_composer_card(notices, contents, cx)
            .into_any_element()
    }

    /// The full composer's card around its `contents`, with the notices over them edge to edge
    /// inside its outline, as the desktop's.
    fn phone_composer_card(&self, notices: Vec<AnyElement>, contents: AnyElement, cx: &App) -> Div {
        v_flex()
            .debug_selector(|| "phone-composer-card".into())
            .w_full()
            .max_w(MAX_CONTENT_WIDTH)
            .min_w_0()
            .relative()
            .rounded(CARD_RADIUS)
            .border_1()
            .border_color(crate::theme_colors::composer_outline(cx))
            .bg(crate::theme_colors::composer_background(cx))
            .children(notices)
            .child(contents)
    }

    /// The `+` circle: filled and bordered at rest, flat in the expanded card's footer.
    /// Opens the Add sheet either way.
    fn render_phone_add_button(
        &self,
        size: gpui::Pixels,
        filled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = cx.theme().colors();
        let hovered = if filled {
            crate::theme_colors::composer_background(cx).blend(colors.element_hover)
        } else {
            colors.element_hover
        };
        div()
            .id("phone-add")
            .debug_selector(|| "phone-add".into())
            .size(size)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .when(filled, |this| {
                this.bg(crate::theme_colors::composer_background(cx))
                    .border_1()
                    .border_color(crate::theme_colors::composer_outline(cx))
            })
            .cursor_pointer()
            .hover(move |style| style.bg(hovered))
            .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_phone_sheet(PhoneSheet::Add, window, cx);
            }))
            .child(
                Icon::new(IconName::Plus)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
    }

    /// The mic circle: focuses the composer for the keyboard, whose own dictation does the
    /// listening (topic 9).
    fn render_phone_mic(&self, size: gpui::Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("phone-mic")
            .debug_selector(|| "phone-mic".into())
            .size(size)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(super::dictation::mic_outline(cx))
            .cursor_pointer()
            .on_click(cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_phone_composer(window, cx);
            }))
            .child(
                Icon::new(IconName::Mic)
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
    }

    /// Who answers, as one chip opening the Thread settings sheet: never a PopoverMenu on a
    /// phone (the desktop's popover is cut off at 390 px, audit item 5).
    fn render_phone_model_chip(&self, style: ComposerStyle, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let label = self.who_answers_label(cx);
        let text: SharedString = match &label.rest {
            Some(rest) => format!("{} {}", label.model_name, rest).into(),
            None => label.model_name.clone(),
        };
        let picker = super::phone_sheet::picker_for(style, self, cx);
        let disabled = picker == PickerFor::NewThread
            && self.replacing.is_some()
            && !self.model_menu.is_open_or_opening();
        let chip = h_flex()
            .id("phone-model-chip")
            .debug_selector(|| "phone-model-chip".into())
            .flex_shrink_1()
            .min_w_0()
            .h(px(40.))
            .px(px(10.))
            .gap(px(5.))
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex_none()
                    .child(self.shown_agent_icon(cx).size(IconSize::Small)),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(rems_from_px(13_f32))
                    .text_color(colors.text_muted)
                    .child(text),
            )
            .child(
                div().flex_none().child(
                    Icon::new(IconName::ChevronDown)
                        .size(IconSize::XSmall)
                        .color(Color::Muted),
                ),
            );
        if disabled {
            return chip.opacity(0.5).into_any_element();
        }
        chip.cursor_pointer()
            .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_phone_sheet(PhoneSheet::ThreadSettings { picker }, window, cx);
            }))
            .into_any_element()
    }
}
