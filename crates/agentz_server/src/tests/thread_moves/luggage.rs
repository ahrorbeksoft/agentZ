//! What goes along with a thread that moves: its artifacts, its queue and its wait for a
//! limit's reset; what changed meanwhile, and how the rest of the connection fares.

use std::collections::VecDeque;
use std::time::{Instant, SystemTime};

use agentz_client::thread_move::{MoveOutcome, MoveStep, drive};
use agentz_protocol::artifacts::{ArtifactId, ArtifactReply, ArtifactRequest, TopicPicks};
use agentz_protocol::thread_move::MoveNote;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::between::{Side, connect, move_thread, over, plan, two_machines};
use super::*;

impl TestClient {
    async fn artifact(&mut self, request: ArtifactRequest) -> Result<ArtifactReply, String> {
        match self.request(Request::Artifact(request)).await {
            Ok(Response::Artifact(reply)) => Ok(reply),
            Ok(response) => panic!("unexpected response: {response:?}"),
            Err(error) => Err(error.message),
        }
    }

    async fn listed_artifacts(&mut self) -> Vec<ArtifactId> {
        match self.artifact(ArtifactRequest::List).await {
            Ok(ArtifactReply::List(listings)) => listings
                .into_iter()
                .map(|listing| listing.artifact.id)
                .collect(),
            reply => panic!("unexpected reply: {reply:?}"),
        }
    }
}

fn artifact_id(published: &Value) -> ArtifactId {
    ArtifactId(
        published["artifactId"]
            .as_str()
            .expect("an artifact id")
            .to_string(),
    )
}

/// A thread's document and design are there under their ids, every version and pick, and its
/// agent publishes the next ones to them. Here they're out of the lists and take no changes,
/// and a page opened from an old link shows the one there.
#[tokio::test(flavor = "multi_thread")]
async fn artifacts_go_along_under_their_ids() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let thread_id = here.worktree_thread("feature").await;
    let staying = here.client.create_thread_in(here.project_id).await;
    here.client.wait_until_ready(thread_id).await;
    here.client.prompt_and_wait(thread_id, "hello").await;
    let files = tempfile::tempdir().expect("temp dir");
    let report = files.path().join("report.md");
    let runs = files.path().join("runs.csv");
    std::fs::write(&runs, "run,ms\n1,20\n").expect("write");
    let mut document = None;
    for text in ["# Faster", "# Faster, again"] {
        std::fs::write(&report, text).expect("write");
        let mut arguments = json!({"title": "Benchmarks", "file": report, "files": [runs]});
        if let Some(ArtifactId(id)) = &document {
            arguments["artifactId"] = json!(id);
        }
        let published = here
            .client
            .tool(thread_id, "agentz_document_publish", arguments)
            .await;
        document = Some(artifact_id(&published));
    }
    let document = document.expect("published");
    let picture = files.path().join("a.svg");
    std::fs::write(&picture, "<svg xmlns='http://www.w3.org/2000/svg'/>").expect("write");
    let variant = |name: &str| json!({"name": name, "picture": picture});
    let published = here
        .client
        .tool(
            thread_id,
            "agentz_design_publish",
            json!({"title": "Plans page", "deviationReason": "a test", "topics": [{
                "title": "The plans page",
                "today": {"picture": picture},
                "variants": [variant("Table"), variant("Cards")]}]}),
        )
        .await;
    let design = artifact_id(&published);
    let picks = TopicPicks {
        pick: Some("Cards".into()),
        ..TopicPicks::default()
    };
    here.client
        .artifact(ArtifactRequest::SetPicks {
            id: design.clone(),
            version: 1,
            topic: 0,
            picks: picks.clone(),
        })
        .await
        .expect("picks");
    let kept = here
        .client
        .tool(
            staying,
            "agentz_document_publish",
            json!({"title": "Stays", "file": report}),
        )
        .await;
    let kept = artifact_id(&kept);

    let plan = plan(1, &here, &there, thread_id);
    let moved = move_thread(&mut here, &mut there, plan).await;
    let mut listed = there.client.listed_artifacts().await;
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    let mut expected = vec![document.clone(), design.clone()];
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(listed, expected);
    for (version, text) in [(1, "# Faster"), (2, "# Faster, again")] {
        let read = there
            .client
            .artifact(ArtifactRequest::Read {
                id: document.clone(),
                version: Some(version),
            })
            .await;
        assert!(
            matches!(&read, Ok(ArtifactReply::Page { source, .. }) if source == text),
            "{read:?}"
        );
    }
    let file = there
        .client
        .artifact(ArtifactRequest::File {
            id: document.clone(),
            version: 1,
            name: "runs.csv".into(),
            thumbnail: false,
        })
        .await;
    assert!(file.is_ok(), "{file:?}");
    let read = there
        .client
        .artifact(ArtifactRequest::Design {
            id: design.clone(),
            version: None,
        })
        .await;
    let Ok(ArtifactReply::Design {
        picks: read,
        listing,
        ..
    }) = read
    else {
        panic!("expected the design: {read:?}");
    };
    assert_eq!(read.topics, std::slice::from_ref(&picks));
    assert_eq!(listing.artifact.thread_id, Some(moved));
    assert_eq!(listing.artifact.project_id, Some(there.project_id));
    let next = there
        .client
        .tool(
            moved,
            "agentz_document_publish",
            json!({"title": "Benchmarks", "file": report, "artifactId": document.0}),
        )
        .await;
    assert_eq!(next["version"], json!(3));

    assert_eq!(here.client.listed_artifacts().await, [kept]);
    let shut = "This thread goes on on devbox1.";
    assert_eq!(
        here.client
            .artifact(ArtifactRequest::SetPicks {
                id: design.clone(),
                version: 1,
                topic: 0,
                picks: TopicPicks::default(),
            })
            .await,
        Err(shut.into())
    );
    let refused = here
        .client
        .call_tool(
            ToolCaller::Thread(staying),
            "agentz_document_publish",
            json!({"title": "Benchmarks", "file": report, "artifactId": document.0}),
        )
        .await;
    assert!(refused.is_error);
    assert_eq!(refused.value["message"], json!(shut));

    // The page here is the old copy's until the app says it reaches the other machine.
    let Response::Session(session) = here.client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.expect("a pages server");
    let link = format!("/a/{}?t={}", document.0, pages.token);
    let page = |target: String| {
        let address = pages.address.clone();
        async move { super::super::artifacts::page_request(&address, "GET", &target, "").await }
    };
    assert_eq!(page(link.clone()).await.0, 200);
    here.client
        .ok(Request::SetPeers(agentz_protocol::Peers {
            this_machine: "mac".into(),
            is_remote: false,
            machines: vec![agentz_protocol::PeerMachine {
                name: "devbox1".into(),
                id: None,
                host: None,
                online: true,
            }],
            checkouts: Vec::new(),
        }))
        .await;
    assert_eq!(page(link).await.0, 302);

    // Go On Here lists them again.
    here.client
        .release(&move_id(1), Release::GoesOnHere)
        .await
        .expect("goes on here");
    assert_eq!(here.client.listed_artifacts().await.len(), 3);
}

/// What was queued goes to its agent there, in order, a secret as the words that it stayed. A
/// file written after the thread was packed is named to the user and the agent.
#[tokio::test(flavor = "multi_thread")]
async fn a_queue_goes_on_and_later_changes_are_named() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    let thread_id = here.worktree_thread("feature").await;
    here.client.wait_until_ready(thread_id).await;
    here.client.prompt_and_wait(thread_id, "hello").await;
    let (source, target) = (here.connection().await, there.connection().await);
    let (source, target) = (over(&source), over(&target));
    here.queue(
        thread_id,
        vec![
            PromptPart::text("first"),
            vec![
                PromptPart::Text("deploy with ".into()),
                PromptPart::Secret {
                    name: "TOKEN".into(),
                    path: "/secrets/1/token".into(),
                },
            ],
        ],
    )
    .await;
    let folder = here.folder(thread_id);
    let plan = plan(1, &here, &there, thread_id);
    let outcome = drive(&source, &target, plan, |step| {
        if step == MoveStep::SettingUp {
            std::fs::write(folder.join("late.txt"), "late").expect("write");
        }
    })
    .await;
    let MoveOutcome::Moved(moved) = outcome else {
        panic!("it didn't move: {outcome:?}");
    };
    there.wait_for_thread(moved).await;
    assert_eq!(
        there.thread(moved).moves[0].notes,
        [MoveNote::ChangedMeanwhile {
            files: vec!["late.txt".into()]
        }]
    );
    there.client.wait_until_ready(moved).await;
    let connection = ConnectionId::Thread(moved);
    there
        .client
        .wait_until(|client| {
            client.user_messages(moved).len() == 3 && !client.thread(connection).is_working()
        })
        .await;
    assert_eq!(
        there.client.user_messages(moved),
        [
            "hello",
            "first",
            "deploy with TOKEN (a secret that stayed on mac; ask for it again)"
        ]
    );
    assert!(there.client.queued_texts(moved).is_empty());
    assert!(!there.folder(moved).join("late.txt").exists());
    // Closing the notice is for good.
    let id = there.thread(moved).moves[0].id.clone();
    there
        .client
        .release(&id, Release::Dismissed)
        .await
        .expect("closes it");
    assert!(there.thread(moved).moves[0].notes.is_empty());
}

/// A thread that waits for its account's limit to reset waits on there on the same login, and
/// not on another.
#[tokio::test(flavor = "multi_thread")]
async fn a_wait_for_the_reset_goes_along_to_the_same_login() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    for same_login in [true, false] {
        let number = u8::from(same_login);
        let thread_id = here.worktree_thread(&format!("feature-{number}")).await;
        here.client.wait_until_ready(thread_id).await;
        here.client.prompt_and_wait(thread_id, "hello").await;
        let resets_at = SystemTime::now() + Duration::from_secs(4);
        here.server
            .handle
            .on_server(move |server| server.continues_for_test(thread_id, resets_at))
            .await;
        let mut plan = plan(number, &here, &there, thread_id);
        plan.same_login = same_login;
        let moved = move_thread(&mut here, &mut there, plan).await;
        if !same_login {
            assert_eq!(there.thread(moved).continues_at, None);
            continue;
        }
        assert!(there.thread(moved).continues_at.is_some());
        there
            .client
            .subscribe_thread(ConnectionId::Thread(moved))
            .await;
        there
            .client
            .wait_until(|client| client.user_messages(moved) == ["hello", "Continue."])
            .await;
        // The copy that stayed doesn't.
        assert_eq!(here.client.user_messages(thread_id), ["hello"]);
    }
}

/// Bytes a second each way, and the time they take on the way.
const SLOW: f64 = 2_000_000. / 8.;
const DELAY: Duration = Duration::from_millis(50);

/// Passes on what's read as a slow line does: so many bytes a second, each later.
async fn pump(
    mut from: impl tokio::io::AsyncRead + Unpin,
    mut to: impl tokio::io::AsyncWrite + Unpin,
) {
    let (sender, mut line) = tokio::sync::mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    let reading = async move {
        let mut sent = Instant::now();
        let mut buffer = vec![0; 1024];
        while let Ok(read @ 1..) = from.read(&mut buffer).await {
            sent = sent.max(Instant::now()) + Duration::from_secs_f64(read as f64 / SLOW);
            tokio::time::sleep_until(sent.into()).await;
            if sender
                .send((sent + DELAY, buffer[..read].to_vec()))
                .is_err()
            {
                break;
            }
        }
    };
    let writing = async move {
        while let Some((at, bytes)) = line.recv().await {
            tokio::time::sleep_until(at.into()).await;
            if to.write_all(&bytes).await.is_err() {
                break;
            }
        }
    };
    tokio::join!(reading, writing);
}

fn over_a_slow_line(side: &Side) -> tokio::io::DuplexStream {
    let (client, near) = tokio::io::duplex(4096);
    let (far, server) = tokio::io::duplex(4096);
    side.server.handle.serve(server);
    let ((near_read, near_write), (far_read, far_write)) =
        (tokio::io::split(near), tokio::io::split(far));
    tokio::spawn(pump(near_read, far_write));
    tokio::spawn(pump(far_read, near_write));
    client
}

/// Bytes that don't compress.
fn noise(count: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    })
    .flatten()
    .take(count)
    .collect()
}

/// While a thread's files go over a slow line, what else is on it waits a moment only. A big
/// one goes over a fast line whole.
#[tokio::test(flavor = "multi_thread")]
async fn a_big_thread_leaves_a_slow_line_usable() {
    let Some((mut here, mut there)) = two_machines().await else {
        return;
    };
    for (number, megabytes, is_slow) in [(1, 2, true), (2, 40, false)] {
        let thread_id = here.worktree_thread(&format!("feature-{number}")).await;
        here.client.wait_until_ready(thread_id).await;
        here.client.prompt_and_wait(thread_id, "hello").await;
        let bytes = noise(megabytes * 1_000_000);
        std::fs::write(here.folder(thread_id).join("big.bin"), &bytes).expect("write");
        let source = here.connection().await;
        let target = match is_slow {
            true => connect(over_a_slow_line(&there)).await,
            false => there.connection().await,
        };
        let pings = tokio::spawn({
            let target = target.clone();
            async move {
                let mut waits = VecDeque::new();
                loop {
                    let asked = Instant::now();
                    if target.request(Request::Ping).await.is_err() {
                        return waits;
                    }
                    waits.push_back(asked.elapsed());
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        });
        let mut steps = Vec::new();
        let outcome = drive(
            &over(&source),
            &over(&target),
            plan(number, &here, &there, thread_id),
            |step| steps.push(step),
        )
        .await;
        target.close();
        let MoveOutcome::Moved(moved) = outcome else {
            panic!("it didn't move: {outcome:?}");
        };
        there.wait_for_thread(moved).await;
        assert!(std::fs::read(there.folder(moved).join("big.bin")).expect("read") == bytes);
        assert_eq!(steps.first(), Some(&MoveStep::Packing));
        assert_eq!(steps.last(), Some(&MoveStep::SettingUp));
        assert!(steps.iter().any(
            |step| matches!(step, MoveStep::Sending { sent, total } if sent == total && *total > 0)
        ));
        if is_slow {
            let waits = pings.await.expect("pinged");
            assert!(waits.len() > 10, "{waits:?}");
            // All parts at once would make it wait for over five seconds.
            let longest = waits.iter().max().expect("waits");
            assert!(*longest < Duration::from_secs(3), "{waits:?}");
        }
    }
}
