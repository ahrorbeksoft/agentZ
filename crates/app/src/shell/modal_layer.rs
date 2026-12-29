//! The shell's modal layer: which modal shows ([`Shell::shown_modal`]), and how it is
//! presented — centered or near the top on desktop, a bottom sheet, full-height sheet or card
//! on a phone (`design/mobile-view`, topic 13 A).

use gpui::{
    AnyElement, AnyView, App, Context, Decorations, Entity, FocusHandle, Focusable, MouseButton,
    Window, div,
};

use ui::prelude::*;

use super::Shell;
use crate::dialog_layout::{
    DIALOG_DIM, DIALOG_MARGIN, PHONE_SHEET_DIM, PICKER_TOP, PhoneDialog, SHEET_TOP_GAP,
    render_phone_dialog,
};
use crate::form_fields::keyboard_scope;
use crate::responsive::SafeAreaInsets;
use crate::sheet_drag;
use crate::window_decorations::{self, RoundedTopCorners as _};

/// The modal on screen, how it shows on a phone, and whether it is centered on desktop
/// (dialogs) or sits near the top as Zed's pickers.
pub(super) struct ShownModal {
    pub(super) view: AnyView,
    pub(super) focus_handle: FocusHandle,
    pub(super) phone: PhoneDialog,
    pub(super) is_centered: bool,
    /// Whether a press beside it leaves it open: it holds something typed, or a login the
    /// user went to the browser for, whose way back is a press on this window.
    stays_open: bool,
}

/// A question or a login, centered.
fn dialog<V: Focusable + Render>(dialog: &Entity<V>, stays_open: bool, cx: &App) -> ShownModal {
    ShownModal {
        view: dialog.clone().into(),
        focus_handle: dialog.focus_handle(cx),
        phone: PhoneDialog::BottomSheet,
        is_centered: true,
        stays_open,
    }
}

impl Shell {
    /// The first of: a question, an agent's account, a login, then the overlay.
    pub(super) fn shown_modal(&self, cx: &App) -> Option<ShownModal> {
        if let Some((confirm, _)) = &self.confirm_dialog {
            return Some(dialog(confirm, false, cx));
        }
        if let Some((account, _)) = &self.account_dialog {
            return Some(dialog(account, account.read(cx).is_logging_in(cx), cx));
        }
        if let Some((sign_in, _)) = &self.mcp_sign_in {
            return Some(dialog(sign_in, sign_in.read(cx).is_authenticating(cx), cx));
        }
        if let Some(login) = self.shown_login() {
            return Some(dialog(login, login.read(cx).is_logging_in(cx), cx));
        }
        let overlay = self.overlay.as_ref()?;
        Some(ShownModal {
            view: overlay.view.clone(),
            focus_handle: overlay.focus_handle.clone(),
            phone: overlay.kind.on_phone(),
            is_centered: overlay.kind.is_dialog(),
            stays_open: overlay
                .holds_draft
                .as_ref()
                .is_some_and(|holds_draft| holds_draft(cx)),
        })
    }

    pub(super) fn render_modal_layer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.shown_modal(cx)?;
        let is_phone = crate::responsive::is_phone(window);
        let insets = SafeAreaInsets::current();
        let view = shown.view;
        let view_id = view.entity_id();
        Some(
            div()
                .id("modal-backdrop")
                .debug_selector(|| "modal-backdrop".into())
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                // On phones, dialogs dock as bottom sheets (`design/mobile-view`, topic 13 A);
                // on desktop, pickers sit near the top as Zed's and dialogs are centered.
                .map(|backdrop| {
                    if is_phone {
                        match shown.phone {
                            PhoneDialog::BottomSheet | PhoneDialog::FullSheet => {
                                backdrop.items_end().pt(SHEET_TOP_GAP + insets.top)
                            }
                            PhoneDialog::Card => backdrop
                                .items_start()
                                .pt(insets.top + DIALOG_MARGIN)
                                .px(DIALOG_MARGIN)
                                .pb(insets.bottom + DIALOG_MARGIN),
                        }
                    } else if shown.is_centered {
                        backdrop.items_center()
                    } else {
                        // As tall as the picker, so a press under it is one beside it.
                        backdrop.items_start().pt(PICKER_TOP)
                    }
                })
                .bg(gpui::black().opacity(if is_phone {
                    PHONE_SHEET_DIM
                } else {
                    DIALOG_DIM
                }))
                .map(|backdrop| match window_decorations::frame(window) {
                    Decorations::Client { tiling } => backdrop.rounded_top_corners(tiling),
                    Decorations::Server => backdrop,
                })
                // As Zed's modal layer: nothing under the backdrop gets the mouse
                // (the title bar would start a window drag and swallow the click),
                // and pressing on it dismisses at once.
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        let stays_open = this.shown_modal(cx).is_some_and(|shown| shown.stays_open);
                        if stays_open {
                            // The press doesn't take the keyboard from the dialog either.
                            window.prevent_default();
                        } else {
                            this.dismiss_modal(window, cx);
                        }
                    }),
                )
                .child({
                    // Presses inside the modal must not reach the backdrop.
                    let container = div()
                        .id("modal-container")
                        .debug_selector(|| "modal-container".into())
                        .when(is_phone, |el| {
                            let el = el.w_full();
                            match shown.phone {
                                PhoneDialog::FullSheet => el.h_full(),
                                _ => el,
                            }
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .map(|container| {
                            if is_phone {
                                let dialog = render_phone_dialog(shown.phone, view, window, cx);
                                if shown.phone == PhoneDialog::Card {
                                    return container.child(dialog);
                                }
                                let id = view_id;
                                let shell = cx.entity().downgrade();
                                container.child(sheet_drag::render_draggable(
                                    ("modal-sheet-rise", id),
                                    dialog,
                                    self.modal_drag.offset(),
                                    shown.phone == PhoneDialog::FullSheet,
                                    move |event, top, window, cx| {
                                        shell
                                            .update(cx, |shell, cx| {
                                                sheet_drag::drag(
                                                    shell,
                                                    |shell| &mut shell.modal_drag,
                                                    Self::dismiss_modal,
                                                    top,
                                                    // What it lists scrolls by itself.
                                                    false,
                                                    event,
                                                    window,
                                                    cx,
                                                )
                                            })
                                            .ok();
                                    },
                                ))
                            } else {
                                container.child(view)
                            }
                        });
                    // A picker's keys are its own: its list goes with the arrows.
                    if shown.is_centered {
                        keyboard_scope(container, cx).into_any_element()
                    } else {
                        container.into_any_element()
                    }
                })
                .into_any_element(),
        )
    }
}
