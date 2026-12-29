//! Tailscale (round topics 3 C and 6 A), with a fake `tailscale` that answers from files and
//! notes what it was asked: never the real one. Connections on 127.0.0.1 stand for the
//! tailnet's here.

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt as _;

use agentz_client::network::{Credential, connect_route, probe};
use agentz_client::tailscale::Tailscale;
use agentz_protocol::network::TailscaleState;

use super::*;

const STATUS: &str = r#"{
  "BackendState": "Running",
  "Self": {"HostName": "devbox1", "DNSName": "devbox1.tail4c2e.ts.net.", "UserID": 42,
           "TailscaleIPs": ["100.101.7.12"], "Online": true},
  "CurrentTailnet": {"Name": "dana@northwind.dev", "MagicDNSEnabled": true},
  "CertDomains": ["devbox1.tail4c2e.ts.net"],
  "Peer": {},
  "User": {"42": {"ID": 42, "LoginName": "dana@northwind.dev"}}
}"#;

fn whois(user: u64, login: &str) -> String {
    format!(
        r#"{{"Node": {{"Name": "studio.tail4c2e.ts.net."}},
            "UserProfile": {{"ID": {user}, "LoginName": "{login}"}}}}"#
    )
}

/// A `tailscale` that prints `status.json` and `whois.json` from its folder and notes each
/// call in `calls`.
struct FakeTailscale {
    folder: tempfile::TempDir,
}

/// The fake's file: a shell script, or on Windows a batch file.
const PROGRAM: &str = if cfg!(windows) {
    "tailscale.cmd"
} else {
    "tailscale"
};

impl FakeTailscale {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let script = folder.path().join(PROGRAM);
        #[cfg(unix)]
        {
            std::fs::write(
                &script,
                format!(
                    "#!/bin/sh\ncd '{}'\necho \"$*\" >> calls\ncase \"$1\" in\n  status) cat status.json;;\n  whois) cat whois.json;;\nesac\n",
                    folder.path().display()
                ),
            )
            .expect("the script");
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
                .expect("mode");
        }
        #[cfg(windows)]
        std::fs::write(
            &script,
            format!(
                "@echo off\r\ncd /d \"{}\"\r\n>>calls echo %*\r\n\
                 if \"%1\"==\"status\" type status.json\r\n\
                 if \"%1\"==\"whois\" type whois.json\r\n",
                folder.path().display()
            ),
        )
        .expect("the script");
        let fake = Self { folder };
        fake.write("status.json", STATUS);
        fake.write("whois.json", &whois(42, "dana@northwind.dev"));
        fake
    }

    fn write(&self, name: &str, contents: &str) {
        std::fs::write(self.folder.path().join(name), contents).expect("writes");
    }

    fn cli(&self) -> Tailscale {
        Tailscale::new(self.folder.path().join(PROGRAM))
    }

    /// What it was asked to do besides reading.
    fn changes(&self) -> Vec<String> {
        std::fs::read_to_string(self.folder.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .filter(|call| call.starts_with("serve"))
            .map(str::to_string)
            .collect()
    }
}

async fn use_tailscale(server: &TestServer, fake: &FakeTailscale) {
    let cli = fake.cli();
    server
        .handle
        .on_server(move |server| server.network_for_test().use_tailscale_for_test(cli))
        .await;
}

fn settings(browsers: bool, trust_tailscale: bool) -> NetworkSettings {
    NetworkSettings {
        this_network: true,
        tailscale: true,
        browsers,
        trust_tailscale,
        https_exit: false,
        connected_apps: true,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_tailscale_user_comes_in_without_a_code() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let fake = FakeTailscale::new();
    use_tailscale(&server, &fake).await;
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, settings(false, true)).await;
    let address = format!("127.0.0.1:{port}");
    let shown = status(&mut client).await;
    assert_eq!(shown.tailscale.state, TailscaleState::Running);
    assert_eq!(shown.tailscale.login.as_deref(), Some("dana@northwind.dev"));
    assert_eq!(
        shown.tailscale.dns_name.as_deref(),
        Some("devbox1.tail4c2e.ts.net")
    );

    // An app learns which server this is before it says anything of itself.
    let machine_id = server.handle.machine().id.clone();
    let (identity, fingerprint) = probe(&address, None).await.expect("it answers");
    assert_eq!(identity.machine_id, machine_id);
    assert_eq!(fingerprint, shown.fingerprint);

    let tailnet = || Credential::Tailnet {
        name: "Studio".into(),
    };
    let connect = |machine_id: String, credential: Credential| {
        let address = address.clone();
        let fingerprint = fingerprint.clone();
        async move {
            connect_route(
                &tokio::runtime::Handle::current(),
                &address,
                &machine_id,
                &fingerprint,
                credential,
                ClientKind::App,
                "0.0.0-test".into(),
                Vec::new(),
            )
            .await
        }
    };
    // Another machine's id at this address: nothing is sent.
    let other = connect("another-machine".into(), tailnet())
        .await
        .err()
        .expect("refused");
    assert!(format!("{other:#}").contains("another machine's server"));

    let connected = connect(machine_id.clone(), tailnet())
        .await
        .expect("let in as the same Tailscale user");
    let token = connected.token.clone().expect("given a token");
    let device = connected.device.clone();
    let (connection, _events) = take_events(connected);
    assert!(matches!(
        connection.request(Request::ServerStatus).await,
        Ok(Response::ServerStatus(_))
    ));
    let listed = status(&mut client).await;
    let listed = listed
        .devices
        .iter()
        .find(|listed| listed.id == device)
        .expect("listed");
    assert_eq!(listed.route, Some(DeviceRoute::Tailscale));
    // The token works from then on.
    connect(machine_id.clone(), Credential::Token(token))
        .await
        .expect("its token lets it in");

    // Someone else shared into the tailnet pairs with a code.
    fake.write("whois.json", &whois(99, "guest@example.com"));
    let guest = connect(machine_id.clone(), tailnet())
        .await
        .err()
        .expect("refused");
    assert!(
        format!("{guest:#}").contains("guest@example.com isn't this machine's Tailscale account")
    );

    // With Trust my Tailscale account off, nobody does.
    fake.write("whois.json", &whois(42, "dana@northwind.dev"));
    listen(&server, &mut client, settings(false, false)).await;
    let refused = connect(machine_id, tailnet()).await.err().expect("refused");
    assert!(format!("{refused:#}").contains("with a code only"));
}

#[tokio::test(flavor = "multi_thread")]
async fn browsers_turn_tailscale_serve_on_and_off() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let fake = FakeTailscale::new();
    use_tailscale(&server, &fake).await;
    let mut client = server.connect().await;
    let port = listen(&server, &mut client, settings(true, true)).await;
    assert_eq!(
        fake.changes(),
        [format!("serve --bg --https=443 http://127.0.0.1:{port}")]
    );
    let shown = status(&mut client).await;
    assert_eq!(
        shown.tailscale.serve_url.as_deref(),
        Some("https://devbox1.tail4c2e.ts.net")
    );
    // Applied again with nothing changed, it isn't run again.
    listen(&server, &mut client, settings(true, true)).await;
    assert_eq!(fake.changes().len(), 1);

    // A browser's code names the tailnet name `tailscale serve` serves (round topic 9 A),
    // where a browser elsewhere reaches it; an app's names the listener's address.
    let for_browser = match network(
        &mut client,
        NetworkRequest::CreatePairing {
            browsers: true,
            tailscale: false,
        },
    )
    .await
    {
        NetworkResponse::Pairing(offer) => offer,
        response => panic!("unexpected response: {response:?}"),
    };
    assert_eq!(for_browser.address, "devbox1.tail4c2e.ts.net");
    assert!(
        for_browser
            .link
            .starts_with("https://agent.1lc.uz/pair#devbox1.tail4c2e.ts.net/")
    );
    let for_app = create_pairing(&mut client).await;
    assert!(
        for_app.address.ends_with(&format!(":{port}")),
        "{for_app:?}"
    );

    listen(&server, &mut client, settings(false, true)).await;
    assert_eq!(fake.changes()[1], "serve --https=443 off");
    assert_eq!(status(&mut client).await.tailscale.serve_url, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_resyncs_tailscale_serve_even_when_saved_port_matches() {
    let data_dir = tempfile::tempdir().expect("a data directory");
    let port = (17_600..17_800)
        .find(|port| std::net::TcpListener::bind(("127.0.0.1", *port)).is_ok())
        .expect("a free port");
    let network_dir = data_dir.path().join("network");
    std::fs::create_dir_all(&network_dir).expect("network folder");
    std::fs::write(
        network_dir.join("settings.json"),
        serde_json::json!({
            "this_network": true,
            "tailscale": true,
            "browsers": true,
            "trust_tailscale": true,
            "https_exit": false,
            "port": port,
            "served": port,
        })
        .to_string(),
    )
    .expect("writes saved settings");

    let fake = FakeTailscale::new();
    let (inputs, _received) = futures::channel::mpsc::unbounded();
    let network =
        crate::network::Network::new(data_dir.path(), tokio::runtime::Handle::current(), inputs);
    network.listen_on_loopback_for_test();
    network.use_tailscale_for_test(fake.cli());
    network.refresh_tailscale().await;
    network.apply(true).await;
    assert_eq!(
        fake.changes(),
        [format!("serve --bg --https=443 http://127.0.0.1:{port}")]
    );

    // Once synced for this process, applying again with the same port does not re-run it.
    network.apply(false).await;
    assert_eq!(fake.changes().len(), 1);

    // Renamed in Tailscale, the machine is served under its new name, once.
    fake.write(
        "status.json",
        &STATUS.replace("devbox1.tail", "studio.tail"),
    );
    for _ in 0..2 {
        network.refresh_tailscale().await;
        network.apply(false).await;
        assert_eq!(fake.changes().len(), 2);
    }
    network.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn without_tailscale_sharing_says_so() {
    let Some(server) = TestServer::start() else {
        return;
    };
    let mut client = server.connect().await;
    let shown = status(&mut client).await;
    assert_eq!(shown.tailscale.state, TailscaleState::NotInstalled);
    assert_eq!(shown.tailscale.serve_url, None);
    assert!(shown.settings.trust_tailscale);
}

/// A browser can't ask Tailscale, so a server it's connected to lists the tailnet's servers
/// that serve browsers, each at its `tailscale serve` name (decision 13 B). Here the fake's
/// peers name 127.0.0.1 ports for those names: one a server with Browsers on, one with
/// nothing listening, one offline.
#[tokio::test(flavor = "multi_thread")]
async fn the_tailnets_servers_that_serve_browsers_are_listed_for_a_browser() {
    let (Some(server), Some(peer)) = (TestServer::start(), TestServer::start()) else {
        return;
    };
    let mut peer_client = peer.connect().await;
    let browsers_only = NetworkSettings {
        this_network: false,
        tailscale: false,
        browsers: true,
        trust_tailscale: true,
        https_exit: false,
        connected_apps: true,
    };
    let peer_port = listen(&peer, &mut peer_client, browsers_only).await;
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port();

    let fake = FakeTailscale::new();
    let peer_entry = |key: &str, name: &str, online: bool| {
        format!(
            r#""{key}": {{"HostName": "{key}", "DNSName": "{name}.", "TailscaleIPs": ["100.101.7.20"], "Online": {online}}}"#
        )
    };
    fake.write(
        "status.json",
        &STATUS.replace(
            r#""Peer": {}"#,
            &format!(
                r#""Peer": {{{}, {}, {}}}"#,
                peer_entry("studio", &format!("127.0.0.1:{peer_port}"), true),
                peer_entry("proton", &format!("127.0.0.1:{closed}"), true),
                peer_entry("laptop", "127.0.0.1:9", false),
            ),
        ),
    );
    use_tailscale(&server, &fake).await;
    let mut client = server.connect().await;
    let NetworkResponse::BrowserServers(found) =
        network(&mut client, NetworkRequest::BrowserServers).await
    else {
        panic!("expected the tailnet's servers");
    };
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].identity.machine_id, peer.handle.machine().id);
    assert_eq!(found[0].address, format!("127.0.0.1:{peer_port}"));

    // Without Tailscale here, there's nothing to list.
    let mut peer_client = peer.connect().await;
    let NetworkResponse::BrowserServers(none) =
        network(&mut peer_client, NetworkRequest::BrowserServers).await
    else {
        panic!("expected the tailnet's servers");
    };
    assert!(none.is_empty());
}
