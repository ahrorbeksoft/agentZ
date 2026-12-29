//! The phone's bottom sheets (`design/mobile-view`, topic 9, mock `pickers-A`): what are
//! popover menus on the desktop — the model picker's cascade, the + menu — are sheets over
//! the whole window on a phone, closing on the dimmed scrim, their Done or Escape. Beside
//! them the thread's own menu and a message's actions are sheets too; the frame is generic.

use gpui::{
    AnyElement, App, BoxShadow, Context, Div, ScrollHandle, SharedString, Stateful, Window,
    anchored, deferred, px,
};
use ui::prelude::*;

use super::agent_picker::PickerFor;
use super::{AgentView, composer::ComposerStyle};
use crate::sheet_drag;

mod add;
mod details;
mod message_actions;
mod select_text;
mod snooze;
mod thread_menu;
mod thread_settings;

/// Which sheet is open.
#[derive(Clone, Copy)]
pub(crate) enum PhoneSheet {
    ThreadSettings {
        picker: PickerFor,
    },
    Add,
    /// The thread's own menu (what the desktop's toolbar buttons and title menu offer).
    ThreadMenu,
    /// The thread's panel: where it works, its branch, commit and push, its subthreads,
    /// servers and terminals, its files, its context and its account's limits.
    Details,
    /// Until when to snooze the thread.
    Snooze,
    /// A message's actions, opened by its long press or the reply footer's More.
    MessageActions {
        entry: usize,
    },
    /// A message's text, to select part of.
    SelectText {
        entry: usize,
    },
}

/// A sheet on a phone held sideways, in the middle.
const MAX_SHEET_WIDTH: gpui::Pixels = px(560.);

impl AgentView {
    pub(crate) fn open_phone_sheet(
        &mut self,
        sheet: PhoneSheet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.phone_sheet = Some(sheet);
        self.phone_sheets_opened += 1;
        self.phone_sheet_scroll = ScrollHandle::new();
        self.phone_sheet_drag = Default::default();
        window.dismiss_virtual_keyboard();
        cx.notify();
    }

    /// Whether the login dialog or an image is over the whole window.
    pub(crate) fn has_overlay(&self) -> bool {
        self.login_dialog.is_some() || self.image_viewer.is_some()
    }

    /// Closes the one on top, as Escape does: marks being drawn on an image go first.
    pub(crate) fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((dialog, _)) = &self.login_dialog {
            dialog.update(cx, |_, cx| cx.emit(gpui::DismissEvent));
        } else if let Some((viewer, _)) = &self.image_viewer {
            viewer.update(cx, |viewer, cx| viewer.close(&menu::Cancel, window, cx));
        }
    }

    pub(crate) fn has_phone_sheet(&self) -> bool {
        self.phone_sheet.is_some()
    }

    pub(crate) fn close_phone_sheet(&mut self, cx: &mut Context<Self>) {
        // Its Files opens from its row again, not in the panel's place the next time.
        if matches!(self.phone_sheet, Some(PhoneSheet::Details)) {
            self.leave_files();
        }
        self.phone_sheet = None;
        self.drop_selectable_text();
        cx.notify();
    }

    /// The open sheet, drawn over the whole window, the shell's header included: the dimmed
    /// scrim, whose tap closes, then the panel rising from the bottom.
    pub(super) fn render_phone_sheet(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // A sheet is a phone's: resize wider and it's gone.
        if !self.is_phone() {
            if self.phone_sheet.is_some() {
                self.phone_sheet = None;
            }
            return None;
        }
        let sheet = self.phone_sheet?;
        let colors = cx.theme().colors();
        let (panel_background, border, text_placeholder, text_accent) = (
            colors.panel_background,
            colors.border,
            colors.text_placeholder,
            colors.text_accent,
        );
        let viewport = window.viewport_size();
        let insets = crate::responsive::SafeAreaInsets::current();
        // A sheet whose message is gone (edited away, the thread reloaded) closes.
        if let PhoneSheet::MessageActions { entry } | PhoneSheet::SelectText { entry } = sheet
            && !self.has_message_actions(entry, cx)
        {
            self.close_phone_sheet(cx);
            return None;
        }
        let (title, has_done) = match sheet {
            PhoneSheet::ThreadSettings { .. } => ("Thread settings", true),
            PhoneSheet::Add => ("Add", false),
            PhoneSheet::ThreadMenu => ("Thread", false),
            PhoneSheet::Details if self.shown_file_explorer().is_some() => ("Files", true),
            PhoneSheet::Details => ("Thread details", true),
            PhoneSheet::Snooze => ("Snooze until", false),
            PhoneSheet::SelectText { .. } => ("Select text", true),
            PhoneSheet::MessageActions { entry } => {
                if self.message_actions_title(entry, cx) == "Message" {
                    ("Message", false)
                } else {
                    ("Response", false)
                }
            }
        };
        let content = match sheet {
            PhoneSheet::ThreadSettings { picker } => self
                .render_thread_settings_sheet(picker, cx)
                .into_any_element(),
            PhoneSheet::Add => self.render_add_sheet(cx).into_any_element(),
            PhoneSheet::ThreadMenu => self.render_thread_menu_sheet(cx).into_any_element(),
            PhoneSheet::Details => self.render_details_sheet(window, cx),
            PhoneSheet::Snooze => self.render_snooze_sheet(cx).into_any_element(),
            PhoneSheet::SelectText { .. } => self.render_select_text_sheet(window, cx),
            PhoneSheet::MessageActions { entry } => self
                .render_message_actions_sheet(entry, cx)
                .into_any_element(),
        };
        let close = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
            this.close_phone_sheet(cx);
            cx.stop_propagation();
        });
        let panel = v_flex()
            .debug_selector(|| "phone-sheet".into())
            .w_full()
            .max_w(MAX_SHEET_WIDTH)
            .mx_auto()
            .max_h((viewport.height * 0.85).min(viewport.height - insets.top - px(12.)))
            .bg(panel_background)
            .rounded_tl(px(18.))
            .rounded_tr(px(18.))
            .border_t_1()
            .border_color(border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(-8.), gpui::black().opacity(0.35)).blur_radius(px(32.)),
            ])
            .overflow_hidden()
            // Taps in the panel are the sheet's own, never the scrim's close.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .debug_selector(|| "sheet-grabber".into())
                    .w(px(36.))
                    .h(px(5.))
                    .rounded(px(3.))
                    .bg(text_placeholder.opacity(0.6))
                    .mx_auto()
                    .mt(px(7.))
                    .mb(px(2.))
                    .flex_none(),
            )
            .child(
                h_flex()
                    .h(px(44.))
                    .px(px(16.))
                    .flex_none()
                    .items_center()
                    .child(
                        div()
                            .debug_selector(|| "phone-sheet-title".into())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems_from_px(17_f32))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .when(has_done, |this| {
                        this.child(
                            div()
                                .id("phone-sheet-done")
                                .debug_selector(|| "phone-sheet-done".into())
                                .h(px(44.))
                                .px(px(8.))
                                .mr(px(-8.))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .text_size(rems_from_px(16_f32))
                                .text_color(text_accent)
                                .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                                    this.close_phone_sheet(cx);
                                    cx.stop_propagation();
                                }))
                                .child("Done"),
                        )
                    }),
            )
            .child(
                div()
                    .id("phone-sheet-content")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.phone_sheet_scroll)
                    .child(content),
            )
            .child(div().h(px(16.).max(insets.bottom)).flex_none());
        let view = cx.entity().downgrade();
        let scrim = div()
            .id("phone-sheet-scrim")
            .debug_selector(|| "phone-sheet-scrim".into())
            .w(viewport.width)
            .h(viewport.height)
            .occlude()
            .bg(gpui::black().opacity(0.45))
            .flex()
            .flex_col()
            .justify_end()
            .on_mouse_down(gpui::MouseButton::Left, close)
            .child(sheet_drag::render_draggable(
                ("phone-sheet-rise", self.phone_sheets_opened),
                panel,
                self.phone_sheet_drag.offset(),
                false,
                move |event, top, window, cx| {
                    view.update(cx, |view, cx| {
                        let is_at_top = view.phone_sheet_scroll.offset().y >= px(0.);
                        sheet_drag::drag(
                            view,
                            |view| &mut view.phone_sheet_drag,
                            |view, _, cx| view.close_phone_sheet(cx),
                            top,
                            is_at_top,
                            event,
                            window,
                            cx,
                        )
                    })
                    .ok();
                },
            ));
        Some(
            deferred(
                anchored()
                    .position(gpui::point(px(0.), px(0.)))
                    .child(scrim),
            )
            // Under the menus and popovers its rows open, which are at 1.
            .with_priority(0)
            .into_any_element(),
        )
    }
}

/// A sheet section's label ("AGENT"): small, quiet, upper-case.
pub(super) fn sheet_section_header(label: impl Into<SharedString>, first: bool, cx: &App) -> Div {
    let colors = cx.theme().colors();
    div()
        .px(px(16.))
        .when(first, |this| this.pt(px(4.)))
        .when(!first, |this| this.pt(px(18.)))
        .pb(px(6.))
        .text_size(rems_from_px(11_f32))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(colors.text_placeholder)
        .child(label.into().to_uppercase())
}

/// One tappable row of a sheet: full width, min height by the caller, the hover of a list
/// row. Selected rows take the selected fill.
pub(super) fn sheet_row(id: impl Into<gpui::ElementId>, cx: &App) -> Stateful<Div> {
    let hover = cx.theme().colors().element_hover;
    h_flex()
        .id(id)
        .w_full()
        .px(px(16.))
        .gap(px(12.))
        .items_center()
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
}

/// Which composer the sheet's settings belong to, as `render_who_answers` picks it.
pub(super) fn picker_for(style: ComposerStyle, view: &AgentView, cx: &App) -> PickerFor {
    if style == ComposerStyle::Thread || view.is_fresh_fork(cx) {
        PickerFor::SentThread
    } else {
        PickerFor::NewThread
    }
}

/// One labelled action row of a sheet (mock `desktop-chrome-B/E`): 44 px minimum, the icon
/// Small and muted, the label 16 px — no key hints. A destructive row is the error colour.
/// Tapping it closes the sheet first, then acts.
pub(super) fn sheet_action(
    id: &'static str,
    icon: IconName,
    label: impl Into<SharedString>,
    destructive: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors();
    let color = if destructive {
        cx.theme().status().error
    } else {
        colors.text
    };
    sheet_row(id, cx)
        .debug_selector(move || id.into())
        .min_h(px(44.))
        .child(
            Icon::new(icon)
                .size(IconSize::Small)
                .color(Color::Custom(color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(rems_from_px(16_f32))
                .text_color(color)
                .child(label.into()),
        )
}

/// A thin divider between a sheet's groups of rows.
pub(super) fn sheet_divider(cx: &App) -> Div {
    div()
        .w_full()
        .h(px(1.))
        .my(px(4.))
        .bg(cx.theme().colors().border)
}
