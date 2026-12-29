//! Two machines for the tests of moves: clients that never connect, answering as servers do.

use agentz_protocol::agents::{
    AgentId, AgentListing, InstallState, RegistryAgentMetadata, RegistrySnapshot,
};
use agentz_protocol::thread_move::{
    MoveCheck, MoveId, MoveRequest, MoveResponse, MoveState, MovedFrom, MovedMachine, PackedFile,
    ThreadMove,
};
use agentz_protocol::{Request, Response};
use gpui::{App, Entity, VisualTestContext};
use projects::{Project, ProjectId, ProjectsSnapshot, RepositoryIdentity, Thread, ThreadId};

use crate::machines::MachineId;
use crate::server_client::ServerClient;

/// What the thread is on the machine it moves to.
pub(crate) const MOVED: ThreadId = ThreadId(20);

pub(crate) fn project(id: u64, path: &str) -> Project {
    Project {
        id: ProjectId(id),
        path: path.into(),
        custom_name: None,
        icon: None,
        workspaces: Vec::new(),
        repository: Some(RepositoryIdentity {
            canonical_key: "github.com/sam/storefront".into(),
            root_path: path.into(),
            remote_name: "origin".into(),
            remote_url: "git@github.com:sam/storefront.git".into(),
            display_name: Some("sam/storefront".into()),
            name: Some("storefront".into()),
        }),
        share_project_skills: false,
        kept_off_skills: Vec::new(),
    }
}

pub(crate) fn thread(id: u64) -> Thread {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "project_id": 1,
        "title": "Rename cart lines",
        "agent_id": "mock",
        "account": 1,
        "session_id": "session",
    }))
    .expect("a thread")
}

pub(crate) fn snapshot(path: &str, threads: Vec<Thread>) -> ProjectsSnapshot {
    ProjectsSnapshot {
        projects: vec![project(1, path)],
        threads,
        ..ProjectsSnapshot::default()
    }
}

pub(crate) fn move_id(number: u8) -> MoveId {
    MoveId(format!("{number:032x}"))
}

pub(crate) fn moved_machine(label: &str) -> MovedMachine {
    MovedMachine {
        id: format!("{label}-id"),
        // Another app's name for it.
        label: format!("the other app's {label}"),
        host: format!("{label}.local"),
    }
}

/// The thread on its way to `to`, or gone there, as `state` says.
pub(crate) fn moving(mut thread: Thread, number: u8, to: &str, state: MoveState) -> Thread {
    thread.moving_to = Some(ThreadMove {
        id: move_id(number),
        machine: moved_machine(to),
        state,
        left: None,
        asked: None,
    });
    thread
}

/// The thread as it came from `from`, where it was `thread_id`.
pub(crate) fn moved_from(mut thread: Thread, number: u8, from: &str, thread_id: u64) -> Thread {
    thread.moves.push(MovedFrom {
        id: move_id(number),
        from: moved_machine(from),
        thread_id: ThreadId(thread_id),
        entries: 2,
        at: std::time::SystemTime::UNIX_EPOCH,
        notes: Vec::new(),
    });
    thread
}

/// A connected machine with what the server says of it, whose agent is the mock.
pub(crate) fn machine(
    machine: MachineId,
    label: &str,
    snapshot: ProjectsSnapshot,
    cx: &mut App,
) -> Entity<ServerClient> {
    let client = ServerClient::new_for_test(machine, label.to_string().into(), cx);
    client.update(cx, |client, cx| {
        client.set_machine_id(Some(format!("{label}-id")));
        client.set_hostname_for_test(&format!("{label}.local"));
        client.set_session_loaded_for_test(cx);
    });
    let projects = client.read(cx).projects().clone();
    projects.update(cx, |store, cx| store.set_snapshot(snapshot, cx));
    install(&client, "mock", "Mock", cx);
    client
}

pub(crate) fn install(client: &Entity<ServerClient>, id: &str, name: &str, cx: &mut App) {
    let registry = client.read(cx).registry().clone();
    registry.update(cx, |registry, cx| {
        registry.set_snapshot(
            RegistrySnapshot {
                agents: vec![AgentListing {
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
                    install_state: InstallState::installed("1.0.0"),
                    custom_command: None,
                    accounts: None,
                }],
                is_fetching: false,
                fetch_error: None,
            },
            cx,
        )
    });
}

/// Answers a move's requests as both machines' servers do, but leaves those `is_held` names
/// waiting. `check` is what the thread's machine says of it.
pub(crate) fn answer_moves(
    client: &Entity<ServerClient>,
    check: MoveCheck,
    is_held: impl Fn(&MoveRequest) -> bool + 'static,
    cx: &mut VisualTestContext,
) {
    client.update(cx, |client, _| {
        client.hold_unanswered_for_test();
        client.answer_for_test(move |request| {
            let request = match request {
                Request::MoveThread(request) => request,
                Request::CloneProject { .. } | Request::AddProject { .. } => {
                    return Some(Response::ProjectAdded(ProjectId(9)));
                }
                _ => return None,
            };
            if is_held(request) {
                return None;
            }
            Some(Response::MoveThread(match request {
                MoveRequest::Check { .. } => MoveResponse::Check(check.clone()),
                MoveRequest::Prepare { .. } => MoveResponse::Prepared { have: Vec::new() },
                MoveRequest::Pack { .. } => MoveResponse::Packed {
                    files: [1000, 3 * 1024 * 1024 - 1000]
                        .map(|bytes| PackedFile {
                            bytes,
                            sha256: String::new(),
                        })
                        .to_vec(),
                },
                MoveRequest::ReadPart { .. } => MoveResponse::Part {
                    data: String::new(),
                },
                MoveRequest::WritePart { .. } => MoveResponse::Written { received: 0 },
                MoveRequest::Confirm { .. } => MoveResponse::Confirmed {
                    changed: Vec::new(),
                },
                MoveRequest::Import { .. } => MoveResponse::Imported { thread_id: MOVED },
                MoveRequest::Accept { .. }
                | MoveRequest::Receive { .. }
                | MoveRequest::Finish { .. }
                | MoveRequest::Release { .. }
                | MoveRequest::Drop { .. } => MoveResponse::Done,
            }))
        });
    });
}

/// What the machine was asked of moves.
pub(crate) fn asked(client: &Entity<ServerClient>, cx: &VisualTestContext) -> Vec<MoveRequest> {
    client.read_with(cx, |client, _| {
        client
            .sent_for_test()
            .into_iter()
            .filter_map(|request| match request {
                Request::MoveThread(request) => Some(request),
                _ => None,
            })
            .collect()
    })
}

/// Changes a thread as its server would.
pub(crate) fn change(
    client: &Entity<ServerClient>,
    threads: Vec<Thread>,
    cx: &mut VisualTestContext,
) {
    let projects = client.read_with(cx, |client, _| client.projects().clone());
    projects.update(cx, |store, cx| {
        let snapshot = ProjectsSnapshot {
            threads,
            ..store.snapshot()
        };
        store.set_snapshot(snapshot, cx)
    });
    cx.run_until_parked();
}
