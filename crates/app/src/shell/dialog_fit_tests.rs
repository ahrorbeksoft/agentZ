//! Headless GPUI tests for `design/mobile-view` topic 13 A: every dialog fits its window —
//! sheets full width on a phone, no empty strip at 512–640, fixed widths centered and
//! clamped on desktop.
use gpui::{Bounds, Modifiers, Pixels, TestAppContext, px, rems, size};
use projects::{Project, ProjectId, ProjectsSnapshot};

use super::*;
use crate::confirm_dialog::ConfirmRequest;
use crate::dialog_layout::{DIALOG_MARGIN, SHEET_TOP_GAP};
use crate::server_client::ServerClient;
use crate::user_account_modal::UserAccountModalMode;
use crate::{GoTo, ShowShortcuts, ToggleCommandPalette};

fn init_shell_with_thread(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| {
            store.set_snapshot(
                ProjectsSnapshot {
                    projects: vec![Project {
                        share_project_skills: false,
                        kept_off_skills: Vec::new(),
                        id: ProjectId(1),
                        path: "/tmp/demo".into(),
                        custom_name: None,
                        icon: None,
                        workspaces: Vec::new(),
                        repository: None,
                    }],
                    threads: vec![
                        serde_json::from_value(serde_json::json!({
                            "id": 10,
                            "project_id": 1,
                            "title": "Fix mobile layout"
                        }))
                        .expect("test thread"),
                    ],
                    ..Default::default()
                },
                cx,
            );
        });
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        crate::new_thread_modal::init(cx);
    });
}

struct ShellWindow<'a> {
    shell: &'a gpui::Entity<Shell>,
    cx: &'a mut gpui::VisualTestContext,
}

impl ShellWindow<'_> {
    fn bounds(&mut self, selector: &'static str) -> Bounds<Pixels> {
        self.cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} shows"))
    }

    fn open_sign_in(&mut self) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.open_user_account_modal(UserAccountModalMode::SignIn, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn open_machine(&mut self) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.open_machine_modal(None, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn open_new_thread(&mut self) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.open_new_thread_modal(window, cx);
        });
        self.cx.run_until_parked();
    }

    fn open_palette(&mut self) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.toggle_command_palette(&ToggleCommandPalette, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn open_go_to(&mut self) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.toggle_go_to(&GoTo, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn open_shortcuts(&mut self) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.toggle_shortcuts(&ShowShortcuts, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn open_confirm(&mut self) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.open_confirm_dialog(
                ConfirmRequest::account_logout("Mock", |_, _| {}),
                window,
                cx,
            );
        });
        self.cx.run_until_parked();
    }

    fn dismiss(&mut self) {
        self.shell.update_in(self.cx, |shell, window, cx| {
            shell.dismiss_modal(window, cx);
        });
        self.cx.run_until_parked();
    }

    fn modal_open(&mut self) -> bool {
        self.cx.debug_bounds("modal-sheet").is_some()
            || self.cx.debug_bounds("modal-card").is_some()
            || self.cx.debug_bounds("modal-backdrop").is_some()
    }
}

fn fits(bounds: Bounds<Pixels>, width: Pixels, selector: &str) {
    assert!(
        bounds.origin.x >= px(-0.5) && bounds.right() <= width + px(0.5),
        "{selector} at {}..{} is outside the {width} window",
        bounds.origin.x,
        bounds.right(),
    );
}

/// Every assertion the narrow widths (390 and 600) share, at `width` wide and 844 tall.
fn assert_narrow(shell_window: &mut ShellWindow, width: Pixels) {
    let height = px(844.);

    // Sign In: a bottom sheet, full width, its buttons inside and a touch tall.
    shell_window.open_sign_in();
    let modal = shell_window.bounds("user-account-modal");
    assert_eq!(modal.origin.x, px(0.));
    assert_eq!(modal.size.width, width);
    let sheet = shell_window.bounds("modal-sheet");
    assert_eq!(sheet.size.width, width);
    assert_eq!(sheet.bottom(), height);
    for selector in ["user-account-cancel", "user-account-submit"] {
        let button = shell_window.bounds(selector);
        fits(button, width, selector);
        assert!(
            button.size.height >= px(44.),
            "{selector} is {} tall",
            button.size.height
        );
    }
    shell_window.dismiss();

    // Add Machine: a full-height sheet under SHEET_TOP_GAP, its header carrying the action.
    shell_window.open_machine();
    let sheet = shell_window.bounds("modal-sheet");
    assert_eq!(sheet.top(), SHEET_TOP_GAP);
    assert_eq!(sheet.bottom(), height);
    assert_eq!(sheet.size.width, width);
    let modal = shell_window.bounds("machine-modal");
    assert_eq!(modal.size.width, width);
    assert!(
        (modal.bottom() - sheet.bottom()).abs() <= px(1.),
        "machine-modal bottom {}, sheet bottom {}",
        modal.bottom(),
        sheet.bottom()
    );
    fits(
        shell_window.bounds("sheet-header-cancel"),
        width,
        "sheet-header-cancel",
    );
    fits(
        shell_window.bounds("sheet-header-action"),
        width,
        "sheet-header-action",
    );
    assert!(
        shell_window.cx.debug_bounds("dialog-foot").is_none(),
        "the sheet has its action in its header, not in a foot"
    );
    let subtitle = shell_window.bounds("machine-modal-subtitle");
    fits(subtitle, width, "machine-modal-subtitle");
    shell_window.dismiss();

    // New Thread: a full-height sheet whose header has Cancel but no action.
    shell_window.open_new_thread();
    let sheet = shell_window.bounds("modal-sheet");
    assert_eq!(sheet.top(), SHEET_TOP_GAP);
    assert_eq!(sheet.bottom(), height);
    assert_eq!(sheet.size.width, width);
    assert!(
        shell_window
            .cx
            .debug_bounds("sheet-header-cancel")
            .is_some()
    );
    assert!(
        shell_window
            .cx
            .debug_bounds("sheet-header-action")
            .is_none(),
        "New Thread's sheet header has no action"
    );
    shell_window.dismiss();

    // Command palette: the card, the window less its margins, at the top. (`modal-card`
    // carries the margins; `command-palette` draws a pixel inside its border.)
    shell_window.open_palette();
    let card = shell_window.bounds("modal-card");
    assert_eq!(card.origin.x, DIALOG_MARGIN);
    assert_eq!(card.size.width, width - DIALOG_MARGIN * 2.);
    assert_eq!(card.top(), DIALOG_MARGIN);
    let palette = shell_window.bounds("command-palette");
    fits(palette, width, "command-palette");
    shell_window.dismiss();

    // Confirm: a bottom sheet, both buttons inside and a touch tall.
    shell_window.open_confirm();
    let dialog = shell_window.bounds("confirm-dialog");
    assert_eq!(dialog.size.width, width);
    let sheet = shell_window.bounds("modal-sheet");
    assert_eq!(sheet.bottom(), height);
    for selector in ["confirm-dialog-cancel", "confirm-dialog-confirm"] {
        let button = shell_window.bounds(selector);
        fits(button, width, selector);
        assert!(
            button.size.height >= px(44.),
            "{selector} is {} tall",
            button.size.height
        );
    }
    shell_window.dismiss();

    // New Thread's rows are a touch tall, and the sheet's parts line up.
    shell_window.open_new_thread();
    let row = shell_window.bounds("new-thread-chat");
    assert!(
        row.size.height >= px(44.),
        "new-thread-chat is {} tall",
        row.size.height
    );
    shell_window.dismiss();

    // The shortcut sheet's note fits inside the card: the list gives up the height.
    shell_window.open_shortcuts();
    let note = shell_window.bounds("shortcut-sheet-note");
    let card = shell_window.bounds("modal-card");
    assert!(
        note.bottom() <= card.bottom() + px(0.5),
        "note bottom {}, card bottom {}",
        note.bottom(),
        card.bottom()
    );
    assert!(
        note.right() <= card.right() + px(0.5),
        "note right {}, card right {}",
        note.right(),
        card.right()
    );
    shell_window.dismiss();
}

#[gpui::test]
fn dialogs_fit_the_phone_width(cx: &mut TestAppContext) {
    // Sheets are in place at once rather than risen into it.
    cx.simulate_system_reduce_motion(true);
    init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    assert_narrow(&mut ShellWindow { shell: &shell, cx }, px(390.));
}

#[gpui::test]
fn dialogs_fit_the_narrow_desktop_width(cx: &mut TestAppContext) {
    // Sheets are in place at once rather than risen into it.
    cx.simulate_system_reduce_motion(true);
    init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(600.), px(844.)));
    cx.run_until_parked();
    assert_narrow(&mut ShellWindow { shell: &shell, cx }, px(600.));
}

#[gpui::test]
fn dialogs_keep_their_width_on_desktop(cx: &mut TestAppContext) {
    // Sheets are in place at once rather than risen into it.
    cx.simulate_system_reduce_motion(true);
    init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(1200.), px(800.)));
    cx.run_until_parked();
    let rem_size = cx.update(|window, _| window.rem_size());
    let mut shell_window = ShellWindow { shell: &shell, cx };

    // Sign In: rems(32.), in the window's middle as every dialog, not near its top as a picker.
    shell_window.open_sign_in();
    let modal = shell_window.bounds("user-account-modal");
    assert_eq!(modal.size.width, rems(32.).to_pixels(rem_size));
    let middle = modal.center();
    assert!(
        (middle.x - px(600.)).abs() <= px(1.) && (middle.y - px(400.)).abs() <= px(1.),
        "Sign In's middle is at {middle:?}"
    );
    assert!(shell_window.cx.debug_bounds("modal-sheet").is_none());
    shell_window.dismiss();

    // Add Machine: rems(32.), no sheet header.
    shell_window.open_machine();
    let modal = shell_window.bounds("machine-modal");
    assert_eq!(modal.size.width, rems(32.).to_pixels(rem_size));
    assert!(shell_window.cx.debug_bounds("sheet-header").is_none());
    shell_window.dismiss();

    // The pickers are one width, New Thread and the command palette here.
    shell_window.open_new_thread();
    let modal = shell_window.bounds("new-thread-modal");
    assert_eq!(modal.size.width, rems(36.).to_pixels(rem_size));
    shell_window.dismiss();

    // Command palette and Go To: as wide as New Thread.
    shell_window.open_palette();
    let palette = shell_window.bounds("command-palette");
    assert_eq!(palette.size.width, rems(36.).to_pixels(rem_size));
    shell_window.dismiss();
    shell_window.open_go_to();
    let go_to = shell_window.bounds("go-to-picker");
    assert_eq!(go_to.size.width, rems(36.).to_pixels(rem_size));
    shell_window.dismiss();

    // Confirm: 380 px, centered.
    shell_window.open_confirm();
    let dialog = shell_window.bounds("confirm-dialog");
    assert_eq!(dialog.size.width, px(380.));
    let centered = (px(1200.) - dialog.size.width) / 2.;
    assert!(
        (dialog.origin.x - centered).abs() <= px(1.),
        "confirm at {}, centered at {}",
        dialog.origin.x,
        centered
    );
    shell_window.dismiss();
}

/// A FullSheet closes from its header's Cancel.
#[gpui::test]
fn the_sheet_header_cancel_closes_a_full_sheet(cx: &mut TestAppContext) {
    // Sheets are in place at once rather than risen into it.
    cx.simulate_system_reduce_motion(true);
    init_shell_with_thread(cx);
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(390.), px(844.)));
    cx.run_until_parked();
    let mut shell_window = ShellWindow { shell: &shell, cx };

    shell_window.open_machine();
    assert!(shell_window.modal_open());
    let cancel = shell_window.bounds("sheet-header-cancel");
    shell_window
        .cx
        .simulate_click(cancel.center(), Modifiers::none());
    shell_window.cx.run_until_parked();
    assert!(
        !shell_window.modal_open(),
        "the modal is gone after the header's Cancel"
    );
}
