//! Remember me and Delete local data (the user's decision of December 16, 2026): what signing
//! in asks the account for, and the sign-in form's and the sign-out dialog's boxes. Where the browser keeps what it writes is `browser_data`'s tests.

use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext};

use crate::confirm_dialog::ConfirmDialog;
use crate::user_account::fake::FakeAccount;
use crate::user_account::sign_out_confirmation;
use crate::user_account_modal::{UserAccountModal, UserAccountModalMode};

#[gpui::test]
async fn signing_in_tells_the_account_whether_to_remember_it(cx: &mut TestAppContext) {
    let account = FakeAccount::default();
    let store = account.device(cx);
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
    assert_eq!(account.lock().remember, [Some(true), Some(false)]);
}

/// A browser signed in without Remember me may be anyone's: it reads the account and changes
/// nothing of it, while one signed in with it syncs as before.
#[gpui::test]
async fn a_browser_signed_in_without_remember_me_only_reads_the_account(cx: &mut TestAppContext) {
    let account = FakeAccount::default();
    let store = account.device(cx);
    let puts = || account.lock().vault_writes;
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
    let account = FakeAccount::default();
    let store = account.device(cx);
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
    store.update(cx, |store, cx| store.sign_out(cx));
    let remembered = || account.lock().remember[1..].to_vec();

    // The desktop app: no box, and it always remembers.
    let (_, desktop) = cx.add_window_view(|window, cx| {
        let modal = cx.new(|cx| UserAccountModal::new(UserAccountModalMode::SignIn, window, cx));
        crate::form_fields::ScopeForTest(modal.into())
    });
    desktop.run_until_parked();
    assert!(desktop.debug_bounds("user-account-remember").is_none());
    fill_in_sign_in(desktop);
    click(desktop, "user-account-submit");
    assert_eq!(remembered(), vec![Some(true)]);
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
    assert_eq!(remembered(), vec![Some(true), Some(false)]);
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
    assert_eq!(remembered(), vec![Some(true), Some(false), Some(true)]);
}

#[gpui::test]
async fn signing_out_on_the_web_asks_with_delete_local_data_ticked(cx: &mut TestAppContext) {
    let account = FakeAccount::default();
    let store = account.device(cx);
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
    assert_eq!(account.lock().logouts, 1);
}

/// A mistake shows under its field before anything is sent, and goes as it's put right; the
/// other way in is a Tab and Enter away.
#[gpui::test]
async fn the_dialog_says_what_to_put_right(cx: &mut TestAppContext) {
    FakeAccount::default().device(cx);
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
