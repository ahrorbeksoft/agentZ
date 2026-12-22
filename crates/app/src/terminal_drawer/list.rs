//! The thread's terminals as a list beside the one that shows, in place of the strip of tabs,
//! while they have the thread's place in Full Screen (`shell/full_place.rs`;
//! `design/small-and-wide`, topic 16 B): a row for each shell, named by what runs in it, then
//! New Terminal.

use gpui::{AnyElement, Context, Stateful};
use ui::{ContextMenu, PopoverMenu, Tooltip, prelude::*};

use super::TerminalDrawer;
use crate::diff_panel::file_list::{ROW_HEIGHT, ROW_INSET, list_heading};
use crate::subthread_rows::render_agent_avatar;
use crate::thread_inspector::rows;

impl TerminalDrawer {
    /// In the thread's place, where the list stands beside the shell and the shell needs no
    /// tabs over it.
    pub fn set_in_place(&mut self, is_in_place: bool, cx: &mut Context<Self>) {
        if self.is_in_place != is_in_place {
            self.is_in_place = is_in_place;
            cx.notify();
        }
    }

    /// What the shell in front is called, for the header over it.
    pub fn active_name(&self, cx: &App) -> SharedString {
        self.name(self.active, cx)
    }

    pub fn is_active_running(&self, cx: &App) -> bool {
        self.running_program(self.active, cx).is_some()
    }

    pub(crate) fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let can_add = self.has_several_terminals(cx);
        let terminals = self
            .terminals
            .iter()
            .map(|terminal| self.render_list_row(terminal.number, cx))
            .collect::<Vec<_>>();
        v_flex()
            .id("terminal-list")
            .debug_selector(|| "terminal-list".into())
            .size_full()
            .overflow_y_scroll()
            .child(list_heading("Terminals"))
            .children(terminals)
            .when(can_add, |list| {
                list.child(
                    row("terminal-list-new".into(), false, cx)
                        .debug_selector(|| "terminal-list-new".into())
                        .child(rows::row_icon(IconName::Plus).size(IconSize::Small))
                        .child(rows::row_label("New Terminal", cx).color(Color::Muted))
                        .on_click(cx.listener(|this, _, window, cx| this.new_terminal(window, cx))),
                )
            })
            .into_any_element()
    }

    fn render_list_row(&self, number: u32, cx: &mut Context<Self>) -> AnyElement {
        let is_running = self.running_program(number, cx).is_some();
        // An idle shell is only told from another by where it is.
        let folder = (!is_running)
            .then(|| {
                let store = self.client.read(cx).projects().read(cx);
                let folder = store.thread_folder(self.thread_id)?;
                Some(folder.file_name()?.to_string_lossy().into_owned())
            })
            .flatten();
        let group = SharedString::from(format!("terminal-list-{number}"));
        row(
            ("terminal-list-row", number as usize).into(),
            number == self.active,
            cx,
        )
        .debug_selector(move || format!("terminal-list-{number}"))
        .group(group.clone())
        .child(render_agent_avatar(
            rows::row_icon(IconName::Terminal),
            is_running,
            IconSize::Small,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(rows::row_label(self.name(number, cx), cx).truncate()),
        )
        .children(folder.map(|folder| {
            div()
                .min_w_0()
                .max_w(relative(0.5))
                .group_hover(group.clone(), |folder| folder.invisible())
                .child(
                    Label::new(folder)
                        .size(LabelSize::XSmall)
                        .color(Color::Placeholder)
                        .truncate(),
                )
        }))
        .child(
            div()
                .debug_selector(move || format!("terminal-list-close-{number}"))
                .absolute()
                .right(ROW_INSET)
                .visible_on_hover(group)
                .child(
                    IconButton::new(("terminal-list-close", number as usize), IconName::Close)
                        .icon_size(IconSize::XSmall)
                        .icon_color(Color::Muted)
                        .tooltip(Tooltip::text("Close Terminal"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.request_close(number, window, cx)
                        })),
                ),
        )
        .on_click(cx.listener(move |this, _, window, cx| this.activate(number, window, cx)))
        .into_any_element()
    }

    /// The header's ⋯: what the strip's buttons do, for the shell in front.
    pub(crate) fn render_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let can_add = self.has_several_terminals(cx);
        div()
            .debug_selector(|| "terminal-menu".into())
            .child(
                PopoverMenu::new("terminal-menu")
                    .trigger(
                        IconButton::new("terminal-menu-button", IconName::Ellipsis)
                            .icon_size(IconSize::Small),
                    )
                    .anchor(gpui::Anchor::TopRight)
                    .menu(move |window, cx| {
                        let add = this.clone();
                        let close = this.clone();
                        Some(ContextMenu::build(window, cx, move |menu, _, _| {
                            menu.when(can_add, |menu| {
                                menu.entry("New Terminal", None, move |window, cx| {
                                    add.update(cx, |this, cx| this.new_terminal(window, cx))
                                        .ok();
                                })
                            })
                            .entry(
                                "Close Terminal",
                                None,
                                move |window, cx| {
                                    close
                                        .update(cx, |this, cx| {
                                            this.request_close(this.active, window, cx)
                                        })
                                        .ok();
                                },
                            )
                        }))
                    }),
            )
            .into_any_element()
    }
}

fn row(id: ElementId, is_selected: bool, cx: &App) -> Stateful<Div> {
    let hover = rows::row_hover(cx);
    h_flex()
        .id(id)
        .relative()
        .flex_none()
        .h(ROW_HEIGHT)
        .mx(ROW_INSET)
        .px(ROW_INSET)
        .gap(rows::ROW_PADDING)
        .rounded_md()
        .cursor_pointer()
        .map(|row| {
            if is_selected {
                row.bg(cx.theme().colors().ghost_element_selected)
            } else {
                row.hover(move |style| style.bg(hover))
            }
        })
}
