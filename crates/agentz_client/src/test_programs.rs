//! Stand-in programs for tests, written so that running them can't fail as "busy".

use std::path::Path;

/// Writes an executable stand-in through a short-lived `sh`, so this process never holds it
/// open for writing. On Linux, a test on another thread forking meanwhile would inherit that
/// handle, and running the program then fails with "Text file busy" until the fork execs: the
/// fake `ssh` sometimes never ran.
#[allow(
    clippy::disallowed_methods,
    reason = "a test writing its stand-in, waiting on a `sh` that only copies its input"
)]
pub(crate) fn write_program(path: &Path, contents: &str) {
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
