//! A device connects in one flight: over a WebSocket the server says who it is as the socket
//! opens, and the token, the handshake and the first requests then go at once; over TLS the
//! pinned certificate stands for that. Frames after the welcome are compressed both ways, and
//! a refused device still hears why, though its first requests were already on their way.

use agentz_client::network::{Credential, connect_route, probe};
use agentz_client::network_ws::connect_relay;

use super::*;

/// A device token for a new device, issued over the server's socket.
async fn issue_token(client: &mut TestClient) -> String {
    match network(
        client,
        NetworkRequest::IssueDeviceToken {
            name: "MacBook Pro".into(),
            current: None,
        },
    )
    .await
    {
        NetworkResponse::Granted(grant) => grant.token.expect("a token"),
        response => panic!("unexpected response: {response:?}"),
    }
}

async fn first_answers(connected: NetworkConnection) -> Vec<Response> {
    let NetworkConnection {
        connection: _connection,
        mut events,
        first_responses,
        ..
    } = connected;
    // The answers come only while the events are taken.
    let taken = tokio::spawn(async move { while events.next().await.is_some() {} });
    let mut answers = Vec::new();
    for response in first_responses {
        answers.push(
            tokio::time::timeout(TIMEOUT, response)
                .await
                .expect("in time")
                .expect("answered"),
        );
    }
    taken.abort();
    answers
}

#[tokio::test(flavor = "multi_thread")]
async fn a_websocket_connects_in_one_flight() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, BROWSERS).await;
    let token = issue_token(&mut client).await;
    let machine_id = server.handle.machine().id.clone();
    let address = format!("127.0.0.1:{port}");
    let connect = |machine_id: String, token: String| {
        let address = address.clone();
        async move {
            connect_relay(
                &tokio::runtime::Handle::current(),
                &address,
                &machine_id,
                async move { anyhow::Ok(NetworkHello::Token(token)) },
                ClientKind::App,
                "0.0.0-test".into(),
                vec![Request::SubscribeSession, Request::ServerStatus],
            )
            .await
        }
    };

    let connected = connect(machine_id.clone(), token.clone())
        .await
        .expect("let in");
    let answers = first_answers(connected).await;
    assert!(matches!(answers[0], Response::Session(_)), "{answers:?}");
    assert!(matches!(answers[1], Response::ServerStatus(_)));

    // The identity comes before the token: another machine's server never gets it.
    let other = connect("another-machine".into(), token)
        .await
        .err()
        .expect("another machine's server is refused");
    assert!(format!("{other:#}").contains("another machine's server"));

    // Refused behind its first requests, it still hears why.
    let refused = connect(machine_id, "not-a-token".into())
        .await
        .err()
        .expect("refused");
    assert!(
        refused.downcast_ref::<agentz_client::Refused>().is_some(),
        "{refused:#}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tls_route_connects_in_one_flight() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    let token = issue_token(&mut client).await;
    let address = format!("127.0.0.1:{port}");
    let (identity, fingerprint) = probe(&address, None).await.expect("it answers");
    let connect = |token: String| {
        let address = address.clone();
        let machine_id = identity.machine_id.clone();
        let fingerprint = fingerprint.clone();
        async move {
            connect_route(
                &tokio::runtime::Handle::current(),
                &address,
                &machine_id,
                &fingerprint,
                Credential::Token(token),
                ClientKind::App,
                "0.0.0-test".into(),
                vec![Request::SubscribeSession],
            )
            .await
        }
    };

    let answers = first_answers(connect(token).await.expect("let in")).await;
    assert!(matches!(answers[0], Response::Session(_)), "{answers:?}");

    let refused = connect("not-a-token".into()).await.err().expect("refused");
    assert!(
        refused.downcast_ref::<agentz_client::Refused>().is_some(),
        "{refused:#}"
    );
}

/// Over Cloud Relay the account's access goes in the first flight too: it's fetched from the
/// Worker while the socket opens, and a fetch that fails fails the connection.
#[tokio::test(flavor = "multi_thread")]
async fn the_accounts_access_goes_in_the_first_flight() {
    let Some((_server, mut client, _scripts)) = super::relay::relay_server().await else {
        return;
    };
    let relay = super::relay::fake::FakeRelay::start().await;
    super::relay::linked(&mut client, super::relay::enable(&relay, "alex", false)).await;
    let port = status(&mut client).await.port.expect("it listens");
    let machine_id = client.welcome.machine.id.clone();
    let address = format!("127.0.0.1:{port}");
    let credential = relay.signer.sign(
        super::relay::fake::ACCOUNT_ID,
        "session-1",
        &machine_id,
        300,
    );

    let fetched_meanwhile = async move {
        // As long as the Worker takes to answer.
        tokio::time::sleep(Duration::from_millis(200)).await;
        anyhow::Ok(NetworkHello::AccountAccess(credential))
    };
    let connected = connect_relay(
        &tokio::runtime::Handle::current(),
        &address,
        &machine_id,
        fetched_meanwhile,
        ClientKind::App,
        "0.0.0-test".into(),
        vec![Request::ServerStatus],
    )
    .await
    .expect("let in");
    assert_eq!(connected.device.0, "account-session-session-1");
    assert_eq!(connected.token, None);
    let answers = first_answers(connected).await;
    assert!(
        matches!(answers[0], Response::ServerStatus(_)),
        "{answers:?}"
    );

    let failed = connect_relay(
        &tokio::runtime::Handle::current(),
        &address,
        &machine_id,
        async { Err::<NetworkHello, _>(anyhow::anyhow!("Sign in to reach it.")) },
        ClientKind::App,
        "0.0.0-test".into(),
        vec![Request::ServerStatus],
    )
    .await
    .err()
    .expect("no access, no connection");
    assert!(format!("{failed:#}").contains("Sign in"), "{failed:#}");
}
