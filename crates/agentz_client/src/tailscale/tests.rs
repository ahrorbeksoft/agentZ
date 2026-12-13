use super::*;

/// `tailscale status --json` on devbox1, cut to what's read.
const STATUS: &str = r#"{
  "Version": "1.76.6-t0a7a0f2e1",
  "TUN": true,
  "BackendState": "Running",
  "TailscaleIPs": ["100.101.7.12", "fd7a:115c:a1e0::4a01:70c"],
  "Self": {
    "ID": "nTk3aXmK2Q11CNTRL",
    "HostName": "devbox1",
    "DNSName": "devbox1.tail4c2e.ts.net.",
    "OS": "linux",
    "UserID": 7316271450123456,
    "TailscaleIPs": ["100.101.7.12", "fd7a:115c:a1e0::4a01:70c"],
    "Online": true
  },
  "MagicDNSSuffix": "tail4c2e.ts.net",
  "CurrentTailnet": {
    "Name": "dana@northwind.dev",
    "MagicDNSSuffix": "tail4c2e.ts.net",
    "MagicDNSEnabled": true
  },
  "CertDomains": ["devbox1.tail4c2e.ts.net"],
  "Peer": {
    "nodekey:7c1f": {
      "HostName": "proton",
      "DNSName": "proton.tail4c2e.ts.net.",
      "OS": "linux",
      "UserID": 7316271450123456,
      "TailscaleIPs": ["100.88.1.20", "fd7a:115c:a1e0::1"],
      "Online": true
    },
    "nodekey:02ab": {
      "HostName": "Dana's iPhone",
      "DNSName": "danas-iphone.tail4c2e.ts.net.",
      "OS": "iOS",
      "UserID": 7316271450123456,
      "TailscaleIPs": ["100.70.3.4"],
      "Online": false
    }
  },
  "User": {
    "7316271450123456": {
      "ID": 7316271450123456,
      "LoginName": "dana@northwind.dev",
      "DisplayName": "Dana"
    }
  }
}"#;

const WHOIS: &str = r#"{
  "Node": {
    "ID": 12345,
    "Name": "studio.tail4c2e.ts.net.",
    "User": 7316271450123456,
    "Addresses": ["100.90.2.2/32"]
  },
  "UserProfile": {
    "ID": 7316271450123456,
    "LoginName": "dana@northwind.dev",
    "DisplayName": "Dana"
  },
  "CapMap": {}
}"#;

#[test]
fn reads_the_status() {
    let status = Status::parse(STATUS.as_bytes()).expect("parses");
    assert!(status.is_running());
    assert_eq!(status.login.as_deref(), Some("dana@northwind.dev"));
    assert!(status.magic_dns);
    assert!(status.https);
    let this_node = status.this_node.as_ref().expect("this machine");
    assert_eq!(this_node.dns_name, "devbox1.tail4c2e.ts.net");
    assert_eq!(
        status.address(),
        Some("100.101.7.12".parse().expect("an address"))
    );
    let peers: Vec<(&str, bool)> = status
        .peers
        .iter()
        .map(|peer| (peer.dns_name.as_str(), peer.online))
        .collect();
    assert_eq!(
        peers,
        [
            ("danas-iphone.tail4c2e.ts.net", false),
            ("proton.tail4c2e.ts.net", true)
        ]
    );
    assert_eq!(
        status.peers[1].ipv4(),
        Some("100.88.1.20".parse().expect("an address"))
    );
}

#[test]
fn signed_out_and_without_certificates() {
    let status = Status::parse(
        br#"{"BackendState": "NeedsLogin", "Self": {"HostName": "studio", "DNSName": "",
            "TailscaleIPs": null, "Online": false}, "Peer": null, "User": null,
            "CurrentTailnet": null, "CertDomains": null}"#,
    )
    .expect("parses");
    assert!(status.needs_login());
    assert!(!status.is_running());
    assert_eq!(status.address(), None);
    assert_eq!(status.login, None);
    assert!(!status.magic_dns);
    assert!(!status.https);
}

#[test]
fn whois_tells_the_same_user() {
    let status = Status::parse(STATUS.as_bytes()).expect("parses");
    let whois = WhoIs::parse(WHOIS.as_bytes()).expect("parses");
    assert_eq!(whois.login, "dana@northwind.dev");
    assert_eq!(whois.node, "studio.tail4c2e.ts.net");
    assert!(status.same_user(&whois));

    let shared = WhoIs {
        user_id: 99,
        login: "guest@example.com".into(),
        node: "guest.tail4c2e.ts.net".into(),
    };
    assert!(!status.same_user(&shared));
    let tagged = WhoIs {
        user_id: 7316271450123456,
        login: "tagged-devices".into(),
        node: "ci.tail4c2e.ts.net".into(),
    };
    assert!(!status.same_user(&tagged));
}

#[test]
fn serve_command_lines() {
    assert_eq!(
        serve_on_arguments(7400),
        ["serve", "--bg", "--https=443", "http://127.0.0.1:7400"]
    );
    assert_eq!(SERVE_OFF_ARGUMENTS, ["serve", "--https=443", "off"]);
}

/// The CLI runs as given, and what it prints on failure is the error.
#[cfg(unix)]
#[tokio::test]
async fn runs_the_cli_it_was_given() {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = tempfile::tempdir().expect("a folder");
    let script = folder.path().join("tailscale");
    let log = folder.path().join("calls");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$1\" in\n  status) cat <<'JSON'\n{STATUS}\nJSON\n;;\n  whois) echo 'no such peer' >&2; exit 1;;\nesac\n",
            log.display()
        ),
    )
    .expect("the script");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let tailscale = Tailscale::new(script);
    let status = tailscale.status().await.expect("status");
    assert_eq!(status.login.as_deref(), Some("dana@northwind.dev"));
    let refused = tailscale
        .whois("100.70.3.4".parse().expect("an address"))
        .await
        .expect_err("whois fails");
    assert_eq!(format!("{refused:#}"), "no such peer");
    tailscale.serve_on(7400).await.expect("serve on");
    tailscale.serve_off().await.expect("serve off");
    let calls = std::fs::read_to_string(&log).expect("the calls");
    assert_eq!(
        calls.lines().collect::<Vec<_>>(),
        [
            "status --json",
            "whois --json 100.70.3.4",
            "serve --bg --https=443 http://127.0.0.1:7400",
            "serve --https=443 off"
        ]
    );
}
