use std::sync::{Arc, Mutex};

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use http_client::{AsyncBody, FakeHttpClient, Response, StatusCode};

use super::*;
use crate::form_fields::{ScopeForTest, press_focused};
use crate::user_account::fake::FakeAccount;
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
    let mut modal = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        let opened = cx.new(|cx| UserAccountModal::new(mode, window, cx));
        modal = Some(opened.clone());
        ScopeForTest(opened.into())
    });
    cx.run_until_parked();
    (modal.expect("the dialog"), cx)
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

/// What's wrong is said under its field, which takes the keys, until something is typed; the
/// eye shows the password beside it; and Tab goes past the eyes and the button to the way to
/// sign in, which Enter presses.
#[gpui::test]
fn the_form_says_whats_wrong_by_its_field_and_works_from_the_keyboard(cx: &mut TestAppContext) {
    fake_account(200_000, cx);
    let (modal, cx) = open(UserAccountModalMode::CreateAccount, cx);
    let wrong = |cx: &mut VisualTestContext| {
        modal.read_with(cx, |modal, _| {
            modal.mistake.as_ref().and_then(|mistake| mistake.field)
        })
    };
    let has_keys = |field: Field, cx: &mut VisualTestContext| {
        modal.update_in(cx, |modal, window, cx| {
            modal.input(field).focus_handle(cx).is_focused(window)
        })
    };
    cx.simulate_input("invite");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("al");
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert_eq!(wrong(cx), Some(Field::Username));
    assert!(has_keys(Field::Username, cx));
    assert!(cx.debug_bounds("user-account-mistake-Username").is_some());
    cx.simulate_input("ice");
    cx.run_until_parked();
    assert_eq!(wrong(cx), None);
    assert!(cx.debug_bounds("user-account-mistake-Username").is_none());

    cx.simulate_keystrokes("tab");
    cx.simulate_input("supersecret");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("supersecre");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(wrong(cx), Some(Field::ConfirmPassword));
    let masked = |cx: &mut VisualTestContext| {
        modal.read_with(cx, |modal, cx| {
            [&modal.password_input, &modal.confirm_password_input]
                .map(|input| input.read(cx).is_masked())
        })
    };
    assert_eq!(masked(cx), [true, true]);
    click("user-account-show-Password", cx);
    assert_eq!(masked(cx), [false, true]);
    click("user-account-show-Confirm password", cx);
    assert_eq!(masked(cx), [false, false]);

    cx.simulate_keystrokes("tab tab");
    press_focused(cx);
    modal.read_with(cx, |modal, _| {
        assert_eq!(modal.mode, UserAccountModalMode::SignIn)
    });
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
            modal.read_with(cx, |modal, _| modal.mistake.is_some()),
            "{rounds}"
        );
    }
}

/// A mistyped current password is called that. Once the new one is on its way the dialog stays,
/// as the server may have taken it, and with the dialog gone all the same, the key that opens
/// the vault from then on is kept here: it went with the dialog, and nothing synced any more.
#[gpui::test]
async fn a_new_password_is_kept_here_though_its_dialog_goes(cx: &mut TestAppContext) {
    let account = FakeAccount::default();
    let store = account.device(cx);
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
                (Field::CurrentPassword, current),
                (Field::Password, "second password"),
                (Field::ConfirmPassword, "second password"),
            ] {
                let input = modal.input(field).clone();
                input.update(cx, |input, cx| input.set_text(text, cx));
            }
            modal.confirm(&menu::Confirm, window, cx);
        });
        cx.run_until_parked();
    };
    change("frist password", cx);
    let error = modal.read_with(cx, |modal, _| {
        modal
            .mistake
            .as_ref()
            .map(|mistake| mistake.text.to_string())
    });
    assert_eq!(error.as_deref(), Some("Current password is incorrect."));

    let (answer, holds) = futures::channel::oneshot::channel();
    account.lock().holds_password = Some(holds);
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
    account.lock().revision += 1;
    store.update(cx, |store, cx| store.sync_now(cx));
    cx.run_until_parked();
    let status = store.read_with(cx, |store, _| store.status().clone());
    assert!(
        matches!(status, crate::user_account::SyncStatus::Synced { .. }),
        "{status:?}"
    );
}

/// A mistake is said in plain words under the field it's about, and what isn't the user's
/// under the button.
#[test]
fn what_the_server_says_goes_to_its_field() {
    let told = |status: u16, message: &str, mode| {
        let error = anyhow::Error::new(ApiError {
            status: StatusCode::from_u16(status).expect("a status"),
            message: message.into(),
        });
        let mistake = Mistake::of(&error, mode);
        (mistake.field, mistake.text.to_string())
    };
    use UserAccountModalMode::*;
    assert_eq!(
        told(401, "Invalid username or password.", SignIn),
        (
            Some(Field::Password),
            "Wrong username or password.".to_string()
        )
    );
    assert_eq!(
        told(400, "Enter a valid username.", SignIn).0,
        Some(Field::Username)
    );
    let refused = Mistake::of(&WrongVaultKey.into(), ChangePassword);
    assert_eq!(refused.field, Some(Field::CurrentPassword));
    assert_eq!(
        told(409, "That username is already taken.", CreateAccount).0,
        Some(Field::Username)
    );
    assert_eq!(
        told(403, "Invalid or expired invite code.", CreateAccount).0,
        Some(Field::InviteCode)
    );
    assert_eq!(
        told(401, "Current password is incorrect.", ChangePassword).0,
        Some(Field::CurrentPassword)
    );
    // A session that ended isn't a wrong password.
    assert_eq!(
        told(401, "Session expired or signed out.", ChangePassword).0,
        None
    );
    assert_eq!(told(429, "Too many sign-in attempts.", SignIn).0, None);
}

/// The first sync's question counts machines only where there are any: with none on either side
/// it's asked for the settings.
#[test]
fn the_first_sync_says_what_differs() {
    let says = |local_machines, cloud_machines| {
        setups_differ(&PendingFirstSync {
            local_machines,
            cloud_machines,
        })
    };
    assert_eq!(
        says(0, 0),
        "This device and your account have different settings."
    );
    assert_eq!(
        says(0, 1),
        "This device has no machines, and your account has 1 machine."
    );
}
