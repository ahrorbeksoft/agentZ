//! Adding a secret to a message (`design/upstream-features`, topic 5 A): the paperclip's
//! Secret… and `/secret` open Add a secret, and what it saved goes in as a key chip that
//! sends the secret's name and file, never its value.

use std::cell::RefCell;
use std::path::PathBuf;

use crate::message_secret::AddSecretDialog;

use super::*;

const FILE: &str = "/data/secrets/files/0123456789abcdef0123456789abcdef";

/// The Add a secret dialogs the view asks the shell to open.
fn watch_dialogs(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<Vec<Entity<AddSecretDialog>>>> {
    let opened: Rc<RefCell<Vec<Entity<AddSecretDialog>>>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenAddSecret(dialog) = event {
                opened.borrow_mut().push(dialog.clone());
            }
        })
        .detach();
    });
    opened
}

/// Secret… opens the dialog; the secret it saves goes in at the cursor as its chip, and the
/// message sends its name and file. `/secret` opens it too, and the name in the message is
/// taken.
#[gpui::test]
fn a_secret_goes_in_as_its_chip(cx: &mut TestAppContext) {
    let (view, cx) = open(2, false, cx);
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        client.answer_for_test(|request| match request {
            Request::SaveMessageSecret { .. } => Some(Response::SecretFile {
                path: PathBuf::from(FILE),
            }),
            _ => None,
        })
    });
    let dialogs = watch_dialogs(&view, cx);
    let focus = view.read_with(cx, |view, cx| view.composer.focus_handle(cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("Deploy with ");

    click_on("add-context", cx);
    click_on("MENU_ITEM-Secret…", cx);
    let dialog = dialogs
        .borrow()
        .last()
        .cloned()
        .expect("Add a secret opened");
    let (value, name) = dialog.read_with(cx, |dialog, _| dialog.inputs_for_test());
    value.update(cx, |input, cx| input.set_text("hunter2-value", cx));
    name.update(cx, |input, cx| input.set_text("DEPLOY_TOKEN", cx));
    cx.run_until_parked();
    dialog.update_in(cx, |dialog, window, cx| dialog.add_for_test(window, cx));
    cx.run_until_parked();

    let saved = sent(&client, cx)
        .into_iter()
        .find_map(|request| match request {
            Request::SaveMessageSecret { value, .. } => Some(value.expose().to_string()),
            _ => None,
        });
    assert_eq!(saved.as_deref(), Some("hunter2-value"));
    let prompt = view.read_with(cx, |view, cx| view.composer_prompt(cx));
    assert_eq!(
        prompt,
        vec![
            PromptPart::Text("Deploy with ".into()),
            PromptPart::Secret {
                name: "DEPLOY_TOKEN".into(),
                path: PathBuf::from(FILE),
            },
            // The space a chip brings after it.
            PromptPart::Text(" ".into()),
        ]
    );
    let typed = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert!(!typed.contains("hunter2"), "{typed}");

    // Opened again, the name in the message is taken.
    click_on("add-context", cx);
    click_on("MENU_ITEM-Secret…", cx);
    let dialog = dialogs
        .borrow()
        .last()
        .cloned()
        .expect("Add a secret opened again");
    let taken = dialog.read_with(cx, |dialog, _| dialog.taken_names_for_test());
    assert_eq!(taken, ["DEPLOY_TOKEN"]);

    // `/secret` opens it too, as a command the agent doesn't have, and takes itself out.
    view.update(cx, |view, cx| {
        view.composer
            .update(cx, |composer, cx| composer.set_text("", cx))
    });
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_input("/secr");
    let commands = view.read_with(cx, |view, cx| {
        view.matching_commands(cx)
            .into_iter()
            .map(|command| command.name)
            .collect::<Vec<_>>()
    });
    assert_eq!(commands, ["secret"]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(dialogs.borrow().len(), 3);
    let typed = view.read_with(cx, |view, cx| view.composer.read(cx).text().to_string());
    assert_eq!(typed, "");
}

/// An archived thread takes no message, so it offers neither.
#[gpui::test]
fn an_archived_thread_adds_no_secret(cx: &mut TestAppContext) {
    let (view, cx) = open(2, true, cx);
    let offered = view.read_with(cx, |view, cx| view.can_add_secret(cx));
    assert!(!offered);
}
