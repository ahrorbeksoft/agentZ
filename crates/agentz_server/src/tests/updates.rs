//! A server updating itself: from a release it downloads, or from a binary its client sends
//! when it can't reach one, over the bare protocol, which is all a client of another
//! protocol version can speak to it (`design/updates/`, topics 7, 9 and 10). In-process
//! servers have no socket to hand off, so each update here ends failing to hand off, with
//! the new binary installed.

use agentz_client::bare::BareConnection;
use agentz_client::ssh::RemotePlatform;
use agentz_protocol::bare::{
    BareClientMessage, BareRequest, BareResponse, BareServerMessage, UpdateStage, UpdateStep,
};
use releases::test_support::{FakeRelease, gzip, sha256_hex};
use tokio::io::AsyncWriteExt as _;

use super::*;

const NEW_SERVER: &[u8] = b"#!/bin/sh\necho the new server\n";

struct Updatable {
    server: TestServer,
    executable: PathBuf,
    _bin_dir: tempfile::TempDir,
}

/// A server whose binary is a scratch file, reading releases at `releases_url`.
fn updatable_server(releases_url: &str) -> Option<Updatable> {
    let bin_dir = tempfile::tempdir().expect("temp dir");
    let executable = bin_dir.path().join("agentz-server");
    std::fs::write(&executable, "the old server").expect("the old server");
    let releases_url = releases_url.to_string();
    let server = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        mock_agent()?,
        mock_accounts(),
        Some(crate::AgentControl {
            executable: executable.clone(),
            socket: bin_dir.path().join("unused.sock"),
        }),
        move |config| {
            config.http_client = Arc::new(reqwest_client::ReqwestClient::new());
            config.releases_url = releases_url;
        },
    )?;
    Some(Updatable {
        server,
        executable,
        _bin_dir: bin_dir,
    })
}

fn release_with(version: &str, server: &[u8], checksums: Option<String>) -> FakeRelease {
    let platform = RemotePlatform::current().expect("a platform agentZ publishes servers for");
    FakeRelease::serve(
        version,
        vec![(
            releases::server_asset_name(platform.rust_target()),
            gzip(server),
        )],
        checksums,
    )
}

async fn bare_connection(server: &ServerHandle) -> BareConnection {
    let (client, server_side) = tokio::io::duplex(1 << 20);
    server.serve(server_side);
    BareConnection::new(client, ClientKind::App, "0.0.0-test".into(), TIMEOUT)
        .await
        .expect("connects")
}

fn build_file(executable: &Path) -> String {
    std::fs::read_to_string(executable.with_file_name("agentz-server.sha256"))
        .expect("the build is recorded")
}

/// A client of another protocol is welcomed with the reason it can't connect, and can still
/// have the server download its update; anything else it sends ends the connection.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_of_another_protocol_can_only_update() {
    let release = release_with("9.9.9", NEW_SERVER, None);
    let Some(updatable) = updatable_server(release.url()) else {
        return;
    };
    let mut client =
        TestClient::connect_with_version(&updatable.server.handle, PROTOCOL_VERSION + 1).await;
    assert!(
        client
            .welcome
            .error
            .as_deref()
            .is_some_and(|error| error.contains("protocol version")),
        "{:?}",
        client.welcome.error
    );

    let update = BareClientMessage {
        id: 7,
        request: BareRequest::UpdateTo {
            version: Some("9.9.9".into()),
            stop_running_turns: false,
        },
    };
    write_message(&mut client.writer, &update)
        .await
        .expect("asks");
    let mut steps = Vec::new();
    let result = loop {
        let message = tokio::time::timeout(TIMEOUT, read_message(&mut client.reader))
            .await
            .expect("answers in time")
            .expect("reads")
            .expect("a message");
        match message {
            BareServerMessage::Progress { id: 7, step } => steps.push(step),
            BareServerMessage::Response { id: 7, result } => break result,
            message => panic!("unexpected message: {message:?}"),
        }
    };
    let failure = result.expect_err("there's no socket to hand off");
    assert_eq!(failure.stage, UpdateStage::HandOff);
    assert!(
        failure.message.contains("doesn't know its socket"),
        "{failure}"
    );
    assert_eq!(steps.first(), Some(&UpdateStep::Checking));
    assert!(steps.contains(&UpdateStep::Verifying));
    assert_eq!(steps.last(), Some(&UpdateStep::HandingOff));
    assert_eq!(
        std::fs::read(&updatable.executable).expect("reads"),
        NEW_SERVER
    );
    assert_eq!(
        build_file(&updatable.executable),
        format!("{}\n", sha256_hex(NEW_SERVER))
    );

    // Requests of its own protocol aren't understood: the connection ends.
    write_message(
        &mut client.writer,
        &ClientMessage::Request {
            id: 8,
            request: Request::Ping,
        },
    )
    .await
    .expect("asks");
    let closed = tokio::time::timeout(
        TIMEOUT,
        read_message::<BareServerMessage>(&mut client.reader),
    )
    .await
    .expect("closes in time");
    assert!(matches!(closed, Ok(None) | Err(_)), "{closed:?}");
}

/// An app sends its first requests with its hello. A server of another protocol can't read
/// them, and closing with some unread would reset the connection and take the welcome along,
/// which left the app showing the machine as offline instead of needing an update.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_of_another_protocol_hears_why_after_its_first_requests() {
    let Some(updatable) = updatable_server("http://127.0.0.1:9") else {
        return;
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("listens");
    let address = listener.local_addr().expect("an address");
    let mut client = tokio::net::TcpStream::connect(address)
        .await
        .expect("connects");
    let (accepted, _) = listener.accept().await.expect("accepts");
    updatable.server.handle.serve(accepted);
    let hello = ClientHello {
        protocol_version: PROTOCOL_VERSION + 1,
        client_version: "0.0.0-test".into(),
        client_kind: ClientKind::App,
        bare: false,
        machine: None,
        compress: false,
        over_ssh: false,
    };
    let mut writer = agentz_protocol::MessageWriter::Plain;
    let mut flight = writer.frames(&hello).expect("encodes");
    for id in 1..=4 {
        let request = Request::Ping;
        let message = ClientMessage::Request { id, request };
        flight.extend(writer.frames(&message).expect("encodes"));
    }
    client.write_all(&flight).await.expect("asks");
    // Long after the server read the first of them, when a reset would have come.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let welcome: ServerWelcome = tokio::time::timeout(TIMEOUT, read_message(&mut client))
        .await
        .expect("answers in time")
        .expect("isn't reset")
        .expect("a welcome");
    assert!(welcome.error.is_some());
    let closed = tokio::time::timeout(TIMEOUT, read_message::<ServerMessage>(&mut client)).await;
    assert!(matches!(closed, Ok(Ok(None))), "{closed:?}");
}

/// Where the release can't be reached, the client sends its own copy of the server, which is
/// checked and installed; a download that doesn't match the release's checksums installs
/// nothing and isn't replaced by the client's; a release the server runs already does nothing.
#[tokio::test(flavor = "multi_thread")]
async fn updates_from_the_release_or_from_the_client() {
    let Some(updatable) = updatable_server("http://127.0.0.1:9") else {
        return;
    };
    let fallback_dir = tempfile::tempdir().expect("temp dir");
    let fallback = fallback_dir.path().join("agentz-server");
    std::fs::write(&fallback, NEW_SERVER).expect("the client's copy");

    let mut connection = bare_connection(&updatable.server.handle).await;
    assert_eq!(connection.welcome().error, None);
    let mut steps = Vec::new();
    let failure = connection
        .update_with_fallback(Some("9.9.9".into()), false, Some(&fallback), &mut |step| {
            steps.push(step)
        })
        .await
        .expect("answers")
        .expect_err("there's no socket to hand off");
    assert_eq!(failure.stage, UpdateStage::HandOff);
    assert_eq!(steps.last(), Some(&UpdateStep::HandingOff));
    assert_eq!(
        std::fs::read(&updatable.executable).expect("reads"),
        NEW_SERVER
    );
    assert_eq!(
        build_file(&updatable.executable),
        format!("{}\n", sha256_hex(NEW_SERVER))
    );

    // A damaged upload is refused.
    let mut connection = bare_connection(&updatable.server.handle).await;
    let refused = connection
        .request(
            BareRequest::UploadServer {
                offset: 0,
                total: 3,
                sha256: "0".repeat(64),
                data: "YWJj".into(),
            },
            &mut |_| {},
        )
        .await
        .expect("answers")
        .expect_err("is damaged");
    assert_eq!(refused.stage, UpdateStage::Checksum);
    assert_eq!(
        std::fs::read(&updatable.executable).expect("reads"),
        NEW_SERVER
    );

    let damaged = release_with(
        "9.9.9",
        NEW_SERVER,
        Some(format!(
            "{}  {}\n",
            "0".repeat(64),
            releases::server_asset_name(
                RemotePlatform::current().expect("a platform").rust_target()
            )
        )),
    );
    let Some(updatable) = updatable_server(damaged.url()) else {
        return;
    };
    let mut connection = bare_connection(&updatable.server.handle).await;
    let failure = connection
        .update_with_fallback(None, false, Some(&fallback), &mut |_| {})
        .await
        .expect("answers")
        .expect_err("doesn't match");
    assert_eq!(failure.stage, UpdateStage::Checksum);
    assert_eq!(
        std::fs::read(&updatable.executable).expect("reads"),
        b"the old server"
    );

    let current = release_with("0.0.0-test", NEW_SERVER, None);
    let Some(updatable) = updatable_server(current.url()) else {
        return;
    };
    let mut connection = bare_connection(&updatable.server.handle).await;
    let answer = connection
        .update_to(None, false, &mut |_| {})
        .await
        .expect("answers");
    assert_eq!(
        answer,
        Ok(BareResponse::AlreadyCurrent("0.0.0-test".into()))
    );
    assert_eq!(
        std::fs::read(&updatable.executable).expect("reads"),
        b"the old server"
    );
}

/// The new server reads the conversations from disk: while one can't be written, as on a full
/// disk, the update is refused rather than left to lose what's unsaved.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_is_refused_while_a_conversation_cannot_be_saved() {
    let Some(server) = TestServer::start() else {
        return;
    };
    // A file is where the conversations' folder goes.
    let transcripts = server.data_dir.path().join("transcripts");
    std::fs::write(&transcripts, "").expect("writes");
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let thread_id = client.create_thread(&server).await;
    let connection = ConnectionId::Thread(thread_id);
    client.subscribe_thread(connection).await;
    client.wait_until_ready(thread_id).await;
    client
        .ok(Request::Prompt {
            connection,
            prompt: PromptPart::text("hello"),
            message_id: None,
        })
        .await;
    client
        .wait_until(|client| {
            let thread = client.thread(connection);
            !thread.is_working() && agent_text(thread).contains("Echo: hello")
        })
        .await;

    let hand_off = || Request::HandOff {
        stop_running_turns: false,
        executable: None,
    };
    let refused = client.request(hand_off()).await.expect_err("refused");
    assert!(refused.message.contains("couldn't be saved"), "{refused:?}");

    // Room again: it's written, and only what this server lacks is in the way.
    std::fs::remove_file(&transcripts).expect("removes");
    let refused = client.request(hand_off()).await.expect_err("no binary");
    assert!(refused.message.contains("its binary"), "{refused:?}");
    let saved = std::fs::read_to_string(transcripts.join(format!("{}.json", thread_id.0)));
    assert!(saved.expect("saved").contains("Echo: hello"));
}
