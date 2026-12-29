//! The shell's modal layer: which modal shows ([`Shell::shown_modal`]), and how it is
//! presented — centered or near the top on desktop, a bottom sheet, full-height sheet or card
//! on a phone (`design/mobile-view`, topic 13 A).

use gpui::{AnyElement, AnyView, Context, Decorations, MouseButton, Window, div};

use ui::prelude::*;

use super::{OverlayKind, Shell};
use crate::dialog_layout::{
    DIALOG_DIM, DIALOG_MARGIN, PHONE_SHEET_DIM, PICKER_TOP, PhoneDialog, SHEET_TOP_GAP,
    render_phone_dialog,
};
use crate::responsive::SafeAreaInsets;
use crate::sheet_drag;
use crate::window_decorations::{self, RoundedTopCorners as _};

/// The modal on screen, how it shows on a phone, and whether it is centered on desktop
/// (dialogs) or sits near the top as Zed's pickers.
pub(super) struct ShownModal {
    pub(super) view: AnyView,
    pub(super) phone: PhoneDialog,
    pub(super) is_centered: bool,
}

fn shown(view: impl Into<AnyView>, phone: PhoneDialog, is_centered: bool) -> ShownModal {
    ShownModal {
        view: view.into(),
        phone,
        is_centered,
    }
}

impl Shell {
    pub(super) fn shown_modal(&self) -> Option<ShownModal> {
        if let Some((modal, _)) = &self.new_thread_modal {
            return Some(shown(modal.clone(), PhoneDialog::FullSheet, false));
        }
        if let Some((modal, _)) = &self.add_project_modal {
            return Some(shown(modal.clone(), PhoneDialog::FullSheet, false));
        }
        if let Some((modal, _)) = &self.machine_modal {
            return Some(shown(modal.clone(), PhoneDialog::FullSheet, true));
        }
        if let Some((dialog, _)) = &self.confirm_dialog {
            return Some(shown(dialog.clone(), PhoneDialog::BottomSheet, true));
        }
        if let Some((dialog, _)) = &self.account_dialog {
            return Some(shown(dialog.clone(), PhoneDialog::BottomSheet, true));
        }
        if let Some((dialog, _)) = &self.import_skills_dialog {
            return Some(shown(dialog.clone(), PhoneDialog::BottomSheet, true));
        }
        if let Some((dialog, _)) = &self.mcp_sign_in {
            return Some(shown(dialog.clone(), PhoneDialog::BottomSheet, true));
        }
        if let Some((dialog, _)) = &self.add_secret {
            return Some(shown(dialog.clone(), PhoneDialog::BottomSheet, true));
        }
        let overlay = self.overlay.as_ref()?;
        let (phone, is_centered) = match overlay.kind {
            OverlayKind::UserAccount
            | OverlayKind::ConnectApp
            | OverlayKind::GitHubSkills
            | OverlayKind::CustomSnooze => (PhoneDialog::BottomSheet, true),
            OverlayKind::ProjectIcon | OverlayKind::UpdateDialog => (PhoneDialog::Card, true),
            OverlayKind::ProjectIconFile
            | OverlayKind::ShortcutSheet
            | OverlayKind::CommandPalette
            | OverlayKind::GoTo => (PhoneDialog::Card, false),
        };
        Some(shown(overlay.view.clone(), phone, is_centered))
    }

    pub(super) fn render_modal_layer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shown = self.shown_modal()?;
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
                        backdrop.pt(PICKER_TOP)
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
                    cx.listener(|this, _, window, cx| this.dismiss_modal(window, cx)),
                )
                .child(
                    // Presses inside the modal must not reach the backdrop.
                    div()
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
                        }),
                )
                .into_any_element(),
        )
    }
}
