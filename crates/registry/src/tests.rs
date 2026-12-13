use std::path::Path;

use super::*;
use crate::download::AssetKind;
use crate::index::registry_agents_from_index;
use crate::install::{
    RegistryArchiveKind, binary_command_path, bounded_npm_package_spec, read_package_executable,
    registry_archive_kind_for_url, runs_with_node,
};
use crate::node_runtime::Node;
use futures::StreamExt as _;

const SAMPLE_INDEX: &str = r#"{
        "version": "1.0.0",
        "agents": [
            {
                "id": "npx-agent", "name": "Npx Agent", "version": "1.2.3",
                "description": "runs with npx", "icon": "./npx-agent/icon.svg",
                "distribution": { "npx": { "package": "npx-agent@1.2.3", "args": ["--acp"] } }
            },
            {
                "id": "binary-agent", "name": "Binary Agent", "version": "0.9.0",
                "description": "ships binaries",
                "distribution": { "binary": {
                    "darwin-aarch64": { "archive": "https://example.com/a.tar.gz", "cmd": "./agent" },
                    "darwin-x86_64": { "archive": "https://example.com/b.tar.gz", "cmd": "./agent" },
                    "linux-aarch64": { "archive": "https://example.com/c.tar.gz", "cmd": "./agent" },
                    "linux-x86_64": { "archive": "https://example.com/d.tar.gz", "cmd": "./agent" },
                    "windows-aarch64": { "archive": "https://example.com/e.zip", "cmd": "./agent.exe" },
                    "windows-x86_64": { "archive": "https://example.com/f.zip", "cmd": "./agent.exe" }
                } }
            },
            {
                "id": "uvx-agent", "name": "Uvx Agent", "version": "2.0.0",
                "description": "only uvx, which we skip",
                "distribution": { "uvx": { "package": "uvx-agent" } }
            }
        ],
        "extensions": []
    }"#;

#[test]
fn npm_bins_run_as_what_they_are() {
    let dir = tempfile::tempdir().expect("temp dir");
    let write = |name: &str, bytes: &[u8]| {
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).expect("write");
        path
    };
    assert!(runs_with_node(&write(
        "cli.js",
        b"#!/usr/bin/env node\nconsole.log(1)"
    )));
    assert!(runs_with_node(&write("plain.js", b"module.exports = 1")));
    assert!(!runs_with_node(&write("tool.sh", b"#!/bin/sh\necho hi")));
    assert!(!runs_with_node(&write(
        "droid",
        &[0xcf, 0xfa, 0xed, 0xfe, 7, 0, 0, 1]
    )));
}

#[test]
fn parses_registry_index() {
    let index: RegistryIndex = serde_json::from_str(SAMPLE_INDEX).expect("valid index");
    let icons = vec![None; index.agents.len()];
    let agents = registry_agents_from_index(index, icons);
    let ids: Vec<_> = agents
        .iter()
        .map(|agent| agent.id().0.to_string())
        .collect();
    assert_eq!(ids, vec!["npx-agent", "binary-agent"]);
    assert!(matches!(agents[0], RegistryAgent::Npx(_)));
    match &agents[1] {
        RegistryAgent::Binary(agent) => assert!(agent.supports_current_platform),
        RegistryAgent::Npx(_) => panic!("expected a binary agent"),
    }
}

#[test]
fn npm_package_spec_is_bounded() {
    assert_eq!(
        bounded_npm_package_spec("@scope/agent@1.2.3"),
        ("@scope/agent", "@scope/agent@0.0.0 - 1.2.3".to_string())
    );
    assert_eq!(
        bounded_npm_package_spec("agent@latest"),
        ("agent", "agent@latest".to_string())
    );
    assert_eq!(
        bounded_npm_package_spec("agent"),
        ("agent", "agent".to_string())
    );
}

#[cfg(unix)]
#[tokio::test]
async fn npm_installs_the_registry_version_and_the_range_only_when_refused() {
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::PathBuf;

    use crate::install::install_npm_package;
    use crate::node_runtime::Node;

    let dir = tempfile::tempdir().expect("temp dir");
    let calls = dir.path().join("calls");
    let refuse_exact = dir.path().join("refuse-exact");
    // With `refuse-exact` present it refuses exact versions, as npm does under a
    // min-release-age policy.
    let fake_npm = dir.path().join("npm");
    std::fs::write(
        &fake_npm,
        format!(
            "#!/bin/sh\necho \"$2\" >> '{calls}'\ncase \"$2\" in *' - '*) exit 0 ;; esac\n\
                 if [ -f '{refuse_exact}' ]; then echo 'No matching version' >&2; exit 1; fi\n",
            calls = calls.display(),
            refuse_exact = refuse_exact.display(),
        ),
    )
    .expect("write");
    std::fs::set_permissions(&fake_npm, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let node = Node::System {
        node: PathBuf::from("/usr/bin/false"),
        npm: fake_npm,
    };
    let recorded_calls = || {
        let recorded = std::fs::read_to_string(&calls).expect("calls");
        std::fs::remove_file(&calls).expect("clear calls");
        recorded.lines().map(str::to_string).collect::<Vec<_>>()
    };

    install_npm_package(&node, dir.path(), "@scope/agent@1.2.3")
        .await
        .expect("install");
    assert_eq!(recorded_calls(), vec!["@scope/agent@1.2.3"]);

    std::fs::write(&refuse_exact, "").expect("write");
    install_npm_package(&node, dir.path(), "@scope/agent@1.2.3")
        .await
        .expect("install through the range");
    assert_eq!(
        recorded_calls(),
        vec!["@scope/agent@1.2.3", "@scope/agent@0.0.0 - 1.2.3"]
    );
}

#[test]
fn archive_kinds() {
    assert!(matches!(
        registry_archive_kind_for_url("https://example.com/agent.tar.gz"),
        Ok(RegistryArchiveKind::Archive(AssetKind::TarGz))
    ));
    assert!(matches!(
        registry_archive_kind_for_url("https://example.com/agent-darwin"),
        Ok(RegistryArchiveKind::RawBinary { .. })
    ));
    assert!(registry_archive_kind_for_url("https://example.com/agent.dmg").is_err());
    assert!(binary_command_path(Path::new("/x"), "../evil").is_err());
    assert!(binary_command_path(Path::new("/x"), "agent").is_err());
}

#[tokio::test]
async fn builds_launch_commands() {
    let dir = tempfile::tempdir().expect("temp dir");
    let index: RegistryIndex = serde_json::from_str(SAMPLE_INDEX).expect("valid index");
    let agents = registry_agents_from_index(index, vec![None; 3]);
    let node_runtime = NodeRuntime::new(
        dir.path().join("node"),
        Arc::new(http_client::BlockedHttpClient),
    );

    let binary = &agents[1];
    let command = agent_command(binary, "0.9.0", dir.path(), &node_runtime)
        .await
        .expect("binary command");
    let expected_name = if cfg!(windows) { "agent.exe" } else { "agent" };
    assert_eq!(
        command.path,
        dir.path()
            .join("binary-agent")
            .join("0.9.0")
            .join(expected_name)
    );

    let package_dir = dir
        .path()
        .join(NPX_DIR_NAME)
        .join("npx-agent")
        .join("node_modules")
        .join("npx-agent");
    std::fs::create_dir_all(&package_dir).expect("mkdir");
    std::fs::write(
        package_dir.join("package.json"),
        r#"{"bin": {"npx-agent": "dist/index.js"}}"#,
    )
    .expect("write");
    assert_eq!(
        read_package_executable(&package_dir).expect("executable"),
        package_dir.join("dist/index.js")
    );
    let script = package_dir.join("dist/index.js");
    std::fs::create_dir_all(script.parent().expect("a folder")).expect("mkdir");
    std::fs::write(&script, "#!/usr/bin/env node\n").expect("script");
    assert!(runs_with_node(&script));
    let node_path = dir
        .path()
        .join(if cfg!(windows) { "node.exe" } else { "node" });
    std::fs::write(&node_path, "").expect("node");
    let node_runtime = NodeRuntime::with_node_for_test(
        dir.path().join("node"),
        Node::System {
            node: node_path.clone(),
            npm: dir.path().join("npm"),
        },
    );
    let command = agent_command(&agents[0], "1.2.3", dir.path(), &node_runtime)
        .await
        .expect("npm command");
    assert_eq!(command.path, node_path);
    assert_eq!(
        command.args,
        [script.to_string_lossy().into_owned(), "--acp".into()]
    );
    std::fs::write(package_dir.join("package.json"), r#"{"bin": "cli.js"}"#).expect("write");
    assert_eq!(
        read_package_executable(&package_dir).expect("executable"),
        package_dir.join("cli.js")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn store_loads_the_cache_and_keeps_it_when_a_refresh_fails() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("registry.json"), SAMPLE_INDEX).expect("write");
    std::fs::create_dir_all(dir.path().join("binary-agent").join("0.9.0")).expect("mkdir");
    std::fs::create_dir_all(dir.path().join("icons")).expect("mkdir");
    let svg = r#"<svg fill="currentColor"/>"#;
    std::fs::write(dir.path().join("icons").join("npx-agent.svg"), svg).expect("write");

    let (mut store, mut inbox) = AgentRegistryStore::new(
        tokio::runtime::Handle::current(),
        Arc::new(http_client::BlockedHttpClient),
        futures::future::ready(()).boxed().shared(),
        dir.path().to_path_buf(),
        dir.path().join("node"),
    );
    let binary_agent = AgentId::new("binary-agent");
    let command = store.command_when_loaded(&binary_agent);
    assert_eq!(
        store.install_state(&binary_agent),
        InstallState::NotInstalled
    );

    let message = inbox.next().await.expect("cache message");
    store.handle(message);
    assert_eq!(store.agents().len(), 2);

    // Clients get the icon by a hash of its SVG, the same on every machine that has it.
    let listing = store.snapshot();
    let npx_agent = listing
        .agent(&AgentId::new("npx-agent"))
        .expect("npx agent");
    let icon_id = npx_agent.icon().expect("icon id").clone();
    assert_eq!(icon_id, agent_icon(svg.to_string()).id);
    assert_eq!(
        store.icon(&icon_id).map(|icon| icon.svg.clone()),
        Some(svg.into())
    );
    assert_eq!(
        listing.agent(&binary_agent).and_then(AgentListing::icon),
        None
    );
    assert_eq!(
        store.install_state(&binary_agent),
        InstallState::Installed {
            version: "0.9.0".into(),
            update_available: false,
        }
    );
    let command = command.await.expect("command");
    assert!(command.path.starts_with(dir.path().join("binary-agent")));

    store.refresh();
    assert!(store.is_fetching());
    let message = inbox.next().await.expect("refresh message");
    store.handle(message);
    assert!(!store.is_fetching());
    assert!(store.fetch_error().is_some());
    assert_eq!(store.agents().len(), 2);
}

#[test]
fn scans_installed_versions() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir_all(dir.path().join("binary-agent").join("0.9.0")).expect("mkdir");
    std::fs::create_dir_all(dir.path().join("icons")).expect("mkdir");
    let npx_dir = dir.path().join(NPX_DIR_NAME).join("npx-agent");
    let package_dir = npx_dir.join("node_modules").join("@scope").join("pkg");
    std::fs::create_dir_all(&package_dir).expect("mkdir");
    std::fs::write(
        npx_dir.join("package.json"),
        r#"{"dependencies": {"@scope/pkg": "0.0.0 - 1.2.3"}}"#,
    )
    .expect("write");
    std::fs::write(package_dir.join("package.json"), r#"{"version": "1.2.1"}"#).expect("write");

    let installed = scan_installed_versions(dir.path());
    assert_eq!(installed.len(), 2);
    assert_eq!(
        installed.get(&AgentId::new("binary-agent")),
        Some(&SharedString::from("0.9.0"))
    );
    assert_eq!(
        installed.get(&AgentId::new("npx-agent")),
        Some(&SharedString::from("1.2.1"))
    );
}
