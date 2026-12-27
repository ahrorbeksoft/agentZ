//! The panel's Terminals: a row for each of the thread's shells, idle ones too, as its server
//! lists them, and New Terminal. A click goes to the shell's tab, or shows it in the thread's
//! place (`agent_view/open_terminal.rs`), its row lit while it shows, and × ends it.

use gpui::{AnyElement, Context, Hsla, Pixels, Window};
use ui::{ScrollAxes, prelude::*};

use super::super::{AgentView, with_scrollbar};
use super::BlockInputs;
use crate::thread_inspector::rows;
use crate::thread_terminals::{ThreadTerminal, fill_row, thread_terminals};

/// The heading and five rows before it scrolls, as Servers.
const TERMINALS_MAX_HEIGHT: Pixels = px(190.);

impl AgentView {
    pub(super) fn render_terminals_block(
        &self,
        inputs: &BlockInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.can_have_terminals(cx) {
            return None;
        }
        let background = inputs.inspector.read(cx).background(cx);
        let terminals: Vec<AnyElement> = thread_terminals(self.store.read(cx), self.thread_id)
            .iter()
            .map(|terminal| self.render_terminal_row(terminal, background, cx))
            .collect();
        let hover = rows::row_hover(cx);
        Some(
            v_flex()
                .debug_selector(|| "panel-terminals".into())
                .when(!terminals.is_empty(), |block| {
                    block.child(
                        h_flex().flex_none().h(px(28.)).px(rows::ROW_PADDING).child(
                            Label::new("Terminals")
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                    )
                })
                .child(with_scrollbar(
                    v_flex()
                        .id("thread-panel-terminals")
                        .flex_auto()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(terminals),
                    v_flex().max_h(TERMINALS_MAX_HEIGHT - px(28.)).min_h_0(),
                    format!("thread-panel-terminals-{}", self.thread_id.0),
                    ScrollAxes::Vertical,
                    window,
                    cx,
                ))
                // Under the scrolling rows, where it's always at hand.
                .child(
                    rows::row_frame("panel-terminal-new")
                        .debug_selector(|| "panel-terminal-new".into())
                        .cursor_pointer()
                        .hover(move |row| row.bg(hover))
                        .child(rows::row_icon(IconName::Plus))
                        .child(rows::row_label("New Terminal", cx).truncate())
                        .on_click(cx.listener(|this, _, _, cx| this.open_terminal(None, cx))),
                )
                .into_any_element(),
        )
    }

    fn render_terminal_row(
        &self,
        terminal: &ThreadTerminal,
        mut background: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let number = terminal.number;
        let is_shown = self.is_terminal_shown(number);
        let hover = rows::row_hover(cx);
        let selected = cx.theme().colors().ghost_element_selected;
        if is_shown {
            background = background.blend(selected);
        }
        let row = rows::row_frame(("panel-terminal-row", number as usize)).map(|row| {
            if is_shown {
                row.bg(selected)
            } else {
                row.hover(move |row| row.bg(hover))
            }
        });
        fill_row(
            row,
            "panel-terminal",
            number,
            terminal.render_icon_over(background, IconSize::Medium),
            rows::row_label(terminal.name(), cx),
            cx.listener(move |this, _, window, cx| this.close_terminal(number, window, cx)),
        )
        .on_click(cx.listener(move |this, _, _, cx| this.open_terminal(Some(number), cx)))
        .into_any_element()
    }
}
