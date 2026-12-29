//! The menu of an opened file, at a right click or a long press: Copy, Add to Prompt and Go to
//! Line, each what its key does, dimmed where there's nothing for it to do. A press on a line
//! outside the selection selects that line first, as Zed's editor moves its cursor to the
//! click. In a Markdown file's preview Copy has the text selected there.

use gpui::{
    Action, AnyElement, ClipboardItem, Context, DismissEvent, Entity, Focusable as _, Pixels,
    Point, SharedString, Subscription, Window,
};
use text_input::{anchored_menu, touch_menu_entry};
use ui::{ContextMenu, ContextMenuEntry, prelude::*};

use super::{AddToPrompt, CopyLines, FileViewer, GoToLine, LineSelection};

pub(super) struct OpenMenu {
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    pub(super) from_touch: bool,
    _dismissed: Subscription,
}

impl FileViewer {
    /// Whether the thread whose panel shows the file has a composer for its lines.
    pub fn set_has_composer(&mut self, has_composer: bool) {
        self.has_composer = has_composer;
    }

    pub(super) fn open_line_menu(
        &mut self,
        line: usize,
        position: Point<Pixels>,
        from_touch: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_selected = self
            .selection
            .is_some_and(|selection| selection.range().contains(&line));
        if !is_selected {
            self.selection = Some(LineSelection {
                anchor: line,
                head: line,
            });
        }
        self.open_menu(None, position, from_touch, window, cx);
    }

    /// `preview_text` is what's selected in the preview, taken as the menu opens: a click on the
    /// menu clears that selection.
    pub(super) fn open_menu(
        &mut self,
        preview_text: Option<SharedString>,
        position: Point<Pixels>,
        from_touch: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Nothing to act on while it's read, or where it couldn't be shown.
        if self.text().is_none() && !self.shows_media() {
            return;
        }
        let preview = self.markdown.clone().filter(|_| self.is_preview());
        let is_preview = preview.is_some();
        // The preview's text has a key of its own, and the viewer's reach it too.
        let focus = preview.map_or_else(
            || self.focus_handle.clone(),
            |preview| preview.focus_handle(cx),
        );
        let has_lines_selected = self.selected_lines().is_some();
        let can_add = has_lines_selected && self.has_composer;
        let can_go_to_line = self.text().is_some() && self.shows_own_file();
        if !from_touch {
            window.focus(&focus, cx);
        }
        let menu = ContextMenu::build(window, cx, {
            let focus = focus.clone();
            move |menu, _, _| {
                let entry = |menu: ContextMenu,
                             label: &'static str,
                             action: &dyn Action,
                             is_enabled: bool| {
                    let action = action.boxed_clone();
                    if from_touch {
                        let focus = focus.clone();
                        touch_menu_entry(menu, label, !is_enabled, move |window, cx| {
                            window.focus(&focus, cx);
                            window.dispatch_action(action.boxed_clone(), cx);
                        })
                    } else {
                        menu.action_disabled_when(!is_enabled, label, action)
                    }
                };
                let menu = menu.context(focus.clone());
                let menu = if is_preview {
                    preview_copy_entry(menu, preview_text, from_touch)
                } else {
                    entry(menu, "Copy", &CopyLines, has_lines_selected)
                };
                let menu = entry(menu, "Add to Prompt", &AddToPrompt, can_add).separator();
                entry(menu, "Go to Line…", &GoToLine, can_go_to_line)
            }
        });
        let menu_focus = menu.focus_handle(cx);
        let dismissed = cx.subscribe_in(&menu, window, {
            let menu_focus = menu_focus.clone();
            move |this, _, _: &DismissEvent, window, cx| {
                if menu_focus.contains_focused(window, cx) {
                    window.focus(&focus, cx);
                }
                this.menu = None;
                cx.notify();
            }
        });
        if !from_touch {
            // It's known to be in the viewer, whose group has the keys, only once it's drawn.
            cx.on_next_frame(window, move |_, window, cx| {
                cx.on_next_frame(window, move |this, window, cx| {
                    if this
                        .menu
                        .as_ref()
                        .is_some_and(|open| open.menu.focus_handle(cx) == menu_focus)
                    {
                        window.focus(&menu_focus, cx);
                    }
                });
            });
        }
        self.menu = Some(OpenMenu {
            menu,
            position,
            from_touch,
            _dismissed: dismissed,
        });
        cx.notify();
    }

    pub(super) fn render_open_menu(&self) -> Option<AnyElement> {
        let open = self.menu.as_ref()?;
        Some(anchored_menu(
            open.menu.clone(),
            open.position,
            open.from_touch,
        ))
    }
}

fn preview_copy_entry(
    menu: ContextMenu,
    text: Option<SharedString>,
    from_touch: bool,
) -> ContextMenu {
    let is_disabled = text.is_none();
    let copy = move |_: &mut Window, cx: &mut App| {
        if let Some(text) = &text {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        }
    };
    if from_touch {
        touch_menu_entry(menu, "Copy", is_disabled, copy)
    } else {
        menu.item(
            ContextMenuEntry::new("Copy")
                .action(Box::new(markdown::Copy))
                .disabled(is_disabled)
                .handler(copy),
        )
    }
}
