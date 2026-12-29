//! A route says which machine's server it reaches before the app sends its token (round topic
//! 1 A), so a token never goes to another machine that took the address.

use agentz_client::network::{Credential, probe};

use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn routes_say_whose_server_they_reach_before_the_token() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    let fingerprint = status(&mut client).await.fingerprint;
    let address = format!("127.0.0.1:{port}");
    let token = issue_token(&mut client).await;

    // Found on the network, it says who it is and which certificate it has, with no token.
    let (identity, found_fingerprint) = probe(&address, None).await.expect("it answers");
    assert_eq!(found_fingerprint, fingerprint);
    assert!(!identity.machine_id.is_empty());
    assert!(probe(&address, Some(&"00".repeat(32))).await.is_err());

    let refused = connect_with(&address, "another-machine", &fingerprint, &token)
        .await
        .err()
        .expect("another machine's server is refused");
    assert!(
        format!("{refused:#}").contains("another machine's server"),
        "{refused:#}"
    );
    let connected = connect_with(&address, &identity.machine_id, &fingerprint, &token)
        .await
        .expect("its own server lets it in");
    let (connection, _events) = take_events(connected);
    assert!(connection.request(Request::ServerStatus).await.is_ok());
}

async fn connect_with(
    address: &str,
    machine_id: &str,
    fingerprint: &str,
    token: &str,
) -> anyhow::Result<NetworkConnection> {
    let token = Credential::Token(token.to_string());
    connect_by_route(address, machine_id, fingerprint, token, Vec::new()).await
}
