//! The connection's first flight and its liveness, against a fake server on a pipe.

use std::time::Duration;

use agentz_protocol::compression::Compressor;
use agentz_protocol::{
    ClientHello, ClientKind, ClientMessage, MachineInfo, MessageReader, PROTOCOL_VERSION, Request,
    Response, ServerMessage, ServerWelcome, read_message, write_message,
};
use tokio::io::AsyncWriteExt as _;

use crate::{Connection, Handshake};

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
            .expect("a request");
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
