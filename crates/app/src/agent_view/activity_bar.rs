//! The bar above the composer: the agent's plan and the queued messages, which can be
//! edited before they're sent.

use std::ops::Range;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::PromptPart;
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::thread::{PlanItem, QueuedMessage};
use gpui::{AnyElement, App, Context, Focusable, ObjectFit, ScrollHandle, Window, img};
use ui::{Disclosure, ScrollAxes, Tooltip, prelude::*};

use crate::animated_height::{Motion, animated_height};
use crate::attachment_image::ImagePreviewTooltip;
use crate::controls::SCROLLBAR_SPACE;
use crate::markdown_text::first_line;
use crate::status_marks::{StepState, render_step_icon};
use crate::theme_colors::words_on;
use crate::thread_entity::Delivery;
use crate::thread_find::FindTarget;

use super::drafts::ComposerDraft;
use super::find::found_text;
use super::{
    AgentView, ClearMessageQueue, EditFirstQueuedMessage, MAX_CONTENT_WIDTH, SendNextQueuedMessage,
    with_scrollbar,
};

/// Names the queue's rows opening or closing ([`AgentView::note_toggle`]).
/// The queue isn't in the conversation's list, so it moves whenever it opens or closes.
const QUEUE_MOTION_KEY: &str = "queue";

impl AgentView {
    fn render_plan_section(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let plan = self.thread.read(cx).plan().to_vec();
        if plan.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let completed = plan
            .iter()
            .filter(|item| item.status == acp::PlanEntryStatus::Completed)
            .count();
        let pending = plan
            .iter()
            .filter(|item| item.status == acp::PlanEntryStatus::Pending)
            .count();
        let in_progress = plan
            .iter()
            .find(|item| item.status == acp::PlanEntryStatus::InProgress)
            .cloned();
        let plan_expanded = self.plan_expanded;

        // Zed fades the item out under "N left" with a cover in the bar's color, which over a
        // picture would have to be solid, so the item is cut short with an ellipsis instead.
        let title = match in_progress.filter(|_| !plan_expanded) {
            Some(item) => h_flex()
                .w_full()
                .gap_1()
                .overflow_hidden()
                .child(
                    div().flex_none().child(
                        Label::new("Current:")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(colors.text_muted)
                        .truncate()
                        .child(item.content),
                )
                .when(pending > 0, |this| {
                    this.child(
                        div().flex_none().pr_0p5().child(
                            Label::new(format!("{pending} left"))
                                .size(LabelSize::Small)
                                .color(Color::Muted),
                        ),
                    )
                }),
            None => h_flex()
                .w_full()
                .gap_1()
                .justify_between()
                .child(
                    Label::new("Plan")
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
                .child(
                    Label::new(if completed == plan.len() {
                        "All done".to_string()
                    } else {
                        format!("{completed}/{} Tasks", plan.len())
                    })
                    .size(LabelSize::Small)
                    .color(Color::Muted)
                    .mr_1(),
                ),
        };
        let summary = h_flex()
            .id("plan-summary")
            .p_1()
            .w_full()
            .gap_1()
            .cursor_pointer()
            .when(plan_expanded, |this| {
                this.border_b_1().border_color(colors.border)
            })
            .child(Disclosure::new("plan-disclosure", plan_expanded))
            .child(title.flex_1())
            .child(
                IconButton::new("dismiss-plan", IconName::Close)
                    .icon_size(IconSize::XSmall)
                    .shape(ui::IconButtonShape::Square)
                    .tooltip(Tooltip::text("Clear Plan"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.thread.update(cx, |thread, cx| thread.clear_plan(cx));
                        cx.stop_propagation();
                    })),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.plan_expanded = !this.plan_expanded;
                cx.notify();
            }));

        Some(
            v_flex()
                .child(summary)
                .when(plan_expanded, |this| {
                    let find = self.find.as_ref();
                    let found = |index: usize| {
                        find.map(|find| find.found_in(&FindTarget::PlanItem(index)))
                            .unwrap_or_default()
                    };
                    let scroll_to = find.and_then(|find| find.scroll_to_plan_item.take());
                    this.child(render_plan_entries(&plan, &found, scroll_to, window, cx))
                })
                .into_any_element(),
        )
    }

    fn render_queue_section(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editing = self.editing_queued_message(cx);
        let is_shut = self.is_shut_by_move(cx);
        let thread = self.thread.read(cx);
        let messages = thread.state.queued_messages.clone();
        let is_steering = thread.state.steering_queued;
        let refusal = thread.state.queue_refusal.clone();
        // Sent into the turn already, so there's nothing left to do with them but wait.
        let steering_messages = thread.state.steering_messages.clone();
        if messages.is_empty() && steering_messages.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        // On the tint a picked button has.
        let steering_words = Color::Custom(words_on(
            colors.text_accent,
            cx.theme().status().info_background,
            cx,
        ));
        let count = steering_messages.len() + messages.len();
        let expanded = self.queue_expanded;
        let title = if count == 1 {
            "1 Queued Message".to_string()
        } else {
            format!("{count} Queued Messages")
        };
        let summary = h_flex()
            .p_1()
            .w_full()
            .gap_1()
            .justify_between()
            .when(expanded, |this| {
                this.border_b_1().border_color(colors.border)
            })
            .child(
                h_flex()
                    .id("queue-summary")
                    // No gap after the arrow's button, whose padding is one: the words start
                    // where the messages' do.
                    .cursor_pointer()
                    .child(Disclosure::new("queue-disclosure", expanded))
                    .child(Label::new(title).size(LabelSize::Small).color(Color::Muted))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.queue_expanded = !this.queue_expanded;
                        let closing = !this.queue_expanded;
                        this.note_toggle(QUEUE_MOTION_KEY.into(), closing, None, cx);
                        cx.notify();
                    })),
            )
            .when(!messages.is_empty() && !is_shut, |this| {
                this.child(
                    Button::new("clear-queue", "Clear All")
                        .label_size(LabelSize::Small)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.thread.update(cx, |thread, cx| thread.clear_queue(cx));
                        })),
                )
            });

        let message_images = |row: usize, message: &QueuedMessage| -> Vec<AnyElement> {
            let image_ids: Vec<AttachmentId> = message
                .prompt
                .iter()
                .filter_map(|part| match part {
                    PromptPart::Image(id) => Some(id.clone()),
                    _ => None,
                })
                .collect();
            (0..image_ids.len())
                .map(|image_index| self.render_queued_image(row, &image_ids, image_index, cx))
                .collect()
        };
        // Closing, its rows stay while they shrink away. Folded, none are made: each reads its
        // message again.
        let shows_rows = expanded || self.is_closing(QUEUE_MOTION_KEY);
        let (steering_messages, messages) = if shows_rows {
            (steering_messages, messages)
        } else {
            (Vec::new(), Vec::new())
        };
        let mut rows = Vec::new();
        for (row, message) in steering_messages.iter().enumerate() {
            let line = first_line(&self.prompt_text(&message.prompt, cx)).unwrap_or_default();
            let images = message_images(row, message);
            rows.push(
                h_flex()
                    .id(("steering-message", row))
                    .debug_selector(move || format!("steering-message-{row}"))
                    .w_full()
                    .p_1p5()
                    .pr(SCROLLBAR_SPACE)
                    .gap_1()
                    .bg(colors.editor_background)
                    .when(row + 1 < count, |this| {
                        this.border_b_1().border_color(colors.border)
                    })
                    .child(
                        div()
                            .id(("steering-message-dot", row))
                            .child(
                                Icon::new(IconName::Circle)
                                    .size(IconSize::Small)
                                    .color(Color::Accent),
                            )
                            .tooltip(Tooltip::text("Sent into the Turn")),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().min_w_0().truncate().text_xs().child(line))
                            .children(images),
                    )
                    .child(
                        Label::new("Steering…")
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .into_any_element(),
            );
        }
        let pending: Vec<Option<(u64, Option<Delivery>)>> = {
            let thread = self.thread.read(cx);
            messages
                .iter()
                .map(|message| {
                    thread
                        .pending_queued(message.id)
                        .map(|pending| (pending.id, pending.delivery()))
                })
                .collect()
        };
        for (index, message) in messages.iter().enumerate() {
            let row = steering_messages.len() + index;
            let is_next = index == 0;
            let id = message.id;
            // This app's, which the server doesn't show yet: nothing to do with it but wait, or
            // take it back once it didn't get through.
            let pending = pending[index];
            let line = first_line(&self.prompt_text(&message.prompt, cx)).unwrap_or_default();
            let images = message_images(row, message);
            // Why it's still here though its turn came. Send Now tries it again.
            let refused = refusal
                .as_ref()
                .filter(|refusal| refusal.message == id)
                .map(|refusal| refusal.reason.clone());
            rows.push(
                h_flex()
                    .group("queue-entry")
                    .w_full()
                    .p_1p5()
                    .pr(SCROLLBAR_SPACE)
                    .gap_1()
                    .bg(colors.editor_background)
                    .when(row + 1 < count, |this| {
                        this.border_b_1().border_color(colors.border)
                    })
                    .child(
                        div()
                            .id(("queue-entry-dot", index))
                            .child(
                                Icon::new(IconName::Circle)
                                    .size(IconSize::Small)
                                    .color(if is_next { Color::Accent } else { Color::Muted }),
                            )
                            .tooltip(Tooltip::text(if is_next {
                                "Next in Queue"
                            } else {
                                "In queue"
                            })),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap_1()
                                    .child(div().min_w_0().truncate().text_xs().child(line))
                                    .children(images),
                            )
                            .when_some(refused, |this, reason| {
                                this.child(
                                    div()
                                        .debug_selector(move || format!("queued-refusal-{index}"))
                                        .child(
                                            Label::new(reason)
                                                .size(LabelSize::XSmall)
                                                .color(Color::Muted)
                                                .truncate(),
                                        ),
                                )
                            }),
                    )
                    .when(editing == Some(id), |this| {
                        this.child(
                            div()
                                .debug_selector(move || format!("queued-editing-{index}"))
                                .child(
                                    Label::new("Editing…")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                        )
                    })
                    .when_some(pending, |this, (pending_id, delivery)| {
                        this.children(delivery.map(|delivery| {
                            self.render_delivery_label(
                                delivery,
                                Some(pending_id),
                                ("queued-delivery", index),
                                cx,
                            )
                        }))
                        .when(
                            delivery == Some(Delivery::NotSent),
                            |this| {
                                this.child(
                                    IconButton::new(("edit-unsent", index), IconName::Pencil)
                                        .icon_size(IconSize::Small)
                                        .tooltip(Tooltip::text("Edit"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.take_back_unsent(pending_id, window, cx);
                                        })),
                                )
                            },
                        )
                    })
                    .when(
                        editing != Some(id) && pending.is_none() && !is_shut,
                        |this| {
                            this.child(
                                h_flex()
                                    .when(!is_next, |this| this.visible_on_hover("queue-entry"))
                                    .gap_1()
                                    .min_w(rems_from_px(160_f32))
                                    .justify_end()
                                    .child(
                                        IconButton::new(("delete-queued", index), IconName::Trash)
                                            .icon_size(IconSize::Small)
                                            .tooltip(Tooltip::text("Remove Message from Queue"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.thread.update(cx, |thread, cx| {
                                                    thread.remove_queued_message(id, cx)
                                                });
                                            })),
                                    )
                                    .child(
                                        IconButton::new(("edit-queued", index), IconName::Pencil)
                                            .icon_size(IconSize::Small)
                                            .tooltip(Tooltip::text("Edit"))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.edit_queued_message(id, window, cx);
                                            })),
                                    )
                                    .child(
                                        Button::new(("steer-queued", index), "Steer")
                                            .label_size(LabelSize::Small)
                                            .style(ButtonStyle::Outlined)
                                            .toggle_state(is_next && is_steering)
                                            .selected_style(ButtonStyle::Tinted(
                                                ui::TintColor::Accent,
                                            ))
                                            .selected_label_color(steering_words)
                                            .tooltip(Tooltip::text(
                                                "Send once the agent finishes the step it's on",
                                            ))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.list_state.scroll_to_end();
                                                this.thread.update(cx, |thread, cx| {
                                                    thread.steer_queued_message(id, cx)
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new(("send-queued-now", index), "Send Now")
                                            .label_size(LabelSize::Small)
                                            .style(ButtonStyle::Outlined)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.list_state.scroll_to_end();
                                                this.thread.update(cx, |thread, cx| {
                                                    thread.send_queued_message_now(id, cx)
                                                });
                                            })),
                                    ),
                            )
                        },
                    )
                    .into_any_element(),
            );
        }
        let messages = shows_rows.then(|| {
            with_scrollbar(
                v_flex()
                    .id("queued-messages")
                    .debug_selector(|| "queued-messages".into())
                    .max_h_40()
                    .overflow_y_scroll()
                    .children(rows),
                div(),
                "queued-messages".into(),
                ScrollAxes::Vertical,
                window,
                cx,
            )
        });
        Some(
            v_flex()
                .child(summary)
                .child(animated_height(
                    "queued-messages-motion",
                    Motion::Toggle(expanded),
                    div().children(messages),
                ))
                .into_any_element(),
        )
    }

    /// An image in a queued message: a small thumbnail, larger on hover, whole on click, with
    /// the message's other images.
    fn render_queued_image(
        &self,
        message_index: usize,
        images: &[AttachmentId],
        image_index: usize,
        cx: &Context<Self>,
    ) -> AnyElement {
        let thumbnail = self
            .attachment_image(images[image_index].clone(), cx)
            .thumbnail();
        let images = images.to_vec();
        let name = format!("queued-image-{message_index}-{image_index}");
        div()
            .id(SharedString::from(name.clone()))
            .debug_selector(move || name)
            .flex_none()
            .size(px(18.))
            .rounded_sm()
            .overflow_hidden()
            .border_1()
            .border_color(cx.theme().colors().border)
            .cursor_pointer()
            .child(
                img(thumbnail.clone())
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .tooltip(move |_, cx| {
                let thumbnail = thumbnail.clone();
                cx.new(|_| ImagePreviewTooltip(thumbnail)).into()
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                let images = this.viewed_images(&images, None, cx);
                this.view_images(images, image_index, cx);
            }))
            .into_any_element()
    }

    /// The message next in the queue, which Zed's queue keys act on.
    fn first_queued_message(&self, cx: &App) -> Option<u64> {
        let thread = self.thread.read(cx);
        thread
            .state
            .queued_messages
            .first()
            .map(|message| message.id)
            .filter(|id| thread.pending_queued(*id).is_none())
    }

    /// Zed's SendNextQueuedMessage: the queue's Send Now on its next message.
    pub(super) fn send_next_queued_message(
        &mut self,
        _: &SendNextQueuedMessage,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.first_queued_message(cx) {
            self.list_state.scroll_to_end();
            self.thread
                .update(cx, |thread, cx| thread.send_queued_message_now(id, cx));
        }
    }

    /// Zed's EditFirstQueuedMessage: the queue's Edit on its next message.
    pub(super) fn edit_first_queued_message(
        &mut self,
        _: &EditFirstQueuedMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.first_queued_message(cx) {
            self.edit_queued_message(id, window, cx);
        }
    }

    /// Zed's ClearMessageQueue: the queue's Clear All.
    pub(super) fn clear_message_queue(
        &mut self,
        _: &ClearMessageQueue,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.thread.update(cx, |thread, cx| thread.clear_queue(cx));
    }

    /// The queued message being edited, only while it's still in the queue: it may have been
    /// sent, steered, removed or cleared meanwhile, and then the composer holds a normal draft.
    pub(super) fn editing_queued_message(&self, cx: &App) -> Option<u64> {
        let id = self.editing_queued?;
        self.thread
            .read(cx)
            .state
            .queued_messages
            .iter()
            .any(|message| message.id == id)
            .then_some(id)
    }

    /// Puts a queued message back in the composer, its mentions as chips again, and keeps its
    /// place in the queue.
    pub(super) fn edit_queued_message(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(message) = self
            .thread
            .read(cx)
            .state
            .queued_messages
            .iter()
            .find(|message| message.id == id)
            .cloned()
        else {
            return;
        };
        self.editing_queued = Some(id);
        self.restore_prompt(&message.prompt, cx);
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Changes the queued message to `prompt`. When that doesn't get through, or the message
    /// went as it was meanwhile, the composer has the `edit` back: nothing else does.
    pub(super) fn send_queued_edit(
        &mut self,
        id: u64,
        prompt: Vec<PromptPart>,
        edit: ComposerDraft,
        cx: &mut Context<Self>,
    ) {
        let changed = self.thread.read(cx).update_queued_message(id, prompt, cx);
        cx.spawn(async move |this, cx| {
            let Err(error) = changed.await else {
                return;
            };
            log::error!("couldn't change a queued message: {error:#}");
            this.update(cx, |this, cx| {
                // Still the edit it was, with nothing begun since.
                if !this.has_typed(cx) && this.editing.is_none() {
                    this.editing_queued = Some(id);
                }
                this.put_back_before(edit, cx);
                this.continue_error =
                    Some(format!("Couldn't change the queued message: {error:#}").into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Leaves a queued message's edit without stopping the turn.
    pub(super) fn cancel_queued_edit(&mut self, cx: &mut Context<Self>) -> bool {
        if self.editing_queued_message(cx).is_none() {
            return false;
        }
        self.editing_queued = None;
        self.composer
            .update(cx, |composer, cx| composer.set_text("", cx));
        cx.notify();
        true
    }

    /// The bar above the message editor: the plan and queued messages. What the
    /// agent left running ends the conversation instead. Subthreads aren't listed there:
    /// they're rows under the parent in the sidebar and cards in the conversation
    /// (`design/subthreads-machines/decisions.md`, topic 3).
    pub(super) fn render_activity_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let sections: Vec<AnyElement> = [
            self.render_plan_section(window, cx),
            self.render_queue_section(window, cx),
        ]
        .into_iter()
        .flatten()
        .collect();
        if sections.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let section_count = sections.len();
        let mut children = Vec::new();
        for (index, section) in sections.into_iter().enumerate() {
            children.push(section);
            if index + 1 < section_count {
                children.push(ui::Divider::horizontal().into_any_element());
            }
        }
        // A tab on the composer card's top edge, inset from its sides.
        Some(
            h_flex()
                .w_full()
                .px_4()
                .justify_center()
                .child(
                    v_flex()
                        .w_full()
                        .mx_3()
                        .max_w(MAX_CONTENT_WIDTH - px(24.))
                        .bg(Self::activity_bar_bg(cx))
                        .border_1()
                        .border_b_0()
                        .border_color(colors.border)
                        .rounded_t_md()
                        .shadow(vec![
                            gpui::BoxShadow::new(px(1.), px(-1.), gpui::black().opacity(0.12))
                                .blur_radius(px(2.)),
                        ])
                        .children(children),
                )
                .into_any_element(),
        )
    }
}

/// The plan section's steps. `found` gives find's matches in each, and the one to
/// `scroll_to` is scrolled into view.
fn render_plan_entries(
    plan: &[PlanItem],
    found: &dyn Fn(usize) -> Vec<(Range<usize>, bool)>,
    scroll_to: Option<usize>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if let Some(index) = scroll_to {
        // The handle `with_scrollbar` keeps for these steps.
        window
            .use_keyed_state(ElementId::Name("plan-entries-scroll".into()), cx, |_, _| {
                ScrollHandle::new()
            })
            .read(cx)
            .scroll_to_item(index);
    }
    let colors = cx.theme().colors();
    let entry_bg = colors.editor_background;
    let count = plan.len();
    let entries = v_flex()
        .id("plan-entries")
        .max_h_40()
        .overflow_y_scroll()
        .children(plan.iter().enumerate().map(|(index, item)| {
            let icon = render_step_icon(match item.status {
                acp::PlanEntryStatus::InProgress => StepState::Working,
                acp::PlanEntryStatus::Completed => StepState::Done,
                _ => StepState::NotStarted,
            });
            // An item longer than the row ends in an ellipsis, as the summary's does, and shows
            // in full in its tooltip, as Zed's does.
            let content: SharedString = item.content.clone().into();
            h_flex()
                .id(("plan-entry", index))
                .debug_selector(move || format!("plan-entry-{index}"))
                .py_1()
                .pl_2()
                .pr(SCROLLBAR_SPACE)
                .gap_2()
                .bg(entry_bg)
                .when(index + 1 < count, |this| {
                    this.border_b_1().border_color(colors.border)
                })
                .child(
                    h_flex()
                        .w_full()
                        .gap_1p5()
                        .min_w_0()
                        .text_xs()
                        .text_color(colors.text_muted)
                        .child(icon)
                        .child(
                            div()
                                .debug_selector(move || format!("plan-entry-text-{index}"))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(found_text(content.clone(), found(index), cx)),
                        ),
                )
                .tooltip(Tooltip::element(move |_, _| {
                    div()
                        .debug_selector(move || format!("plan-entry-tooltip-{index}"))
                        .child(content.clone())
                        .into_any_element()
                }))
        }));
    with_scrollbar(
        entries,
        div(),
        "plan-entries".into(),
        ScrollAxes::Vertical,
        window,
        cx,
    )
    .into_any_element()
}
