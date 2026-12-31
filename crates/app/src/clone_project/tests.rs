//! Tests of the dialog that clones a repository, headless, against a client that answers as a
//! server would.

use agentz_protocol::Request;
use gpui::{TestAppContext, VisualTestContext};
use projects::ProjectId;

use super::*;
use crate::server_client::ServerClient;

/// The dialog, for This Mac and a second machine, both online.
fn open<'a>(
    typed: Option<&str>,
    cx: &'a mut TestAppContext,
) -> (
    Entity<CloneProjectDialog>,
    Entity<ServerClient>,
    &'a mut VisualTestContext,
) {
    let devbox = cx.update(|cx| {
        crate::init_for_test(cx);
        let clients: Vec<_> = [
            (MachineId::Local, "This Mac"),
            (MachineId::Remote(7), "devbox"),
        ]
        .into_iter()
        .map(|(machine, label)| {
            let client = ServerClient::new_for_test(machine, label.into(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            client
        })
        .collect();
        let devbox = clients[1].clone();
        crate::machines::init_for_test(clients, cx);
        devbox
    });
    let typed = typed.map(str::to_string);
    let (dialog, cx) = cx.add_window_view(|window, cx| {
        let dialog = CloneProjectDialog::new(None, typed, cx);
        window.focus(&dialog.focus_handle(cx), cx);
        dialog
    });
    cx.run_until_parked();
    (dialog, devbox, cx)
}

fn folder(dialog: &Entity<CloneProjectDialog>, cx: &mut VisualTestContext) -> String {
    dialog.read_with(cx, |dialog, cx| dialog.folder.read(cx).text().to_string())
}

fn cloned(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> Vec<(String, PathBuf)> {
    client.read_with(cx, |client, _| {
        let sent = client.sent_for_test().into_iter();
        sent.filter_map(|request| match request {
            Request::CloneProject { url, path } => Some((url, path)),
            _ => None,
        })
        .collect()
    })
}

/// The folder follows the link until the user writes one, and a pasted command's own is used.
#[gpui::test]
fn the_folder_is_named_after_the_repository(cx: &mut TestAppContext) {
    let (dialog, _, cx) = open(None, cx);
    cx.simulate_input("zed-industries/zed");
    cx.run_until_parked();
    assert_eq!(folder(&dialog, cx), "~/projects/zed");
    dialog.update(cx, |dialog, cx| {
        dialog.repository.update(cx, |input, cx| {
            input.set_text("git clone git@github.com:me/api.git ~/code/server", cx)
        })
    });
    cx.run_until_parked();
    assert_eq!(folder(&dialog, cx), "~/code/server");

    dialog.update(cx, |dialog, cx| {
        dialog
            .folder
            .update(cx, |input, cx| input.set_text("~/mine", cx));
        dialog.repository.update(cx, |input, cx| {
            input.set_text("https://github.com/me/web", cx)
        });
    });
    cx.run_until_parked();
    assert_eq!(folder(&dialog, cx), "~/mine");
}

/// Enter clones on the machine picked, once; what went wrong is said, and it can be tried
/// again.
#[gpui::test]
fn it_clones_on_the_machine_picked(cx: &mut TestAppContext) {
    let (dialog, devbox, cx) = open(Some("https://github.com/me/web"), cx);
    let done = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let done = done.clone();
        cx.subscribe(&dialog, move |_, ProjectCloned(project), _| {
            done.borrow_mut().push(*project)
        })
        .detach();
    });
    assert_eq!(folder(&dialog, cx), "~/projects/web");
    dialog.update(cx, |dialog, cx| {
        dialog.pick_machine(MachineId::Remote(7), cx)
    });
    // Not the answer there should be.
    devbox.update(cx, |client, _| {
        client.answer_for_test(|_| Some(Response::Ok))
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cloned(&devbox, cx).len(), 1);
    assert!(cx.debug_bounds("dialog-error").is_some());
    assert!(done.borrow().is_empty());

    devbox.update(cx, |client, _| {
        client.answer_for_test(|request| {
            matches!(request, Request::CloneProject { .. })
                .then_some(Response::ProjectAdded(ProjectId(9)))
        })
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let asked = (
        "https://github.com/me/web".to_string(),
        "~/projects/web".into(),
    );
    assert_eq!(cloned(&devbox, cx), [asked.clone(), asked]);
    let project = ProjectKey {
        machine: MachineId::Remote(7),
        project: ProjectId(9),
    };
    assert_eq!(*done.borrow(), [project]);
}

/// What names no repository isn't sent.
#[gpui::test]
fn a_folder_is_not_cloned(cx: &mut TestAppContext) {
    let (dialog, devbox, cx) = open(Some("~/projects/web"), cx);
    dialog.update(cx, |dialog, cx| {
        dialog
            .folder
            .update(cx, |input, cx| input.set_text("~/x", cx));
        dialog.clone_repository(cx);
    });
    cx.run_until_parked();
    assert!(cloned(&devbox, cx).is_empty());
    assert!(!dialog.read_with(cx, |dialog, cx| dialog.can_clone(cx)));
}
