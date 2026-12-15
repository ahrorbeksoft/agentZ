//! The menu a right-click or a long press opens in an input: Cut, Copy, Paste and Select
//! All, owned by the input itself so every input offers it. On a touch screen the input
//! keeps focus while the menu is up — moving focus to the menu would hide the software
//! keyboard and reflow the page under the user's finger — and the rows are finger-sized
//! with no key hints, as Android's editing toolbar has none.

use gpui::{
    Anchor, AnyElement, App, Context, DismissEvent, Entity, Focusable, Pixels, Point, Subscription,
    Window, anchored, deferred, point, prelude::*, px,
};
use ui::{Color, ContextMenu, Label, LabelCommon, h_flex};

use crate::{Copy, Cut, Paste, PasteRaw, SelectAll, TextInput};

/// How far above a long press the touch menu's bottom edge sits, so the finger doesn't
/// cover it and it doesn't cover the word just selected.
const TOUCH_MENU_LIFT: Pixels = px(12.);

pub(crate) struct EditMenu {
    pub menu: Entity<ContextMenu>,
    pub position: Point<Pixels>,
    pub from_touch: bool,
    pub _dismissed: Subscription,
}

/// Which entries an input's edit menu offers, and which it greys: the pure description,
/// unit-tested apart from the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct EditMenuItems {
    pub can_cut: bool,
    pub can_copy: bool,
    pub can_select_all: bool,
    pub paste_as_plain_text: bool,
}

/// The menu entries, as the input's own methods rather than dispatched actions:
/// `Window::dispatch_action` is deferred, so a touch entry that reopened the menu after
/// Select All would build it before the selection changed. The entries call these
/// synchronously instead.
#[derive(Clone, Copy, Debug)]
pub(crate) enum EditCommand {
    Cut,
    Copy,
    Paste,
    PasteRaw,
    SelectAll,
}

impl TextInput {
    pub(crate) fn run_edit_command(
        &mut self,
        command: EditCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            EditCommand::Cut => self.cut(&Cut, window, cx),
            EditCommand::Copy => self.copy(&Copy, window, cx),
            EditCommand::Paste => self.paste(&Paste, window, cx),
            EditCommand::PasteRaw => self.paste_raw(&PasteRaw, window, cx),
            EditCommand::SelectAll => self.select_all(&SelectAll, window, cx),
        }
    }

    pub(crate) fn edit_menu_items(&self) -> EditMenuItems {
        let can_copy_selection = self.has_selection() && !self.masked;
        EditMenuItems {
            can_cut: can_copy_selection,
            can_copy: can_copy_selection,
            can_select_all: !self.content.is_empty(),
            paste_as_plain_text: self.handles_paste,
        }
    }

    pub fn has_edit_menu(&self) -> bool {
        self.edit_menu.is_some()
    }

    /// What a long press does when it's recognized: focus the input and select what the
    /// finger is on — the word a double-click would pick, chips included, everything in a
    /// masked input, or just the caret in an empty one — so the drag that continues it
    /// extends by whole words.
    pub(super) fn long_press_started(
        &mut self,
        start_position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let offset = self.index_for_mouse_position(start_position);
        let inside_selection = !self.selected_range.is_empty()
            && (self.selected_range.start..=self.selected_range.end).contains(&offset);
        if inside_selection {
            cx.notify();
            return;
        }
        if self.content.is_empty() {
            self.move_to(offset, cx);
            cx.notify();
            return;
        }
        let range = if self.masked {
            0..self.content.len()
        } else {
            match self.chip_at_position(start_position) {
                Some((id, _)) => self
                    .chips
                    .iter()
                    .find(|chip| chip.id == id)
                    .map_or_else(|| self.surrounding_word(offset), |chip| chip.range.clone()),
                None => self.surrounding_word(offset),
            }
        };
        self.select_between(range.start, range.end, cx);
        self.select_mode = crate::SelectMode::Word(range);
        cx.notify();
    }

    pub(super) fn open_edit_menu(
        &mut self,
        position: Point<Pixels>,
        from_touch: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.edit_menu_items();
        let input = cx.entity().downgrade();
        let focus_handle = self.focus_handle.clone();
        let menu = ContextMenu::build(window, cx, |menu, _, _| {
            let menu = if from_touch {
                menu
            } else {
                menu.context(focus_handle.clone())
            };
            // Desktop entries carry the input's action, which the menu focuses the input
            // for and dispatches (and shows the key hint of); touch entries update the
            // input directly instead, which keeps focus and the keyboard on it and runs
            // the edit synchronously — a dispatched action would be deferred, too late
            // for the selection Select All's reopen depends on.
            if from_touch {
                let entry = |menu: ContextMenu,
                             label: &'static str,
                             command: EditCommand,
                             disabled: bool,
                             reopen: bool| {
                    let input = input.clone();
                    touch_menu_entry(menu, label, disabled, move |window, cx| {
                        input
                            .update(cx, |input, cx| {
                                input.run_edit_command(command, window, cx);
                                // Android's editing toolbar stays up after Select All:
                                // with everything selected, Cut and Copy are then enabled.
                                if reopen {
                                    input.open_edit_menu(position, true, window, cx);
                                }
                            })
                            .ok();
                    })
                };
                let menu = entry(menu, "Cut", EditCommand::Cut, !items.can_cut, false);
                let menu = entry(menu, "Copy", EditCommand::Copy, !items.can_copy, false);
                let menu = entry(menu, "Paste", EditCommand::Paste, false, false);
                let menu = if items.paste_as_plain_text {
                    entry(
                        menu,
                        "Paste as Plain Text",
                        EditCommand::PasteRaw,
                        false,
                        false,
                    )
                } else {
                    menu
                };
                entry(
                    menu,
                    "Select All",
                    EditCommand::SelectAll,
                    !items.can_select_all,
                    true,
                )
            } else {
                menu.action_disabled_when(!items.can_cut, "Cut", Box::new(Cut))
                    .action_disabled_when(!items.can_copy, "Copy", Box::new(Copy))
                    .action("Paste", Box::new(Paste))
                    .when(items.paste_as_plain_text, |menu| {
                        menu.action("Paste as Plain Text", Box::new(PasteRaw))
                    })
                    .action_disabled_when(!items.can_select_all, "Select All", Box::new(SelectAll))
            }
        });
        // The old menu's DismissEvent arrives after a Select All reopen built the new one,
        // so the subscription clears `edit_menu` only for the menu that was dismissed.
        let subscription = cx.subscribe_in(
            &menu,
            window,
            |this, dismissed, _: &DismissEvent, window, cx| {
                if this
                    .edit_menu
                    .as_ref()
                    .is_some_and(|edit_menu| edit_menu.menu.entity_id() == dismissed.entity_id())
                {
                    let from_touch = this.edit_menu.as_ref().is_some_and(|menu| menu.from_touch);
                    this.edit_menu = None;
                    if !from_touch && dismissed.read(cx).focus_handle(cx).is_focused(window) {
                        window.focus(&this.focus_handle, cx);
                    }
                    cx.notify();
                }
            },
        );
        if !from_touch {
            window.focus(&menu.focus_handle(cx), cx);
        }
        self.edit_menu = Some(EditMenu {
            menu,
            position,
            from_touch,
            _dismissed: subscription,
        });
        cx.notify();
    }
}

/// A finger-sized menu row for the touch menus: 44px tall with the label vertically
/// centred, in the menu's usual padding (the row's `ListItem` shell) and label font, and
/// without the key hints a touch screen has no keys for. Greyed and unselectable when
/// disabled.
pub fn touch_menu_entry(
    menu: ContextMenu,
    label: &'static str,
    disabled: bool,
    handler: impl Fn(&mut Window, &mut App) + 'static,
) -> ContextMenu {
    let color = if disabled {
        Color::Disabled
    } else {
        Color::Default
    };
    let menu = menu.custom_entry(
        move |_window, _cx| {
            h_flex()
                .h(px(44.))
                .w_full()
                .child(Label::new(label).color(color))
                .debug_selector(|| format!("MENU_ITEM-{label}"))
                .into_any_element()
        },
        move |window, cx| {
            if !disabled {
                handler(window, cx);
            }
        },
    );
    if disabled {
        menu.selectable(false)
    } else {
        menu
    }
}

/// The anchored overlay both the inputs' edit menu and the messages' Copy menu render
/// through: at the click for a mouse, just above the press for a touch, where the finger
/// and the selected word aren't covered.
pub fn anchored_menu(
    menu: Entity<ContextMenu>,
    position: Point<Pixels>,
    from_touch: bool,
) -> AnyElement {
    let (anchor, position) = if from_touch {
        (
            Anchor::BottomLeft,
            position - point(px(0.), TOUCH_MENU_LIFT),
        )
    } else {
        (Anchor::TopLeft, position)
    };
    deferred(
        anchored()
            .position(position)
            .anchor(anchor)
            .snap_to_window_with_margin(px(8.))
            .child(menu),
    )
    .with_priority(1)
    .into_any_element()
}
