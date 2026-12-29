//! The pages server's tests.

use super::*;

#[test]
fn files_show_as_pictures_and_pages_or_download() {
    assert_eq!(shown_as("plans-A.PNG"), Some("image/png"));
    assert_eq!(shown_as("plans-B.html"), Some("text/html; charset=utf-8"));
    assert_eq!(shown_as("report.csv"), None);
    assert_eq!(shown_as("README"), None);
    assert_eq!(icon_type("favicon.ICO"), Some("image/x-icon"));
    assert_eq!(icon_type("favicon.svg"), Some("image/svg+xml"));
    assert_eq!(icon_type("icon.html"), None);
}

#[test]
fn only_a_plain_picture_name_is_served() {
    let backgrounds = Path::new("/data/backgrounds");
    assert_eq!(
        picture_file(backgrounds, "17-soft.jpg"),
        Some(backgrounds.join("17-soft.jpg"))
    );
    for name in ["", "..", ".hidden", "../state.json", "a/b.jpg", "a\\b.jpg"] {
        assert_eq!(picture_file(backgrounds, name), None, "{name}");
    }
}

#[test]
fn markdown_escapes_raw_html() {
    let html =
        markdown_html("# Title\n\n<script>alert(1)</script>\n\n| a | b |\n|---|---|\n| 1 | 2 |\n");
    assert!(html.contains("<h1>Title</h1>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("<th>a</th>"));
    assert!(html.contains("<td>1</td>"));
}

/// A server that took over serves on the socket handed to it, on the port the links name,
/// which it couldn't bind while the server before held it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn serves_on_a_handed_over_socket() {
    use std::io::{Read as _, Write as _};

    let data_dir = tempfile::tempdir().expect("temp dir");
    let held = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("binds");
    let port = held.local_addr().expect("an address").port();
    PagesConfig {
        port,
        token: "token".into(),
    }
    .save(data_dir.path())
    .expect("saves");
    let handed = OwnedFd::from(held.try_clone().expect("clones"));
    let (inputs, _inputs) = mpsc::unbounded();
    let pages = start(
        &tokio::runtime::Handle::current(),
        data_dir.path(),
        inputs,
        PagesListener::HandedOver(Some(handed)),
    )
    .expect("starts");
    assert_eq!(pages.address, format!("127.0.0.1:{port}"));
    let kept = PagesConfig::load(data_dir.path()).expect("loads");
    assert_eq!((kept.port, kept.token.as_str()), (port, "token"));

    let reply = tokio::task::spawn_blocking(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connects");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .expect("a timeout");
        stream
            .write_all(b"GET /?t=token HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .expect("asks");
        let mut reply = Vec::new();
        let mut buffer = [0; 4096];
        while !String::from_utf8_lossy(&reply).contains("\r\n\r\n") {
            let read = stream.read(&mut buffer).expect("reads");
            assert!(read > 0, "the connection closed");
            reply.extend_from_slice(&buffer[..read]);
        }
        String::from_utf8_lossy(&reply).into_owned()
    })
    .await
    .expect("asks the pages server");
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
}

/// A page's stream ends with its page. Each is a descriptor or three, and a page opens one
/// every time it's shown.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_pages_stream_ends() {
    let data_dir = tempfile::tempdir().expect("temp dir");
    let (inputs, _inputs) = mpsc::unbounded();
    let pages = start(
        &tokio::runtime::Handle::current(),
        data_dir.path(),
        inputs,
        PagesListener::Bind,
    )
    .expect("starts");
    let streams = async |count: usize| {
        let reached = async {
            while pages.events.receiver_count() != count {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), reached)
            .await
            .unwrap_or_else(|_| panic!("never {count} streams"));
    };
    let mut page = tokio::net::TcpStream::connect(&pages.address)
        .await
        .expect("connects");
    let request = format!("GET /events?t={} HTTP/1.1\r\n\r\n", pages.token);
    page.write_all(request.as_bytes()).await.expect("asks");
    streams(1).await;
    drop(page);
    streams(0).await;
}
