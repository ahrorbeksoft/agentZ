//! The prompt `window.prompt` shows, as Zed's `ui_prompt` crate ports it: where GPUI's own
//! fallback is a white card that fits nothing and answers no key, this one is themed, wraps
//! its text, answers Escape and Enter, and on a phone docks as the same bottom sheet the
//! shell's modals use (`design/mobile-view`, topic 13 A). Linux and the web build use it;
//! macOS keeps the system alert.

use gpui::{
    App, Context, Decorations, EventEmitter, FocusHandle, Focusable, KeyBinding, PromptButton,
    PromptHandle, PromptLevel, PromptResponse, RenderablePromptHandle, SharedString, Window, div,
    px, rems,
};
use ui::TintColor;
use ui::prelude::*;

use crate::controls::{ActionButton, ActionSize, ActionStyle};
use crate::dialog_layout::{
    SHEET_TOP_GAP, dialog_width, in_sheet, sheet_frame, sheet_grabber, sheet_title,
};
use crate::responsive::SafeAreaInsets;
use crate::window_decorations::{self, RoundedTopCorners as _};

/// The prompt's width on desktop: Zed's `w_80`.
const PROMPT_WIDTH: gpui::Rems = rems(20.);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", menu::Confirm, Some("Prompt")),
        KeyBinding::new("escape", menu::Cancel, Some("Prompt")),
        KeyBinding::new("up", menu::SelectPrevious, Some("Prompt")),
        KeyBinding::new("left", menu::SelectPrevious, Some("Prompt")),
        KeyBinding::new("shift-tab", menu::SelectPrevious, Some("Prompt")),
        KeyBinding::new("down", menu::SelectNext, Some("Prompt")),
        KeyBinding::new("right", menu::SelectNext, Some("Prompt")),
        KeyBinding::new("tab", menu::SelectNext, Some("Prompt")),
    ]);
    // macOS keeps the system alert, as Zed does by default there.
    #[cfg(not(target_os = "macos"))]
    cx.set_prompt_builder(prompt_renderer);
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
        _level: level,
        message: SharedString::from(message.to_string()),
        detail: detail
            .filter(|text| !text.is_empty())
            .map(|text| SharedString::from(text.to_string())),
        actions: actions.to_vec(),
        focus: cx.focus_handle(),
        active_action_id: 0,
    });
    handle.with_view(renderer, window, cx)
}

struct PromptRenderer {
    _level: PromptLevel,
    message: SharedString,
    detail: Option<SharedString>,
    actions: Vec<PromptButton>,
    focus: FocusHandle,
    active_action_id: usize,
}

impl PromptRenderer {
    fn confirm(&mut self, _: &menu::Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(self.active_action_id));
    }

    fn cancel(&mut self, _: &menu::Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        let cancel = self
            .actions
            .iter()
            .position(|action| action.is_cancel())
            .or_else(|| {
                self.actions
                    .iter()
                    .position(|action| action.label().as_ref() == "Cancel")
            });
        if let Some(index) = cancel {
            cx.emit(PromptResponse(index));
        }
    }

    fn select_next(&mut self, _: &menu::SelectNext, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions.is_empty() {
            self.active_action_id = (self.active_action_id + 1) % self.actions.len();
            cx.notify();
        }
    }

    fn select_previous(
        &mut self,
        _: &menu::SelectPrevious,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_action_id > 0 {
            self.active_action_id -= 1;
        } else {
            self.active_action_id = self.actions.len().saturating_sub(1);
        }
        cx.notify();
    }
}

impl Render for PromptRenderer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let sheet = in_sheet(window);

        // The interactive part is the same in the sheet and the card; the frame and the
        // buttons' look are what differ.
        let content = v_flex()
            .key_context("Prompt")
            .cursor_default()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_previous))
            .debug_selector(|| "prompt".into())
            .child(div().w_full().map(|title| {
                if sheet {
                    title.child(sheet_title(self.message.clone(), cx))
                } else {
                    title.text_color(colors.text).child(self.message.clone())
                }
            }))
            .children(self.detail.clone().map(|detail| {
                div().w_full().child(
                    Label::new(detail)
                        .size(LabelSize::Small)
                        .color(Color::Muted),
                )
            }))
            .child(
                v_flex()
                    .map(|buttons| {
                        if sheet {
                            buttons.gap_2()
                        } else {
                            buttons.gap_1()
                        }
                    })
                    .children(self.actions.iter().enumerate().map(|(ix, action)| {
                        div()
                            .debug_selector(move || format!("prompt-action-{ix}"))
                            .child(if sheet {
                                ActionButton::new(ix, action.label().clone())
                                    .size(ActionSize::Sheet)
                                    .style(if ix == self.active_action_id {
                                        ActionStyle::Primary
                                    } else {
                                        ActionStyle::Outline
                                    })
                                    .on_click(cx.listener(move |_, _, _window, cx| {
                                        cx.emit(PromptResponse(ix));
                                    }))
                                    .into_any_element()
                            } else {
                                Button::new(ix, action.label().clone())
                                    .full_width()
                                    .style(ButtonStyle::Outlined)
                                    .when(ix == self.active_action_id, |button| {
                                        button.style(ButtonStyle::Tinted(TintColor::Accent))
                                    })
                                    .tab_index(ix as isize)
                                    .on_click(cx.listener(move |_, _, _window, cx| {
                                        cx.emit(PromptResponse(ix));
                                    }))
                                    .into_any_element()
                            })
                    })),
            );

        let dialog = if sheet {
            sheet_frame(false, cx)
                .child(sheet_grabber(cx))
                .child(content.w_full().px_4().pt_3().pb_4().gap_3())
                .into_any_element()
        } else {
            content
                .w(dialog_width(PROMPT_WIDTH, window))
                .p_4()
                .gap_4()
                .elevation_3(cx)
                .overflow_hidden()
                .into_any_element()
        };

        // The prompt draws over the window's own frame on Linux; inset its backdrop the way
        // the shell is inset, so the frame's shadow and resize grips stay visible.
        let decorations = window_decorations::frame(window);
        let inset = window.client_inset().unwrap_or(px(0.));
        let dim = if sheet { 0.45 } else { 0.2 };
        div().size_full().child(
            v_flex()
                .occlude()
                .absolute()
                .inset_0()
                .bg(gpui::black().opacity(dim))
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
                .child(dialog),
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

    /// At 1200 the prompt is Zed's 20-rem card, centered.
    #[gpui::test]
    fn desktop_width_centers_the_card(cx: &mut TestAppContext) {
        init(cx);
        let (_view, cx) = cx.add_window_view(|_, _| EmptyView);
        cx.simulate_window_resize(cx.window_handle(), size(px(1200.), px(800.)));
        let _answer = open_prompt(cx);
        cx.run_until_parked();

        let prompt = cx.debug_bounds("prompt").expect("the prompt shows");
        assert_eq!(prompt.size.width, px(320.));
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
}
