//! The thread's panel as a phone's sheet (`design/phone`): the desktop's blocks, in the order
//! and choice the user made there, with rows a finger can press. Its Files opens the project's
//! explorer in the panel's place, whose files open over the thread.

use gpui::{AnyElement, Context, Window, px};
use ui::prelude::*;
use ui::utils::WithRemSize;

use super::super::AgentView;
use crate::agent_view::thread_panel::blocks::BlockInputs;

/// The panel's rows, 32 px in the desktop's rems, are 40 px here, and their text 16 px.
const REM_SCALE: f32 = 1.25;

impl AgentView {
    pub(super) fn render_details_sheet(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(inspector) = self.inspector.clone() else {
            return gpui::Empty.into_any_element();
        };
        let height = window.viewport_size().height;
        let rem_size = window.rem_size() * REM_SCALE;
        if let Some(explorer) = self.shown_file_explorer() {
            return WithRemSize::new(rem_size)
                // Its list fills what it's given.
                .h(height * 0.7)
                .child(
                    div()
                        .debug_selector(|| "phone-sheet-files".into())
                        .size_full()
                        .child(explorer),
                )
                .into_any_element();
        }
        inspector.update(cx, |inspector, _| inspector.set_floating(true));
        let inputs = BlockInputs {
            is_new_thread: self.is_on_new_thread_screen,
            is_docked: false,
            inspector,
        };
        let blocks = self.arrange_panel_blocks(&inputs, window, cx);
        let has_body = !blocks.body.is_empty();
        let border = cx.theme().colors().border;
        WithRemSize::new(rem_size)
            .w_full()
            .px(px(6.))
            .child(
                v_flex()
                    .debug_selector(|| "phone-sheet-details".into())
                    .w_full()
                    .children(blocks.body)
                    .when(has_body && !blocks.foot.is_empty(), |column| {
                        column.child(
                            v_flex()
                                .border_t_1()
                                .border_color(border)
                                .children(blocks.foot),
                        )
                    }),
            )
            .into_any_element()
    }

    /// Under a new thread's composer, where it will work: its machine, its checkout or worktree
    /// and its branch, as the rows its details have.
    pub(in crate::agent_view) fn render_phone_place(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let inputs = BlockInputs {
            is_new_thread: true,
            is_docked: false,
            inspector: self.inspector.clone()?,
        };
        let rows: Vec<AnyElement> = [
            self.render_machine_block(&inputs, window, cx),
            self.render_branch_block(&inputs, window, cx),
        ]
        .into_iter()
        .flatten()
        .collect();
        let colors = cx.theme().colors();
        Some(
            WithRemSize::new(window.rem_size() * REM_SCALE)
                .w_full()
                .rounded(px(16.))
                .border_1()
                .border_color(colors.border)
                .p_1()
                .child(
                    v_flex()
                        .debug_selector(|| "phone-new-thread-place".into())
                        .w_full()
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    /// The project's files, in the same sheet: opened at once, without the panel first.
    pub(super) fn open_phone_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_phone_sheet(super::PhoneSheet::Details, window, cx);
        self.show_files(window, cx);
        // Opened by itself, the sheet has no details to go back to.
        if let Some(explorer) = self.shown_file_explorer() {
            explorer.update(cx, |explorer, cx| explorer.set_way_back(false, cx));
        }
    }

    /// Whether the open sheet is the project's files.
    pub(crate) fn shows_phone_files(&self) -> bool {
        self.has_phone_sheet() && self.shown_file_explorer().is_some()
    }

    /// The files' sheet again, as it was left for one of its files.
    pub(crate) fn return_to_phone_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_phone_sheet(super::PhoneSheet::Details, window, cx);
        self.take_files_back(cx);
    }
}
