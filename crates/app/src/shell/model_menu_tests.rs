//! The model picker across the pick that makes a draft again: the new draft's view shows it
//! from its first frame, so it never vanishes for a frame between the two views.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::accounts::{AccountId, AgentAccounts};
use agentz_protocol::agents::AgentId;
use agentz_protocol::spaces::SpacesSnapshot;
use gpui::{AnyView, TestAppContext};
use projects::ThreadId;

use super::draft_tests::{active_thread, demo_snapshot, demo_thread, install_mock_agent};
use super::*;
use crate::server_client::ServerClient;

/// The shell, under a root that notes how many times pickers were drawn before each frame,
/// so a frame without the picker shows as two notes alike.
struct FrameProbe {
    shell: AnyView,
    notes: Rc<RefCell<Vec<usize>>>,
}

impl Render for FrameProbe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.notes
            .borrow_mut()
            .push(crate::model_picker::renders_for_test());
        div().size_full().child(self.shell.clone())
    }
}

/// Whether every frame since the picker was first drawn drew it.
fn drawn_in_every_frame_since_it_opened(notes: &[usize]) -> bool {
    let drawn: Vec<bool> = notes.windows(2).map(|pair| pair[1] > pair[0]).collect();
    let Some(opened) = drawn.iter().position(|drawn| *drawn) else {
        return false;
    };
    drawn[opened..].iter().all(|drawn| *drawn)
}

#[gpui::test]
fn picking_a_model_in_a_draft_keeps_the_picker_drawn(cx: &mut TestAppContext) {
    let created = Rc::new(Cell::new(0));
    let (client, store) = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        let created = created.clone();
        client.update(cx, |client, cx| {
            client.set_online_for_test(cx);
            // The launch's draft is 9; the replacements a pick makes, 10 and 11.
            client.answer_for_test(move |request| match request {
                agentz_protocol::Request::CreateThread { .. } => {
                    created.set(created.get() + 1);
                    let thread = match created.get() {
                        1 => 9,
                        2 => 10,
                        _ => 11,
                    };
                    Some(agentz_protocol::Response::ThreadCreated(ThreadId(thread)))
                }
                _ => None,
            });
        });
        let store = client.read(cx).projects().clone();
        crate::machines::init_for_test(vec![client.clone()], cx);
        crate::sidebar::init(cx);
        install_mock_agent(cx);
        (client, store)
    });
    let options = serde_json::from_value::<Vec<acp::SessionConfigOption>>(serde_json::json!([
        {"id": "model", "name": "Model", "category": "model", "type": "select",
         "currentValue": "sonnet",
         "options": [{"value": "sonnet", "name": "Sonnet 4.6"},
                     {"value": "opus", "name": "Opus 4.7"}]},
    ]))
    .expect("options");
    let mut accounts = AgentAccounts::default();
    let account = accounts.add();
    if let Some(account) = accounts.account_mut(account) {
        account.logged_in = Some(true);
        account.settings.known_config_options = options;
    }
    client.update(cx, |client, cx| {
        client.set_accounts_for_test([(AgentId::new("mock"), accounts)].into(), cx)
    });

    let notes: Rc<RefCell<Vec<usize>>> = Rc::default();
    let (shell, cx) = cx.add_window_view(|window, cx| {
        let shell = cx.new(|cx| Shell::new(window, cx));
        FrameProbe {
            shell: shell.into(),
            notes: notes.clone(),
        }
    });
    let shell = shell.read_with(cx, |probe, _| {
        probe.shell.clone().downcast::<Shell>().expect("the shell")
    });
    let mut snapshot = demo_snapshot(&[], &[]);
    snapshot.threads.push(demo_thread(10, 2, 0, true));
    snapshot.threads.push(demo_thread(11, 2, 0, true));
    // The drafts are on the account that knows the models.
    for thread in &mut snapshot.threads {
        thread.account = Some(AccountId(1));
    }
    store.update(cx, |store, cx| store.set_snapshot(snapshot, cx));
    cx.run_until_parked();
    assert_eq!(active_thread(&shell, cx), Some(9));

    // Room under the chip for the picker, which opens below it on a draft.
    cx.simulate_resize(gpui::size(gpui::px(1400.), gpui::px(1200.)));
    cx.run_until_parked();
    let chip = cx.debug_bounds("who-answers").expect("the chip is shown");
    cx.simulate_click(chip.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    notes.borrow_mut().clear();
    // The rail's tabs, then a model: the picker is drawn in every frame between.
    for tab in ["picker-tab-favorites", "picker-target-mock-1"] {
        let tab = cx
            .debug_bounds(tab)
            .unwrap_or_else(|| panic!("{tab} is in the rail"));
        cx.simulate_click(tab.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }
    let opus = cx
        .debug_bounds("picker-model-0-opus")
        .expect("the picker offers Opus");
    cx.simulate_click(opus.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    // One more frame, so the last one's picker is noted too.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    assert_eq!(
        active_thread(&shell, cx),
        Some(10),
        "the draft was made again"
    );
    assert!(
        cx.debug_bounds("model-picker").is_some(),
        "the picker is open"
    );
    assert!(
        cx.debug_bounds("picker-checked").is_some(),
        "the picked model is checked immediately before the session starts"
    );
    {
        let notes = notes.borrow();
        assert!(
            drawn_in_every_frame_since_it_opened(&notes),
            "a frame without the picker: {notes:?}"
        );
    }

    // Search text survives picking a model that replaces the draft.
    cx.simulate_input("opus");
    cx.run_until_parked();
    assert!(cx.debug_bounds("picker-model-0-sonnet").is_none());
    let opus = cx
        .debug_bounds("picker-model-0-opus")
        .expect("search narrowed to Opus");
    cx.simulate_click(opus.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("picker-model-0-sonnet").is_none(),
        "search filter is preserved across draft replacement"
    );
    assert!(cx.debug_bounds("picker-model-0-opus").is_some());
}
