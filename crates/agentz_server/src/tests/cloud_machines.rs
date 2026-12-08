//! Cloud providers' machines, driven through a fake provider CLI.

use super::*;

/// A fake `proton` CLI in a folder of its own: signed in as `alex@example.com`, with one
/// computer whose state is kept in a file, so `start` and `stop` change what `list` says, and
/// `create scratch` with a key adds a second. A `balance` file there replaces what `balance`
/// prints.
#[cfg(unix)]
fn fake_proton_cli() -> (tempfile::TempDir, std::ffi::OsString) {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = tempfile::tempdir().expect("temp dir");
    let state = folder.path().join("state");
    std::fs::write(&state, "stopped").expect("writes the state");
    let script = format!(
        r#"#!/bin/sh
echo "$*" >> '{log}'
case "$*" in
  "--version") echo "proton 0.1.2" ;;
  "whoami") echo "alex@example.com" ;;
  "list --json") printf '[{{"id": "c-1", "name": "devbox-3", "state": "%s", "vcpus": 8, "error": "", "public_ssh": {{"hostname": "ssh.proton.computer", "port": 22021, "enabled": 1}}}}%s]' "$(cat '{state}')" "$(cat '{created}' 2>/dev/null)" ;;
  "create scratch --yes --key "*) printf ', {{"id": "c-2", "name": "scratch", "state": "running"}}' > '{created}' ;;
  "balance") cat '{balance}' 2>/dev/null || printf 'Shared Cube balance: $24.27\nProton runtime: 26.78 hours · deducted $0.7336\n' ;;
  "start c-1 --yes") echo running > '{state}'; echo "  start: succeeded" >&2 ;;
  "stop c-1") echo stopped > '{state}' ;;
  "ssh-config c-1") printf 'Host proton-devbox-3\n  HostName ssh.proton.computer\n  User ubuntu\n  Port 22021\n' ;;
  "show c-1 --json") printf '{{"machine": {{"id": "c-1", "name": "devbox-3", "state": "%s", "last_activity": 1792244584.5}}, "operations": [{{"action": "start", "status": "succeeded", "finished": 1792244584.5}}]}}' "$(cat '{state}')" ;;
  "keys c-1 --key "*) echo "  replaced 1 key" ;;
  *) echo "proton: unknown command: $*" >&2; exit 1 ;;
esac
"#,
        log = folder.path().join("log").display(),
        state = state.display(),
        created = folder.path().join("created").display(),
        balance = folder.path().join("balance").display(),
    );
    let program = folder.path().join("proton");
    std::fs::write(&program, script).expect("writes the CLI");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
        .expect("makes it runnable");
    // `sh`, `cat` and `printf` from the system.
    let path = std::ffi::OsString::from(format!("{}:/bin:/usr/bin", folder.path().display()));
    (folder, path)
}

#[cfg(unix)]
fn cloud_snapshot(client: &TestClient) -> Option<agentz_protocol::cloud::CloudSnapshot> {
    client.events.iter().rev().find_map(|event| match event {
        Event::Cloud(snapshot) => Some(snapshot.clone()),
        _ => None,
    })
}

/// Once an app asks, this Mac's server looks for the providers' CLIs and runs them: Proton
/// signed in, with its computer and balance. It starts a computer through the CLI, skipping the
/// CLI's own price question, lists it again after, and gives the computer's SSH options. It
/// makes a computer with agentZ's own key, made then, and answers with it. A computer's page
/// reads when it started, and replaces its SSH keys, keeping agentZ's. Once the key is made, it
/// reaches computers with it.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn finds_cloud_providers_and_changes_their_machines() {
    use agentz_protocol::cloud::{
        CloudState, CloudUsage, CreateMachine, Lifecycle, MachineAction, Provider, ProviderStatus,
        SshOptions,
    };

    let Some(command) = mock_agent() else {
        return;
    };
    let (cli, path) = fake_proton_cli();
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.cloud_path = Some(path),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    client.ok(Request::CheckCloud).await;
    let cloud = cloud_snapshot(&client).expect("the providers were sent");
    assert!(!cloud.checking);
    let proton = cloud.provider(Provider::Proton).expect("Proton");
    assert_eq!(
        proton.status,
        ProviderStatus::SignedIn {
            version: "0.1.2".into(),
            account: "alex@example.com".into(),
        }
    );
    assert_eq!(proton.machines.len(), 1);
    assert_eq!(proton.machines[0].state, CloudState::Stopped);
    assert!(matches!(
        proton.usage,
        Some(CloudUsage::Balance {
            balance_micro_usd: Some(24_270_000),
            ..
        })
    ));

    client
        .ok(Request::ChangeCloudMachine {
            provider: Provider::Proton,
            machine: "c-1".into(),
            change: Lifecycle::Start,
        })
        .await;
    client
        .wait_until(|client| {
            cloud_snapshot(client)
                .and_then(|cloud| cloud.machine(Provider::Proton, "c-1").cloned())
                .is_some_and(|machine| machine.state == CloudState::Running)
        })
        .await;
    let options = client
        .ok(Request::CloudSshOptions {
            provider: Provider::Proton,
            machine: "c-1".into(),
        })
        .await;
    assert_eq!(
        options,
        Response::SshOptions(SshOptions {
            host_name: "ssh.proton.computer".into(),
            port: Some(22021),
            user: Some("ubuntu".into()),
            options: Vec::new(),
        })
    );
    let Response::CloudMachineDetails(details) = client
        .ok(Request::CloudMachineDetails {
            provider: Provider::Proton,
            machine: "c-1".into(),
        })
        .await
    else {
        panic!("not its details");
    };
    assert!(details.started_at.is_some());
    let key = cli.path().join("id_ed25519.pub");
    assert_eq!(
        client
            .ok(Request::CloudMachineAction {
                provider: Provider::Proton,
                machine: "c-1".into(),
                action: MachineAction::ReplaceSshKeys(vec![key.clone()]),
            })
            .await,
        Response::Ok
    );
    let Response::CloudMachineCreated(created) = client
        .ok(Request::CreateCloudMachine {
            provider: Provider::Proton,
            machine: CreateMachine {
                name: "scratch".into(),
            },
        })
        .await
    else {
        panic!("not a machine");
    };
    assert_eq!(created.id, "c-2");
    client
        .wait_until(|client| {
            cloud_snapshot(client).is_some_and(|cloud| {
                cloud.machine(Provider::Proton, "c-2").is_some()
                    && cloud
                        .provider(Provider::Proton)
                        .is_some_and(|proton| proton.changing.is_empty())
            })
        })
        .await;
    let own_key = server.data_dir.path().join("cloud").join("id_ed25519");
    let own_public = server.data_dir.path().join("cloud").join("id_ed25519.pub");
    assert!(own_public.is_file(), "agentZ's key was made");
    let Response::SshOptions(options) = client
        .ok(Request::CloudSshOptions {
            provider: Provider::Proton,
            machine: "c-1".into(),
        })
        .await
    else {
        panic!("not SSH options");
    };
    assert_eq!(
        options.options.first(),
        Some(&("IdentityFile".to_string(), own_key.display().to_string()))
    );
    let log = std::fs::read_to_string(cli.path().join("log")).expect("the CLI ran");
    assert!(log.lines().any(|line| line == "start c-1 --yes"), "{log}");
    let made = format!("create scratch --yes --key {}", own_public.display());
    assert!(log.lines().any(|line| line == made), "{log}");
    let replaced = format!(
        "keys c-1 --key {} --key {}",
        key.display(),
        own_public.display()
    );
    assert!(log.lines().any(|line| line == replaced), "{log}");
    // Kept for after a restart.
    let saved = std::fs::read_to_string(server.data_dir.path().join("cloud.json"))
        .expect("cloud.json was written");
    assert!(saved.contains("devbox-3"));
}

/// This Mac's server stops a Proton computer once nothing has worked on it or had it open for
/// as long as its Stop when idle says, and doesn't tell of that stop. It tells of a stop it
/// didn't ask for, naming what was working, and of a balance that runs out within a day, once,
/// until an app dismisses them.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn stops_idle_cloud_machines_and_tells_of_what_their_provider_did() {
    use agentz_protocol::cloud::{CloudActivity, CloudState, MachineAction, NoticeKind, Provider};

    let Some(command) = mock_agent() else {
        return;
    };
    let (cli, path) = fake_proton_cli();
    let state = cli.path().join("state");
    std::fs::write(&state, "running").expect("writes the state");
    let Some(server) = TestServer::start_with_config(
        tempfile::tempdir().expect("temp dir"),
        tempfile::tempdir().expect("temp dir"),
        command,
        mock_accounts(),
        None,
        move |config| config.cloud_path = Some(path),
    ) else {
        return;
    };
    let mut client = server.connect().await;
    client.ok(Request::SubscribeSession).await;
    let working = |working: &[&str]| {
        Request::ReportCloudActivity(vec![CloudActivity {
            provider: Provider::Proton,
            machine: "c-1".into(),
            working: working.iter().map(|title| title.to_string()).collect(),
            open: false,
        }])
    };
    let stop_when_idle = |after: Option<Duration>| Request::CloudMachineAction {
        provider: Provider::Proton,
        machine: "c-1".into(),
        action: MachineAction::StopWhenIdle(after),
    };
    let machine_state = |client: &TestClient| {
        cloud_snapshot(client)
            .and_then(|cloud| cloud.machine(Provider::Proton, "c-1").cloned())
            .map(|machine| machine.state)
    };

    // A thread works on it, so it runs on.
    client.ok(working(&["Fix the login bug"])).await;
    client.ok(Request::CheckCloud).await;
    client.ok(stop_when_idle(Some(Duration::ZERO))).await;
    client.ok(Request::CheckCloud).await;
    assert_eq!(machine_state(&client), Some(CloudState::Running));
    let cloud = cloud_snapshot(&client).expect("the providers were sent");
    let proton = cloud.provider(Provider::Proton).expect("Proton");
    assert_eq!(proton.stop_when_idle.get("c-1"), Some(&Duration::ZERO));
    assert_eq!(cloud.notices, Vec::new());

    // Once nothing works on it, it's stopped, and that isn't told of.
    client.ok(working(&[])).await;
    client
        .wait_until(|client| machine_state(client) == Some(CloudState::Stopped))
        .await;
    let log = std::fs::read_to_string(cli.path().join("log")).expect("the CLI ran");
    assert!(log.lines().any(|line| line == "stop c-1"), "{log}");
    client.ok(Request::CheckCloud).await;
    assert_eq!(
        cloud_snapshot(&client).expect("the providers").notices,
        Vec::new()
    );

    // Proton suspends it while a thread works on it: that's told, naming the thread.
    client.ok(stop_when_idle(None)).await;
    std::fs::write(&state, "running").expect("writes the state");
    client.ok(working(&["Fix the login bug"])).await;
    client.ok(Request::CheckCloud).await;
    std::fs::write(&state, "suspended").expect("writes the state");
    client.ok(Request::CheckCloud).await;
    let cloud = cloud_snapshot(&client).expect("the providers");
    let kinds: Vec<_> = cloud.notices.iter().map(|notice| &notice.kind).collect();
    assert_eq!(
        kinds,
        [&NoticeKind::Stopped {
            machine: "c-1".into(),
            name: "devbox-3".into(),
            state: CloudState::Suspended,
            working: vec!["Fix the login bug".into()],
        }]
    );

    // With $0.30 left, the running computer lasts about 11 hours: that's told once.
    std::fs::write(
        cli.path().join("balance"),
        "Shared Cube balance: $0.30\nProton runtime: 26.78 hours · deducted $0.7336\n",
    )
    .expect("writes the balance");
    std::fs::write(&state, "running").expect("writes the state");
    client.ok(Request::CheckCloud).await;
    client.ok(Request::CheckCloud).await;
    let cloud = cloud_snapshot(&client).expect("the providers");
    let low: Vec<_> = cloud
        .notices
        .iter()
        .filter_map(|notice| match &notice.kind {
            NoticeKind::LowBalance {
                balance_micro_usd,
                hours_left,
                running,
            } => Some((*balance_micro_usd, *hours_left, running.clone())),
            NoticeKind::Stopped { .. } => None,
        })
        .collect();
    let [(balance, hours_left, running)] = &low[..] else {
        panic!("not one low-balance notice: {:?}", cloud.notices);
    };
    assert_eq!(*balance, 300_000);
    assert!((10.0..12.0).contains(hours_left), "{hours_left}");
    assert_eq!(running, &["devbox-3".to_string()]);
    assert_eq!(cloud.last_notice, 2);

    // Dismissed, they're gone.
    client
        .ok(Request::DismissCloudNotices(cloud.last_notice))
        .await;
    assert_eq!(
        cloud_snapshot(&client).expect("the providers").notices,
        Vec::new()
    );
}
