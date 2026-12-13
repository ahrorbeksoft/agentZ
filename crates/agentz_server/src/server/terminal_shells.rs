//! The shell new terminals start (`Request::TerminalShells`, `Request::SetTerminalShell`;
//! Settings › General › Shell, `design/windows` decision 10 A): the shells found on this
//! machine, and the one chosen, kept in `terminal-shell.json`. Only Windows finds any: Macs
//! and Linux follow the login shell. Commands (agent CLIs in terminals, agents' own) keep
//! the default rule, since they're Windows programs whatever shell the user types in.

use std::path::{Path, PathBuf};

use agentz_protocol::terminal::{TerminalShell, TerminalShells};
use anyhow::{Result, bail};

use super::Server;
use crate::agent_settings::{read_json, write_json};

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("terminal-shell.json")
}

pub(crate) fn load(data_dir: &Path) -> Result<Option<TerminalShell>> {
    Ok(read_json::<Option<TerminalShell>>(&path(data_dir))?.flatten())
}

impl Server {
    pub(super) fn terminal_shells(&self) -> TerminalShells {
        TerminalShells {
            found: found(),
            chosen: self.chosen_shell.clone(),
        }
    }

    /// Only a shell found here can be chosen, so a client can't have terminals start any
    /// program it names.
    pub(super) fn set_terminal_shell(
        &mut self,
        shell: Option<TerminalShell>,
    ) -> Result<TerminalShells> {
        let found = found();
        let shell = match shell {
            None => None,
            Some(shell) => match found.iter().find(|candidate| candidate.path == shell.path) {
                Some(candidate) => Some(candidate.clone()),
                None => bail!(
                    "{} isn't a shell found on this machine",
                    shell.path.display()
                ),
            },
        };
        write_json(&path(&self.data_dir), &shell)?;
        self.chosen_shell = shell;
        Ok(TerminalShells {
            found,
            chosen: self.chosen_shell.clone(),
        })
    }

    /// The chosen shell, while it's still installed.
    pub(super) fn chosen_terminal_shell(&self) -> Option<&TerminalShell> {
        self.chosen_shell
            .as_ref()
            .filter(|shell| shell.path.is_file())
    }
}

#[cfg(not(windows))]
fn found() -> Vec<TerminalShell> {
    Vec::new()
}

/// PowerShell 7, Windows PowerShell, Command Prompt, Git Bash and WSL, those that are here,
/// in that order.
#[cfg(windows)]
fn found() -> Vec<TerminalShell> {
    let environment = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let system_root = environment("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let shell = |label: &str, path: PathBuf, args: &[&str]| TerminalShell {
        label: label.to_string(),
        path,
        args: args.iter().map(|arg| arg.to_string()).collect(),
    };
    let mut shells = Vec::new();
    // The same lookup the default uses, which names Windows PowerShell when there's no 7.
    if let Some(pwsh) = gpui_util::get_powershell().map(PathBuf::from)
        && pwsh
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("pwsh.exe"))
    {
        shells.push(shell("PowerShell 7", pwsh, &[]));
    }
    let windows_powershell = system_root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    if windows_powershell.is_file() {
        shells.push(shell("Windows PowerShell", windows_powershell, &[]));
    }
    let command_prompt = environment("ComSpec")
        .filter(|path| path.is_file())
        .unwrap_or_else(|| system_root.join(r"System32\cmd.exe"));
    if command_prompt.is_file() {
        shells.push(shell("Command Prompt", command_prompt, &[]));
    }
    if let Some(bash) = git_bash() {
        // As Windows Terminal starts it, so its profile sets up `PATH`.
        shells.push(shell("Git Bash", bash, &["-i", "-l"]));
    }
    let wsl = system_root.join(r"System32\wsl.exe");
    if wsl.is_file() && has_wsl_distribution() {
        shells.push(shell("WSL", wsl, &[]));
    }
    shells
}

/// Git for Windows' `bin\bash.exe`, which sets up its environment, as opposed to
/// `System32\bash.exe`, WSL's, which a `bash` on `PATH` often is.
#[cfg(windows)]
fn git_bash() -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|root| PathBuf::from(root).join("Git"))
        .collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join(r"Programs\Git"));
    }
    // `<root>\cmd\git.exe`, `<root>\bin\git.exe` or `<root>\mingw64\bin\git.exe`.
    if let Ok(git) = which::which_global("git.exe") {
        roots.extend(
            git.ancestors()
                .skip(2)
                .take(2)
                .map(Path::to_path_buf)
                .collect::<Vec<_>>(),
        );
    }
    roots
        .into_iter()
        .map(|root| root.join(r"bin\bash.exe"))
        .find(|bash| bash.is_file())
}

/// `wsl.exe` is there on most machines; a distribution to run is only once one's installed,
/// which WSL records under `Lxss`.
#[cfg(windows)]
fn has_wsl_distribution() -> bool {
    let Ok(key) =
        windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Lxss")
    else {
        return false;
    };
    key.keys().is_ok_and(|mut keys| keys.next().is_some())
}

#[cfg(test)]
mod tests {
    use agentz_protocol::terminal::TerminalShell;

    #[test]
    fn a_chosen_shell_survives_a_restart() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        assert_eq!(super::load(directory.path()).expect("reads"), None);
        let shell = TerminalShell {
            label: "Git Bash".into(),
            path: r"C:\Program Files\Git\bin\bash.exe".into(),
            args: vec!["-i".into(), "-l".into()],
        };
        crate::agent_settings::write_json(&super::path(directory.path()), &Some(shell.clone()))
            .expect("writes");
        assert_eq!(super::load(directory.path()).expect("reads"), Some(shell));
    }
}
