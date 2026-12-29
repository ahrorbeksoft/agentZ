//! Phone and touch helpers of the thread view (`design/mobile-view`): whether this view is
//! on a phone layout or a coarse pointer, and the phone sizes of the conversation's rows.

use gpui::{App, Pixels, Rems, Styled, Window, px, rems};
use markdown::MarkdownStyle;
use ui::rems_from_px;

impl super::AgentView {
    /// On a phone: one pane wide, sheets instead of popovers, the resting composer pill.
    pub(super) fn is_phone(&self) -> bool {
        self.in_mobile_shell
    }

    /// Whether the composer has grown over the keyboard.
    pub(crate) fn is_phone_composer_open(&self) -> bool {
        self.in_mobile_shell && self.phone_composer_open
    }

    /// Touch-driven (a phone, or a coarse pointer), where hover and keyboard can't be
    /// counted on: no keyboard hints, larger targets.
    pub(super) fn is_touch(&self) -> bool {
        self.touch_layout
    }

    /// A conversation work row's height.
    pub(super) fn work_row_height(&self) -> Pixels {
        if self.is_phone() { px(36.) } else { px(24.) }
    }

    /// The height of the pills over the conversation's end.
    pub(super) fn pill_height(&self) -> Pixels {
        if self.is_phone() { px(40.) } else { px(26.) }
    }

    /// The size of a work row's text.
    pub(super) fn work_text_size(&self) -> Rems {
        if self.is_phone() {
            rems(14. / 16.)
        } else {
            rems(13. / 16.)
        }
    }

    /// A message's markdown on a phone: 16 px text, inline code at its 0.85 scale
    /// of it. The user bubble's lines are tighter than the agent's prose.
    pub(super) fn message_style(
        &self,
        mut style: MarkdownStyle,
        user_bubble: bool,
    ) -> MarkdownStyle {
        if !self.is_phone() {
            return style;
        }
        style.base_text_style.font_size = rems_from_px(16_f32).into();
        style.base_text_style.line_height =
            rems_from_px(if user_bubble { 22_f32 } else { 24_f32 }).into();
        style.inline_code.font_size = Some(rems_from_px(16. * 0.85_f32).into());
        style
    }

    /// The text size of a message's container on a phone, where the desktop is `.text_ui`.
    pub(super) fn message_text_size(&self) -> Rems {
        rems_from_px(16_f32)
    }
}

/// A long-press sensor over its parent (topic 16 A): an invisible canvas filling it, whose
/// hitbox lets taps and link clicks pass as they do today, and which answers a long press —
/// once the gesture is recognised and still over it — by claiming it and running
/// `on_long_press` (the message actions sheet). Used on touch only.
pub(super) fn long_press_area(
    on_long_press: impl Fn(&mut Window, &mut App) + 'static,
) -> impl gpui::IntoElement {
    gpui::canvas(
        |bounds, window, _cx| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
        move |_bounds, hitbox, window, _cx| {
            window.on_mouse_event(move |event: &gpui::LongPressEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Bubble
                    || event.phase != gpui::TouchPhase::Started
                    || window.default_prevented()
                    || !hitbox.is_hovered(window)
                {
                    return;
                }
                // Claiming the gesture keeps the touch from becoming a click or a scroll.
                window.prevent_default();
                cx.stop_propagation();
                on_long_press(window, cx);
            });
        },
    )
    .absolute()
    .inset_0()
}
