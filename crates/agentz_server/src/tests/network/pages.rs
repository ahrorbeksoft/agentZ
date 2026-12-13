//! Artifacts' pages for browsers: the listener passes HTTP that isn't the WebSocket to the
//! pages server while Browsers is on, where the token is checked as on 127.0.0.1.

use super::super::artifacts::page_request;
use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn browsers_open_pages_through_the_listener() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let port = listen(&server, &mut client, BROWSERS).await;
    let listener = format!("127.0.0.1:{port}");

    let (status, body) = page_request(&listener, "GET", &format!("/?t={}", pages.token), "").await;
    assert_eq!(status, 200);
    assert!(body.contains("<html"), "the artifacts page: {body}");
    let (status, _) = page_request(&listener, "GET", "/", "").await;
    assert_eq!(status, 403, "a page without the token is refused");
    let (status, _) = page_request(
        &listener,
        "POST",
        &format!("/api/picks?t={}", pages.token),
        "{}",
    )
    .await;
    assert_ne!(status, 403, "the design page's saves get through");

    // With Browsers off, nothing is passed on.
    let port = listen(&server, &mut client, THIS_NETWORK).await;
    let (status, _) = page_request(
        &format!("127.0.0.1:{port}"),
        "GET",
        &format!("/?t={}", pages.token),
        "",
    )
    .await;
    assert_ne!(status, 200);
}
