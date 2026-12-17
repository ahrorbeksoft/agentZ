use std::path::PathBuf;
use std::sync::Arc;

use agentz_client::ssh::RemotePlatform;
use agentz_protocol::artifacts::ArtifactId;
use agentz_protocol::layout::Node;
use agentz_protocol::spaces::{
    Pane, PaneAgent, PaneAgentState, PaneContent, PaneTerminal, Space, SpaceId, Tab, TabId,
};
use futures::AsyncReadExt as _;
use gpui::TestAppContext;
use http_client::AsyncBody;

use super::server_binary::download_remote_server;
use super::*;

fn spaces(state: Option<PaneAgentState>) -> SpacesSnapshot {
    SpacesSnapshot {
        spaces: vec![Space {
            id: SpaceId(1),
            name: None,
            folder: PathBuf::from("/tmp/demo"),
            project_id: None,
            tabs: vec![Tab {
                id: TabId(2),
                name: None,
                root: Node::Pane(PaneId(3)),
                panes: vec![Pane {
                    id: PaneId(3),
                    content: PaneContent::Terminal(PaneTerminal {
                        folder: PathBuf::from("/tmp/demo"),
                        command: None,
                    }),
                    agent: state.map(|state| PaneAgent {
                        registry_agent: None,
                        name: "Codex".to_string(),
                        state,
                    }),
                    folder: None,
                    program: None,
                    command_line: None,
                }],
            }],
            git: None,
            current: None,
        }],
    }
}

/// A published app downloads another machine's server from its release once, checked
/// against the release's checksums, and drops older releases' servers.
#[test]
fn downloads_other_machines_servers_from_the_release() {
    use async_compression::futures::bufread::GzipEncoder;
    use sha2::Digest as _;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    let server = b"#!/bin/sh\necho agentz-server\n".to_vec();
    let mut compressed = Vec::new();
    smol::block_on(GzipEncoder::new(&server[..]).read_to_end(&mut compressed)).expect("compresses");
    let digest: String = sha2::Sha256::digest(&compressed)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let damaged = "0".repeat(64);
    let checksums = format!(
        "{digest}  agentz-server-aarch64-unknown-linux-musl.gz\n\
         {damaged} *agentz-server-x86_64-unknown-linux-musl.gz\n\
         {digest}  agentZ-linux-x86_64.tar.xz\n"
    );
    let downloads = Arc::new(AtomicUsize::new(0));
    let http_client = {
        let downloads = downloads.clone();
        http_client::FakeHttpClient::create(move |request| {
            let body = match request.uri().path() {
                "/agentZ/releases/download/v9.9.9/SHA256SUMS" => {
                    Some(checksums.clone().into_bytes())
                }
                "/agentZ/releases/download/v9.9.9/agentz-server-aarch64-unknown-linux-musl.gz"
                | "/agentZ/releases/download/v9.9.9/agentz-server-x86_64-unknown-linux-musl.gz" => {
                    downloads.fetch_add(1, SeqCst);
                    Some(compressed.clone())
                }
                _ => None,
            };
            async move {
                Ok(match body {
                    Some(body) => http_client::Response::builder()
                        .status(200)
                        .body(AsyncBody::from(body))?,
                    None => http_client::Response::builder()
                        .status(404)
                        .body(AsyncBody::empty())?,
                })
            }
        })
    };
    let directory = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir(directory.path().join("v9.9.8")).expect("an older release");
    let download = |os, arch| {
        let platform = RemotePlatform::from_uname(os, arch).expect("parses");
        smol::block_on(download_remote_server(
            http_client.as_ref(),
            directory.path(),
            "https://example.com/agentZ",
            "v9.9.9",
            platform,
        ))
    };

    for _ in 0..2 {
        let path = download("Linux", "aarch64").expect("downloads");
        assert_eq!(std::fs::read(&path).expect("reads it"), server);
    }
    assert_eq!(downloads.load(SeqCst), 1);
    assert!(!directory.path().join("v9.9.8").exists());

    let error = download("Linux", "x86_64").expect_err("is damaged");
    assert!(
        format!("{error:#}").contains("doesn't match agentZ v9.9.9's SHA256SUMS"),
        "{error:#}"
    );
    assert!(
        !directory
            .path()
            .join("v9.9.9/agentz-server-x86_64-unknown-linux-musl")
            .exists()
    );
    let error = download("Darwin", "arm64").expect_err("isn't in the release");
    assert_eq!(
        format!("{error:#}"),
        "downloading agentz-server for macOS aarch64: SHA256SUMS of agentZ v9.9.9 doesn't name \
         agentz-server-aarch64-apple-darwin.gz"
    );
}
/// herdr's wake recovery: a machine over SSH that waits to reconnect is tried now, keeping
/// its backoff, and a connected one is asked to answer. This Mac's own socket is left alone.
#[gpui::test]
fn waking_retries_and_checks_machines_over_ssh(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        ServerClient::new_for_test(MachineId::Local, "devbox".into(), spaces(None), cx)
    });
    let (retry_now, mut retry_requested) = oneshot::channel();
    let (check_connection, mut check_requests) = mpsc::unbounded();
    client.update(cx, |client, _| {
        client.retry_now = Some(retry_now);
        client.check_connection = Some(check_connection);
        client.system_woke();
        assert!(client.retry_now.is_some());
        assert!(client.woke_at.is_none());

        client.set_transport_for_test(Transport::Ssh("devbox".into()));
        client.system_woke();
        assert!(client.woke_at.is_some());
    });
    assert_eq!(retry_requested.try_recv(), Ok(Some(Retry::Woke)));
    assert_eq!(check_requests.try_recv(), Ok(()));
}

/// t3code's `NetworkChanged`: joining another network tries the routes above the one in use
/// now, asks the connection to answer, and has a machine waiting to reconnect tried now.
#[gpui::test]
fn a_network_change_probes_checks_and_retries(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        ServerClient::new_for_test(MachineId::Remote(1), "devbox".into(), spaces(None), cx)
    });
    let mut probe_requests = client.update(cx, |client, _| {
        client.set_transport_for_test(Transport::Ssh("devbox".into()));
        client.probe_requests_for_test()
    });
    let (retry_now, mut retry_requested) = oneshot::channel();
    let (check_connection, mut check_requests) = mpsc::unbounded();
    client.update(cx, |client, _| {
        client.retry_now = Some(retry_now);
        client.check_connection = Some(check_connection);
        client.network_changed();
    });
    assert_eq!(probe_requests.try_recv().ok(), Some(false));
    assert_eq!(check_requests.try_recv(), Ok(()));
    assert_eq!(retry_requested.try_recv(), Ok(Some(Retry::Woke)));
}

#[gpui::test]
fn a_pane_agent_that_finishes_is_unseen_until_shown(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces(None), cx)
    });
    let status = |cx: &mut TestAppContext| {
        client.read_with(cx, |client, _| {
            let (_, _, pane) = client.spaces().pane(PaneId(3)).expect("the pane");
            client.pane_agent_status(pane)
        })
    };
    let set = |state, cx: &mut TestAppContext| {
        client.update(cx, |client, cx| client.set_spaces(spaces(Some(state)), cx))
    };

    // Idle from the start isn't a finish.
    set(PaneAgentState::Idle, cx);
    assert_eq!(status(cx), None);
    set(PaneAgentState::Working, cx);
    assert_eq!(status(cx), Some(ThreadStatus::Working));
    set(PaneAgentState::Blocked, cx);
    assert_eq!(status(cx), Some(ThreadStatus::PendingApproval));
    set(PaneAgentState::Working, cx);
    set(PaneAgentState::Idle, cx);
    assert_eq!(status(cx), Some(ThreadStatus::Completed));

    client.update(cx, |client, cx| client.mark_pane_seen(PaneId(3), cx));
    assert_eq!(status(cx), None);
}

#[gpui::test]
fn a_pane_agent_asks_for_attention_as_it_finishes_or_gets_blocked(cx: &mut TestAppContext) {
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces(None), cx)
    });
    let attention = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|cx| {
        let attention = attention.clone();
        cx.subscribe(&client, move |_, event: &ServerClientEvent, _| {
            if let ServerClientEvent::PaneNeedsAttention(pane, status) = event {
                attention.borrow_mut().push((*pane, *status));
            }
        })
        .detach();
    });
    let set = |state, cx: &mut TestAppContext| {
        client.update(cx, |client, cx| client.set_spaces(spaces(Some(state)), cx))
    };

    set(PaneAgentState::Idle, cx);
    set(PaneAgentState::Working, cx);
    set(PaneAgentState::Blocked, cx);
    set(PaneAgentState::Working, cx);
    set(PaneAgentState::Idle, cx);
    // An agent at its prompt from the start finished nothing.
    set(PaneAgentState::Unknown, cx);
    set(PaneAgentState::Idle, cx);
    assert_eq!(
        *attention.borrow(),
        vec![
            (PaneId(3), ThreadStatus::PendingApproval),
            (PaneId(3), ThreadStatus::Completed),
        ]
    );

    // A pane the client hasn't seen before is no news, blocked or not: so are the spaces
    // that arrive on connecting.
    attention.borrow_mut().clear();
    client.update(cx, |client, cx| {
        client.set_spaces(SpacesSnapshot::default(), cx);
        client.set_spaces(spaces(Some(PaneAgentState::Blocked)), cx);
    });
    assert!(attention.borrow().is_empty());
}

#[gpui::test]
fn only_a_publish_while_connected_is_news(cx: &mut TestAppContext) {
    use agentz_protocol::artifacts::{ArtifactKind, ArtifactVersion};

    let artifact = |id: &str, versions: usize| Artifact {
        id: ArtifactId(id.to_string()),
        title: id.to_string(),
        kind: ArtifactKind::Document,
        versions: vec![
            ArtifactVersion {
                published_at: 1,
                bytes: 10,
                files: Vec::new(),
            };
            versions
        ],
        thread_id: Some(ThreadId(1)),
        project_id: None,
        agent_id: None,
        preview: String::new(),
        design: None,
        frame_key: "key".into(),
    };
    let artifacts = |list: Vec<Artifact>| Artifacts {
        artifacts: list,
        pages: None,
    };
    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        ServerClient::new_for_test(
            MachineId::Local,
            "This Mac".into(),
            SpacesSnapshot::default(),
            cx,
        )
    });
    let published = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    cx.update(|cx| {
        let published = published.clone();
        cx.subscribe(&client, move |_, event: &ServerClientEvent, _| {
            if let ServerClientEvent::ArtifactPublished(artifact) = event {
                published
                    .borrow_mut()
                    .push((artifact.id.0.clone(), artifact.latest()));
            }
        })
        .detach();
    });

    // What the session brings was published before.
    client.update(cx, |client, cx| {
        client.set_artifacts_for_test(artifacts(vec![artifact("plan", 1)]), cx)
    });
    let change = |list: Vec<Artifact>, cx: &mut TestAppContext| {
        client.update(cx, |client, cx| {
            client.handle_event(Event::Artifacts(artifacts(list)), cx)
        })
    };
    change(vec![artifact("plan", 1), artifact("report", 1)], cx);
    change(vec![artifact("plan", 2), artifact("report", 1)], cx);
    // A deletion is no publish.
    change(vec![artifact("plan", 2)], cx);
    assert_eq!(
        *published.borrow(),
        vec![("report".to_string(), 1), ("plan".to_string(), 2)]
    );
}

#[test]
fn names_a_request_by_its_variant() {
    use agentz_protocol::Request;
    assert_eq!(
        super::request_name(&Request::SubscribeSession),
        "SubscribeSession"
    );
    assert_eq!(
        super::request_name(&Request::BrowseDirectories {
            partial_path: "~/projects".to_string()
        }),
        "BrowseDirectories"
    );
}

/// What the first flight subscribed to waits for its thread, with the updates that came
/// meanwhile; one nothing takes is let go, so the server doesn't keep its agent for it.
#[gpui::test]
fn a_thread_takes_what_the_first_flight_fetched_for_it(cx: &mut TestAppContext) {
    use agentz_protocol::thread::ThreadUpdate;
    use agentz_protocol::{ConnectionId, ThreadId};
    use futures::FutureExt as _;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces(None), cx)
    });
    let open = ConnectionId::Thread(ThreadId(3));
    let unclaimed = ConnectionId::Thread(ThreadId(4));
    let projects = agentz_protocol::ProjectsRevision {
        epoch: 9,
        revision: 12,
    };
    let first = first_flight::FirstRequests {
        registry_hash: Some(7),
        projects: Some(projects),
        threads: vec![(open, Some((30, 5))), (unclaimed, None)],
    };
    assert_eq!(
        first.requests(),
        [
            Request::ResubscribeSession {
                registry_hash: Some(7),
                projects: Some(projects),
            },
            Request::ResumeThread {
                connection: open,
                copy: 30,
                revision: 5,
            },
            Request::SubscribeThread(unclaimed),
        ]
    );
    let answered = |answer: Response| -> agentz_client::ResponseFuture {
        futures::future::ready(Ok(answer)).boxed()
    };
    let answers = first.answers(vec![
        answered(Response::Ok),
        answered(Response::Ok),
        answered(Response::ThreadCreated(ThreadId(4))),
    ]);
    assert!(answers.session.is_some());
    let update = |entry_count| ThreadUpdate {
        state: Vec::new(),
        entry_count,
        entries: Vec::new(),
        appended: Vec::new(),
        tool_calls: Vec::new(),
        elided: Vec::new(),
        revision: entry_count as u64,
    };
    client.update(cx, |client, cx| {
        client.keep_prefetched(answers.threads, cx);
        assert_eq!(client.prefetched_threads_for_test(), [open, unclaimed]);
        assert_eq!(client.keep_prefetched_update(open, update(1)), None);
        let other = ConnectionId::Thread(ThreadId(5));
        assert_eq!(
            client.keep_prefetched_update(other, update(2)),
            Some(update(2))
        );

        let (response, updates) = client.subscribe_thread(open, Some((30, 5)));
        assert_eq!(updates, [update(1)]);
        assert!(matches!(response.now_or_never(), Some(Ok(Response::Ok))));
        assert_eq!(client.prefetched_threads_for_test(), [unclaimed]);
    });

    cx.executor()
        .advance_clock(std::time::Duration::from_secs(31));
    cx.run_until_parked();
    client.read_with(cx, |client, _| {
        assert!(client.prefetched_threads_for_test().is_empty());
        assert_eq!(client.sent_for_test(), [Request::UnwatchThread(unclaimed)]);
    });
}

/// A thread the first flight subscribed to arrives as a window of its newest entries, as any
/// subscription's answer does, and the updates since go onto it.
#[gpui::test]
fn a_prefetched_thread_arrives_as_a_window(cx: &mut TestAppContext) {
    use agentz_protocol::thread::{Entry, ThreadUpdate, ThreadView};
    use agentz_protocol::{ConnectionId, ThreadId};
    use futures::FutureExt as _;

    let client = cx.update(|cx| {
        crate::init_for_test(cx);
        ServerClient::new_for_test(MachineId::Local, "This Mac".into(), spaces(None), cx)
    });
    let connection = ConnectionId::Thread(ThreadId(3));
    let view = ThreadView {
        entries: (0..200)
            .flat_map(|turn| {
                [
                    Entry::UserMessage(format!("Message {turn}")),
                    Entry::AgentMessage(format!("Reply {turn}")),
                ]
            })
            .collect(),
        ..ThreadView::default()
    };
    let window = view.window();
    let start = window.page.start;
    assert!(start > 0, "a long thread opens on a window");
    client.update(cx, |client, cx| {
        let answer = futures::future::ready(Ok(Response::Thread(window))).boxed();
        client.keep_prefetched(vec![((connection, None), answer)], cx);
        let since = ThreadUpdate {
            state: Vec::new(),
            entry_count: 401,
            entries: vec![(400, Entry::UserMessage("Since".into()))],
            appended: Vec::new(),
            tool_calls: Vec::new(),
            elided: Vec::new(),
            revision: 1,
        };
        assert_eq!(client.keep_prefetched_update(connection, since), None);
    });
    let thread = cx.new(|cx| {
        crate::thread_entity::AgentThread::open(client.clone(), ThreadId(3), "Mock".into(), cx)
    });
    cx.run_until_parked();
    thread.read_with(cx, |thread, _| {
        assert_eq!(thread.first_loaded(), start);
        assert_eq!(thread.entries.len(), 401);
        assert!(
            thread.entries[..start]
                .iter()
                .all(|entry| *entry == Entry::Unloaded)
        );
        assert_eq!(thread.entries[start..400], view.entries[start..]);
        assert_eq!(thread.entries[400], Entry::UserMessage("Since".into()));
    });
    // It took the first flight's answer.
    client.read_with(cx, |client, _| {
        assert!(client.prefetched_threads_for_test().is_empty());
    });
}
