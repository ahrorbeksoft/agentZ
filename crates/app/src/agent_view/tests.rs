//! Tests of the thread view, by feature in the modules below, with the snapshots, threads
//! and helpers they share.

mod background_tasks;
mod chat_markdown;
mod composer;
mod composer_images;
mod composer_keys;
mod conversation;
mod conversation_images;
mod delegation;
mod delivery;
mod described_calls;
mod dictation;
mod elicitations;
mod failed_turns;
mod file_chips;
mod find;
mod first_frames;
mod forks;
mod formatting;
mod header_and_panel;
mod limits;
mod local_copy;
mod machines;
mod markdown_lifecycle;
mod mcp_sign_in;
mod message_edits;
mod message_menu;
mod message_secrets;
mod models;
mod motion;
mod new_thread;
mod notices;
mod open_subthread;
mod opening_choices;
mod panel_blocks;
mod panel_card;
mod panel_terminals;
mod panel_usage;
mod paused_accounts;
mod permissions;
mod phone_actions;
mod phone_composer;
mod phone_conversation;
mod phone_docks;
mod phone_sheets;
mod prompt_suggestions;
mod read_lines;
mod secret_requests;
mod setup_cards;
mod steering;
mod subagents;
mod subthread_requests;
mod subthreads_panel;
mod thread_markdown;
mod thread_window;
mod tool_calls;
mod turn_marks;
mod who_answers;
mod work_groups;

use std::ops::Range;

use agentz_protocol::accounts::{AccountChoice, AccountId, AgentAccounts, LimitWindow};
use agentz_protocol::agents::InstallState;
use agentz_protocol::artifacts::{Artifact, ArtifactId, ArtifactKind};
use agentz_protocol::attachments::AttachmentId;
use agentz_protocol::models::ModelPreferences;
use agentz_protocol::spaces::SpacesSnapshot;
use agentz_protocol::thread::{
    ConnectionStatus, Entry, FailedMessage, FileDiff, HandoffSource, LostHistory, ModeSwitch,
    PlanItem, QueuedMessage, SessionRestore, ThreadAgent, ToolAnswer, ToolCall, TurnOutcome,
    TurnTime,
};
use agentz_protocol::workspace::{SetupStepState, WorkspaceChoice, WorkspaceSetup};
use agentz_protocol::{PromptPart, Request, Response};
use gpui::{DismissEvent, TestAppContext, VisualTestContext, point};
use markdown::{MarkdownElement, MarkdownStyle};
use projects::{
    PlannedWorkspace, Project, ProjectsSnapshot, TaskEnd, UnsentMention, WorkspaceKind,
};
use ui::LOOPING_ANIMATION_FPS;

use crate::attachment_image::image_chip;
use crate::image_markup::{Mark, MarkupEvent};
use crate::machines::{MachineId, Machines};
use crate::mention_menu::{CopiedMention, MentionTarget};
use crate::model_picker::select_choices;
use crate::open_in_editor::Choices;
use crate::thread_find::{FindTarget, MATCH_TOP_OFFSET, RESCAN_DELAY};
use crate::{OpenInEditor, ToggleTerminalDrawer};

use super::drafts::UNSENT_TEXT_SAVE_DELAY;
use super::format::{day_aware_time, format_duration};
use super::handoffs::{model_switch_label, turn_model_tooltip};
use super::header::MIN_HEADER_TITLE_WIDTH;
use super::images::{MESSAGE_IMAGE_SIZE, TOOL_IMAGE_SIZE, WorkImageSource, viewed_work_images};
use super::limit_notice::limit_notice_text;
use super::model_settings::select_choice_name;
use super::permissions::chosen_words;
use super::rendered_markdown::{as_code_block, as_streaming_code_block};
use super::subthreads::{working_threads, working_tooltip};
use super::turn_rail::{strip_count, strip_of, turn_at, turn_preview, turn_rail_height};
use super::work_groups::{
    format_work_duration, live_thought_line, shimmer_sweep, shimmering_label, summarize_work,
    thought_patterns,
};
use super::workspace_setup::setup_step_label;
use super::*;

fn thread(id: u64, session_id: Option<&str>) -> projects::Thread {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "project_id": 1,
        "title": "New thread",
        "agent_id": "mock",
        "account": 1,
        "session_id": session_id,
    }))
    .expect("a thread")
}

/// The agent's accounts, with the one the test threads run on (`AccountId(1)`) logged in
/// and its last read.
fn first_account(status: Option<agentz_protocol::accounts::StatusRead>) -> AgentAccounts {
    let mut accounts = AgentAccounts::default();
    let first = accounts.add();
    if let Some(account) = accounts.account_mut(first) {
        account.logged_in = Some(true);
        account.status = status;
    }
    accounts
}

fn snapshot(unsent_text: Option<&str>) -> ProjectsSnapshot {
    let mut typed = thread(3, None);
    typed.is_draft = true;
    typed.unsent_text = unsent_text.map(str::to_string);
    let mut workspaces_draft = thread(4, None);
    workspaces_draft.project_id = ProjectId::WORKSPACES;
    workspaces_draft.workspace = Some("/tmp/docs".into());
    workspaces_draft.is_draft = true;
    ProjectsSnapshot {
        projects: vec![Project {
            share_project_skills: false,
            kept_off_skills: Vec::new(),
            id: ProjectId(1),
            path: "/tmp/demo".into(),
            custom_name: None,
            icon: None,
            workspaces: Vec::new(),
            repository: None,
        }],
        threads: vec![
            thread(1, None),
            thread(2, Some("session")),
            typed,
            workspaces_draft,
        ],
        ..Default::default()
    }
}

fn open(
    thread_id: u64,
    is_archived: bool,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    open_in(snapshot(Some("Fix the login")), thread_id, is_archived, cx)
}

fn open_in(
    snapshot: ProjectsSnapshot,
    thread_id: u64,
    is_archived: bool,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        let client = ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        );
        client.update(cx, |client, cx| client.set_online_for_test(cx));
        let projects = client.read(cx).projects().clone();
        projects.update(cx, |store, cx| store.set_snapshot(snapshot, cx));
        crate::machines::init_for_test(vec![client.clone()], cx);
        client
    });
    let (view, cx) = cx.add_window_view(|_, cx| {
        let thread_id = ThreadId(thread_id);
        let thread = AgentThread::shared(&client, thread_id, cx);
        let mut view = AgentView::new(
            thread_id,
            thread,
            "New thread".into(),
            Some(AgentId::new("mock")),
            cx,
        );
        view.set_archived(is_archived, cx);
        view
    });
    cx.run_until_parked();
    (view, cx)
}

/// Opens every folded turn and run, for tests of the rows folded in them.
fn open_work(view: &Entity<AgentView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        loop {
            let closed: Vec<Row> = view
                .rows
                .iter()
                .filter(|row| match row {
                    Row::TurnHead(head) => !head.is_open,
                    Row::Group(group) => !group.is_open,
                    _ => false,
                })
                .cloned()
                .collect();
            if closed.is_empty() {
                break;
            }
            for row in closed {
                match row {
                    Row::TurnHead(head) => view.opened_turns.insert(head.start),
                    Row::Group(group) => view.opened_groups.insert(group.entries.start),
                    _ => false,
                };
            }
            view.lay_out_rows(&[], cx);
        }
        cx.notify();
    });
    cx.run_until_parked();
}

/// Turns on Settings › Threads' "Show thinking", which thoughts' rows need.
fn show_thinking(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        crate::app_settings::AppSettingsStore::global(cx).update(cx, |store, cx| {
            store.update(|settings| settings.show_thinking = true, cx)
        })
    });
    cx.run_until_parked();
}

/// How many quads over the selector's exact bounds are painted in the conversation rows'
/// hover color. A folded bubble already has a fill of its own, so a hover shows as one more.
fn painted_hovers(cx: &mut VisualTestContext, selector: &'static str) -> usize {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.update(|window, cx| {
        let scale = window.scale_factor();
        let expected = gpui::solid_background(cx.theme().colors().ghost_element_hover);
        let scaled = |coordinate: gpui::Pixels| (coordinate.as_f32() * scale).round();
        window
            .painted_quads()
            .iter()
            .filter(|quad| {
                quad.background == expected
                    && (quad.bounds.left().as_f32() - scaled(bounds.left())).abs() < 0.6
                    && (quad.bounds.top().as_f32() - scaled(bounds.top())).abs() < 0.6
                    && (quad.bounds.right().as_f32() - scaled(bounds.right())).abs() < 0.6
                    && (quad.bounds.bottom().as_f32() - scaled(bounds.bottom())).abs() < 0.6
            })
            .count()
    })
}

fn click_on(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
}

/// A click away from the menu, which closes it.
fn dismiss_menu(cx: &mut VisualTestContext) {
    cx.simulate_click(gpui::point(px(4.), px(690.)), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn opened(editor: &str, path: &str) -> Request {
    Request::OpenInEditor {
        editor: editor.into(),
        path: path.into(),
        line: None,
    }
}

fn tool_call(status: acp::ToolCallStatus) -> Entry {
    Entry::ToolCall(ToolCall {
        text: vec!["PASS src/cart/total.test.ts".into()],
        ..ToolCall::new(
            acp::ToolCallId::new("call-1"),
            "`npm test`".into(),
            acp::ToolKind::Execute,
            status,
        )
    })
}

fn mcp_call(title: &str, input: &str, output: &str) -> Entry {
    Entry::ToolCall(ToolCall {
        text: vec![output.into()],
        raw_input: Some(format!("```json\n{input}\n```")),
        ..ToolCall::new(
            acp::ToolCallId::new(title.to_string()),
            title.into(),
            acp::ToolKind::Other,
            acp::ToolCallStatus::Completed,
        )
    })
}

fn work(id: &str, kind: acp::ToolKind, path: Option<&str>) -> Entry {
    Entry::ToolCall(ToolCall {
        diffs: path
            .map(|path| FileDiff {
                path: path.into(),
                old_text: None,
                new_text: "a\n".into(),
                start_line: None,
            })
            .into_iter()
            .collect(),
        ..ToolCall::new(
            acp::ToolCallId::new(id.to_string()),
            id.to_string(),
            kind,
            acp::ToolCallStatus::Completed,
        )
    })
}

/// An edit whose diff holds a ~200-character line.
fn long_line_edit() -> Entry {
    let long = "let total = items.map((item) => item.price * item.count).reduce((sum, price) => sum + price, 0) + computeShipping(cart) + computeTax(cart, region) + computeHandlingFees(cart, region, customer) + conversionAdjustment(currency);";
    assert!(long.len() >= 200);
    Entry::ToolCall(ToolCall {
        diffs: vec![FileDiff {
            path: "/tmp/demo/total.ts".into(),
            old_text: Some("start\nend\n".into()),
            new_text: format!("start\n{long}\nend\n"),
            start_line: Some(1),
        }],
        ..ToolCall::new(
            acp::ToolCallId::new("long-edit"),
            "Edit total.ts".into(),
            acp::ToolKind::Edit,
            acp::ToolCallStatus::Completed,
        )
    })
}

/// A horizontal scroll over the diff moves the first line's content left while the card's
/// own bounds don't change.
fn assert_diff_scrolls_sideways(cx: &mut VisualTestContext) {
    let scroller = cx.debug_bounds("tool-diff-1-0").expect("the diff is open");
    let line_before = cx
        .debug_bounds("tool-diff-line-1-0")
        .expect("the first line is drawn");
    let position = scroller.center();
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                position,
                delta: gpui::ScrollDelta::Pixels(point(px(-120.), px(0.))),
                modifiers: gpui::Modifiers::none(),
                touch_phase: gpui::TouchPhase::Moved,
                source: gpui::ScrollSource::Pointer,
            }),
            cx,
        );
    });
    cx.run_until_parked();
    let scroller_after = cx
        .debug_bounds("tool-diff-1-0")
        .expect("the diff is still open");
    let line_after = cx
        .debug_bounds("tool-diff-line-1-0")
        .expect("the first line is still drawn");
    assert_eq!(
        scroller_after.origin, scroller.origin,
        "the card does not move"
    );
    assert_eq!(scroller_after.size, scroller.size);
    assert!(
        line_after.origin.x < line_before.origin.x - px(60.),
        "the long line's content scrolls sideways inside the card: {:?} -> {:?}",
        line_before.origin.x,
        line_after.origin.x
    );
}

const TINY_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn image_id() -> AttachmentId {
    AttachmentId::parse(&format!("{}.png", "ab".repeat(32))).expect("an id")
}

/// A 100 by 2000 pixel PNG.
const TALL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAfQAQAAAAAcZccUAAAAMklEQVR42u3BMQEAAADCoPVPbQ0PoAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD4MbWAAAVQlHfcAAAAASUVORK5CYII=";

/// Answers for the images the view fetches, and for one it keeps.
fn serve_images(client: &Entity<ServerClient>, cx: &mut VisualTestContext) {
    serve_image(client, TINY_PNG, cx);
}

/// Answers every image the view fetches with this PNG.
fn serve_image(client: &Entity<ServerClient>, png: &'static str, cx: &mut VisualTestContext) {
    client.update(cx, |client, _| {
        client.answer_for_test(move |request| match request {
            Request::Attachment { .. } | Request::ImageFile { .. } => Some(
                Response::AttachmentData(agentz_protocol::attachments::AttachmentData {
                    mime_type: "image/png".into(),
                    data: png.into(),
                }),
            ),
            Request::AddAttachment { .. } => Some(Response::Attachment(image_id())),
            _ => None,
        })
    });
}

fn sent(client: &Entity<ServerClient>, cx: &mut VisualTestContext) -> Vec<Request> {
    client.read_with(cx, |client, _| client.sent_for_test())
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    settle_motion(cx);
}

/// Puts the pointer on the element.
fn hover(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    cx.simulate_mouse_move(bounds.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
}

/// The view in a column of a wide window, as a panel's tab is: a window this narrow by itself
/// is a phone's.
struct Column {
    view: Entity<AgentView>,
    width: f32,
}

impl Render for Column {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().h_full().w(px(self.width)).child(self.view.clone())
    }
}

/// Answers the view's requests with [`Response::Ok`], and keeps them.
fn record_requests(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Rc<std::cell::RefCell<Vec<Request>>> {
    let requests: Rc<std::cell::RefCell<Vec<Request>>> = Rc::default();
    let client = view.read_with(cx, |view, _| view.client.clone());
    client.update(cx, |client, _| {
        let requests = requests.clone();
        client.answer_for_test(move |request| {
            requests.borrow_mut().push(request.clone());
            Some(Response::Ok)
        });
    });
    requests
}

/// ⌘-clicks (Ctrl-clicks off macOS) the element: a subthread opens in the thread's place rather
/// than beside it.
fn click_for_other_place(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is shown"));
    let modifiers = cx.update(|_, cx| gpui::Modifiers::secondary_key(cx));
    cx.simulate_click(bounds.center(), modifiers);
    cx.run_until_parked();
    settle_motion(cx);
}

/// Lets what a click opened or closed finish moving (`animated_height`), as the user sees it
/// once it's still: frames are drawn 16 ms apart while something asks for them.
fn settle_motion(cx: &mut VisualTestContext) {
    for _ in 0..20 {
        if cx.update(|window, cx| window.simulate_next_frame(cx)) == 0 {
            break;
        }
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(16));
        cx.run_until_parked();
    }
}

/// What the open image viewer's caption says.
fn viewer_caption(view: &Entity<AgentView>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, cx| {
        let (viewer, _) = view.image_viewer.as_ref()?;
        Some(viewer.read(cx).caption())
    })
}

/// A thread with subthreads: 2 delegated 10 (researching, still running) and then 11
/// (testing, done).
fn subthreads_snapshot(running: &[u64]) -> ProjectsSnapshot {
    let mut snapshot = snapshot(None);
    snapshot.threads[1].title = "Spawn some subthreads".into();
    let started_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
    for (id, title) in [
        (10, "Research: UI for child tasks"),
        (11, "Test: run the delegation tests"),
    ] {
        let mut subthread = thread(id, Some("subsession"));
        subthread.title = title.into();
        subthread.model = Some("Opus 5.5".into());
        subthread.created_at = Some(started_at);
        subthread.task = Some(projects::Task {
            parent: ThreadId(2),
            prompt: "Look into it".into(),
            client_request_id: None,
            outcome: (!running.contains(&id)).then(|| projects::TaskOutcome {
                summary_cut: false,
                end: TaskEnd::Completed,
                summary: None,
                ended_at: started_at + Duration::from_secs(134),
            }),
            delivered: false,
            agent_session: None,
            runs_on: None,
            parent_machine: None,
            stoppable: false,
            queued: None,
            can_delegate: false,
            changes: None,
            started_at: None,
        });
        snapshot.threads.push(subthread);
    }
    snapshot
}

/// Opens the parent, with a conversation.
fn open_parent(
    snapshot: ProjectsSnapshot,
    cx: &mut TestAppContext,
) -> (Entity<AgentView>, &mut VisualTestContext) {
    let (view, cx) = open_in(snapshot, 2, false, cx);
    let thread = view.read_with(cx, |view, _| view.thread.clone());
    thread.update(cx, |thread, cx| {
        thread.set_entries_for_test(vec![Entry::UserMessage("Spawn some".into())], cx)
    });
    cx.run_until_parked();
    (view, cx)
}

fn opened_threads(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Rc<std::cell::RefCell<Vec<ThreadId>>> {
    let opened: Rc<std::cell::RefCell<Vec<ThreadId>>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenThread(thread_id) = event {
                opened.borrow_mut().push(*thread_id);
            }
        })
        .detach();
    });
    opened
}

/// The threads the view asked to open as tabs of the tabbed panel.
fn opened_in_panel(
    view: &Entity<AgentView>,
    cx: &mut VisualTestContext,
) -> Rc<std::cell::RefCell<Vec<ThreadId>>> {
    let opened: Rc<std::cell::RefCell<Vec<ThreadId>>> = Rc::default();
    cx.update(|_, cx| {
        let opened = opened.clone();
        cx.subscribe(view, move |_, event: &AgentViewEvent, _| {
            if let AgentViewEvent::OpenInPanel(key) = event {
                opened.borrow_mut().push(key.thread);
            }
        })
        .detach();
    });
    opened
}

/// This Mac's [`subthreads_snapshot`], whose 10 was delegated to Devbox 1, where its
/// thread is 7, and Devbox 1's, with that thread.
fn delegated_snapshots() -> (ProjectsSnapshot, ProjectsSnapshot) {
    let mut mac = subthreads_snapshot(&[10]);
    if let Some(task) = mac
        .threads
        .iter_mut()
        .find(|thread| thread.id == ThreadId(10))
        .and_then(|thread| thread.task.as_mut())
    {
        task.runs_on = Some(projects::RemoteThread {
            machine: "Devbox 1".into(),
            thread: ThreadId(7),
        });
    }
    let mut devbox = snapshot(None);
    devbox.threads[1].title = "Devbox 1's own thread".into();
    let mut working = thread(7, Some("devbox-session"));
    working.title = "Research: UI for child tasks".into();
    working.task = Some(projects::Task {
        parent: ThreadId(2),
        prompt: "Look into it".into(),
        client_request_id: None,
        outcome: None,
        delivered: false,
        agent_session: None,
        runs_on: None,
        parent_machine: Some("This Mac".into()),
        stoppable: false,
        queued: None,
        can_delegate: false,
        changes: None,
        started_at: None,
    });
    devbox.threads.push(working);
    (mac, devbox)
}

/// This Mac's and Devbox 1's clients, with [`delegated_snapshots`].
fn two_machines(cx: &mut TestAppContext) -> (Entity<ServerClient>, Entity<ServerClient>) {
    let (mac, devbox) = delegated_snapshots();
    cx.update(|cx| {
        crate::init_for_test(cx);
        let [mac, devbox] = [
            (MachineId::Local, "This Mac", mac),
            (MachineId::Remote(1), "Devbox 1", devbox),
        ]
        .map(|(machine, label, snapshot)| {
            let client =
                ServerClient::new_for_test(machine, label.into(), SpacesSnapshot::default(), cx);
            client.update(cx, |client, cx| client.set_online_for_test(cx));
            let projects = client.read(cx).projects().clone();
            projects.update(cx, |store, cx| store.set_snapshot(snapshot, cx));
            client
        });
        crate::machines::init_for_test(vec![mac.clone(), devbox.clone()], cx);
        (mac, devbox)
    })
}

fn open_on<'a>(
    client: &Entity<ServerClient>,
    thread_id: u64,
    cx: &'a mut TestAppContext,
) -> (Entity<AgentView>, &'a mut VisualTestContext) {
    let client = client.clone();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let thread_id = ThreadId(thread_id);
        let thread = AgentThread::shared(&client, thread_id, cx);
        AgentView::new(
            thread_id,
            thread,
            "New thread".into(),
            Some(AgentId::new("mock")),
            cx,
        )
    });
    cx.run_until_parked();
    (view, cx)
}

/// The registry of a test client, with `agents` installed, by id and name.
fn install_agents(client: &Entity<ServerClient>, agents: &[(&str, &str)], cx: &mut App) {
    use agentz_protocol::agents::{AgentListing, RegistryAgentMetadata, RegistrySnapshot};

    let agents = agents
        .iter()
        .map(|(id, name)| AgentListing {
            metadata: RegistryAgentMetadata {
                id: AgentId::new(id.to_string()),
                name: name.to_string().into(),
                description: "For tests".into(),
                version: "1.0.0".into(),
                repository: None,
                website: None,
                license_url: None,
                icon: None,
            },
            supports_current_platform: true,
            install_state: InstallState::Installed {
                version: "1.0.0".into(),
                update_available: false,
            },
            custom_command: None,
            accounts: None,
        })
        .collect();
    let registry = client.read(cx).registry().clone();
    registry.update(cx, |registry, cx| {
        registry.set_snapshot(
            RegistrySnapshot {
                agents,
                is_fetching: false,
                fetch_error: None,
            },
            cx,
        )
    });
}

/// Claude Agent's choices for running `npm test`.
fn run_tests_options() -> Vec<agentz_protocol::thread::PermissionOption> {
    [
        ("allow-once", "Yes", acp::PermissionOptionKind::AllowOnce),
        (
            "allow-with-updates",
            "Yes, and don't ask again for npm test commands",
            acp::PermissionOptionKind::AllowAlways,
        ),
        ("reject", "No", acp::PermissionOptionKind::RejectOnce),
    ]
    .into_iter()
    .map(
        |(id, name, kind)| agentz_protocol::thread::PermissionOption {
            id: acp::PermissionOptionId::new(id),
            name: name.into(),
            kind,
        },
    )
    .collect()
}

fn run_tests_call(
    status: acp::ToolCallStatus,
    answer: Option<agentz_protocol::thread::PermissionOption>,
) -> Entry {
    let mut entry = work("run-1", acp::ToolKind::Execute, None);
    if let Entry::ToolCall(tool_call) = &mut entry {
        tool_call.title = "npm test".into();
        // What it printed, so a finished run has no "no output" mark.
        tool_call.text = vec!["PASS".into()];
        tool_call.status = status;
        tool_call.answer = answer.map(ToolAnswer::Chose);
    }
    entry
}
