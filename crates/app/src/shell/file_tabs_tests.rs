//! Tests of files in the tabbed panel (`design/panels`, topics 6 E and 12 to 15): the thread
//! panel's Files row gives the panel to the explorer, a file picked there opens as a tab, and
//! lines sent from it land in the thread's composer.

use agentz_protocol::browser_files::{BrowserFilesRequest, BrowserFilesResponse};
use agentz_protocol::{FileEntry, FileListing, Request, Response};
use base64::Engine as _;
use gpui::{Modifiers, TestAppContext, VisualTestContext};
use projects::ThreadId;

use super::panel_tests::{open, open_shell};
use super::*;
use crate::tabbed_panel::PanelTab;

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn answer_files(shell: &Entity<Shell>, cx: &mut VisualTestContext) {
    shell.update(cx, |shell, cx| {
        let client = shell
            .machines
            .read(cx)
            .client(MachineId::Local, cx)
            .expect("This Mac");
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            client.answer_for_test(|request| match request {
                Request::ListFiles(_) => Some(Response::Files(FileListing {
                    root: "/tmp/demo".into(),
                    entries: vec![FileEntry {
                        path: "pay.ts".into(),
                        is_dir: false,
                    }],
                })),
                Request::FileStatuses(_) => Some(Response::FileStatuses(Vec::new())),
                Request::BrowserFiles(BrowserFilesRequest::ReadFile(_)) => {
                    Some(Response::BrowserFiles(BrowserFilesResponse::File {
                        name: "pay.ts".into(),
                        data: base64::engine::general_purpose::STANDARD
                            .encode("let a = 1;\nlet b = 2;\nlet c = 3;\n"),
                    }))
                }
                _ => None,
            })
        });
    });
}

/// Files opens the explorer in the thread panel, and Details goes back; a file picked there
/// opens as a tab, whose lines ⌘L mentions in the thread's composer.
#[gpui::test]
fn a_file_from_the_explorer_opens_as_a_tab_and_sends_lines(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    open(&shell, 5, cx);
    click("inspector-files", cx);
    assert!(cx.debug_bounds("file-explorer").is_some());
    click("file-explorer-back", cx);
    assert!(cx.debug_bounds("file-explorer").is_none());
    click("inspector-files", cx);
    click("file-row-pay.ts", cx);

    assert!(cx.debug_bounds("panel-tab-file-/tmp/demo/pay.ts").is_some());
    let tabs = shell.read_with(cx, |shell, cx| shell.panel_tabs(cx).map(|(_, tabs)| tabs));
    assert!(tabs.is_some_and(|tabs| tabs.shows(&PanelTab::File {
        machine: MachineId::Local.slug(),
        path: "/tmp/demo/pay.ts".into(),
    })));
    click("file-line-2", cx);
    let line = cx.debug_bounds("file-line-3").expect("line 3");
    cx.simulate_click(line.center(), Modifiers::shift());
    cx.run_until_parked();
    cx.simulate_keystrokes(text_input::secondary!("l"));
    cx.run_until_parked();

    let prompt = shell.read_with(cx, |shell, cx| {
        let key = ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(5),
        };
        match &shell.open_threads.get(&key).map(|open| &open.view) {
            Some(ThreadView::Agent(view)) => view.read(cx).composer_prompt_for_test(cx),
            _ => Vec::new(),
        }
    });
    assert!(
        prompt.contains(&agentz_protocol::PromptPart::Text(
            "\npay.ts:2–3\n```\nlet b = 2;\nlet c = 3;\n```\n".into()
        )),
        "{prompt:?}"
    );
}

/// A link to a file in the conversation opens it as a tab, at its line.
#[gpui::test]
fn a_link_opens_its_file_as_a_tab_at_its_line(cx: &mut TestAppContext) {
    let (shell, cx) = open_shell(cx);
    answer_files(&shell, cx);
    open(&shell, 5, cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_file_in_panel(
            MachineId::Local,
            std::path::Path::new("/tmp/demo/pay.ts"),
            Some(3),
            window,
            cx,
        )
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-tab-file-/tmp/demo/pay.ts").is_some());
    assert!(cx.debug_bounds("file-line-3").is_some());
}
