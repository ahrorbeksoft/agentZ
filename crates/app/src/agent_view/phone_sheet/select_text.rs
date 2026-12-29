//! Select Text, a message's sheet with its text for the phone's own selection
//! (`crate::selectable_text`), as chat apps have: a long press in the conversation opens the
//! message's actions, so part of it is copied from here.

use agentz_protocol::thread::{Entry, without_handoff};
use gpui::{AnyElement, Context, Window, px};
use ui::prelude::*;

use super::super::AgentView;
use super::{PhoneSheet, sheet_action};

impl AgentView {
    pub(super) fn render_select_text_row(&self, entry: usize, cx: &Context<Self>) -> AnyElement {
        sheet_action(
            "message-action-select",
            IconName::CursorIBeam,
            "Select Text",
            false,
            cx,
        )
        .on_click(cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            this.open_select_text(entry, window, cx);
        }))
        .into_any_element()
    }

    fn open_select_text(&mut self, entry: usize, window: &mut Window, cx: &mut Context<Self>) {
        let text = match self.thread.read(cx).entries().get(entry) {
            Some(Entry::AgentMessage(text)) => text.clone(),
            Some(Entry::UserMessage(text)) => without_handoff(text).to_string(),
            _ => return,
        };
        self.open_phone_sheet(PhoneSheet::SelectText { entry }, window, cx);
        self.show_selectable_text(&text);
    }

    /// The room the text lies over, as high as the sheet can be.
    #[cfg_attr(not(target_family = "wasm"), allow(unused_variables))]
    pub(super) fn render_select_text_sheet(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let place = div()
            .debug_selector(|| "phone-sheet-select-text".into())
            .relative()
            .w_full()
            .h(window.viewport_size().height * 0.7);
        #[cfg(target_family = "wasm")]
        let place = {
            let colors = cx.theme().colors();
            let look = crate::selectable_text::Look {
                color: colors.text,
                background: colors.panel_background,
                size: window.rem_size(),
            };
            let view = cx.entity().downgrade();
            place.child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        view.update(cx, |view, _| {
                            if let Some(text) = &mut view.selectable_text {
                                text.place(bounds, look);
                            }
                        })
                        .ok();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
        };
        place.pb(px(4.)).into_any_element()
    }

    #[cfg(target_family = "wasm")]
    fn show_selectable_text(&mut self, text: &str) {
        self.selectable_text = crate::selectable_text::SelectableText::new(text);
    }

    /// Only the web app is a phone's.
    #[cfg(not(target_family = "wasm"))]
    fn show_selectable_text(&mut self, _: &str) {}

    pub(super) fn drop_selectable_text(&mut self) {
        #[cfg(target_family = "wasm")]
        {
            self.selectable_text = None;
        }
    }
}
