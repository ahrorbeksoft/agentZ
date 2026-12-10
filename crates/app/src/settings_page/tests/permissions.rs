//! Tests of Settings › Permissions: what This Mac's server says it has, Open System Settings,
//! and reading them again as the app comes back to the front.

use std::rc::Rc;

use agentz_protocol::mac_permissions::{MacPermission, MacPermissions};

use super::*;

/// This Mac's server answering with `granted`, which records what it was asked for.
fn server_with(
    granted: Rc<RefCell<MacPermissions>>,
    asked: Rc<RefCell<Vec<Option<MacPermission>>>>,
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, _| {
            client.answer_for_test(move |request| match request {
                Request::MacPermissions { ask } => {
                    asked.borrow_mut().push(*ask);
                    Some(Response::MacPermissions(*granted.borrow()))
                }
                _ => None,
            })
        });
        crate::machines::init_for_test(vec![client], cx);
    });
}

#[gpui::test]
fn shows_what_the_server_has_and_opens_system_settings_for_the_rest(cx: &mut TestAppContext) {
    let granted = Rc::new(RefCell::new(MacPermissions {
        screen_recording: true,
        accessibility: false,
    }));
    let asked = Rc::new(RefCell::new(Vec::new()));
    server_with(granted.clone(), asked.clone(), cx);
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    if cfg!(target_os = "macos") {
        let nav = cx
            .debug_bounds("settings-nav-permissions")
            .expect("Permissions is listed on macOS");
        cx.simulate_click(nav.center(), gpui::Modifiers::none());
    } else {
        page.update_in(cx, |page, window, cx| {
            page.select(Section::Permissions, window, cx)
        });
    }
    cx.run_until_parked();
    assert_eq!(*asked.borrow(), vec![None]);
    assert!(cx.debug_bounds("screen-recording-granted").is_some());
    assert!(cx.debug_bounds("screen-recording-open-settings").is_none());
    assert!(cx.debug_bounds("accessibility-granted").is_none());

    // Open System Settings asks macOS for it, which lists agentZ there, and opens its pane.
    let button = cx
        .debug_bounds("accessibility-open-settings")
        .expect("Accessibility isn't granted");
    cx.simulate_click(button.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        *asked.borrow(),
        vec![None, Some(MacPermission::Accessibility)]
    );
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
    );

    // Granted there, it shows once agentZ is in front again.
    granted.borrow_mut().accessibility = true;
    cx.deactivate_window();
    cx.run_until_parked();
    assert_eq!(asked.borrow().len(), 2);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(asked.borrow().len(), 3);
    assert!(cx.debug_bounds("accessibility-granted").is_some());
}

/// Without an answer, both offer System Settings, and the page says why.
#[gpui::test]
fn without_an_answer_both_offer_system_settings(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        crate::machines::init_for_test(vec![client], cx);
    });
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Permissions, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("screen-recording-open-settings").is_some());
    assert!(cx.debug_bounds("accessibility-open-settings").is_some());
    assert!(page.read_with(cx, |page, _| page.permissions.error.is_some()));
}
