//! Starting the server where it outlives an SSH session on Windows (`design/windows` decision
//! 15 A). Windows' sshd runs each session in a job object that ends every process in it when
//! the session ends, so a server `proxy` or `start` started there would stop with the
//! connection. As herdr does (`launch_server_daemon_with_wmi`), `agentz-server start` is
//! started through WMI's `Win32_Process.Create` instead, which makes the process outside the
//! job, with this process's environment, and then starts the server as it would anywhere.
//! Windows PowerShell's CIM commands make the call, so no WMI client is linked in.

use std::path::Path;

use anyhow::{Context as _, Result, bail};

/// Whether this process is in a job that ends its processes when it closes, as sshd's does.
pub fn job_kills_on_close() -> bool {
    use windows_sys::Win32::System::JobObjects::{
        IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, QueryInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut in_job = 0;
    // SAFETY: the pseudo handle needs no closing, and `in_job` is writable.
    if unsafe { IsProcessInJob(GetCurrentProcess(), std::ptr::null_mut(), &mut in_job) } == 0
        || in_job == 0
    {
        return false;
    }
    // SAFETY: zeroed is a valid value of this plain C struct.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a null job is this process's own; `limits` is writable and its size is given.
    let queried = unsafe {
        QueryInformationJobObject(
            std::ptr::null_mut(),
            JobObjectExtendedLimitInformation,
            (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            std::ptr::null_mut(),
        )
    };
    // A job it can't read is taken to end it, which is what sshd's does.
    queried == 0
        || limits.BasicLimitInformation.LimitFlags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE != 0
}

/// Runs `executable start` outside this process's job through WMI, with this process's
/// environment, and returns the new process's id. The environment goes through a file in the
/// data directory, which can hold more than a command line.
#[allow(
    clippy::disallowed_methods,
    reason = "runs before any async runtime, so there's nothing to block"
)]
pub fn start_server(executable: &Path, data_dir: &Path) -> Result<u32> {
    std::fs::create_dir_all(data_dir)
        .with_context(|| format!("creating {}", data_dir.display()))?;
    let environment_file = data_dir.join(format!("start-environment.{}", std::process::id()));
    let mut environment: Vec<(String, String)> = std::env::vars()
        // A value over several lines can't be one line of the file; nothing agentZ needs is.
        .filter(|(key, value)| !key.contains('\n') && !value.contains('\n'))
        .collect();
    // In the order Windows keeps an environment block in, as herdr gives it.
    environment.sort_by_key(|(key, _)| key.to_uppercase());
    let environment: String = environment
        .into_iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect();
    std::fs::write(&environment_file, environment)
        .with_context(|| format!("writing {}", environment_file.display()))?;
    let command_line = format!("\"{}\" start", executable.display());
    // `Win32_ProcessStartup` takes only some of `CreateProcess`'s flags: with
    // `CREATE_NO_WINDOW`, `Create` fails with 21, an invalid parameter. Detached, as herdr
    // starts its server, the server has no console, and `start` makes it one of its own.
    use windows_sys::Win32::System::Threading::DETACHED_PROCESS;
    let script = format!(
        "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'\n\
         $environment = [string[]][IO.File]::ReadAllLines({environment_file})\n\
         $startup = New-CimInstance -ClassName Win32_ProcessStartup -ClientOnly -Property @{{\
         CreateFlags = [uint32]{DETACHED_PROCESS}; ShowWindow = [uint16]0; \
         EnvironmentVariables = $environment }}\n\
         $result = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{{\
         CommandLine = {command_line}; CurrentDirectory = {directory}; \
         ProcessStartupInformation = $startup }}\n\
         if ($result.ReturnValue -ne 0) {{ \
         [Console]::Error.WriteLine('Win32_Process.Create returned ' + $result.ReturnValue); \
         exit 1 }}\n\
         [Console]::Out.WriteLine($result.ProcessId)",
        environment_file = quote(&environment_file.to_string_lossy()),
        command_line = quote(&command_line),
        directory = quote(&data_dir.to_string_lossy()),
    );
    let encoded: Vec<u16> = script.encode_utf16().collect();
    let encoded: Vec<u8> = encoded.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let mut command = std::process::Command::new("powershell.exe");
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
        ])
        .arg(base64_encode(&encoded))
        .stdin(std::process::Stdio::null());
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let output = command.output();
    if let Err(error) = std::fs::remove_file(&environment_file)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        log::warn!("removing {}: {error}", environment_file.display());
    }
    let output = output.context("running Windows PowerShell")?;
    if !output.status.success() {
        bail!(
            "starting the server outside the SSH session failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .context("Win32_Process.Create gave no process id")
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
