//! Installed agents: where they live, finding the versions on disk, installing binary and npm
//! agents, and the command that launches one.

use std::path::{Path, PathBuf};

use agentz_protocol::agents::{AgentCommand, AgentId};
use anyhow::{Context as _, Result, anyhow, bail};
use collections::HashMap;
use gpui_shared_string::SharedString;
use http_client::HttpClient;
use percent_encoding::percent_decode_str;
use url::Url;
use util::ResultExt as _;

use crate::download::AssetKind;
use crate::index::current_platform_key;
use crate::install_record::{self, Launch, LaunchFiles};
use crate::node_runtime::{Node, NodeRuntime};
use crate::{
    NPX_DIR_NAME, RegistryAgent, RegistryBinaryAgent, RegistryNpxAgent, RegistryTargetConfig,
};

pub(super) async fn scan_installed_versions_in_background(
    registry_dir: PathBuf,
) -> HashMap<AgentId, SharedString> {
    tokio::task::spawn_blocking(move || scan_installed_versions(&registry_dir))
        .await
        .unwrap_or_default()
}

pub(super) fn sanitize_path_component(input: &str) -> String {
    let sanitized = input
        .chars()
        .map(|character| match character {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '-' => character,
            _ => '-',
        })
        .collect::<String>();

    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        "unknown".to_string()
    } else {
        sanitized
    }
}

pub(super) fn binary_agent_dir(registry_dir: &Path, id: &AgentId) -> PathBuf {
    registry_dir.join(sanitize_path_component(&id.0))
}

pub(super) fn npx_agent_dir(registry_dir: &Path, id: &AgentId) -> PathBuf {
    registry_dir
        .join(NPX_DIR_NAME)
        .join(sanitize_path_component(&id.0))
}

/// Finds the installed version of every agent by looking at what is on disk.
///
/// Binary agents live in `<registry>/<id>/<version>/`; npx agents in
/// `<registry>/npx/<id>/` with the package's own `package.json` recording the version.
pub(super) fn scan_installed_versions(registry_dir: &Path) -> HashMap<AgentId, SharedString> {
    let mut installed = HashMap::default();
    let Ok(entries) = std::fs::read_dir(registry_dir) else {
        return installed;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if !path.is_dir() || name == "icons" {
            continue;
        }
        if name == NPX_DIR_NAME {
            let Ok(npx_entries) = std::fs::read_dir(&path) else {
                continue;
            };
            for npx_entry in npx_entries.flatten() {
                let id = npx_entry.file_name().to_string_lossy().into_owned();
                if let Some(version) = installed_npx_version(&npx_entry.path()) {
                    installed.insert(AgentId::new(id), version.into());
                }
            }
            continue;
        }
        let newest_version = std::fs::read_dir(&path)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|version_entry| version_entry.path().is_dir())
            .filter_map(|version_entry| {
                let modified = version_entry.metadata().ok()?.modified().ok()?;
                let version = version_entry.file_name().to_string_lossy().into_owned();
                (!version.starts_with('.')).then_some((modified, version))
            })
            .max();
        if let Some((_, version)) = newest_version {
            installed.insert(AgentId::new(name), version.into());
        }
    }
    installed
}

fn installed_npx_version(install_dir: &Path) -> Option<String> {
    let manifest = std::fs::read(install_dir.join("package.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest).ok()?;
    let (package_name, _) = manifest.get("dependencies")?.as_object()?.iter().next()?;
    let package_manifest = std::fs::read(
        install_dir
            .join("node_modules")
            .join(package_name)
            .join("package.json"),
    )
    .ok()?;
    let package_manifest: serde_json::Value = serde_json::from_slice(&package_manifest).ok()?;
    Some(package_manifest.get("version")?.as_str()?.to_string())
}

pub(super) async fn install_agent(
    agent: &RegistryAgent,
    registry_dir: &Path,
    http_client: &dyn HttpClient,
    node_runtime: &NodeRuntime,
) -> Result<()> {
    let npx_dir = npx_agent_dir(registry_dir, agent.id());
    let binary_dir = binary_agent_dir(registry_dir, agent.id());
    let (agent_dir, other_dir, version) = match agent {
        RegistryAgent::Binary(agent) => {
            install_binary_agent(agent, registry_dir, http_client).await?;
            let version = sanitize_path_component(&agent.metadata.version);
            (binary_dir, npx_dir, Some(version))
        }
        RegistryAgent::Npx(agent) => {
            install_npx_agent(agent, registry_dir, node_runtime).await?;
            let version = installed_npx_version(&npx_dir);
            (npx_dir, binary_dir, version)
        }
    };
    if let Some(version) = version {
        install_record::write(agent, version, &agent_dir).log_err();
    }
    // The registry can move an agent between npm and a binary, and what was installed the
    // other way would still read as the version installed.
    if other_dir.is_dir() {
        std::fs::remove_dir_all(&other_dir)
            .with_context(|| format!("removing {}", other_dir.display()))
            .log_err();
    }
    Ok(())
}

async fn install_binary_agent(
    agent: &RegistryBinaryAgent,
    registry_dir: &Path,
    http_client: &dyn HttpClient,
) -> Result<()> {
    let target = current_target(agent)?;
    let agent_dir = binary_agent_dir(registry_dir, &agent.metadata.id);
    let version_dir = agent_dir.join(sanitize_path_component(&agent.metadata.version));
    let command_path = binary_command_path(&version_dir, &target.cmd)?;
    if command_path.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(&agent_dir)
        .with_context(|| format!("creating {}", agent_dir.display()))?;

    let archive_url = &target.archive;
    match registry_archive_kind_for_url(archive_url)? {
        RegistryArchiveKind::Archive(asset_kind) => {
            crate::download::download_server_binary(
                http_client,
                archive_url,
                target.sha256.as_deref(),
                &version_dir,
                asset_kind,
            )
            .await?;
        }
        RegistryArchiveKind::RawBinary { file_name } => {
            crate::download::download_server_raw_binary(
                http_client,
                archive_url,
                target.sha256.as_deref(),
                &version_dir,
                &file_name,
            )
            .await?;
        }
    }

    if !command_path.is_file() {
        // Left there, it would read as the version installed, which no update replaces.
        std::fs::remove_dir_all(&version_dir)
            .with_context(|| format!("removing {}", version_dir.display()))
            .log_err();
        bail!(
            "missing command {} after extraction",
            command_path.display()
        );
    }

    remove_other_versions(&agent_dir, &version_dir).log_err();
    Ok(())
}

pub(super) fn current_target(agent: &RegistryBinaryAgent) -> Result<&RegistryTargetConfig> {
    let platform_key = current_platform_key().context("unsupported platform")?;
    agent.targets.get(platform_key).with_context(|| {
        let mut available: Vec<_> = agent.targets.keys().map(String::as_str).collect();
        available.sort();
        format!(
            "{} has no build for {platform_key}. Available platforms: {}",
            agent.metadata.name,
            available.join(", ")
        )
    })
}

pub(super) fn binary_command_path(version_dir: &Path, cmd: &str) -> Result<PathBuf> {
    anyhow::ensure!(
        !cmd.contains(".."),
        "command path cannot contain '..': {cmd}"
    );
    let relative = cmd
        .strip_prefix("./")
        .or_else(|| cmd.strip_prefix(".\\"))
        .with_context(|| format!("command must be relative (start with './'): {cmd}"))?;
    Ok(version_dir.join(relative))
}

pub(super) fn remove_other_versions(agent_dir: &Path, current_version_dir: &Path) -> Result<()> {
    for entry in std::fs::read_dir(agent_dir)? {
        let path = entry?.path();
        if path != current_version_dir && path.is_dir() {
            std::fs::remove_dir_all(&path)
                .with_context(|| format!("removing old version {}", path.display()))?;
        }
    }
    Ok(())
}

async fn install_npx_agent(
    agent: &RegistryNpxAgent,
    registry_dir: &Path,
    node_runtime: &NodeRuntime,
) -> Result<()> {
    let node = node_runtime.node().await?;
    let install_dir = npx_agent_dir(registry_dir, &agent.metadata.id);
    std::fs::create_dir_all(&install_dir)
        .with_context(|| format!("creating {}", install_dir.display()))?;
    let manifest_path = install_dir.join("package.json");
    if !manifest_path.exists() {
        std::fs::write(&manifest_path, "{\"private\": true}\n")
            .with_context(|| format!("writing {}", manifest_path.display()))?;
    }
    install_npm_package(&node, &install_dir, &agent.package).await?;
    let (package_name, _) = bounded_npm_package_spec(&agent.package);
    keep_only_dependency(&manifest_path, package_name)
}

/// Drops the package an agent had before it moved to `package_name`, so the manifest names the
/// one installed. npm deletes the other's files with its next install.
fn keep_only_dependency(manifest_path: &Path, package_name: &str) -> Result<()> {
    let manifest = std::fs::read(manifest_path)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    let mut manifest: serde_json::Value = serde_json::from_slice(&manifest)
        .with_context(|| format!("parsing {}", manifest_path.display()))?;
    let Some(dependencies) = manifest
        .get_mut("dependencies")
        .and_then(|dependencies| dependencies.as_object_mut())
    else {
        return Ok(());
    };
    if dependencies.len() < 2 || !dependencies.contains_key(package_name) {
        return Ok(());
    }
    dependencies.retain(|name, _| name == package_name);
    let directory = manifest_path.parent().context("a manifest in no folder")?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    std::io::Write::write_all(&mut file, &serde_json::to_vec_pretty(&manifest)?)?;
    file.persist(manifest_path)
        .with_context(|| format!("writing {}", manifest_path.display()))?;
    Ok(())
}

/// Installs the registry's exact version, and the bounded range only when npm refuses that.
/// npm resolves a range to the `latest` dist-tag whenever `latest` satisfies it, so with the range
/// alone a package whose newest release sits under another tag (Grok's under `alpha`) never gets
/// past `latest`, and shows an update that installing doesn't bring.
pub(super) async fn install_npm_package(
    node: &Node,
    install_dir: &Path,
    package: &str,
) -> Result<()> {
    let (_, bounded_spec) = bounded_npm_package_spec(package);
    let mut specs = vec![package.to_string()];
    if bounded_spec != package {
        specs.push(bounded_spec);
    }
    let mut last_error = None;
    for spec in specs {
        let output = child_process::output(
            node.npm(
                "install",
                &[spec.as_str(), "--save-exact", "--no-fund", "--no-audit"],
            )
            .current_dir(install_dir),
        )
        .await
        .context("running npm install")?;
        if output.status.success() {
            return Ok(());
        }
        let error = anyhow!(
            "npm install {spec} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        log::info!("{error:#}");
        last_error = Some(error);
    }
    Err(last_error.unwrap_or_else(|| anyhow!("nothing to install for {package}")))
}

pub(super) async fn agent_command(
    agent: &RegistryAgent,
    installed_version: &str,
    registry_dir: &Path,
    node_runtime: &NodeRuntime,
) -> Result<AgentCommand> {
    let launch = Launch::of_installed(agent, installed_version, registry_dir)?;
    match launch.files {
        LaunchFiles::Binary { cmd } => {
            let version_dir = binary_agent_dir(registry_dir, agent.id())
                .join(sanitize_path_component(installed_version));
            Ok(AgentCommand {
                path: binary_command_path(&version_dir, &cmd)?,
                args: launch.args,
                env: launch.env,
                env_remove: Vec::new(),
            })
        }
        LaunchFiles::Npx { package_name } => {
            // npm creates `.cmd` and `.ps1` shims on Windows, but the package's own `bin`
            // entry names the JavaScript file they forward to; running that with node.exe is
            // what decision 12 A requires.
            let package_dir = npx_agent_dir(registry_dir, agent.id())
                .join("node_modules")
                .join(package_name);
            let executable = read_package_executable(&package_dir)?;
            let node = node_runtime.node().await?;
            let mut env = node.env();
            env.extend(launch.env);
            // Like npx, run the bin as what it is: some packages ship a native binary there.
            if !runs_with_node(&executable) {
                return Ok(AgentCommand {
                    path: executable,
                    args: launch.args,
                    env,
                    env_remove: Vec::new(),
                });
            }
            let mut args = vec![executable.to_string_lossy().into_owned()];
            args.extend(launch.args);
            Ok(AgentCommand {
                path: node.node_path(),
                args,
                env,
                env_remove: Vec::new(),
            })
        }
    }
}

/// Whether an npm bin is a Node script (a `node` shebang, or JavaScript without one) rather than
/// a native executable or a script for another interpreter.
pub(super) fn runs_with_node(executable: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(executable) else {
        return true;
    };
    let mut head = [0u8; 256];
    let read = std::io::Read::read(&mut file, &mut head).unwrap_or(0);
    let head = &head[..read];
    if let Some(shebang) = head.strip_prefix(b"#!") {
        let line_end = shebang
            .iter()
            .position(|byte| *byte == b'\n')
            .unwrap_or(shebang.len());
        return String::from_utf8_lossy(&shebang[..line_end]).contains("node");
    }
    const NATIVE_MAGIC: [[u8; 4]; 6] = [
        [0x7f, b'E', b'L', b'F'],
        [0xfe, 0xed, 0xfa, 0xce],
        [0xfe, 0xed, 0xfa, 0xcf],
        [0xce, 0xfa, 0xed, 0xfe],
        [0xcf, 0xfa, 0xed, 0xfe],
        [0xca, 0xfe, 0xba, 0xbe],
    ];
    if head.starts_with(b"MZ") {
        return false;
    }
    !NATIVE_MAGIC.iter().any(|magic| head.starts_with(magic))
}

/// Reads the first `bin` entry of an installed npm package.
pub(super) fn read_package_executable(package_dir: &Path) -> Result<PathBuf> {
    let manifest_path = package_dir.join("package.json");
    let manifest = std::fs::read(&manifest_path)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest)
        .with_context(|| format!("parsing {}", manifest_path.display()))?;
    let relative = match manifest.get("bin") {
        Some(serde_json::Value::String(path)) => path.clone(),
        Some(serde_json::Value::Object(bins)) => bins
            .values()
            .find_map(|path| path.as_str().map(str::to_string))
            .context("package has an empty bin map")?,
        _ => bail!("package at {} has no executable", package_dir.display()),
    };
    Ok(package_dir.join(relative))
}

/// Uses an npm range (`0.0.0 - <version>`) instead of an exact pin so npm can fall back to an
/// older release when a min-release-age policy hides the newest one. Ported from Zed.
pub(super) fn bounded_npm_package_spec(package_spec: &str) -> (&str, String) {
    let Some((package_name, version)) = package_spec.rsplit_once('@') else {
        return (package_spec, package_spec.to_string());
    };
    if package_name.is_empty() {
        return (package_spec, package_spec.to_string());
    }
    if semver::Version::parse(version).is_err() {
        return (package_name, package_spec.to_string());
    }

    (package_name, format!("{package_name}@0.0.0 - {version}"))
}

pub(super) enum RegistryArchiveKind {
    Archive(AssetKind),
    /// The registry schema allows an archive URL to point straight at an executable.
    RawBinary {
        file_name: String,
    },
}

pub(super) fn registry_archive_kind_for_url(archive_url: &str) -> Result<RegistryArchiveKind> {
    const UNSUPPORTED_SUFFIXES: &[&str] = &[
        // Installer formats explicitly rejected by the registry schema.
        ".dmg",
        ".pkg",
        ".deb",
        ".rpm",
        ".msi",
        ".appimage",
        // Archive formats we cannot extract; treating them as raw binaries would produce a
        // broken install.
        ".tar.xz",
        ".txz",
        ".tar",
        ".gz",
        ".bz2",
        ".xz",
        ".7z",
    ];

    let archive_path = Url::parse(archive_url)
        .ok()
        .map(|url| url.path().to_string())
        .unwrap_or_else(|| archive_url.to_string());
    let lowercase_path = archive_path.to_lowercase();

    if lowercase_path.ends_with(".zip") {
        Ok(RegistryArchiveKind::Archive(AssetKind::Zip))
    } else if lowercase_path.ends_with(".tar.gz") || lowercase_path.ends_with(".tgz") {
        Ok(RegistryArchiveKind::Archive(AssetKind::TarGz))
    } else if lowercase_path.ends_with(".tar.bz2") || lowercase_path.ends_with(".tbz2") {
        Ok(RegistryArchiveKind::Archive(AssetKind::TarBz2))
    } else if let Some(suffix) = UNSUPPORTED_SUFFIXES
        .iter()
        .find(|suffix| lowercase_path.ends_with(*suffix))
    {
        bail!("unsupported archive type {suffix} in URL: {archive_url}");
    } else {
        let file_name = raw_binary_file_name(&archive_path)
            .with_context(|| format!("determining binary file name from URL: {archive_url}"))?;
        Ok(RegistryArchiveKind::RawBinary { file_name })
    }
}

fn raw_binary_file_name(archive_path: &str) -> Result<String> {
    let last_segment = archive_path
        .rsplit('/')
        .next()
        .filter(|segment| !segment.is_empty())
        .context("URL has no file name")?;
    let file_name = percent_decode_str(last_segment)
        .decode_utf8()
        .context("file name is not valid UTF-8")?
        .into_owned();
    anyhow::ensure!(
        !file_name.is_empty()
            && file_name != "."
            && file_name != ".."
            && !file_name.contains(['/', '\\'])
            && !file_name.contains('\0'),
        "invalid binary file name: {file_name}"
    );
    Ok(file_name)
}
