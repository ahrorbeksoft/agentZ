//! The connection's first flight and its liveness, against a fake server on a pipe.

use std::time::Duration;

use agentz_protocol::compression::Compressor;
use agentz_protocol::{
    ClientHello, ClientKind, ClientMessage, MachineInfo, MessageReader, PROTOCOL_VERSION, Request,
    Response, ServerMessage, ServerWelcome, read_message, write_message,
};
use tokio::io::AsyncWriteExt as _;

use crate::{Connection, Handshake, connect_asking_first, protocol_mismatch};

fn welcome() -> ServerWelcome {
    ServerWelcome {
        protocol_version: PROTOCOL_VERSION,
        server_version: "0.0.0-test".into(),
        machine: MachineInfo {
            id: "machine".into(),
            hostname: "devbox1".into(),
            os: "linux".into(),
            arch: "x86_64".into(),
        },
        pid: 1,
        capabilities: Vec::new(),
        build: None,
        binary_modified: None,
        executable: None,
        service: false,
        clock: None,
        error: None,
    }
}

/// A long answer that hardly compresses, so it takes several frames.
fn long_text() -> String {
    let mut state: u64 = 7;
    (0..400_000)
        .map(|_| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            char::from(b'a' + ((state >> 33) % 26) as u8)
        })
        .collect()
}

/// The first request goes with the hello, before the welcome comes; a big answer then
/// arrives in parts, slowly, and each part shows the server is alive, though the answer
/// itself takes far longer than a part.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_answer_in_parts_keeps_the_connection_alive() {
    let (client_stream, server_stream) = tokio::io::duplex(1 << 20);
    let pause = Duration::from_millis(300);
    let server = tokio::spawn(async move {
        let (mut reader, mut writer) = tokio::io::split(server_stream);
        let hello: ClientHello = read_message(&mut reader)
            .await
            .expect("reads")
            .expect("a hello");
        assert!(hello.compress);
        // Asked before the welcome went out.
        let mut messages = MessageReader::new(true);
        let request: ClientMessage = messages
            .read(&mut reader, &mut || {})
            .await
            .expect("reads")
            .expect("a request")
            .expect("one it knows");
        let ClientMessage::Request { id, request } = request;
        assert_eq!(request, Request::Ping);
        write_message(&mut writer, &welcome())
            .await
            .expect("writes");

        let answer = ServerMessage::Response {
            id,
            result: Ok(Response::Message(long_text())),
        };
        let json = serde_json::to_vec(&answer).expect("encodes");
        let bodies = Compressor::new().encode(&json).expect("compresses");
        assert!(bodies.len() >= 4, "{} frames", bodies.len());
        for body in bodies {
            tokio::time::sleep(pause).await;
            let length = u32::try_from(body.len()).expect("fits");
            writer
                .write_all(&length.to_le_bytes())
                .await
                .expect("writes");
            writer.write_all(&body).await.expect("writes");
            writer.flush().await.expect("writes");
        }
        // Kept open until the client is done.
        tokio::time::sleep(Duration::from_secs(5)).await;
    });

    let started = Connection::start(
        &tokio::runtime::Handle::current(),
        client_stream,
        Handshake {
            compress: true,
            first_requests: vec![Request::Ping],
            ..Handshake::new(
                ClientKind::App,
                "0.0.0-test".into(),
                Duration::from_secs(10),
            )
        },
    )
    .await
    .expect("connects");
    let mut events = started.events;
    let taken = tokio::spawn(async move { while events.next().await.is_some() {} });
    let connection = started.connection;
    let mut answer = std::pin::pin!(
        started
            .first_responses
            .into_iter()
            .next()
            .expect("the first answer")
    );
    let began = std::time::Instant::now();
    let mut longest_quiet = Duration::ZERO;
    let answer = loop {
        tokio::select! {
            answer = &mut answer => break answer.expect("answered"),
            () = tokio::time::sleep(Duration::from_millis(50)) => {
                if began.elapsed() > pause * 2 {
                    longest_quiet = longest_quiet.max(connection.since_last_frame());
                }
            }
        }
    };
    assert!(began.elapsed() >= pause * 4, "{:?}", began.elapsed());
    assert!(longest_quiet < pause * 2, "{longest_quiet:?}");
    assert!(matches!(answer, Response::Message(text) if text == long_text()));
    taken.abort();
    server.abort();
}

/// A server of an older protocol can't read the first requests, and hangs up on them, which
/// can take its answer along. Asked again with only the hello, it says what it speaks.
#[tokio::test]
async fn a_server_that_hung_up_on_the_first_requests_is_asked_again() {
    let connections = std::sync::atomic::AtomicUsize::new(0);
    let connections = &connections;
    let connected = connect_asking_first(vec![Request::Ping], |first_requests| async move {
        let asked = connections.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(first_requests.is_empty(), asked == 1);
        let (client_stream, server_stream) = tokio::io::duplex(1 << 16);
        tokio::spawn(async move {
            let (mut reader, mut writer) = tokio::io::split(server_stream);
            read_message::<ClientHello>(&mut reader)
                .await
                .expect("reads")
                .expect("a hello");
            if asked == 0 {
                return;
            }
            let older = ServerWelcome {
                protocol_version: PROTOCOL_VERSION - 1,
                error: Some("another protocol".into()),
                ..welcome()
            };
            write_message(&mut writer, &older).await.expect("writes");
        });
        Connection::start(
            &tokio::runtime::Handle::current(),
            client_stream,
            Handshake {
                first_requests,
                ..Handshake::new(
                    ClientKind::App,
                    "0.0.0-test".into(),
                    Duration::from_secs(10),
                )
            },
        )
        .await
    })
    .await;
    let error = connected.err().expect("refused");
    let mismatch = protocol_mismatch(&error).expect("a protocol mismatch");
    assert!(mismatch.server_is_older());
    assert_eq!(connections.load(std::sync::atomic::Ordering::Relaxed), 2);
}

/// A connection dropped without closing it ends at the server too, rather than at its next
/// event, and what was sent just before still arrives.
#[tokio::test]
async fn a_dropped_connection_ends_after_what_was_sent() {
    let (client_stream, server_stream) = tokio::io::duplex(1 << 16);
    let server = tokio::spawn(async move {
        let (mut reader, mut writer) = tokio::io::split(server_stream);
        let hello: Option<ClientHello> = read_message(&mut reader).await.expect("reads");
        assert!(hello.is_some());
        write_message(&mut writer, &welcome())
            .await
            .expect("writes");
        let mut received = Vec::new();
        while let Some(ClientMessage::Request { request, .. }) =
            read_message(&mut reader).await.expect("reads")
        {
            received.push(request);
        }
        received
    });
    let started = Connection::start(
        &tokio::runtime::Handle::current(),
        client_stream,
        Handshake::new(
            ClientKind::App,
            "0.0.0-test".into(),
            Duration::from_secs(10),
        ),
    )
    .await
    .expect("connects");
    drop(started.connection.request(Request::Ping));
    drop(started);
    let received = tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .expect("the connection ends")
        .expect("the server's side");
    assert_eq!(received, [Request::Ping]);
}
