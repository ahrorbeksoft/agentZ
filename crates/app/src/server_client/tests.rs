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
    let asset = |name: &str| {
        serde_json::json!({
            "name": name,
            "browser_download_url": format!("https://example.com/download/v9.9.9/{name}"),
        })
    };
    let release = serde_json::json!({
        "tag_name": "v9.9.9",
        "assets": [
            asset("SHA256SUMS"),
            asset("agentz-server-aarch64-unknown-linux-musl.gz"),
            asset("agentz-server-x86_64-unknown-linux-musl.gz"),
        ],
    })
    .to_string();
    let http_client = {
        let downloads = downloads.clone();
        http_client::FakeHttpClient::create(move |request| {
            let body = match request.uri().path() {
                "/repos/agentZ/releases/tags/v9.9.9" => Some(release.clone().into_bytes()),
                "/download/v9.9.9/SHA256SUMS" => Some(checksums.clone().into_bytes()),
                "/download/v9.9.9/agentz-server-aarch64-unknown-linux-musl.gz"
                | "/download/v9.9.9/agentz-server-x86_64-unknown-linux-musl.gz" => {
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
            "https://example.com/repos/agentZ",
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
