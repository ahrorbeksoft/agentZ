//! The sessions an agent's remote MCP servers opened for it, through the relay of the server that
//! takes over.

use super::*;

/// A remote MCP server that opens session `upstream-1` for whoever asks, by its address.
async fn fake_mcp_server() -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("listen");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                // The requests are small, so each comes in one or two reads; the answer doesn't
                // depend on them.
                let mut request = Vec::new();
                while !request.ends_with(b"}") {
                    let mut chunk = [0; 4096];
                    match stream.read(&mut chunk).await {
                        Ok(read) if read > 0 => request.extend_from_slice(&chunk[..read]),
                        _ => return,
                    }
                }
                let answer = r#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Mcp-Session-Id: upstream-1\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{answer}",
                    answer.len()
                );
                stream.write_all(response.as_bytes()).await.ok();
            });
        }
    });
    format!("http://{address}/mcp")
}

/// POSTs an MCP request to the relay as the agent does, and returns the answer's head.
async fn relayed(url: &str, authorization: &str, session: Option<&str>) -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let (host, path) = url
        .strip_prefix("http://")
        .and_then(|rest| rest.split_once('/'))
        .expect("a loopback address");
    let session = session
        .map(|session| format!("Mcp-Session-Id: {session}\r\n"))
        .unwrap_or_default();
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#;
    let mut stream = tokio::net::TcpStream::connect(host)
        .await
        .expect("connects");
    stream
        .write_all(
            format!(
                "POST /{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: {authorization}\r\n\
                 {session}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .expect("writes");
    let mut answer = String::new();
    tokio::time::timeout(TIMEOUT, stream.read_to_string(&mut answer))
        .await
        .expect("answered in time")
        .expect("reads");
    answer
        .split_once("\r\n\r\n")
        .map(|(head, _)| head.to_ascii_lowercase())
        .expect("an answer's head")
}

/// An agent goes on with the session a remote MCP server opened for it, through the new
/// server's relay.
#[tokio::test(flavor = "multi_thread")]
async fn an_agents_remote_mcp_session_goes_on_in_the_new_server() {
    let Some(data_dir) = start_with_the_mock(serde_json::json!({"MOCK_MCP_HTTP": "1"})) else {
        return;
    };
    let project_dir = tempfile::tempdir().expect("temp dir");
    let socket = data_dir.path().join("server.sock");
    let (connection, mut events) = connect_app(&socket).await.expect("connects");
    let response = connection
        .request(Request::SaveMcpServer {
            replacing: None,
            server: McpServer {
                name: "fake".into(),
                enabled: true,
                transport: McpTransport::Remote {
                    url: fake_mcp_server().await,
                    headers: Default::default(),
                    oauth: None,
                },
                kept_off: Vec::new(),
                sign_in: None,
                missing_environment: Vec::new(),
            },
        })
        .await
        .expect("saves the server");
    assert_eq!(response, Response::Ok);
    let (thread, mut view) = open_thread(&connection, project_dir.path()).await;
    prompt(&connection, thread, "mcp-show fake").await;
    wait_for_thread(&mut events, thread, &mut view, |view| {
        !view.is_working() && agent_text(view).starts_with("MCP: ")
    })
    .await;
    let text = agent_text(&view);
    let entry: serde_json::Value = text
        .strip_prefix("MCP: ")
        .and_then(|entry| serde_json::from_str(entry).ok())
        .unwrap_or_else(|| panic!("expected the session's entry, got {text}"));
    let url = entry["url"].as_str().expect("the relay's address");
    let authorization = entry["headers"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|header| header["name"] == "Authorization")
        .and_then(|header| header["value"].as_str())
        .expect("the session's credential");
    let opened = relayed(url, authorization, None).await;
    assert!(opened.contains("mcp-session-id: upstream-1"), "{opened}");

    let (connection, _events, _view) = hand_off(connection, &socket, thread).await;
    let answer = relayed(url, authorization, Some("upstream-1")).await;
    assert!(answer.starts_with("http/1.1 200"), "{answer}");
    let foreign = relayed(url, authorization, Some("upstream-2")).await;
    assert!(foreign.starts_with("http/1.1 404"), "{foreign}");

    shut_down(connection, &socket).await;
}
