//! The menu over a message's text: Copy, and Copy Link when the press was on a link,
//! after Zed's thread view but minimal. A right-click asks for it at the click, a long
//! press at the finger — the markdown has by then captured the selection and the link
//! under the pointer, which the entries copy when they're built, because a click on the
//! menu clears the markdown's selection before the entry runs.

use gpui::{Context, DismissEvent, Focusable, Window, prelude::*};
use markdown::{ContextMenuRequest, Markdown};
use text_input::touch_menu_entry;
use ui::{ContextMenu, ContextMenuEntry};

use super::AgentView;

impl AgentView {
    /// What a markdown's [`markdown::MarkdownElement::on_context_menu`] deploys: the Copy
    /// menu at the request's position, focused on a mouse click and unfocused on a touch,
    /// where moving focus would hide the software keyboard.
    pub(super) fn deploy_message_menu(
        &mut self,
        markdown: gpui::Entity<Markdown>,
        request: ContextMenuRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from_touch = request.from_touch;
        let (link, selected_text) = markdown.read_with(cx, |markdown, _| {
            (
                markdown.context_menu_link().cloned(),
                markdown.context_menu_selected_text().cloned(),
            )
        });
        let menu = ContextMenu::build(window, cx, |menu, _, _| {
            if from_touch {
                let menu = if let Some(url) = link {
                    touch_menu_entry(menu, "Copy Link", false, move |_, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.to_string()));
                    })
                    .separator()
                } else {
                    menu
                };
                touch_menu_entry(menu, "Copy", selected_text.is_none(), move |_, cx| {
                    if let Some(text) = &selected_text {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_string()));
                    }
                })
            } else {
                let menu = menu.when_some(link, |menu, url| {
                    menu.item(ContextMenuEntry::new("Copy Link").handler(move |_, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.to_string()));
                    }))
                    .separator()
                });
                menu.item(
                    ContextMenuEntry::new("Copy")
                        .disabled(selected_text.is_none())
                        .handler(move |_, cx| {
                            if let Some(text) = &selected_text {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    text.to_string(),
                                ));
                            }
                        }),
                )
            }
        });
        let previous_focus = window.focused(cx);
        let subscription = cx.subscribe_in(
            &menu,
            window,
            move |this, dismissed, _: &DismissEvent, window, cx| {
                let Some((menu, _, from_touch, _)) = &this.message_menu else {
                    return;
                };
                if menu.entity_id() != dismissed.entity_id() {
                    return;
                }
                let from_touch = *from_touch;
                let menu_had_focus = dismissed.read(cx).focus_handle(cx).is_focused(window);
                this.message_menu = None;
                if !from_touch
                    && menu_had_focus
                    && let Some(focus) = &previous_focus
                {
                    window.focus(focus, cx);
                }
                cx.notify();
            },
        );
        if !from_touch {
            window.focus(&menu.focus_handle(cx), cx);
        }
        self.message_menu = Some((menu, request.position, from_touch, subscription));
        cx.notify();
    }

    pub(super) fn render_message_menu(&self) -> Option<gpui::AnyElement> {
        let (menu, position, from_touch, _) = self.message_menu.as_ref()?;
        Some(text_input::anchored_menu(
            menu.clone(),
            *position,
            *from_touch,
        ))
    }
}
