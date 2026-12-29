//! A data directory whose server ends with it, for the tests that run the real server.
//! Included by each test binary that needs it (`#[path]`), as tests share no crate.

#![allow(
    clippy::disallowed_methods,
    reason = "a test's end waits for its server's"
)]

use std::path::Path;

/// The server's binary on a data directory: never the server of the agent running the tests,
/// nor this machine's Tailscale.
pub fn server_command(data_dir: &Path, argument: &str) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_agentz-server"));
    command
        .arg(argument)
        .env("AGENTZ_DATA_DIR", data_dir)
        .env_remove("AGENTZ_SOCKET")
        .env(agentz_client::tailscale::TAILSCALE_ENV_VAR, "");
    command
}

/// Stops the directory's server as the test ends, however it does: one left running goes on
/// for good, beside every test after it.
pub struct ServerDir(tempfile::TempDir);

impl ServerDir {
    pub fn new() -> Self {
        let builder = tempfile::Builder::new().prefix("az").clone();
        // `server.sock`'s path must fit in `SUN_LEN`.
        #[cfg(unix)]
        let data_dir = builder.tempdir_in("/tmp");
        #[cfg(not(unix))]
        let data_dir = builder.tempdir();
        Self(data_dir.expect("temp dir"))
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for ServerDir {
    fn drop(&mut self) {
        let stopped = server_command(self.path(), "stop").status();
        // A second panic would hide why the test failed.
        if !std::thread::panicking() {
            assert!(stopped.expect("stop").success(), "the server didn't stop");
        }
    }
}
