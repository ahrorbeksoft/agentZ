//! Pages and artifacts: the pages the server serves, and artifacts published, served
//! and sent back.

use super::*;

impl TestClient {
    /// The artifacts the server last said it has.
    fn artifacts(&self) -> Option<&agentz_protocol::artifacts::Artifacts> {
        self.events.iter().rev().find_map(|event| match event {
            Event::Artifacts(artifacts) => Some(artifacts),
            _ => None,
        })
    }
}

/// One request to the pages server, as a browser sends it: the status and the body.
pub(super) async fn page_request(
    address: &str,
    method: &str,
    target: &str,
    body: &str,
) -> (u16, String) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let mut stream = tokio::net::TcpStream::connect(address)
        .await
        .expect("the pages server");
    let request = format!(
        "{method} {target} HTTP/1.1\r\nhost: {address}\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.expect("write");
    let mut response = Vec::new();
    tokio::time::timeout(TIMEOUT, stream.read_to_end(&mut response))
        .await
        .expect("an answer in time")
        .expect("read");
    let response = String::from_utf8_lossy(&response).into_owned();
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .expect("a status");
    let body = response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    (status, body)
}

/// agentZ's own pages take the app's theme, whichever page is asked for next.
#[tokio::test(flavor = "multi_thread")]
async fn pages_take_the_apps_theme() {
    use agentz_protocol::artifacts::PageTheme;

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let (address, token) = (pages.address.as_str(), &pages.token);
    client
        .ok(Request::SetPageTheme(PageTheme {
            dark: true,
            variables: vec![("--background".into(), "#1a1206".into())],
            chats: true,
        }))
        .await;
    let (_, home) = page_request(address, "GET", &format!("/?t={token}"), "").await;
    let theme = ":root{color-scheme:dark;--background:#1a1206;}";
    assert!(home.contains(theme), "{home}");
}

/// Raw lines to the pages server, answered line by line, as an event stream is.
async fn page_lines(
    address: &str,
    request: &str,
) -> tokio::io::Lines<tokio::io::BufReader<tokio::net::TcpStream>> {
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};

    let mut stream = tokio::net::TcpStream::connect(address)
        .await
        .expect("the pages server");
    stream.write_all(request.as_bytes()).await.expect("write");
    tokio::io::BufReader::new(stream).lines()
}

/// A page open on another machine's artifact hears what the app passes on of it, and its
/// stream starts with the theme, which may have changed while the page was hidden.
#[tokio::test(flavor = "multi_thread")]
async fn open_pages_hear_of_other_machines() {
    use agentz_protocol::artifacts::ArtifactId;
    use agentz_protocol::{PeerMachine, Peers};

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let (address, token) = (pages.address.as_str(), &pages.token);
    let request = format!("GET /events?t={token} HTTP/1.1\r\nhost: {address}\r\n\r\n");
    let mut lines = page_lines(address, &request).await;
    let mut next = async || {
        loop {
            let line = tokio::time::timeout(TIMEOUT, lines.next_line()).await;
            let line = line.expect("an event").expect("reads").expect("a line");
            if let Some(event) = line.strip_prefix("data: ") {
                break serde_json::from_str::<Value>(event).expect("an event");
            }
        }
    };
    assert_eq!(next().await["type"], json!("theme"));

    let peers = |online| {
        Request::SetPeers(Peers {
            this_machine: "This Mac".into(),
            is_remote: false,
            machines: vec![PeerMachine {
                name: "devbox".into(),
                online,
                id: None,
                host: None,
            }],
            checkouts: Vec::new(),
        })
    };
    client.ok(peers(true)).await;
    assert_eq!(next().await, json!({"type": "machines"}));
    // The same machines again are no news.
    client.ok(peers(true)).await;
    client
        .ok(Request::PeerArtifacts {
            machine: "devbox".into(),
            changed: vec![ArtifactId("plan".into())],
            deleted: vec![ArtifactId("old".into())],
        })
        .await;
    assert_eq!(
        next().await,
        json!({"type": "artifact", "machine": "devbox", "id": "plan"})
    );
    assert_eq!(
        next().await,
        json!({"type": "deleted", "machine": "devbox", "id": "old"})
    );

    // A page keeps what it shows while a machine is away, and gives up on what's deleted.
    client.ok(peers(false)).await;
    let ask = |machine: &str| format!("/api/artifact/plan?machine={machine}&t={token}");
    assert_eq!(
        page_request(address, "GET", &ask("devbox"), "").await.0,
        503
    );
    assert_eq!(page_request(address, "GET", &ask(""), "").await.0, 404);
}

/// What an agent made is framed in pages whose address holds the token: they don't send it as
/// a referrer, and its origin, which is its own, picks and submits nothing even with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_framed_page_gets_no_token_and_cant_post() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let (address, token) = (pages.address.as_str(), &pages.token);
    let page = format!("GET /?t={token} HTTP/1.1\r\nhost: {address}\r\n\r\n");
    let mut lines = page_lines(address, &page).await;
    let mut head = Vec::new();
    while let Some(line) = lines.next_line().await.expect("reads") {
        if line.is_empty() {
            break;
        }
        head.push(line);
    }
    assert!(
        head.contains(&"referrer-policy: no-referrer".to_string()),
        "{head:?}"
    );

    let post = async |origin: &str| {
        let request = format!(
            "POST /api/show-thread?t={token} HTTP/1.1\r\nhost: {address}\r\norigin: {origin}\r\n\
             content-length: 2\r\n\r\n{{}}"
        );
        let mut lines = page_lines(address, &request).await;
        let status = lines.next_line().await.expect("reads");
        status.expect("a status line")
    };
    assert_eq!(post("null").await, "HTTP/1.1 403 Forbidden");
    // The pages are reached by other names too: `tailscale serve`'s and the relay's.
    assert_eq!(post("https://mac.tail4c2e.ts.net").await, "HTTP/1.1 200 OK");
}

/// The artifacts page shows a project's icon as the app's sidebar does: its favicon, from its
/// machine, and its letters till then.
#[tokio::test(flavor = "multi_thread")]
async fn the_artifacts_page_shows_projects_icons() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let folder = server.project_dir.path();
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let (address, token) = (pages.address.as_str(), &pages.token);
    client.projects = Some(session.projects);
    std::fs::create_dir_all(folder.join("public")).expect("a folder");
    std::fs::write(folder.join("public/favicon.svg"), "<svg/>").expect("written");
    let project_id = client.add_project(folder).await;
    client
        .wait_until(|client| {
            client
                .projects
                .as_ref()
                .is_some_and(|projects| projects.favicons.iter().any(|(id, _)| *id == project_id))
        })
        .await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;
    let report = folder.join("report.md");
    std::fs::write(&report, "# Report").expect("report");
    client
        .tool(
            thread,
            "agentz_document_publish",
            json!({"title": "Report", "file": report}),
        )
        .await;

    let (status, everything) =
        page_request(address, "GET", &format!("/api/artifacts?t={token}"), "").await;
    assert_eq!(status, 200);
    let everything: serde_json::Value = serde_json::from_str(&everything).expect("json");
    let icon = &everything[0]["artifacts"][0]["project_icon"];
    assert_eq!(icon["file"], json!(true), "{everything}");
    assert_eq!(icon["emoji"], json!(null));
    assert_eq!(icon["text"].as_str().map(str::len), Some(2));

    let link = format!("/api/project-icon?project={}&t={token}", project_id.0);
    assert_eq!(
        page_request(address, "GET", &link, "").await,
        (200, "<svg/>".to_string())
    );
    let without_token = format!("/api/project-icon?project={}", project_id.0);
    assert_eq!(
        page_request(address, "GET", &without_token, "").await.0,
        403
    );
}

/// A design that isn't as the user's design defaults say is sent back, with the defaults as they
/// are now, unless it says why; the reason shows with the design.
#[tokio::test(flavor = "multi_thread")]
async fn designs_that_differ_from_the_defaults_need_a_reason() {
    use agentz_protocol::artifacts::{DesignDefaults, DesignSettings};

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;

    let pictures: Vec<_> = ["today", "a", "b", "c"]
        .into_iter()
        .map(|name| {
            let path = server.project_dir.path().join(format!("{name}.svg"));
            std::fs::write(&path, "<svg xmlns='http://www.w3.org/2000/svg'/>").expect("picture");
            path
        })
        .collect();
    let design = |variants: usize, reason: Option<&str>| {
        let mut arguments = json!({
            "title": "Plans page",
            "topics": [{
                "title": "The plans page",
                "today": {"picture": pictures[0]},
                "variants": pictures[1..=variants]
                    .iter()
                    .enumerate()
                    .map(|(place, picture)| json!({
                        "name": format!("Variant {}", place + 1),
                        "picture": picture,
                    }))
                    .collect::<Vec<_>>(),
            }],
        });
        if let Some(reason) = reason {
            arguments["deviationReason"] = json!(reason);
        }
        arguments
    };
    let caller = ToolCaller::Thread(thread);

    let sent_back = client
        .call_tool(caller.clone(), "agentz_design_publish", design(2, None))
        .await;
    assert!(sent_back.is_error, "{}", sent_back.value);
    let message = sent_back.value["message"].as_str().expect("a message");
    assert!(
        message.contains("3 variants, today's included, desktop, pictures"),
        "{message}"
    );
    assert!(
        message.contains("the topic has 2 variants, not 3"),
        "{message}"
    );
    assert!(message.contains("deviationReason"), "{message}");

    let reason = "the user asked for just two";
    let published = client
        .tool(thread, "agentz_design_publish", design(2, Some(reason)))
        .await;
    let read = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": published["artifactId"]}),
        )
        .await;
    let text = read["text"].as_str().expect("the design as text");
    assert!(
        text.contains(&format!(
            "Not as your design defaults say (the topic has 2 variants, not 3): {reason}"
        )),
        "{text}"
    );

    client
        .tool(thread, "agentz_design_publish", design(3, None))
        .await;

    // What counts is what the user has chosen now, not what the agent's tool list said.
    client
        .ok(Request::SetDesignDefaults(DesignSettings {
            general: DesignDefaults {
                variants: 2,
                ..DesignDefaults::default()
            },
            projects: Vec::new(),
        }))
        .await;
    let sent_back = client
        .call_tool(caller, "agentz_design_publish", design(3, None))
        .await;
    assert!(sent_back.is_error, "{}", sent_back.value);
    let message = sent_back.value["message"].as_str().expect("a message");
    assert!(
        message.contains("the topic has 3 variants, not 2"),
        "{message}"
    );
    client
        .tool(thread, "agentz_design_publish", design(2, None))
        .await;
}

/// A pick-any topic is features in words: no pictures, no today's and none of the design
/// defaults' counts, picked variant by variant over the page's API, and said so in what the
/// agent reads and what Submit sends.
#[tokio::test(flavor = "multi_thread")]
async fn a_pick_any_topic_is_published_in_words_and_marked_over_the_pages() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    let (address, token) = (pages.address.as_str(), &pages.token);
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;

    let design = |multi: bool| {
        json!({
            "title": "Roadmap",
            "topics": [{
                "title": "Features to build",
                "multi": multi,
                "variants": [
                    {"name": "Export", "description": "As CSV."},
                    {"name": "Search"},
                    {"name": "Sharing"},
                    {"name": "Comments"},
                ],
            }],
        })
    };
    // In a pick-one topic, a variant without a picture or a page is sent back.
    let sent_back = client
        .call_tool(
            ToolCaller::Thread(thread),
            "agentz_design_publish",
            design(false),
        )
        .await;
    assert!(sent_back.is_error, "{}", sent_back.value);
    let mut with_today = design(true);
    with_today["topics"][0]["today"] = json!({"name": "Today's", "description": "Nothing."});
    let sent_back = client
        .call_tool(
            ToolCaller::Thread(thread),
            "agentz_design_publish",
            with_today,
        )
        .await;
    assert!(sent_back.is_error, "{}", sent_back.value);

    let published = client
        .tool(thread, "agentz_design_publish", design(true))
        .await;
    let design_id = published["artifactId"].as_str().expect("an artifact id");
    let picks = |body: serde_json::Value| {
        json!({"id": design_id, "version": 1, "topic": 0, "picks": body}).to_string()
    };
    let picks_path = format!("/api/picks?t={token}");
    let (status, _) = page_request(
        address,
        "POST",
        &picks_path,
        &picks(json!({"wanted": ["Sharing", "Export"]})),
    )
    .await;
    assert_eq!(status, 200);
    let (status, reply) = page_request(
        address,
        "POST",
        &picks_path,
        &picks(json!({"pick": "Export"})),
    )
    .await;
    assert!(status != 200, "a pick in a pick-any topic: {reply}");

    let read = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": design_id}),
        )
        .await;
    let text = read["text"].as_str().expect("the picks as text");
    assert!(
        text.contains("## 1. Features to build (pick any): A. Export, C. Sharing\n"),
        "{text}"
    );
    assert!(text.contains("**A. Export (wanted):** As CSV.\n"), "{text}");
    assert!(text.contains("**B. Search**\n"), "{text}");

    let submit = json!({"id": design_id, "version": 1, "send": true, "note": ""});
    let (status, _) = page_request(
        address,
        "POST",
        &format!("/api/submit?t={token}"),
        &submit.to_string(),
    )
    .await;
    assert_eq!(status, 200);
    client
        .wait_until(|client| {
            client
                .user_messages(thread)
                .iter()
                .any(|message| message.contains("Submitted: wanted A, C."))
        })
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn artifacts_are_published_served_and_sent_back() {
    use agentz_protocol::artifacts::ArtifactId;

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let Response::Session(session) = client.ok(Request::SubscribeSession).await else {
        panic!("expected a session snapshot");
    };
    let pages = session.artifacts.pages.clone().expect("a pages server");
    client.projects = Some(session.projects);
    let project_id = client.add_project(server.project_dir.path()).await;
    let thread = client.create_thread_in(project_id).await;
    client.wait_until_ready(thread).await;

    let report = server.project_dir.path().join("report.md");
    std::fs::write(&report, "# Benchmarks\n\nFaster.").expect("report");
    let data = server.project_dir.path().join("runs.csv");
    std::fs::write(&data, "run,ms\n1,20\n").expect("data");
    // Another package's results, under the same name.
    let other_data = server.project_dir.path().join("other/runs.csv");
    std::fs::create_dir(server.project_dir.path().join("other")).expect("folder");
    std::fs::write(&other_data, "run,ms\n1,30\n").expect("data");
    let published = client
        .tool(
            thread,
            "agentz_document_publish",
            json!({"title": "Benchmarks", "file": report, "files": [data, other_data, data]}),
        )
        .await;
    let id = ArtifactId(
        published["artifactId"]
            .as_str()
            .expect("an artifact id")
            .to_string(),
    );
    assert_eq!(published["version"], json!(1));
    assert_eq!(published["files"], json!(["runs.csv", "runs-2.csv"]));

    // Published again, it's the same document's second version.
    std::fs::write(&report, "# Benchmarks\n\nFaster, again.").expect("report");
    let again = client
        .tool(
            thread,
            "agentz_document_publish",
            json!({"title": "Benchmarks", "file": report, "artifactId": id.0}),
        )
        .await;
    assert_eq!(again["version"], json!(2));
    client
        .wait_until(|client| {
            client.artifacts().is_some_and(|artifacts| {
                artifacts.artifacts.len() == 1 && artifacts.artifacts[0].latest() == 2
            })
        })
        .await;
    let artifact = client.artifacts().expect("artifacts").artifacts[0].clone();
    assert_eq!(artifact.thread_id, Some(thread));
    assert_eq!(artifact.project_id, Some(project_id));
    let listed = client.tool(thread, "agentz_artifact_list", json!({})).await;
    assert_eq!(listed["artifacts"][0]["artifactId"], json!(id.0));
    assert_eq!(listed["artifacts"][0]["kind"], json!("document"));
    let read = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": id.0, "version": 1}),
        )
        .await;
    assert_eq!(read["text"], json!("# Benchmarks\n\nFaster."));
    assert_eq!(read["totalLines"], json!(3));
    assert_eq!(read["hasMore"], Value::Null);
    let rest = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": id.0, "version": 1, "limit": 1}),
        )
        .await;
    assert_eq!(rest["text"], json!("# Benchmarks\n"));
    assert_eq!(rest["nextOffset"], json!(2));
    assert_eq!(read["files"][0]["name"], json!("runs.csv"));
    for (file, content) in [(0usize, "run,ms\n1,20\n"), (1, "run,ms\n1,30\n")] {
        let path = read["files"][file]["path"]
            .as_str()
            .expect("the file's path");
        assert_eq!(std::fs::read_to_string(path).expect("the file"), content);
    }
    let file = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": id.0, "version": 1, "file": "runs.csv"}),
        )
        .await;
    let path = file["path"].as_str().expect("the file's path");
    assert_eq!(
        std::fs::read_to_string(path).expect("the file"),
        "run,ms\n1,20\n"
    );

    // The page needs the token, and its content the frame's key, which isn't the token.
    let address = pages.address.as_str();
    let token = &pages.token;
    let shell = format!("/a/{}?t={token}", id.0);
    assert_eq!(page_request(address, "GET", &shell, "").await.0, 200);
    assert_eq!(
        page_request(address, "GET", &format!("/a/{}", id.0), "")
            .await
            .0,
        403
    );
    assert_eq!(page_request(address, "GET", "/", "").await.0, 403);
    assert_eq!(
        page_request(address, "GET", &format!("/?t={token}"), "")
            .await
            .0,
        200
    );
    let (status, body) =
        page_request(address, "GET", &format!("/api/artifacts?t={token}"), "").await;
    assert_eq!(status, 200);
    let everything: Value = serde_json::from_str(&body).expect("every machine's artifacts");
    assert_eq!(everything[0]["artifacts"][0]["artifact"]["id"], json!(id.0));
    let (status, body) = page_request(
        address,
        "GET",
        &format!("/api/search?t={token}&q=again"),
        "",
    )
    .await;
    assert_eq!(status, 200);
    let found: Value = serde_json::from_str(&body).expect("search results");
    assert_eq!(found[0]["id"], json!(id.0));
    // The page's bar reads the artifact as a listing.
    let (status, body) = page_request(
        address,
        "GET",
        &format!("/api/artifact/{}?t={token}", id.0),
        "",
    )
    .await;
    assert_eq!(status, 200);
    let listing: Value = serde_json::from_str(&body).expect("a listing");
    assert_eq!(listing["artifact"]["id"], json!(id.0));
    assert_eq!(listing["has_thread"], json!(true));
    let content = format!("/a/{}/content/1?key={}", id.0, artifact.frame_key);
    let (status, body) = page_request(address, "GET", &content, "").await;
    assert_eq!(status, 200);
    assert!(body.contains("Benchmarks</h1>"), "{body}");
    let with_token = format!("/a/{}/content/1?key={token}", id.0);
    assert_eq!(page_request(address, "GET", &with_token, "").await.0, 403);
    let raw = format!("/a/{}/raw/2?t={token}", id.0);
    let (status, body) = page_request(address, "GET", &raw, "").await;
    assert_eq!(
        (status, body.as_str()),
        (200, "# Benchmarks\n\nFaster, again.")
    );
    let download = format!("/a/{}/files/1/runs.csv?key={}", id.0, artifact.frame_key);
    let (status, body) = page_request(address, "GET", &download, "").await;
    assert_eq!((status, body.as_str()), (200, "run,ms\n1,20\n"));

    // A design: a topic with today's and two variants, by their pictures.
    let picture = |name: &str| {
        let path = server.project_dir.path().join(format!("{name}.svg"));
        std::fs::write(&path, "<svg xmlns='http://www.w3.org/2000/svg'/>").expect("picture");
        path
    };
    let (today, table, cards) = (picture("today"), picture("table"), picture("cards"));
    let design = client
        .tool(
            thread,
            "agentz_design_publish",
            json!({
                "title": "Plans page",
                "deviationReason": "the test publishes what it needs",
                "topics": [{
                    "title": "The plans page",
                    "today": {"picture": today},
                    "variants": [
                        {"name": "Compare table", "picture": table, "good": "Every limit"},
                        {"name": "Three cards", "picture": cards},
                    ],
                    "recommended": "B",
                }],
            }),
        )
        .await;
    let design_id = ArtifactId(design["artifactId"].as_str().expect("an id").to_string());
    let (status, body) = page_request(
        address,
        "GET",
        &format!("/api/design/{}?t={token}", design_id.0),
        "",
    )
    .await;
    assert_eq!(status, 200);
    let shown: Value = serde_json::from_str(&body).expect("a design");
    let topic = &shown["design"]["topics"][0];
    assert_eq!(topic["recommended"], json!("Three cards"));
    assert_eq!(topic["variants"][0]["picture"], json!("1-A.svg"));
    assert_eq!(topic["today"]["name"], json!("Today's"));

    // The page saves picks as they're made, and the agent reads them as text.
    let picks = json!({
        "id": design_id.0,
        "version": 1,
        "topic": 0,
        "picks": {"pick": "Three cards", "also": ["Compare table"], "comments": {"Three cards": "Shorter"}},
    });
    let picks_path = format!("/api/picks?t={token}");
    let (status, _) = page_request(address, "POST", &picks_path, &picks.to_string()).await;
    assert_eq!(status, 200);
    let read = client
        .tool(
            thread,
            "agentz_artifact_read",
            json!({"artifactId": design_id.0}),
        )
        .await;
    let text = read["text"].as_str().expect("the picks as text");
    assert!(text.contains("1 of 1 decided, not submitted"), "{text}");
    assert!(
        text.contains(
            "**A. Compare table (also)**\n- Good: Every limit\n- Files: 1-A.svg (picture)\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("**B. Three cards (picked, recommended)**\n"),
        "{text}"
    );
    assert!(text.contains("- The user's comment: Shorter"), "{text}");
    // Each variant's files are named in the text, and their paths are in files.
    let files = read["files"].as_array().expect("the design's files");
    let table_path = files
        .iter()
        .find(|file| file["name"] == json!("1-A.svg"))
        .and_then(|file| file["path"].as_str())
        .expect("Compare table's picture by its path");
    assert_eq!(
        std::fs::read_to_string(table_path).expect("the picture"),
        "<svg xmlns='http://www.w3.org/2000/svg'/>"
    );

    // Submit marks it decided, and with Also send puts a short message in the thread.
    let submit = json!({"id": design_id.0, "version": 1, "send": true, "note": "Go with it"});
    let (status, _) = page_request(
        address,
        "POST",
        &format!("/api/submit?t={token}"),
        &submit.to_string(),
    )
    .await;
    assert_eq!(status, 200);
    client
        .wait_until(|client| {
            client.user_messages(thread).iter().any(|message| {
                message.contains(&format!("(agentz://artifact/{}/1)", design_id.0))
                    && message.contains("Submitted: picked B, also A")
                    && message.ends_with(" Go with it")
            })
        })
        .await;
    let decided = |client: &TestClient| {
        client.artifacts().and_then(|artifacts| {
            let design = artifacts
                .artifacts
                .iter()
                .find(|artifact| artifact.id == design_id)?;
            Some(design.design.as_ref()?.status())
        })
    };
    client
        .wait_until(|client| decided(client).as_deref() == Some("Decided"))
        .await;

    // Published again without Compare table, the picks carry over but its Also doesn't, and
    // the design waits for a Submit again.
    let v2 = client
        .tool(
            thread,
            "agentz_design_publish",
            json!({
                "title": "Plans page",
                "deviationReason": "the test publishes what it needs",
                "artifactId": design_id.0,
                "topics": [{
                    "title": "The plans page",
                    "variants": [{"name": "Three cards", "picture": cards}],
                }],
            }),
        )
        .await;
    assert_eq!(v2["version"], json!(2));
    assert_eq!(v2["picksCarriedOverFrom"], json!(1));
    assert_eq!(v2["variantsGone"], json!(["A. Compare table"]));
    client
        .wait_until(|client| decided(client).as_deref() == Some("1 of 1 decided"))
        .await;

    // Deleted, it's gone from the list and its page.
    client.ok(Request::DeleteArtifact(id.clone())).await;
    client
        .wait_until(|client| {
            client
                .artifacts()
                .is_some_and(|artifacts| artifacts.artifacts.len() == 1)
        })
        .await;
    assert_eq!(page_request(address, "GET", &content, "").await.0, 404);
}

/// An agent opens a version's files by the paths it's given. A version is listed before it's
/// written, so another thread's read of it waits until they're there.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_names_files_that_are_on_the_disk() {
    use crate::artifacts::{Content, Publish};

    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let thread = client.create_thread(&server).await;
    for file in [None, Some("runs.csv")] {
        let publish = Publish {
            id: None,
            title: "Benchmarks".into(),
            content: Content::Document {
                source: "Faster.".into(),
                files: vec![("runs.csv".into(), b"1,20".to_vec())],
            },
            thread_id: thread,
            project_id: ProjectId(1),
            agent_id: None,
        };
        let (id, write_what_is_queued) = server
            .handle
            .on_server(move |server| server.publish_unwritten(publish))
            .await
            .expect("published");
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            write_what_is_queued();
        });
        let mut arguments = json!({"artifactId": id.0});
        if let Some(name) = file {
            arguments["file"] = json!(name);
        }
        let read = client.tool(thread, "agentz_artifact_read", arguments).await;
        let path = match file {
            Some(_) => &read["path"],
            None => &read["files"][0]["path"],
        };
        let path = path.as_str().expect("the file's path");
        assert_eq!(std::fs::read(path).expect("the file"), b"1,20", "{file:?}");
    }
}
