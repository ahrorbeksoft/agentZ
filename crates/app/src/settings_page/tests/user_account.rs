//! Settings › Account's tests.

use std::sync::{Arc, Mutex};

use http_client::{AsyncBody, FakeHttpClient, Response as HttpResponse, StatusCode};

use super::*;
use crate::user_account::{AccountApi, UserAccountStore, init_with_client};

/// Signing out another device, or loading the list of them, can fail, and says so under the
/// list until it works: the row only stayed, as if the click hadn't counted.
#[gpui::test]
async fn a_device_that_couldnt_be_signed_out_says_so(cx: &mut TestAppContext) {
    let is_down = Arc::new(Mutex::new(false));
    let http = FakeHttpClient::create({
        let is_down = is_down.clone();
        move |request| {
            let asks = format!("{} {}", request.method(), request.uri().path());
            let is_down = *is_down.lock().expect("whether it's down");
            async move {
                let device = |id: &str, current: bool| {
                    serde_json::json!({
                        "id": id, "device_name": id, "device_kind": "desktop",
                        "created_at": 100, "last_seen_at": 100, "current": current,
                    })
                };
                let answer = match asks.as_str() {
                    "POST /api/auth/register" => serde_json::json!({
                        "user": {"id": "u1", "username": "alice"},
                        "session_id": "here", "session_token": "token", "vault_revision": 0,
                    }),
                    "PUT /api/sync/vault" => serde_json::json!({"revision": 1, "updated_at": 1000}),
                    "GET /api/auth/sessions" => {
                        serde_json::json!({"sessions": [device("here", true), device("laptop", false)]})
                    }
                    "DELETE /api/auth/sessions/laptop" => serde_json::json!({"ok": true}),
                    asks => anyhow::bail!("asked for {asks}"),
                };
                let (status, answer) = match is_down {
                    true => (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        serde_json::json!({"error": "down for a moment"}),
                    ),
                    false => (StatusCode::OK, answer),
                };
                Ok(HttpResponse::builder()
                    .status(status)
                    .body(AsyncBody::from(answer.to_string()))?)
            }
        }
    });
    let store = cx.update(|cx| {
        crate::init_for_test(cx);
        init_with_client(AccountApi::new(http), cx);
        let client = ServerClient::new_for_test(MachineId::Local, "This Mac".into(), cx);
        crate::machines::init_for_test(vec![client], cx);
        UserAccountStore::try_global(cx).expect("the account store")
    });
    store
        .update(cx, |store, cx| {
            store.register(
                "alice".into(),
                "supersecret".into(),
                "invite".into(),
                true,
                cx,
            )
        })
        .await
        .expect("an account");
    let (page, cx) = cx.add_window_view(|_, cx| SettingsPage::new(cx));
    page.update_in(cx, |page, window, cx| {
        page.select(Section::Account, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("account-devices-error").is_none());

    *is_down.lock().expect("whether it's down") = true;
    account_sync::click("end-session-1", cx);
    assert!(cx.debug_bounds("account-devices-error").is_some());
    assert!(cx.debug_bounds("end-session-1").is_some());

    *is_down.lock().expect("whether it's down") = false;
    account_sync::click("end-session-1", cx);
    assert!(cx.debug_bounds("account-devices-error").is_none());
    assert!(cx.debug_bounds("end-session-1").is_none());
}
