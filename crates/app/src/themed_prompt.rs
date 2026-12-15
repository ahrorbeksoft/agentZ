//! agentZ's own alert for `window.prompt` where the platform has none (Linux, Windows and the
//! web; GPUI's fallback there is an unthemed white box Escape doesn't close and clicks pass
//! through), in `confirm_dialog`'s frame, as Zed's `ui_prompt` stands in on Linux. macOS
//! keeps its native alert.

use gpui::{
    App, BoxShadow, Context, Decorations, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyBinding, Pixels, PromptButton, PromptHandle, PromptLevel, PromptResponse,
    RenderablePromptHandle, SharedString, Window,
};
use theme::ClientDecorationsExt as _;
use ui::prelude::*;

use crate::controls::{ActionButton, ActionStyle};
use crate::theme_colors::dialog_footer_fill;

const KEY_CONTEXT: &str = "ThemedPrompt";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
    if cfg!(not(target_os = "macos")) {
        cx.set_prompt_builder(build);
    }
}

pub(crate) fn build(
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    actions: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view = cx.new(|cx| ThemedPrompt {
        level,
        message: SharedString::from(message.to_string()),
        detail: detail
            .filter(|detail| !detail.is_empty())
            .map(|detail| SharedString::from(detail.to_string())),
        actions: actions.to_vec(),
        focus_handle: cx.focus_handle(),
    });
    handle.with_view(view, window, cx)
}

struct ThemedPrompt {
    level: PromptLevel,
    message: SharedString,
    detail: Option<SharedString>,
    actions: Vec<PromptButton>,
    focus_handle: FocusHandle,
}

impl EventEmitter<PromptResponse> for ThemedPrompt {}

impl Focusable for ThemedPrompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ThemedPrompt {
    fn confirm(&mut self, _: &menu::Confirm, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(0));
    }

    fn cancel(&mut self, _: &menu::Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self
            .actions
            .iter()
            .position(|action| matches!(action, PromptButton::Cancel(_)))
        {
            cx.emit(PromptResponse(index));
        } else if self.actions.len() == 1 {
            cx.emit(PromptResponse(0));
        }
    }
}

impl Render for ThemedPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let danger = matches!(self.level, PromptLevel::Warning | PromptLevel::Critical)
            && self.actions.len() > 1;
        let dialog = v_flex()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .w(px(380.))
            .max_w_full()
            .rounded(px(12.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .shadow(vec![
                BoxShadow::new(px(0.), px(24.), gpui::black().opacity(0.45)).blur_radius(px(64.)),
            ])
            .overflow_hidden()
            .debug_selector(|| "themed-prompt".into())
            .child(
                v_flex()
                    .p_5()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.message.clone()),
                    )
                    .children(self.detail.clone().map(|detail| {
                        Label::new(detail)
                            .size(LabelSize::Custom(rems_from_px(13_f32)))
                            .color(Color::Muted)
                    })),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .px_5()
                    .py_3()
                    .border_t_1()
                    .border_color(colors.border)
                    .bg(dialog_footer_fill(cx))
                    .children(self.actions.iter().enumerate().skip(1).rev().map(
                        |(index, action)| {
                            div()
                                .debug_selector(move || format!("themed-prompt-action-{index}"))
                                .child(
                                    ActionButton::new(
                                        ("themed-prompt-action", index),
                                        action.label().clone(),
                                    )
                                    .style(ActionStyle::Ghost)
                                    .on_click(cx.listener(
                                        move |_, _, _, cx| {
                                            cx.emit(PromptResponse(index));
                                        },
                                    )),
                                )
                                .into_any_element()
                        },
                    ))
                    .children(self.actions.first().map(|action| {
                        div()
                            .debug_selector(|| "themed-prompt-action-0".into())
                            .child(
                                ActionButton::new(
                                    ("themed-prompt-action", 0_usize),
                                    action.label().clone(),
                                )
                                .style(if danger {
                                    ActionStyle::Danger
                                } else {
                                    ActionStyle::Primary
                                })
                                .on_click(cx.listener(
                                    move |_, _, _, cx| {
                                        cx.emit(PromptResponse(0));
                                    },
                                )),
                            )
                            .into_any_element()
                    })),
            );

        let decorations = window.window_decorations();
        let inset = window.client_inset().unwrap_or(Pixels::ZERO);
        div().size_full().child(
            v_flex()
                .occlude()
                .absolute()
                .inset_0()
                .bg(gpui::black().opacity(0.25))
                .map(|this| match decorations {
                    Decorations::Server => this,
                    Decorations::Client { tiling } => this
                        .when(!tiling.top, |this| this.top(inset))
                        .when(!tiling.bottom, |this| this.bottom(inset))
                        .when(!tiling.left, |this| this.left(inset))
                        .when(!tiling.right, |this| this.right(inset))
                        .rounded_client_corners(tiling),
                })
                .items_center()
                .justify_center()
                .child(dialog),
        )
    }
}

#[cfg(test)]
mod tests {
    use futures::channel::oneshot;
    use gpui::TestAppContext;

    use super::*;

    struct Host {
        focus_handle: FocusHandle,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().track_focus(&self.focus_handle)
        }
    }

    fn focused_host(cx: &mut TestAppContext) -> &mut gpui::VisualTestContext {
        let (host, cx) = cx.add_window_view(|_, cx| Host {
            focus_handle: cx.focus_handle(),
        });
        host.update_in(cx, |host, window, cx| window.focus(&host.focus_handle, cx));
        cx
    }

    fn open_prompt(actions: &[&str], cx: &mut gpui::VisualTestContext) -> oneshot::Receiver<usize> {
        cx.update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                "Delete the thread?",
                Some("This can't be undone."),
                actions,
                cx,
            )
        })
    }

    fn answer(receiver: &mut oneshot::Receiver<usize>) -> Option<usize> {
        receiver.try_recv().ok().flatten()
    }

    /// Enter takes the first answer, Escape the Cancel one, and a click its own button; the
    /// themed prompt is drawn while open and gone once answered.
    #[gpui::test]
    fn keys_and_clicks_answer(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
            cx.set_prompt_builder(build);
        });
        let cx = focused_host(cx);

        let mut receiver = open_prompt(&["Delete", "Cancel"], cx);
        cx.run_until_parked();
        assert!(cx.debug_bounds("themed-prompt").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(answer(&mut receiver), Some(1));
        assert!(cx.debug_bounds("themed-prompt").is_none());

        let mut receiver = open_prompt(&["Delete", "Cancel"], cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(answer(&mut receiver), Some(0));

        let mut receiver = open_prompt(&["Delete", "Cancel"], cx);
        cx.run_until_parked();
        let cancel = cx
            .debug_bounds("themed-prompt-action-1")
            .expect("the cancel action");
        cx.simulate_click(cancel.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(answer(&mut receiver), Some(1));
        assert!(cx.debug_bounds("themed-prompt").is_none());
    }

    /// An alert with only OK answers Escape with it.
    #[gpui::test]
    fn escape_answers_a_single_ok(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            init(cx);
            cx.set_prompt_builder(build);
        });
        let cx = focused_host(cx);
        let mut receiver = open_prompt(&["OK"], cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(answer(&mut receiver), Some(0));
    }
}
