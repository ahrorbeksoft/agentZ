//! Add a secret's behavior: the name a key's shape fills in, the problems a name has, and a
//! value that goes once and stays nowhere in the dialog.

use std::cell::RefCell;
use std::rc::Rc;

use agentz_protocol::thread::SECRET_NOT_STORED;
use gpui::{TestAppContext, VisualTestContext};

use super::*;

const FILE: &str = "/data/secrets/files/0123456789abcdef0123456789abcdef";

fn github_token() -> String {
    format!("ghp_{}", &"aB3cDE9fGh".repeat(4)[..36])
}

struct Opened<'a> {
    dialog: Entity<AddSecretDialog>,
    saved: Rc<RefCell<Vec<String>>>,
    added: Rc<RefCell<Vec<(String, PathBuf)>>>,
    dismissed: Rc<RefCell<usize>>,
    cx: &'a mut VisualTestContext,
}

fn open<'a>(
    taken: &[&str],
    answer: Result<PathBuf, &'static str>,
    cx: &'a mut TestAppContext,
) -> Opened<'a> {
    cx.update(crate::init_for_test);
    let saved: Rc<RefCell<Vec<String>>> = Rc::default();
    let save: SaveSecret = {
        let saved = saved.clone();
        Box::new(move |value, _| {
            saved.borrow_mut().push(value.expose().to_string());
            Task::ready(answer.clone())
        })
    };
    let taken = taken.iter().map(|name| name.to_string()).collect();
    let (dialog, cx) = cx.add_window_view(|_, cx| AddSecretDialog::new(taken, save, cx));
    let added: Rc<RefCell<Vec<(String, PathBuf)>>> = Rc::default();
    let dismissed: Rc<RefCell<usize>> = Rc::default();
    cx.update(|window, cx| {
        let added = added.clone();
        cx.subscribe(&dialog, move |_, event: &SecretAdded, _| {
            added
                .borrow_mut()
                .push((event.name.clone(), event.path.clone()))
        })
        .detach();
        let dismissed = dismissed.clone();
        cx.subscribe(&dialog, move |_, _: &DismissEvent, _| {
            *dismissed.borrow_mut() += 1
        })
        .detach();
        window.focus(&dialog.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    Opened {
        dialog,
        saved,
        added,
        dismissed,
        cx,
    }
}

fn set(input: impl Fn(&AddSecretDialog) -> Entity<TextInput>, opened: &mut Opened, text: &str) {
    let input = opened
        .dialog
        .read_with(opened.cx, |dialog, _| input(dialog));
    input.update(opened.cx, |input, cx| input.set_text(text.to_string(), cx));
    opened.cx.run_until_parked();
}

fn text(input: impl Fn(&AddSecretDialog) -> Entity<TextInput>, opened: &mut Opened) -> String {
    opened.dialog.read_with(opened.cx, |dialog, cx| {
        input(dialog).read(cx).text().to_string()
    })
}

/// A pasted key names itself; Enter sends its value once, with no field left holding it,
/// and the dialog closes with the secret's name and file.
#[gpui::test]
fn a_key_names_itself_and_goes_once(cx: &mut TestAppContext) {
    let mut opened = open(&[], Ok(PathBuf::from(FILE)), cx);
    assert!(opened.cx.debug_bounds("add-secret-dialog").is_some());
    let token = github_token();
    set(
        |dialog| dialog.value.clone(),
        &mut opened,
        &format!(" {token}\n"),
    );
    assert_eq!(
        text(|dialog| dialog.name.clone(), &mut opened),
        "GITHUB_TOKEN"
    );
    // The value shows only once Show is pressed.
    assert!(
        opened
            .dialog
            .read_with(opened.cx, |dialog, cx| dialog.value.read(cx).is_masked())
    );

    opened.cx.simulate_keystrokes("enter");
    opened.cx.run_until_parked();
    assert_eq!(*opened.saved.borrow(), vec![token]);
    assert_eq!(
        *opened.added.borrow(),
        vec![("GITHUB_TOKEN".to_string(), PathBuf::from(FILE))]
    );
    assert_eq!(*opened.dismissed.borrow(), 1);
    assert_eq!(text(|dialog| dialog.value.clone(), &mut opened), "");
}

/// Tab goes from the value over its Show button to its name, and Shift-Tab back, so a name
/// typed after it never joins the secret.
#[gpui::test]
fn tab_goes_between_the_value_and_its_name(cx: &mut TestAppContext) {
    let mut opened = open(&[], Ok(PathBuf::from(FILE)), cx);
    opened.cx.update(|window, cx| {
        let dialog = opened.dialog.clone().into();
        window.replace_root(cx, |_, _| crate::form_fields::ScopeForTest(dialog));
    });
    opened.cx.run_until_parked();
    opened.cx.simulate_input("hunter2");
    opened.cx.simulate_keystrokes("tab");
    opened.cx.simulate_input("lost");
    opened.cx.simulate_keystrokes("tab");
    opened.cx.simulate_input("NAME");
    assert_eq!(text(|dialog| dialog.value.clone(), &mut opened), "hunter2");
    assert_eq!(text(|dialog| dialog.name.clone(), &mut opened), "NAME");
    opened.cx.simulate_keystrokes("shift-tab shift-tab");
    opened.cx.simulate_input("!");
    assert_eq!(text(|dialog| dialog.value.clone(), &mut opened), "hunter2!");
    assert_eq!(text(|dialog| dialog.name.clone(), &mut opened), "NAME");
}

/// A name the user typed stays as the value changes; one already in the message, or one
/// that isn't a variable's name, says so and can't be added.
#[gpui::test]
fn a_name_is_the_users_and_must_be_free(cx: &mut TestAppContext) {
    let mut opened = open(&["GITHUB_TOKEN"], Ok(PathBuf::from(FILE)), cx);
    set(|dialog| dialog.value.clone(), &mut opened, "hunter2");
    assert_eq!(text(|dialog| dialog.name.clone(), &mut opened), "");
    // No name yet: Enter adds nothing.
    opened.cx.simulate_keystrokes("enter");
    opened.cx.run_until_parked();
    assert!(opened.saved.borrow().is_empty());

    set(|dialog| dialog.value.clone(), &mut opened, &github_token());
    assert_eq!(
        text(|dialog| dialog.name.clone(), &mut opened),
        "GITHUB_TOKEN"
    );
    assert!(opened.cx.debug_bounds("add-secret-name-problem").is_some());
    opened.cx.simulate_keystrokes("enter");
    opened.cx.run_until_parked();
    assert!(opened.saved.borrow().is_empty(), "the name is taken");

    set(|dialog| dialog.name.clone(), &mut opened, "my token");
    assert!(opened.cx.debug_bounds("add-secret-name-problem").is_some());
    set(|dialog| dialog.name.clone(), &mut opened, "DEPLOY_TOKEN");
    assert!(opened.cx.debug_bounds("add-secret-name-problem").is_none());
    set(|dialog| dialog.value.clone(), &mut opened, "other-value");
    assert_eq!(
        text(|dialog| dialog.name.clone(), &mut opened),
        "DEPLOY_TOKEN"
    );
    let add = opened
        .cx
        .debug_bounds("add-secret-add")
        .expect("Add to Message");
    opened
        .cx
        .simulate_click(add.center(), gpui::Modifiers::none());
    opened.cx.run_until_parked();
    assert_eq!(*opened.saved.borrow(), vec!["other-value".to_string()]);
}

/// Spaces around a pasted name aren't part of it (t3code's 474b1d775), and a name of only
/// spaces is none.
#[gpui::test]
fn spaces_around_a_name_are_dropped(cx: &mut TestAppContext) {
    let mut opened = open(&["GITHUB_TOKEN"], Ok(PathBuf::from(FILE)), cx);
    set(|dialog| dialog.value.clone(), &mut opened, "hunter2");
    set(|dialog| dialog.name.clone(), &mut opened, "  ");
    assert!(opened.cx.debug_bounds("add-secret-name-problem").is_none());
    opened.cx.simulate_keystrokes("enter");
    opened.cx.run_until_parked();
    assert!(opened.saved.borrow().is_empty());

    set(|dialog| dialog.name.clone(), &mut opened, " GITHUB_TOKEN ");
    assert!(opened.cx.debug_bounds("add-secret-name-problem").is_some());
    set(|dialog| dialog.name.clone(), &mut opened, " DEPLOY_TOKEN ");
    assert!(opened.cx.debug_bounds("add-secret-name-problem").is_none());
    opened.cx.simulate_keystrokes("enter");
    opened.cx.run_until_parked();
    assert_eq!(
        *opened.added.borrow(),
        vec![("DEPLOY_TOKEN".to_string(), PathBuf::from(FILE))]
    );
}

/// A save that fails says the server's known words and keeps the dialog, its value gone.
#[gpui::test]
fn a_failed_save_says_so(cx: &mut TestAppContext) {
    let mut opened = open(&[], Err(SECRET_NOT_STORED), cx);
    set(|dialog| dialog.value.clone(), &mut opened, "hunter2");
    set(|dialog| dialog.name.clone(), &mut opened, "PASSWORD");
    opened.cx.simulate_keystrokes("enter");
    opened.cx.run_until_parked();
    assert!(opened.cx.debug_bounds("add-secret-error").is_some());
    assert_eq!(*opened.dismissed.borrow(), 0);
    assert!(opened.added.borrow().is_empty());
    assert_eq!(text(|dialog| dialog.value.clone(), &mut opened), "");
}

/// In a phone's sheet its boxes are a touch tall, as every dialog's there, with Show in the
/// value's.
#[gpui::test]
fn its_boxes_are_a_touch_tall_on_a_phone(cx: &mut TestAppContext) {
    let opened = open(&[], Ok(PathBuf::from(FILE)), cx);
    let cx = opened.cx;
    cx.simulate_window_resize(
        cx.window_handle(),
        gpui::size(gpui::px(390.), gpui::px(844.)),
    );
    cx.run_until_parked();
    let mut bounds = |selector| cx.debug_bounds(selector).expect("drawn");
    let value = bounds("add-secret-value");
    let touch = crate::responsive::TOUCH_TARGET_MIN;
    assert_eq!(
        (value.size.height, bounds("add-secret-name").size.height),
        (touch, touch)
    );
    let reveal = bounds("add-secret-reveal");
    assert!(value.contains(&reveal.origin) && value.contains(&reveal.bottom_right()));
}

#[test]
fn a_secrets_link_draws_as_its_chip() {
    let uri = agentz_protocol::secret_uri("OPENAI_API_KEY", std::path::Path::new(FILE));
    let chip = secret_chip(&uri).expect("a chip");
    assert_eq!(chip.label.as_ref(), "OPENAI_API_KEY");
    assert_eq!(chip.copy_text.as_ref(), "@OPENAI_API_KEY");
    assert!(secret_chip("https://example.com").is_none());
}
