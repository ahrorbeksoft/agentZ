//! What a message the user sent shows of its delivery, under its bubble or in its queue row,
//! only where it's needed (the user's word of December 16, 2026: "show only the necessary
//! state"): nothing once it's read, a faint "Sending…" once the server hasn't answered for a
//! second, a faint "Not read yet" while the agent hasn't taken it in, and "Not sent · Retry"
//! as the thread's failed message shows it when it didn't get through.

use gpui::{AnyElement, ClickEvent, Context};
use ui::prelude::*;

use crate::status_marks::render_failed_icon;
use crate::thread_entity::Delivery;

use super::AgentView;

impl AgentView {
    /// The delivery of the message at `index` in the conversation.
    pub(super) fn render_delivery(&self, index: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let thread = self.thread.read(cx);
        let delivery = thread.delivery(index)?;
        let pending = thread.pending_at(index);
        Some(self.render_delivery_label(delivery, pending, ("message-delivery", index), cx))
    }

    /// `delivery`'s words; `pending` is this app's copy, which Retry sends again.
    pub(super) fn render_delivery_label(
        &self,
        delivery: Delivery,
        pending: Option<u64>,
        key: (&'static str, usize),
        cx: &Context<Self>,
    ) -> AnyElement {
        let (name, index) = key;
        // `message-delivery-sending-2`, `queued-delivery-retry-0`, …
        let muted = |text: &'static str, kind: &'static str| {
            div()
                .debug_selector(move || format!("{name}-{kind}-{index}"))
                .child(Label::new(text).size(LabelSize::XSmall).color(Color::Muted))
                .into_any_element()
        };
        match delivery {
            Delivery::Sending => muted("Sending…", "sending"),
            Delivery::NotRead => muted("Not read yet", "not-read"),
            Delivery::NotSent => h_flex()
                .debug_selector(move || format!("{name}-not-sent-{index}"))
                .gap_1()
                .child(render_failed_icon().size(IconSize::XSmall))
                .child(
                    Label::new("Not sent")
                        .size(LabelSize::XSmall)
                        .color(Color::Error),
                )
                .child(Label::new("·").size(LabelSize::XSmall).color(Color::Muted))
                .child(
                    div()
                        .debug_selector(move || format!("{name}-retry-{index}"))
                        // The button's own padding is the gap after the dot.
                        .ml_neg_1()
                        .child(
                            Button::new((name, index), "Retry")
                                .style(ButtonStyle::Transparent)
                                .label_size(LabelSize::XSmall)
                                .color(Color::Accent)
                                .disabled(pending.is_none())
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if let Some(id) = pending {
                                        this.thread
                                            .update(cx, |thread, cx| thread.retry_pending(id, cx));
                                    }
                                })),
                        ),
                )
                .into_any_element(),
        }
    }
}
