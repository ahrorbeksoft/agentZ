//! Remember me and Delete local data (the user's decision of December 16, 2026): what signing
//! in asks the account for, and the sign-in form's and the sign-out dialog's boxes. Where the browser keeps what it writes is `browser_data`'s tests.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use futures::AsyncReadExt as _;
use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};
use http_client::{AsyncBody, FakeHttpClient, Response, StatusCode};

use crate::confirm_dialog::ConfirmDialog;
use crate::user_account::{AccountApi, UserAccountStore, init_with_client, sign_out_confirmation};
use crate::user_account_modal::{UserAccountModal, UserAccountModalMode};

/// What the fake account server heard.
#[derive(Default)]
struct Heard {
    /// Each sign-in's and sign-up's `remember`, in order.
    remember: Vec<Option<bool>>,
    salt: String,
    auth_key: String,
    /// How many times the vault was written.
    puts: usize,
}

fn fake_account(cx: &mut TestAppContext) -> (Arc<Mutex<Heard>>, Arc<AtomicUsize>) {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let logouts = Arc::new(AtomicUsize::new(0));
    let http = FakeHttpClient::create({
        let heard = heard.clone();
        let logouts = logouts.clone();
        move |request| {
            let heard = heard.clone();
            let logouts = logouts.clone();
            async move {
                let path = request.uri().path().to_string();
                let method = request.method().as_str().to_string();
                let mut body = Vec::new();
                request.into_body().read_to_end(&mut body).await?;
                let json: serde_json::Value = if body.is_empty() {
                    serde_json::json!({})
                } else {
                    serde_json::from_slice(&body)?
                };
                let signed_in = serde_json::json!({
                    "user": { "id": "u1", "username": "alice" },
                    "session_id": "s1",
                    "session_token": "token-1",
                    "vault_revision": 0,
                });
                let (status, payload) = match (method.as_str(), path.as_str()) {
                    ("POST", "/api/auth/register") => {
                        let mut heard = heard.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
                        heard.remember.push(json["remember"].as_bool());
                        heard.salt = json["client_salt"].as_str().unwrap_or_default().into();
                        heard.auth_key = json["auth_key"].as_str().unwrap_or_default().into();
                        (StatusCode::CREATED, signed_in)
                    }
                    ("POST", "/api/auth/prelogin") => {
                        let heard = heard.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
                        (
                            StatusCode::OK,
                            serde_json::json!({
                                "client_salt": heard.salt,
                                "kdf_iterations": super::super::crypto::DEFAULT_KDF_ITERATIONS,
                            }),
                        )
                    }
                    ("POST", "/api/auth/login") => {
                        let mut heard = heard.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
                        heard.remember.push(json["remember"].as_bool());
                        (StatusCode::OK, signed_in)
                    }
                    ("POST", "/api/auth/logout") => {
                        logouts.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::OK, serde_json::json!({ "ok": true }))
                    }
                    ("GET", "/api/auth/sessions") => {
                        (StatusCode::OK, serde_json::json!({ "sessions": [] }))
                    }
                    ("GET", "/api/sync/vault") => (
                        StatusCode::OK,
                        serde_json::json!({
                            "revision": 0, "nonce": null, "ciphertext": null, "updated_at": null,
                        }),
                    ),
                    ("PUT", "/api/sync/vault") => {
                        heard.lock().map_err(|_| anyhow::anyhow!("poisoned"))?.puts += 1;
                        (
                            StatusCode::OK,
                            serde_json::json!({ "revision": 1, "updated_at": 1000 }),
                        )
                    }
                    _ => (
                        StatusCode::NOT_FOUND,
                        serde_json::json!({ "error": "not found" }),
                    ),
                };
                Ok(Response::builder()
                    .status(status)
                    .header("Content-Type", "application/json")
                    .body(AsyncBody::from(serde_json::to_vec(&payload)?))?)
            }
        }
    });
    cx.update(|cx| {
        crate::init_for_test(cx);
        crate::user_account_modal::init(cx);
        crate::confirm_dialog::init(cx);
        init_with_client(AccountApi::with_base_url(http, "https://agent.1lc.uz"), cx);
    });
    (heard, logouts)
}

fn store(cx: &mut TestAppContext) -> gpui::Entity<UserAccountStore> {
    cx.read(|cx| UserAccountStore::try_global(cx).expect("the account store"))
}

fn remembered(heard: &Arc<Mutex<Heard>>) -> Vec<Option<bool>> {
    heard.lock().expect("heard").remember.clone()
}

#[gpui::test]
async fn signing_in_tells_the_account_whether_to_remember_it(cx: &mut TestAppContext) {
    let (heard, _) = fake_account(cx);
    let store = store(cx);
    store
        .update(cx, |store, cx| {
            store.register(
                "alice".into(),
                "supersecret123".into(),
                "x".into(),
                true,
                cx,
            )
        })
        .await
        .expect("signing up");
    cx.run_until_parked();
    store.update(cx, |store, cx| store.sign_out(cx));
    store
        .update(cx, |store, cx| {
            store.login("alice".into(), "supersecret123".into(), false, cx)
        })
        .await
        .expect("signing in");
    cx.run_until_parked();
    assert_eq!(remembered(&heard), vec![Some(true), Some(false)]);
}

/// A browser signed in without Remember me may be anyone's: it reads the account and changes
/// nothing of it, while one signed in with it syncs as before.
#[gpui::test]
async fn a_browser_signed_in_without_remember_me_only_reads_the_account(cx: &mut TestAppContext) {
    let (heard, _) = fake_account(cx);
    let store = store(cx);
    let puts = || heard.lock().expect("heard").puts;
    store
        .update(cx, |store, cx| {
            store.register(
                "alice".into(),
                "supersecret123".into(),
                "x".into(),
                false,
                cx,
            )
        })
        .await
        .expect("signing up");
    cx.run_until_parked();
    store.read_with(cx, |store, _| assert!(store.is_read_only()));
    store.update(cx, |store, cx| {
        store.sync_now(cx);
        store.push_now(cx);
        store.schedule_push(cx);
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(5));
    cx.run_until_parked();
    assert_eq!(puts(), 0, "a read-only session never writes the vault");

    store.update(cx, |store, cx| store.sign_out(cx));
    store
        .update(cx, |store, cx| {
            store.login("alice".into(), "supersecret123".into(), true, cx)
        })
        .await
        .expect("signing in");
    cx.run_until_parked();
    store.read_with(cx, |store, _| assert!(!store.is_read_only()));
    assert_eq!(puts(), 1, "remembered, it uploads its setup");
}

/// Types the sign-in form's username and password, as the user does.
fn fill_in_sign_in(cx: &mut VisualTestContext) {
    cx.simulate_input("alice");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("supersecret123");
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("no {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
async fn remember_me_starts_unticked_on_the_web_and_isnt_offered_on_the_desktop(
    cx: &mut TestAppContext,
) {
    let (heard, _) = fake_account(cx);
    let salt = super::super::crypto::random_salt_b64().expect("a salt");
    heard.lock().expect("heard").salt = salt;

    // The desktop app: no box, and it always remembers.
    let (_, desktop) = cx.add_window_view(|window, cx| {
        let modal = cx.new(|cx| UserAccountModal::new(UserAccountModalMode::SignIn, window, cx));
        crate::form_fields::ScopeForTest(modal.into())
    });
    desktop.run_until_parked();
    assert!(desktop.debug_bounds("user-account-remember").is_none());
    fill_in_sign_in(desktop);
    click(desktop, "user-account-submit");
    assert_eq!(remembered(&heard), vec![Some(true)]);
    let store = store(cx);
    store.update(cx, |store, cx| store.sign_out(cx));

    // The web: unticked to start with, so signing in as is remembers nothing.
    let (_, web) = cx.add_window_view(|window, cx| {
        let modal = cx.new(|cx| {
            UserAccountModal::new(UserAccountModalMode::SignIn, window, cx).offering_remember()
        });
        crate::form_fields::ScopeForTest(modal.into())
    });
    web.run_until_parked();
    assert!(web.debug_bounds("user-account-remember").is_some());
    fill_in_sign_in(web);
    click(web, "user-account-submit");
    assert_eq!(remembered(&heard), vec![Some(true), Some(false)]);
    store.update(cx, |store, cx| store.sign_out(cx));

    // Ticked, it does.
    let (_, ticked) = cx.add_window_view(|window, cx| {
        let modal = cx.new(|cx| {
            UserAccountModal::new(UserAccountModalMode::SignIn, window, cx).offering_remember()
        });
        crate::form_fields::ScopeForTest(modal.into())
    });
    ticked.run_until_parked();
    fill_in_sign_in(ticked);
    click(ticked, "user-account-remember");
    click(ticked, "user-account-submit");
    assert_eq!(
        remembered(&heard),
        vec![Some(true), Some(false), Some(true)]
    );
}

#[gpui::test]
async fn signing_out_on_the_web_asks_with_delete_local_data_ticked(cx: &mut TestAppContext) {
    let (_, logouts) = fake_account(cx);
    let store = store(cx);
    store
        .update(cx, |store, cx| {
            store.register(
                "alice".into(),
                "supersecret123".into(),
                "x".into(),
                true,
                cx,
            )
        })
        .await
        .expect("signing up");
    cx.run_until_parked();

    let request = sign_out_confirmation(&store);
    let check = request.check.clone().expect("Delete local data");
    assert_eq!(check.label.as_ref(), "Delete local data");
    assert!(check.ticked.get(), "ticked to start with");

    let (_, dialog) = cx.add_window_view(|window, cx| ConfirmDialog::new(request, window, cx));
    dialog.run_until_parked();
    // Unticking it only signs out, as before.
    click(dialog, "confirm-dialog-check");
    assert!(!check.ticked.get());
    click(dialog, "confirm-dialog-check");
    assert!(check.ticked.get());
    dialog.simulate_keystrokes("enter");
    dialog.run_until_parked();
    store.read_with(cx, |store, _| assert!(!store.is_signed_in()));
    assert_eq!(logouts.load(Ordering::SeqCst), 1);
}

/// A mistake shows under its field before anything is sent, and goes as it's put right; the
/// other way in is a Tab and Enter away, and a server's page never shows as an error.
#[gpui::test]
async fn the_dialog_says_what_to_put_right(cx: &mut TestAppContext) {
    fake_account(cx);
    let (_, cx) = cx.add_window_view(|window, cx| {
        let modal = cx.new(|cx| UserAccountModal::new(UserAccountModalMode::SignIn, window, cx));
        crate::form_fields::ScopeForTest(modal.into())
    });
    cx.run_until_parked();
    cx.simulate_input("alice");
    cx.simulate_keystrokes("enter");
    assert!(
        cx.debug_bounds("user-account-mistake-Password").is_some(),
        "the password is missing"
    );
    // The cursor is in the field to put right.
    cx.simulate_input("s");
    cx.run_until_parked();
    assert!(cx.debug_bounds("user-account-mistake-Password").is_none());

    // The button, then the other way in.
    cx.simulate_keystrokes("tab tab");
    crate::form_fields::press_focused(cx);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert!(
        cx.debug_bounds("user-account-mistake-Invite code")
            .is_some(),
        "it's creating an account now"
    );
}

#[gpui::test]
async fn a_page_in_the_servers_place_isnt_shown(cx: &mut TestAppContext) {
    cx.update(crate::init_for_test);
    let http = FakeHttpClient::create(|_| async {
        Ok(Response::builder()
            .status(StatusCode::BAD_GATEWAY)
            .body(AsyncBody::from("<html>502 Bad Gateway</html>".to_string()))?)
    });
    let api = AccountApi::with_base_url(http, "https://agent.1lc.uz");
    let error = api.prelogin("alice").await.expect_err("the server is down");
    let told = format!("{error:#}");
    assert!(told.contains("isn't working right now"), "{told}");
    assert!(!told.contains("html"), "{told}");
}
