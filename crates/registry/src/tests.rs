use std::path::Path;

use super::*;
use crate::download::AssetKind;
use crate::download::tests::StaticResponseClient;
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
    use std::path::PathBuf;

    use crate::install::install_npm_package;
    use crate::node_runtime::Node;

    let dir = tempfile::tempdir().expect("temp dir");
    let calls = dir.path().join("calls");
    let refuse_exact = dir.path().join("refuse-exact");
    // With `refuse-exact` present it refuses exact versions, as npm does under a
    // min-release-age policy.
    let fake_npm = dir.path().join("npm");
    write_program(
        &fake_npm,
        &format!(
            "#!/bin/sh\necho \"$2\" >> '{calls}'\ncase \"$2\" in *' - '*) exit 0 ;; esac\n\
                 if [ -f '{refuse_exact}' ]; then echo 'No matching version' >&2; exit 1; fi\n",
            calls = calls.display(),
            refuse_exact = refuse_exact.display(),
        ),
    );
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
        InstallState::installed("0.9.0")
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

/// An update runs on an installed agent: it stays installed while the update runs and when it
/// fails, and says why it failed until it's up to date.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_stays_installed_while_its_update_runs_and_fails() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("registry.json"), SAMPLE_INDEX).expect("write");
    std::fs::create_dir_all(dir.path().join("binary-agent").join("0.8.0")).expect("mkdir");
    let (mut store, mut inbox) = AgentRegistryStore::new(
        tokio::runtime::Handle::current(),
        Arc::new(http_client::BlockedHttpClient),
        futures::future::ready(()).boxed().shared(),
        dir.path().to_path_buf(),
        dir.path().join("node"),
    );
    store.handle(inbox.next().await.expect("cache message"));
    let id = AgentId::new("binary-agent");
    assert_eq!(store.install_state(&id), InstallState::outdated("0.8.0"));

    store.install(&id);
    let state = store.install_state(&id);
    assert!(state.is_installed() && state.is_installing(), "{state:?}");

    store.handle(inbox.next().await.expect("install message"));
    let update_error = |store: &AgentRegistryStore| match store.install_state(&id) {
        InstallState::Installed {
            is_updating: false,
            update_error,
            ..
        } => update_error,
        state => panic!("expected an installed agent, got {state:?}"),
    };
    assert!(update_error(&store).is_some());

    // Reading the registry again finds the old version, which says nothing about the error.
    store.refresh();
    store.handle(inbox.next().await.expect("refresh message"));
    assert!(update_error(&store).is_some());

    std::fs::remove_dir_all(dir.path().join("binary-agent")).expect("remove");
    std::fs::create_dir_all(dir.path().join("binary-agent").join("0.9.0")).expect("mkdir");
    store.refresh();
    store.handle(inbox.next().await.expect("refresh message"));
    assert_eq!(store.install_state(&id), InstallState::installed("0.9.0"));
}

fn one_agent(distribution: &str, version: &str) -> RegistryAgent {
    let index: RegistryIndex = serde_json::from_str(&format!(
        r#"{{"version": "1.0.0", "extensions": [], "agents": [{{
            "id": "agent", "name": "Agent", "version": "{version}", "description": "",
            "distribution": {distribution}
        }}]}}"#
    ))
    .expect("valid index");
    registry_agents_from_index(index, vec![None]).remove(0)
}

fn binary_agent(archive: &str, version: &str) -> RegistryAgent {
    let platform = crate::index::current_platform_key().expect("a platform");
    one_agent(
        &format!(
            r#"{{"binary": {{"{platform}": {{
                "archive": "https://example.com/{archive}", "cmd": "./agent", "args": ["serve"]
            }}}}}}"#
        ),
        version,
    )
}

/// An agent the registry moved to another npm package, or from npm to a binary, starts as it
/// was installed until it's updated, and only what the update installed is there after it.
#[cfg(unix)]
#[tokio::test]
async fn an_agent_starts_as_installed_after_the_registry_moves_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let registry_dir = dir.path().join("registry");
    // Installs as npm does: the package beside those there, and named in the manifest.
    let fake_npm = dir.path().join("npm");
    write_program(
        &fake_npm,
        r#"#!/bin/sh
name="${2%@*}"; version="${2##*@}"
mkdir -p "node_modules/$name"
echo '#!/usr/bin/env node' > "node_modules/$name/cli.js"
echo "{\"version\": \"$version\", \"bin\": \"cli.js\"}" > "node_modules/$name/package.json"
echo "\"$name\": \"$version\"" >> dependencies
echo "{\"dependencies\": {$(paste -sd, dependencies)}}" > package.json
"#,
    );
    let node_runtime = NodeRuntime::with_node_for_test(
        dir.path().join("node"),
        Node::System {
            node: "/usr/bin/false".into(),
            npm: fake_npm,
        },
    );
    let client = StaticResponseClient {
        status: 200,
        body: b"#!/bin/sh\n".to_vec(),
    };
    let id = AgentId::new("agent");
    let install = async |agent: &RegistryAgent| {
        install_agent(agent, &registry_dir, &client, &node_runtime)
            .await
            .expect("install");
        let installed = scan_installed_versions(&registry_dir);
        installed.get(&id).cloned().expect("installed")
    };
    let command = async |agent: &RegistryAgent, version: &str| {
        agent_command(agent, version, &registry_dir, &node_runtime)
            .await
            .expect("command")
    };

    let first = one_agent(
        r#"{"npx": {"package": "a-package@1.0.0", "args": ["acp"]}}"#,
        "1.0.0",
    );
    let moved = one_agent(
        r#"{"npx": {"package": "b-package@2.0.0", "args": ["--acp"]}}"#,
        "2.0.0",
    );
    let binary = binary_agent("agent", "3.0.0");
    let modules = registry_dir.join("npx/agent/node_modules");

    assert_eq!(install(&first).await, "1.0.0");
    for registry_now in [&first, &moved, &binary] {
        let command = command(registry_now, "1.0.0").await;
        let script = modules.join("a-package/cli.js");
        assert_eq!(command.args, [script.to_string_lossy().as_ref(), "acp"]);
    }
    assert_eq!(install(&moved).await, "2.0.0");
    let updated = command(&moved, "2.0.0").await;
    let script = modules.join("b-package/cli.js");
    assert_eq!(updated.args, [script.to_string_lossy().as_ref(), "--acp"]);

    assert_eq!(install(&binary).await, "3.0.0");
    let updated = command(&binary, "3.0.0").await;
    assert_eq!(updated.path, registry_dir.join("agent/3.0.0/agent"));
    assert_eq!(updated.args, ["serve"]);
    assert!(!registry_dir.join("npx/agent").exists());
}

/// A download without the command the registry names doesn't read as installed, so the version
/// before it goes on and installing again tries again.
#[tokio::test]
async fn a_download_without_its_command_isnt_installed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let node_runtime = NodeRuntime::new(
        dir.path().join("node"),
        Arc::new(http_client::BlockedHttpClient),
    );
    let registry_dir = dir.path().join("registry");
    let client = StaticResponseClient {
        status: 200,
        body: b"#!/bin/sh\n".to_vec(),
    };
    let id = AgentId::new("agent");
    let install = async |agent: RegistryAgent| {
        let result = install_agent(&agent, &registry_dir, &client, &node_runtime).await;
        let version = scan_installed_versions(&registry_dir).get(&id).cloned();
        (result.is_ok(), version)
    };

    assert_eq!(
        install(binary_agent("agent", "1.0.0")).await,
        (true, Some("1.0.0".into()))
    );
    assert_eq!(
        install(binary_agent("something-else", "2.0.0")).await,
        (false, Some("1.0.0".into()))
    );
    assert_eq!(
        install(binary_agent("agent", "2.0.0")).await,
        (true, Some("2.0.0".into()))
    );
}

/// Writes an executable stand-in through a short-lived `sh`, so this process never holds it
/// open for writing. On Linux, a test on another thread forking meanwhile would inherit that
/// handle, and running the program then fails with "Text file busy" until the fork execs.
#[cfg(unix)]
#[allow(
    clippy::disallowed_methods,
    reason = "a test writing its stand-in, waiting on a `sh` that only copies its input"
)]
fn write_program(path: &std::path::Path, contents: &str) {
    use std::io::Write as _;

    let mut child = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("cat > \"$0\" && chmod 755 \"$0\"")
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("starts sh");
    child
        .stdin
        .take()
        .expect("sh's input")
        .write_all(contents.as_bytes())
        .expect("writes the program");
    assert!(
        child.wait().expect("waits for sh").success(),
        "sh wrote the program"
    );
}
