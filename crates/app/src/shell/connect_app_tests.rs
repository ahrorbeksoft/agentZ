//! Tests of Connect an App: what each tab gives to copy, moving through them, why none can
//! connect yet, signing in first, and fitting a phone.

use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};

use super::*;
use crate::ConnectApp;
use crate::connect_app_modal::{ConnectTab, Line, lines};
use crate::server_client::ServerClient;
use crate::user_account::UserAccountStore;
use crate::user_account::apps_server::{self, ADDRESS, AppsServer};

fn open_shell(
    server: AppsServer,
    signed_in: bool,
    width: f32,
    cx: &mut TestAppContext,
) -> (
    gpui::Entity<Shell>,
    gpui::Entity<UserAccountStore>,
    &mut VisualTestContext,
) {
    let store = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
        crate::sidebar::init(cx);
        crate::connect_app_modal::init(cx);
        crate::user_account_modal::init(cx);
        let (_, store) = apps_server::start(server, cx);
        if signed_in {
            store.update(cx, |store, cx| {
                store.sign_in_for_test("alex", cx);
                store.refresh_sessions(cx);
            });
        }
        store
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(window, cx));
    cx.simulate_window_resize(cx.window_handle(), size(px(width), px(844.)));
    cx.run_until_parked();
    shell.update_in(cx, |shell, window, cx| {
        shell.connect_app(&ConnectApp, window, cx)
    });
    cx.run_until_parked();
    (shell, store, cx)
}

fn copied(cx: &mut VisualTestContext) -> String {
    let copy = cx
        .debug_bounds("connect-app-copy")
        .expect("something to copy");
    cx.simulate_click(copy.center(), Modifiers::none());
    cx.run_until_parked();
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .expect("copied text")
}

fn offered(machines: usize) -> AppsServer {
    AppsServer {
        offers: true,
        machines,
        ..Default::default()
    }
}

#[gpui::test]
fn each_tab_gives_its_app_the_address(cx: &mut TestAppContext) {
    let (_, _, cx) = open_shell(offered(1), true, 1200., cx);
    assert_eq!(
        copied(cx),
        format!(
            "claude mcp add --scope user --transport http agentz {ADDRESS}\nclaude mcp login agentz"
        )
    );
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(copied(cx), format!("codex mcp add agentz --url {ADDRESS}"));
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    let link = cx
        .debug_bounds("connect-app-link")
        .expect("claude.ai's link");
    cx.simulate_click(link.center(), Modifiers::none());
    assert_eq!(
        cx.opened_url().as_deref(),
        Some(
            "https://claude.ai/customize/connectors?modal=add-custom-connector&\
             connectorName=agentZ&connectorUrl=https%3A%2F%2Fagent.example%2Fmcp"
        )
    );
    // Round from the first to the last.
    cx.simulate_keystrokes("left left left");
    cx.run_until_parked();
    assert_eq!(copied(cx), ADDRESS);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("connect-app-modal").is_none());
}

/// The machines are asked for afresh as it opens: Cloud Relay may be on by now. While its
/// server lets no apps in, a signed-in account hasn't the command at all.
#[gpui::test]
fn it_reads_the_account_as_it_opens(cx: &mut TestAppContext) {
    let (shell, store, cx) = open_shell(AppsServer::default(), true, 1200., cx);
    assert!(cx.debug_bounds("connect-app-problem").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    let is_offered = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.is_action_available(&ConnectApp, cx))
    };
    assert!(!is_offered(cx));
    let server = cx.update(|_, cx| {
        let (server, store) = apps_server::start(offered(0), cx);
        store.update(cx, |store, cx| {
            store.sign_in_for_test("alex", cx);
            store.refresh_sessions(cx);
        });
        server
    });
    cx.run_until_parked();
    drop(store);
    server.lock().expect("the server").machines = 1;
    shell.update_in(cx, |shell, window, cx| {
        shell.connect_app(&ConnectApp, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("connect-app-problem").is_none());
    assert!(cx.debug_bounds("connect-app-copy").is_some());
    assert!(is_offered(cx));
}

/// No machine is reachable without Cloud Relay, so an app would sign in to find nothing.
#[gpui::test]
fn it_says_why_no_app_can_connect(cx: &mut TestAppContext) {
    let (_, _, cx) = open_shell(offered(0), true, 1200., cx);
    assert!(cx.debug_bounds("connect-app-problem").is_some());
    assert!(cx.debug_bounds("connect-app-copy").is_none());
}

#[gpui::test]
fn signing_in_comes_first(cx: &mut TestAppContext) {
    let (shell, store, cx) = open_shell(offered(1), false, 1200., cx);
    assert!(cx.debug_bounds("user-account-modal").is_some());
    assert!(cx.debug_bounds("connect-app-modal").is_none());
    // Cancelled, it goes no further.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("user-account-modal").is_none());
    assert!(cx.debug_bounds("connect-app-modal").is_none());

    shell.update_in(cx, |shell, window, cx| {
        shell.connect_app(&ConnectApp, window, cx)
    });
    cx.run_until_parked();
    store.update(cx, |store, cx| store.sign_in_for_test("alex", cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("connect-app-modal").is_some());
}

/// The five tabs and what's copied stay inside a phone's sheet.
#[gpui::test]
fn it_fits_a_phone(cx: &mut TestAppContext) {
    let (_, _, cx) = open_shell(offered(1), true, 390., cx);
    for selector in ["connect-app-tabs", "connect-app-copy", "connect-app-done"] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is shown"));
        assert!(
            bounds.left() >= px(0.) && bounds.right() <= px(390.),
            "{selector} is at {bounds:?}"
        );
    }
}

/// The address goes to every app, and only as the account's server gives it.
#[test]
fn every_tab_names_the_address() {
    for tab in [
        ConnectTab::ClaudeCode,
        ConnectTab::Codex,
        ConnectTab::ChatGpt,
        ConnectTab::Other,
    ] {
        assert!(
            lines(tab, ADDRESS)
                .iter()
                .any(|line| matches!(line, Line::Copy(text) if text.contains(ADDRESS))),
            "{tab:?}"
        );
    }
}
