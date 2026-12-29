use std::sync::{Arc, Mutex};

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use http_client::{AsyncBody, FakeHttpClient, HttpClient, Response, StatusCode};

use super::*;
use crate::user_account::{AccountApi, init_with_client};

/// An account server that answers every request with `rounds` for deriving the password's
/// keys, and the paths it was asked.
fn fake_account(rounds: u32, cx: &mut TestAppContext) -> Arc<Mutex<Vec<String>>> {
    let asked = Arc::<Mutex<Vec<String>>>::default();
    let http = FakeHttpClient::create({
        let asked = asked.clone();
        move |request| {
            let path = request.uri().path().to_string();
            asked.lock().expect("the paths asked").push(path);
            async move {
                Response::builder()
                    .status(StatusCode::OK)
                    .body(AsyncBody::from(
                        serde_json::json!({
                            "client_salt": "AAAAAAAAAAAAAAAAAAAAAA==",
                            "kdf_iterations": rounds,
                        })
                        .to_string(),
                    ))
                    .map_err(anyhow::Error::from)
            }
        }
    });
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        init_with_client(AccountApi::new(http), cx);
    });
    asked
}

fn open(
    mode: UserAccountModalMode,
    cx: &mut TestAppContext,
) -> (Entity<UserAccountModal>, &mut VisualTestContext) {
    let (modal, cx) = cx.add_window_view(|window, cx| UserAccountModal::new(mode, window, cx));
    cx.run_until_parked();
    (modal, cx)
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

/// What's wrong is said under its field, which takes the keys, until something is typed; the
/// eye shows a new password's two fields; and Tab goes past them to the buttons, where Enter
/// presses the one it's on.
#[gpui::test]
fn the_form_says_whats_wrong_by_its_field_and_works_from_the_keyboard(cx: &mut TestAppContext) {
    fake_account(200_000, cx);
    let (modal, cx) = open(UserAccountModalMode::CreateAccount, cx);
    let wrong = |cx: &mut VisualTestContext| {
        modal.read_with(cx, |modal, _| {
            modal.error.as_ref().and_then(|error| error.field)
        })
    };
    let has_keys = |field: AccountField, cx: &mut VisualTestContext| {
        modal.update_in(cx, |modal, window, cx| {
            modal.input(field).focus_handle(cx).is_focused(window)
        })
    };
    cx.simulate_input("invite");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("al");
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert_eq!(wrong(cx), Some(AccountField::Username));
    assert!(has_keys(AccountField::Username, cx));
    assert!(cx.debug_bounds("user-account-field-error").is_some());
    cx.simulate_input("ice");
    cx.run_until_parked();
    assert_eq!(wrong(cx), None);
    assert!(cx.debug_bounds("user-account-field-error").is_none());

    cx.simulate_keystrokes("tab");
    cx.simulate_input("supersecret");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("supersecre");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(wrong(cx), Some(AccountField::ConfirmPassword));
    let masked = |cx: &mut VisualTestContext| {
        modal.read_with(cx, |modal, cx| {
            [&modal.password_input, &modal.confirm_password_input]
                .map(|input| input.read(cx).is_masked())
        })
    };
    assert_eq!(masked(cx), [true, true]);
    click("user-account-reveal", cx);
    assert_eq!(masked(cx), [false, false]);

    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&modal, move |_, _: &DismissEvent, _| closed.set(true))
            .detach();
    });
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert!(closed.get(), "Tab went from the last field to Cancel");
}

/// An account server that asks for the password to be protected with almost nothing, or with
/// enough to hang the app, hears nothing of it.
#[gpui::test]
fn a_password_isnt_sent_with_too_little_or_too_much_protection(cx: &mut TestAppContext) {
    for rounds in [1, 99_999, 1_000_001] {
        let asked = fake_account(rounds, cx);
        let (modal, cx) = open(UserAccountModalMode::SignIn, cx);
        cx.simulate_input("alice");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("supersecret");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(
            *asked.lock().expect("the paths asked"),
            ["/api/auth/prelogin"],
            "{rounds}"
        );
        assert!(
            modal.read_with(cx, |modal, _| modal.error.is_some()),
            "{rounds}"
        );
    }
}

/// The account server's side of a password: what it was last given, and the vault under it.
#[derive(Default)]
pub(crate) struct Kept {
    client_salt: String,
    kdf_iterations: u64,
    pub(crate) revision: u64,
    nonce: String,
    ciphertext: String,
    /// Holds the answer to a new password until it's dropped.
    holds_password: Option<futures::channel::oneshot::Receiver<()>>,
}

/// An account server with one account, which keeps what it's given.
pub(crate) fn keeping_server() -> (Arc<Mutex<Kept>>, Arc<dyn HttpClient>) {
    use futures::AsyncReadExt as _;

    let kept = Arc::<Mutex<Kept>>::default();
    let http = FakeHttpClient::create({
        let kept = kept.clone();
        move |request| {
            let kept = kept.clone();
            async move {
                let asks = format!("{} {}", request.method(), request.uri().path());
                let mut body = Vec::new();
                request.into_body().read_to_end(&mut body).await?;
                let sent: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
                let text =
                    |value: &serde_json::Value| value.as_str().unwrap_or_default().to_string();
                let held = (asks == "POST /api/auth/password")
                    .then(|| kept.lock().expect("the account").holds_password.take())
                    .flatten();
                let answer = {
                    let mut kept = kept.lock().expect("the account");
                    match asks.as_str() {
                        "POST /api/auth/register" => {
                            kept.client_salt = text(&sent["client_salt"]);
                            kept.kdf_iterations = sent["kdf_iterations"].as_u64().unwrap_or(0);
                            serde_json::json!({
                                "user": {"id": "u1", "username": "alice"},
                                "session_id": "s1",
                                "session_token": "token",
                                "vault_revision": 0,
                            })
                        }
                        "POST /api/auth/prelogin" => serde_json::json!({
                            "client_salt": kept.client_salt,
                            "kdf_iterations": kept.kdf_iterations,
                        }),
                        "GET /api/auth/sessions" => serde_json::json!({"sessions": []}),
                        "GET /api/sync/vault" => serde_json::json!({
                            "revision": kept.revision,
                            "nonce": kept.nonce,
                            "ciphertext": kept.ciphertext,
                            "updated_at": 1000,
                        }),
                        "PUT /api/sync/vault" => {
                            kept.revision += 1;
                            kept.nonce = text(&sent["nonce"]);
                            kept.ciphertext = text(&sent["ciphertext"]);
                            serde_json::json!({"revision": kept.revision, "updated_at": 1000})
                        }
                        "POST /api/auth/password" => {
                            kept.client_salt = text(&sent["new_client_salt"]);
                            kept.revision += 1;
                            kept.nonce = text(&sent["vault"]["nonce"]);
                            kept.ciphertext = text(&sent["vault"]["ciphertext"]);
                            serde_json::json!({"vault_revision": kept.revision})
                        }
                        asks => anyhow::bail!("asked for {asks}"),
                    }
                };
                if let Some(held) = held {
                    held.await.ok();
                }
                Ok(Response::builder()
                    .status(StatusCode::OK)
                    .body(AsyncBody::from(answer.to_string()))?)
            }
        }
    });
    (kept, http)
}

fn keeping_account(cx: &mut TestAppContext) -> Arc<Mutex<Kept>> {
    let (kept, http) = keeping_server();
    cx.update(|cx| {
        crate::init_for_test(cx);
        super::init(cx);
        init_with_client(AccountApi::new(http), cx);
    });
    kept
}

/// A mistyped current password is called that. Once the new one is on its way the dialog stays,
/// as the server may have taken it, and with the dialog gone all the same, the key that opens
/// the vault from then on is kept here: it went with the dialog, and nothing synced any more.
#[gpui::test]
async fn a_new_password_is_kept_here_though_its_dialog_goes(cx: &mut TestAppContext) {
    let kept = keeping_account(cx);
    let store = cx
        .read(UserAccountStore::try_global)
        .expect("the account store");
    store
        .update(cx, |store, cx| {
            store.register(
                "alice".into(),
                "first password".into(),
                "invite".into(),
                true,
                cx,
            )
        })
        .await
        .expect("an account");
    cx.run_until_parked();
    let cx = cx.add_empty_window();
    let modal = cx.update(|window, cx| {
        cx.new(|cx| UserAccountModal::new(UserAccountModalMode::ChangePassword, window, cx))
    });
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    cx.update(|_, cx| {
        let closed = closed.clone();
        cx.subscribe(&modal, move |_, _: &DismissEvent, _| closed.set(true))
            .detach();
    });
    let change = |current: &'static str, cx: &mut VisualTestContext| {
        modal.update_in(cx, |modal, window, cx| {
            for (field, text) in [
                (AccountField::CurrentPassword, current),
                (AccountField::Password, "second password"),
                (AccountField::ConfirmPassword, "second password"),
            ] {
                let input = modal.input(field).clone();
                input.update(cx, |input, cx| input.set_text(text, cx));
            }
            modal.submit(window, cx);
        });
        cx.run_until_parked();
    };
    change("frist password", cx);
    let error = modal.read_with(cx, |modal, _| {
        modal.error.as_ref().map(|error| error.message.to_string())
    });
    assert_eq!(error.as_deref(), Some("Current password is incorrect."));

    let (answer, holds) = futures::channel::oneshot::channel();
    kept.lock().expect("the account").holds_password = Some(holds);
    change("first password", cx);
    modal.update(cx, |modal, cx| modal.dismiss(cx));
    cx.run_until_parked();
    assert!(!closed.get(), "it may be the account's password already");

    drop(modal);
    // It's let go of as the app next does something.
    cx.update(|_, _| {});
    cx.run_until_parked();
    drop(answer);
    cx.run_until_parked();
    // A change from another device, encrypted with the new password's key.
    kept.lock().expect("the account").revision += 1;
    store.update(cx, |store, cx| store.sync_now(cx));
    cx.run_until_parked();
    let status = store.read_with(cx, |store, _| store.status().clone());
    assert!(
        matches!(status, crate::user_account::SyncStatus::Synced { .. }),
        "{status:?}"
    );
}
