//! The app-wide dictation's presence while its thread is out of sight.

use gpui::{AnyElement, Context, px};
use ui::{Tooltip, control_accent, prelude::*};

use super::{MainView, Shell};
use crate::dictation::session::{DictationSession, LEVEL_HISTORY};

impl Shell {
    /// Starts the push-to-talk key in the visible thread's composer. False when no composer is
    /// on screen, in which case the press is for the focused app instead.
    pub(crate) fn start_dictation_in_active_thread(&self, cx: &mut Context<Self>) -> bool {
        if self.view != MainView::Agents || self.has_sheet() {
            return false;
        }
        let Some(open_thread) = self
            .active_thread
            .and_then(|thread| self.open_threads.get(&thread))
        else {
            return false;
        };
        match &open_thread.view {
            super::ThreadView::Agent(view) => view.update(cx, |view, cx| view.start_dictation(cx)),
            super::ThreadView::Terminal(_) => false,
        }
    }

    /// t3code's GlobalVoiceInputIndicator: while another thread or Workspaces is showing, a
    /// centered pill names the thread still listening. Its title goes back; × cancels and ✓
    /// finishes in place.
    pub(super) fn render_dictation_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = DictationSession::global(cx);
        let session = session.read(cx);
        if !session.is_active() {
            return None;
        }
        let target = session.target_key()?;
        let away =
            self.active_thread != Some(target) || self.view != MainView::Agents || self.has_sheet();
        if !away {
            return None;
        }
        let title = self
            .thread(target, cx)
            .map(|thread| thread.title.to_string())
            .unwrap_or_else(|| "Dictation".to_string());
        let seconds = session.elapsed().as_secs();
        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
        let levels = session.levels().to_vec();
        let colors = cx.theme().colors();
        let accent = control_accent(cx);
        let error = cx.theme().status().error;
        let border = colors.border;
        let panel = colors.elevated_surface_background;
        let wave = h_flex().h(px(14.)).items_center().gap(px(2.)).children(
            (0..LEVEL_HISTORY.min(16)).map(|index| {
                let missing = 16usize.saturating_sub(levels.len());
                let level = if index >= missing {
                    levels[levels.len() + index - 16]
                } else {
                    0.08
                };
                div()
                    .w(px(2.))
                    .h(px((2. + level * 12.).max(2.)))
                    .rounded_full()
                    .bg(colors.text.opacity(0.35 + 0.65 * (index as f32 / 15.)))
            }),
        );
        let control = h_flex()
            .h(px(28.))
            .items_center()
            .gap_1()
            .px(px(3.))
            .rounded_full()
            .bg(colors.element_background)
            .child(
                IconButton::new("dictation-away-cancel", IconName::Close)
                    .icon_size(IconSize::XSmall)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text("Cancel voice input"))
                    .on_click(|_, _, cx| {
                        cx.stop_propagation();
                        DictationSession::cancel(cx);
                    }),
            )
            .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(error))
            .child(Label::new(time).size(LabelSize::Small).color(Color::Muted))
            .child(wave)
            .child(
                div()
                    .id("dictation-away-finish")
                    .debug_selector(|| "dictation-away-finish".into())
                    .cursor_pointer()
                    .w(px(28.))
                    .h(px(28.))
                    .rounded_full()
                    .bg(accent.fill)
                    .flex()
                    .items_center()
                    .justify_center()
                    .tooltip(Tooltip::text("Finish voice input"))
                    .on_click(|_, _, cx| {
                        cx.stop_propagation();
                        DictationSession::finish(cx);
                    })
                    .child(
                        Icon::new(IconName::Check)
                            .size(IconSize::XSmall)
                            .color(Color::Custom(accent.mark)),
                    ),
            );
        Some(
            div()
                .absolute()
                .top(px(10.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    h_flex()
                        .id("dictation-pill")
                        .debug_selector(|| "dictation-pill".into())
                        .items_center()
                        .gap_1()
                        .p(px(3.))
                        .rounded_full()
                        .bg(panel)
                        .shadow_lg()
                        .border_1()
                        .border_color(border)
                        .child(
                            div()
                                .id("dictation-pill-thread")
                                .debug_selector(|| "dictation-pill-thread".into())
                                .cursor_pointer()
                                .max_w(px(240.))
                                .px_2()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_thread(target, window, cx)
                                }))
                                .child(
                                    Label::new(title)
                                        .size(LabelSize::Small)
                                        .color(Color::Muted)
                                        .truncate(),
                                ),
                        )
                        .child(control),
                )
                .into_any_element(),
        )
    }
}
