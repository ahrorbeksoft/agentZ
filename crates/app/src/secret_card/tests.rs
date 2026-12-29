//! Tests of the secret card on its own (design/secrets, section 11's app tests); its place in
//! the conversation is `agent_view::tests::secret_requests`'.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::SystemTime;

use agentz_protocol::thread::{
    SECRET_NOT_STORED, SecretAnswer, SecretField, SecretRequest, SecretStatus,
};
use gpui::{Entity, Task, TestAppContext, VisualTestContext};

use super::{SecretCard, SendSecretAnswer};

pub(crate) fn secret_request(id: u64, fields: Vec<SecretField>) -> SecretRequest {
    SecretRequest {
        id,
        tool_call_id: None,
        label: "GitHub token".into(),
        reason: "Make one at https://github.com/settings/tokens to push the release.".into(),
        url: None,
        placeholder: None,
        fields,
        status: SecretStatus::Pending,
        asked_at: SystemTime::UNIX_EPOCH,
        answered_at: None,
        files: Vec::new(),
        setting: None,
    }
}

type Answers = Rc<RefCell<Vec<(u64, SecretAnswer)>>>;

/// The card in a window of its own, answering with `result` and noting each answer.
fn open_card<'a>(
    request: SecretRequest,
    result: Result<(), &'static str>,
    cx: &'a mut TestAppContext,
) -> (Entity<SecretCard>, Answers, &'a mut VisualTestContext) {
    cx.update(crate::init_for_test);
    let answers: Answers = Rc::default();
    let send: SendSecretAnswer = {
        let answers = answers.clone();
        Rc::new(move |id, answer, _| {
            answers.borrow_mut().push((id, answer));
            Task::ready(result)
        })
    };
    let (card, cx) = cx.add_window_view(|_, cx| SecretCard::new(request, send, cx));
    cx.run_until_parked();
    (card, answers, cx)
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn typed(card: &Entity<SecretCard>, position: usize, cx: &mut VisualTestContext) -> String {
    card.read_with(cx, |card, cx| {
        card.inputs()[position].read(cx).text().to_string()
    })
}

fn is_masked(card: &Entity<SecretCard>, position: usize, cx: &mut VisualTestContext) -> bool {
    card.read_with(cx, |card, cx| card.inputs()[position].read(cx).is_masked())
}

/// One value: its field is masked, with the eye to show it and hide it again; the page in
/// the reason is the Open button with its address under it; Save waits for text, then sends
/// the value once and leaves a new, empty field.
#[gpui::test]
fn a_card_masks_its_value_and_saves_it(cx: &mut TestAppContext) {
    let (card, answers, cx) = open_card(secret_request(1, Vec::new()), Ok(()), cx);
    assert!(cx.debug_bounds("secret-card-1").is_some());
    assert!(cx.debug_bounds("secret-open-1").is_some());
    assert!(cx.debug_bounds("secret-address-1").is_some());
    assert!(is_masked(&card, 0, cx));

    click("secret-reveal-1-0", cx);
    assert!(!is_masked(&card, 0, cx), "the eye shows it");
    click("secret-reveal-1-0", cx);
    assert!(is_masked(&card, 0, cx), "and hides it again");

    click("secret-save-1", cx);
    assert!(answers.borrow().is_empty(), "nothing to save yet");

    click("secret-field-1-0", cx);
    cx.simulate_input("ghp_secret ");
    let typed_into = card.read_with(cx, |card, _| card.inputs()[0].clone());
    click("secret-save-1", cx);
    let answers = answers.borrow();
    let [(1, SecretAnswer::Save { values })] = answers.as_slice() else {
        panic!("one save: {answers:?}");
    };
    assert_eq!(
        values.get("").map(|value| value.expose()),
        Some("ghp_secret")
    );
    assert_eq!(typed(&card, 0, cx), "", "the field is emptied at once");
    assert!(is_masked(&card, 0, cx));
    let replaced = card.read_with(cx, |card, _| card.inputs()[0] != typed_into);
    assert!(replaced, "the typed field, with its undo, is gone");
}

/// A private key pasted in arrives whole, its last line break too, without the blanks around
/// it; a one-line value still loses the line break that copying brings.
#[gpui::test]
fn a_key_of_several_lines_is_saved_whole(cx: &mut TestAppContext) {
    let key = "-----BEGIN KEY-----\nabc\ndef\n-----END KEY-----\n";
    let (_, answers, cx) = open_card(secret_request(5, Vec::new()), Ok(()), cx);
    for pasted in [format!("\n  {key}\n"), "ghp_secret\n".to_string()] {
        click("secret-field-5-0", cx);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(pasted));
        cx.simulate_keystrokes("secondary-v enter");
        cx.run_until_parked();
    }
    let saved: Vec<String> = answers
        .borrow()
        .iter()
        .filter_map(|(_, answer)| match answer {
            SecretAnswer::Save { values } => Some(values.get("")?.expose().to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(saved, [key, "ghp_secret"]);
}

/// Decline sends Decline.
#[gpui::test]
fn decline_sends_decline(cx: &mut TestAppContext) {
    let (_, answers, cx) = open_card(secret_request(2, Vec::new()), Ok(()), cx);
    click("secret-decline-2", cx);
    assert!(matches!(
        answers.borrow().as_slice(),
        [(2, SecretAnswer::Decline)]
    ));
}

/// Several values: a field each, the one that isn't secret plain, and Save Securely in the
/// footer, enabled once every field has text, sending each by its name.
#[gpui::test]
fn several_values_save_together(cx: &mut TestAppContext) {
    let fields = vec![
        SecretField {
            name: "email".into(),
            label: "Email".into(),
            placeholder: None,
            secret: false,
        },
        SecretField {
            name: "password".into(),
            label: "Password".into(),
            placeholder: None,
            secret: true,
        },
    ];
    let (card, answers, cx) = open_card(secret_request(3, fields), Ok(()), cx);
    assert!(!is_masked(&card, 0, cx));
    assert!(cx.debug_bounds("secret-reveal-3-0").is_none());
    assert!(is_masked(&card, 1, cx));
    assert!(cx.debug_bounds("secret-reveal-3-1").is_some());

    click("secret-field-3-0", cx);
    cx.simulate_input("me@example.com");
    click("secret-save-3", cx);
    assert!(answers.borrow().is_empty(), "the password is still empty");
    click("secret-field-3-1", cx);
    cx.simulate_input("hunter2");
    click("secret-save-3", cx);
    let answers = answers.borrow();
    let [(3, SecretAnswer::Save { values })] = answers.as_slice() else {
        panic!("one save: {answers:?}");
    };
    let value = |name: &str| values.get(name).map(|value| value.expose().to_string());
    assert_eq!(value("email").as_deref(), Some("me@example.com"));
    assert_eq!(value("password").as_deref(), Some("hunter2"));
}

/// A failed answer shows the server's known message and puts back what was typed, still
/// masked, to be sent again.
#[gpui::test]
fn a_failed_answer_says_why_and_puts_back_what_was_typed(cx: &mut TestAppContext) {
    let (card, _, cx) = open_card(secret_request(4, Vec::new()), Err(SECRET_NOT_STORED), cx);
    click("secret-field-4-0", cx);
    cx.simulate_input("ghp_secret");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-error-4").is_some());
    assert_eq!(
        card.read_with(cx, |card, _| card.error()),
        Some(SECRET_NOT_STORED)
    );
    assert_eq!(typed(&card, 0, cx), "ghp_secret");
    assert!(is_masked(&card, 0, cx));
}
