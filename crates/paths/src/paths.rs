//! Where the app keeps its data on disk.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{server_pipe, user_sid};

const DATA_DIR_ENV_VAR: &str = "AGENTZ_DATA_DIR";

/// The app's data directory, `~/Library/Application Support/agentZ` on macOS. Elsewhere only
/// the server runs, reached over SSH, and everything it keeps is in `~/.agentz`, next to the
/// binaries the app uploads.
///
/// `AGENTZ_DATA_DIR` overrides it, so development runs and tests can use a scratch directory
/// instead of the real one.
pub fn data_dir() -> &'static PathBuf {
    static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
    DATA_DIR.get_or_init(|| {
        if let Some(dir) = std::env::var_os(DATA_DIR_ENV_VAR) {
            return PathBuf::from(dir);
        }
        // A browser has no folders: the web app keeps what it would write here in its storage,
        // by these paths.
        if cfg!(target_family = "wasm") {
            return PathBuf::from("/agentZ");
        }
        if cfg!(target_os = "macos") {
            dirs::data_dir()
                .or_else(dirs::home_dir)
                .unwrap_or_else(std::env::temp_dir)
                .join("agentZ")
        } else {
            dirs::home_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join(".agentz")
        }
    })
}

pub fn state_file() -> PathBuf {
    data_dir().join("state.json")
}

/// App-wide preferences, such as the theme.
pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

/// Agents installed from the ACP registry, and the cached registry index.
pub fn registry_dir() -> PathBuf {
    data_dir().join("agents").join("registry")
}

/// Where `agentz-server` listens: `server.sock` on Unix, this user's named pipe on Windows.
pub fn server_socket() -> PathBuf {
    server_socket_in(data_dir())
}

/// Where the server of the data directory `data_dir` listens: `server.sock` there, or on
/// Windows a named pipe of its own.
pub fn server_socket_in(data_dir: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        windows::server_pipe(data_dir)
    }
    #[cfg(not(windows))]
    {
        data_dir.join("server.sock")
    }
}

/// Servers for other machines that a published app downloaded from its release, in a folder
/// per release.
pub fn remote_servers_dir() -> PathBuf {
    data_dir().join("remote-servers")
}

/// The running server's process id.
pub fn server_pid_file() -> PathBuf {
    data_dir().join("server.pid")
}

/// The server's log, when it was started in the background.
pub fn server_log_file() -> PathBuf {
    data_dir().join("logs").join("server.log")
}

/// The app's hangs, while `AGENTZ_HANG_MONITOR` has it watch for them.
pub fn hang_log_file() -> PathBuf {
    data_dir().join("logs").join("hangs.jsonl")
}

/// The app's last input-latency report (`dev: dump input latency histogram`).
pub fn input_latency_report_file() -> PathBuf {
    data_dir().join("logs").join("input-latency.txt")
}
