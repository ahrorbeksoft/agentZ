//! The prompt `window.prompt` shows, as Zed's `ui_prompt` crate ports it: where GPUI's own
//! fallback is a white card that fits nothing and answers no key, this one is themed, wraps
//! its text, answers Escape and Enter, and is drawn as the confirms are (`confirm_dialog.rs`),
//! in the same bottom sheet on a phone (`design/mobile-view`, topic 13 A). Linux, Windows and
//! the web build use it; macOS keeps the system alert, so the module is built there only for
//! its tests.

use gpui::{
    AnyElement, App, Context, Decorations, EventEmitter, FocusHandle, Focusable, KeyBinding,
    MouseButton, PromptButton, PromptHandle, PromptLevel, PromptResponse, RenderablePromptHandle,
    SharedString, Window, div, px,
};
use ui::prelude::*;

use crate::confirm_dialog::{CONFIRM_WIDTH, bind_answer_keys};
use crate::controls::card_frame_style;
use crate::dialog_layout::{
    DIALOG_DIM, FooterRole, PHONE_SHEET_DIM, SHEET_TOP_GAP, dialog_body, dialog_footer,
    dialog_width, footer_button, in_sheet, question_heading, question_line, sheet_frame,
    sheet_grabber,
};
use crate::form_fields::{focus_next_answer, keyboard_scope};
use crate::responsive::SafeAreaInsets;
use crate::window_decorations::{self, RoundedTopCorners as _};

const KEY_CONTEXT: &str = "Prompt";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some(KEY_CONTEXT)),
        KeyBinding::new("escape", menu::Cancel, Some(KEY_CONTEXT)),
    ]);
    bind_answer_keys(KEY_CONTEXT, cx);
    cx.set_prompt_builder(prompt_renderer);
}

/// The prompt with its keys, for tests on any platform, macOS included.
#[cfg(test)]
pub(crate) fn init_for_test(cx: &mut App) {
    init(cx);
}

fn prompt_renderer(
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    actions: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let renderer = cx.new(|cx| PromptRenderer {
        level,
        message: SharedString::from(message.to_string()),
        detail: detail
            .filter(|text| !text.is_empty())
            .map(|text| SharedString::from(text.to_string())),
        actions: actions.to_vec(),
        focus: cx.focus_handle(),
    });
    handle.with_view(renderer, window, cx)
}

struct PromptRenderer {
    level: PromptLevel,
    message: SharedString,
    detail: Option<SharedString>,
    actions: Vec<PromptButton>,
    focus: FocusHandle,
}

impl PromptRenderer {
    /// Enter, unless it's on one of the answers.
    fn confirm(&mut self, _: &menu::Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(0));
    }

    /// Escape, or a press beside it. A message with one answer has nothing to choose, so it's
    /// that one; a question of several without a Cancel stays.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        let cancel = self
            .actions
            .iter()
            .position(|action| action.is_cancel() || action.label().as_ref() == "Cancel")
            .or_else(|| (self.actions.len() == 1).then_some(0));
        if let Some(index) = cancel {
            cx.emit(PromptResponse(index));
        }
    }
}

impl Render for PromptRenderer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sheet = in_sheet(window);
        // The first answer is what the prompt is for, so it's at the right end, as a dialog's
        // main button. The one Enter answers is solid, in red where the prompt warns that it
        // deletes something: the others are asked at `PromptLevel::Info`.
        let buttons: Vec<AnyElement> = self
            .actions
            .iter()
            .enumerate()
            .rev()
            .map(|(ix, action)| {
                let role = match self.level {
                    _ if ix != 0 => FooterRole::Cancel,
                    PromptLevel::Warning => FooterRole::Danger,
                    PromptLevel::Info | PromptLevel::Critical => FooterRole::Primary,
                };
                footer_button(
                    format!("prompt-action-{ix}"),
                    action.label().clone(),
                    role,
                    false,
                    cx.listener(move |_, _, _window, cx| cx.emit(PromptResponse(ix))),
                    window,
                )
            })
            .collect();
        let (icon, color) = match self.level {
            PromptLevel::Info => (IconName::Info, Color::Accent),
            PromptLevel::Warning => (IconName::Trash, Color::Error),
            PromptLevel::Critical => (IconName::StatusFailed, Color::Error),
        };
        let content = v_flex()
            .key_context(KEY_CONTEXT)
            .cursor_default()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(|this, _: &menu::Cancel, _, cx| this.cancel(cx)))
            .on_action(cx.listener(|this, _: &menu::SelectNext, window, cx| {
                focus_next_answer(&this.focus, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &menu::SelectPrevious, window, cx| {
                focus_next_answer(&this.focus, false, window, cx)
            }))
            .debug_selector(|| "prompt".into())
            .child(
                dialog_body(window)
                    .child(question_heading(
                        icon,
                        color,
                        self.message.clone(),
                        window,
                        cx,
                    ))
                    .children(self.detail.clone().map(question_line)),
            )
            .child(dialog_footer(None, buttons, window, cx));

        let dialog = if sheet {
            sheet_frame(false, cx)
                .child(sheet_grabber(cx))
                .child(content.w_full())
                .into_any_element()
        } else {
            card_frame_style(content, cx)
                .w(dialog_width(CONFIRM_WIDTH, window))
                .overflow_hidden()
                .into_any_element()
        };

        // The prompt draws over the window's own frame on Linux; inset its backdrop the way
        // the shell is inset, so the frame's shadow and resize grips stay visible.
        let decorations = window_decorations::frame(window);
        let inset = window.client_inset().unwrap_or(px(0.));
        let dim = if sheet { PHONE_SHEET_DIM } else { DIALOG_DIM };
        div().size_full().child(
            v_flex()
                .occlude()
                .absolute()
                .inset_0()
                .bg(gpui::black().opacity(dim))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.cancel(cx)),
                )
                .map(|this| match decorations {
                    Decorations::Server => this,
                    Decorations::Client { tiling } => this
                        .when(!tiling.top, |this| this.top(inset))
                        .when(!tiling.bottom, |this| this.bottom(inset))
                        .when(!tiling.left, |this| this.left(inset))
                        .when(!tiling.right, |this| this.right(inset))
                        .rounded_top_corners(tiling),
                })
                .map(|this| {
                    if sheet {
                        this.items_center()
                            .justify_end()
                            .pt(SHEET_TOP_GAP + SafeAreaInsets::current().top)
                    } else {
                        this.items_center().justify_center()
                    }
                })
                .child(keyboard_scope(
                    div()
                        .when(sheet, |this| this.w_full())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(dialog),
                    cx,
                )),
        )
    }
}

impl EventEmitter<PromptResponse> for PromptRenderer {}

impl Focusable for PromptRenderer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt as _;
    use gpui::{EmptyView, TestAppContext, size};

    use super::*;

    fn init(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init_for_test(cx);
            super::init(cx);
            // Tests run the custom builder on every platform, macOS included.
            cx.set_prompt_builder(prompt_renderer);
        });
    }

    fn open_prompt(cx: &mut gpui::VisualTestContext) -> futures::channel::oneshot::Receiver<usize> {
        cx.update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                "Delete “demo”?",
                Some("This cannot be undone."),
                &["Delete", "Cancel"],
                cx,
            )
        })
    }

    /// At 390 the prompt is the bottom sheet: full width, on the bottom edge, its buttons
    /// inside the window and a touch tall.
    #[gpui::test]
    fn phone_width_docks_the_sheet(cx: &mut TestAppContext) {
        init(cx);
        let (_view, cx) = cx.add_window_view(|_, _| EmptyView);
        cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
        let _answer = open_prompt(cx);
        cx.run_until_parked();

        let prompt = cx.debug_bounds("prompt").expect("the prompt shows");
        assert_eq!(prompt.origin.x, px(0.));
        assert_eq!(prompt.size.width, px(390.));
        assert_eq!(prompt.bottom(), px(844.));
        for (ix, selector) in [(0, "prompt-action-0"), (1, "prompt-action-1")] {
            let button = cx.debug_bounds(selector).expect("the button shows");
            assert!(button.origin.x >= px(0.));
            assert!(button.right() <= px(390.));
            assert!(
                button.size.height >= px(44.),
                "button {ix} is {} tall",
                button.size.height
            );
        }
    }

    /// At 1200 the prompt is a card as wide as a confirm's, centered.
    #[gpui::test]
    fn desktop_width_centers_the_card(cx: &mut TestAppContext) {
        init(cx);
        let (_view, cx) = cx.add_window_view(|_, _| EmptyView);
        cx.simulate_window_resize(cx.window_handle(), size(px(1200.), px(800.)));
        let _answer = open_prompt(cx);
        cx.run_until_parked();

        let prompt = cx.debug_bounds("prompt").expect("the prompt shows");
        assert_eq!(prompt.size.width, CONFIRM_WIDTH);
        let centered = (px(1200.) - prompt.size.width) / 2.;
        assert!(
            (prompt.origin.x - centered).abs() <= px(1.),
            "prompt at {}, centered at {}",
            prompt.origin.x,
            centered
        );
    }

    /// Escape answers with the Cancel button's index, Enter with the active (first) one.
    #[gpui::test]
    fn escape_cancels_and_enter_confirms(cx: &mut TestAppContext) {
        init(cx);
        let (_view, cx) = cx.add_window_view(|_, _| EmptyView);
        cx.simulate_window_resize(cx.window_handle(), size(px(1200.), px(800.)));

        let answer = open_prompt(cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(answer.now_or_never().expect("answered"), Ok(1));

        let answer = open_prompt(cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(answer.now_or_never().expect("answered"), Ok(0));
    }

    /// The answers sit from right to left, and the arrows go the way they sit.
    #[gpui::test]
    fn the_arrows_go_the_way_the_answers_sit(cx: &mut TestAppContext) {
        init(cx);
        let (_view, cx) = cx.add_window_view(|_, _| EmptyView);
        cx.simulate_window_resize(cx.window_handle(), size(px(1200.), px(800.)));
        let answer = cx.update(|window, cx| {
            window.prompt(
                PromptLevel::Warning,
                "Save “demo”?",
                None,
                &["Save", "Don't Save", "Cancel"],
                cx,
            )
        });
        cx.run_until_parked();
        let mut left_edge = |selector| cx.debug_bounds(selector).expect("the button").left();
        assert!(left_edge("prompt-action-1") < left_edge("prompt-action-0"));
        assert!(left_edge("prompt-action-2") < left_edge("prompt-action-1"));

        cx.simulate_keystrokes("left");
        crate::form_fields::press_focused(cx);
        assert_eq!(answer.now_or_never().expect("answered"), Ok(1));
    }

    /// Tab goes through the answers, and Enter gives the one it's on, not the main one.
    #[gpui::test]
    fn enter_presses_the_answer_tab_reached(cx: &mut TestAppContext) {
        init(cx);
        let (_view, cx) = cx.add_window_view(|_, _| EmptyView);
        cx.simulate_window_resize(cx.window_handle(), size(px(1200.), px(800.)));
        let answer = open_prompt(cx);
        cx.run_until_parked();
        cx.simulate_keystrokes("tab");
        crate::form_fields::press_focused(cx);
        assert_eq!(answer.now_or_never().expect("answered"), Ok(1));
    }

    /// A message with only OK closes on Escape and on a press beside it; a question of two
    /// answers without a Cancel stays.
    #[gpui::test]
    fn a_message_closes_on_escape(cx: &mut TestAppContext) {
        init(cx);
        let (_view, cx) = cx.add_window_view(|_, _| EmptyView);
        cx.simulate_window_resize(cx.window_handle(), size(px(1200.), px(800.)));
        let ask = |answers: &[&str], cx: &mut gpui::VisualTestContext| {
            let answer = cx.update(|window, cx| {
                window.prompt(PromptLevel::Critical, "Couldn't revert", None, answers, cx)
            });
            cx.run_until_parked();
            answer
        };
        let answer = ask(&["OK"], cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(answer.now_or_never().expect("answered"), Ok(0));

        let answer = ask(&["OK"], cx);
        cx.simulate_click(gpui::point(px(20.), px(20.)), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(answer.now_or_never().expect("answered"), Ok(0));

        let mut answer = ask(&["Save", "Don't Save"], cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(answer.try_recv(), Ok(None));
    }

    /// On a phone a long question wraps instead of being cut at the window's edge.
    #[gpui::test]
    fn a_long_question_wraps_on_a_phone(cx: &mut TestAppContext) {
        init(cx);
        let (_view, cx) = cx.add_window_view(|_, _| EmptyView);
        cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
        let mut height = |title: &str| {
            let answer = cx.update(|window, cx| {
                window.prompt(PromptLevel::Warning, title, None, &["Delete", "Cancel"], cx)
            });
            cx.run_until_parked();
            let height = cx.debug_bounds("prompt").expect("the prompt").size.height;
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            drop(answer);
            height
        };
        let short = height("Delete it?");
        let long =
            height("Delete “Fix the Pay button that does nothing in Safari on the checkout page”?");
        assert!(long > short, "{long} against {short}");
    }
}
