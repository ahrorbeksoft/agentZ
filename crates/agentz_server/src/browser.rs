//! Login pages for agents on a machine agentZ reaches over SSH. Agents log in by opening a page
//! in a browser, which on that machine is no browser the user sees (or none at all), and the page
//! sends its answer to `localhost` there. So agents get agentZ's own `xdg-open` (and `BROWSER`,
//! and `open` on a Mac), which hand the page to the server while the agent logs in. The clients
//! show it, and open it where the user is, forwarding its `localhost` port back over SSH. Outside
//! a login, the real program runs, as it would have. A login started from another computer
//! hands its page over on any machine (`server/login_pages.rs`).
//!
//! Every machine's agents get them: one that opens a page while its session opens, with nobody
//! asking it to log in, started a login of its own, which the server doesn't open.
//!
//! Windows has no `xdg-open`, and agents there open pages through the shell
//! (`ShellExecute`, `start`), which no program on `PATH` stands in for: only `BROWSER`
//! reaches them, as Python's `webbrowser` reads it (the plan's accepted limit, as herdr's).
//! It names [`WINDOWS_PROGRAM`], a link to the server's own binary, which `main` runs as
//! `open-url` when started by that name: a batch file would hand a page's `&` to `cmd`.

use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;

use agentz_protocol::ConnectionId;
use anyhow::{Context as _, Result};

/// The variable naming the connection whose agent runs the program.
pub const CONNECTION_ENV_VAR: &str = "AGENTZ_CONNECTION";

/// The programs agents open pages with: `xdg-open` (Node's `open`, Rust's `open`, Go's
/// `pkg/browser`), the Debian alternatives, and on a Mac, `open`.
#[cfg(unix)]
const PROGRAMS: &[&str] = &[
    "xdg-open",
    "x-www-browser",
    "www-browser",
    "sensible-browser",
    #[cfg(target_os = "macos")]
    "open",
];

/// Whether agents' pages go to the clients: this server runs on a machine reached over SSH.
/// Linux machines always are, since agentZ runs on Macs; a Mac is when SSH started the server,
/// not when it inherited the `SSH_CONNECTION` agentZ gives Antigravity (a server started from
/// one of its threads).
pub fn hands_pages_to_clients() -> bool {
    cfg!(target_os = "linux")
        || std::env::var_os("SSH_CONNECTION")
            .is_some_and(|connection| connection != crate::accounts::STAND_IN_SSH_CONNECTION)
}

/// The name `BROWSER` runs the server's binary by on Windows, which makes it `open-url`.
#[cfg(windows)]
pub const WINDOWS_PROGRAM: &str = WINDOWS_PROGRAM_NAME;

/// Links [`WINDOWS_PROGRAM`] in `directory` to `executable`: a hard link, which costs nothing,
/// else a copy. Made again at every start, since an update replaces the executable; one an
/// agent is running stays until the next.
#[cfg(windows)]
pub fn install(directory: &Path, executable: &Path) -> Result<()> {
    std::fs::create_dir_all(directory)
        .with_context(|| format!("creating {}", directory.display()))?;
    let path = directory.join(WINDOWS_PROGRAM);
    if path.exists() {
        if let Err(error) = std::fs::remove_file(&path) {
            log::info!("keeping {}, which runs: {error}", path.display());
            return Ok(());
        }
    }
    if std::fs::hard_link(executable, &path).is_err() {
        std::fs::copy(executable, &path)
            .with_context(|| format!("copying {} to {}", executable.display(), path.display()))?;
    }
    Ok(())
}

/// Writes the programs into `directory`, each running `executable`'s `open-url`. Written at
/// every start, since an update may move the executable.
#[cfg(unix)]
pub fn install(directory: &Path, executable: &Path) -> Result<()> {
    std::fs::create_dir_all(directory)
        .with_context(|| format!("creating {}", directory.display()))?;
    for program in PROGRAMS {
        let path = directory.join(program);
        let script = format!(
            "#!/bin/sh\n\
             # agentZ: hands an agent's login page to agentZ first. See agentz-server open-url.\n\
             exec {} open-url --program {program} --skip {} -- \"$@\"\n",
            shell_quote(&executable.to_string_lossy()),
            shell_quote(&directory.to_string_lossy()),
        );
        write_executable(&path, &script)?;
    }
    Ok(())
}

pub(crate) fn write_executable(path: &Path, contents: &str) -> Result<()> {
    use std::io::Write as _;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;
    projects::write_durably(path, &path.with_extension("tmp"), |file| {
        file.write_all(contents.as_bytes())?;
        #[cfg(unix)]
        {
            file.set_permissions(std::fs::Permissions::from_mode(0o755))
        }
        #[cfg(windows)]
        {
            Ok(())
        }
    })
}

/// The environment that puts the programs first for an agent of `connection`, or its login
/// terminal. `path` is the `PATH` it would have had.
pub fn agent_env(
    directory: &Path,
    connection: ConnectionId,
    path: Option<&str>,
) -> Vec<(String, String)> {
    let separator = if cfg!(windows) { ";" } else { ":" };
    let browser = if cfg!(windows) {
        directory.join(WINDOWS_PROGRAM_NAME)
    } else if cfg!(target_os = "macos") {
        // A Mac has no `xdg-open` to fall back on.
        directory.join("open")
    } else {
        directory.join("xdg-open")
    };
    let directory = directory.to_string_lossy().into_owned();
    let path = match path.filter(|path| !path.is_empty()) {
        Some(path) => format!("{directory}{separator}{path}"),
        None => directory,
    };
    vec![
        ("PATH".to_string(), path),
        // Python's `webbrowser` and Rust's `webbrowser` try it first.
        (
            "BROWSER".to_string(),
            browser.to_string_lossy().into_owned(),
        ),
        (
            CONNECTION_ENV_VAR.to_string(),
            connection_to_string(connection),
        ),
    ]
}

pub fn connection_to_string(connection: ConnectionId) -> String {
    match connection {
        ConnectionId::Thread(thread_id) => format!("thread:{}", thread_id.0),
        ConnectionId::LoginSession(login_session_id) => format!("login:{login_session_id}"),
    }
}

pub fn connection_from_string(text: &str) -> Option<ConnectionId> {
    let (kind, id) = text.split_once(':')?;
    let id = id.parse().ok()?;
    match kind {
        "thread" => Some(ConnectionId::Thread(projects::ThreadId(id))),
        "login" => Some(ConnectionId::LoginSession(id)),
        _ => None,
    }
}

/// The page to hand over, when the program was asked to open just one web page, as logins do.
pub fn page_to_hand_over(arguments: &[String]) -> Option<&str> {
    match arguments {
        [url] if url.starts_with("https://") || url.starts_with("http://") => Some(url),
        _ => None,
    }
}

/// The program that `program` stands in for: the next one on `path` (a `PATH`) outside
/// `skip`.
#[cfg(unix)]
pub fn real_program(program: &str, skip: &Path, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let skip = dunce::canonicalize(&skip).unwrap_or_else(|_| skip.to_path_buf());
    std::env::split_paths(path)
        .filter(|directory| {
            dunce::canonicalize(&directory).map_or(true, |directory| directory != skip)
        })
        .map(|directory| directory.join(program))
        .find(|candidate| candidate.is_file())
}

/// [`WINDOWS_PROGRAM`]'s name on every system, for [`agent_env`].
const WINDOWS_PROGRAM_NAME: &str = "agentz-open-url.exe";

/// Quotes a word for a POSIX shell.
#[cfg(unix)]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections_round_trip() {
        for connection in [
            ConnectionId::Thread(projects::ThreadId(12)),
            ConnectionId::LoginSession(3),
        ] {
            assert_eq!(
                connection_from_string(&connection_to_string(connection)),
                Some(connection)
            );
        }
        assert_eq!(connection_from_string("thread:x"), None);
        assert_eq!(connection_from_string("pane:1"), None);
    }

    #[test]
    fn hands_over_single_web_pages() {
        let page = |arguments: &[&str]| {
            let arguments: Vec<String> = arguments.iter().map(|text| text.to_string()).collect();
            page_to_hand_over(&arguments).map(str::to_string)
        };
        assert_eq!(
            page(&["https://app.devin.ai/auth?state=1"]).as_deref(),
            Some("https://app.devin.ai/auth?state=1")
        );
        assert_eq!(page(&["/tmp/report.html"]), None);
        assert_eq!(page(&["-a", "Safari", "https://example.com"]), None);
        assert_eq!(page(&[]), None);
    }

    #[cfg(unix)]
    #[test]
    fn finds_the_program_it_stands_in_for() {
        let shims = tempfile::tempdir().expect("temp dir");
        let real = tempfile::tempdir().expect("temp dir");
        install(shims.path(), Path::new("/bin/agentz-server")).expect("installs");
        std::fs::write(real.path().join("xdg-open"), "").expect("writes");
        let script =
            std::fs::read_to_string(shims.path().join("xdg-open")).expect("the shim is written");
        assert!(script.contains("open-url --program xdg-open"));
        let path = std::env::join_paths([shims.path(), real.path()]).expect("joins");
        assert_eq!(
            real_program("xdg-open", shims.path(), &path),
            Some(real.path().join("xdg-open"))
        );
        assert_eq!(real_program("www-browser", shims.path(), &path), None);
    }
}
