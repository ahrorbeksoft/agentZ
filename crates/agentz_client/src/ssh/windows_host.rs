//! A Windows machine over SSH (`design/windows` decision 15 A, after herdr's
//! `remote/attach.rs`). Windows' sshd hands the command to the account's shell, which may be
//! cmd, PowerShell or Git Bash, so every command is Windows PowerShell given its script as
//! `-EncodedCommand`, which each of them runs as it is. The machine is found to be Windows
//! when `uname` fails or names MSYS, MinGW or Cygwin; the server is uploaded to
//! `~\.agentz\server\agentz-server.exe` through ssh's input as on other machines, the binary
//! there renamed aside first, since Windows can't replace a running `.exe`, and `proxy` is
//! started so that it reads and writes ssh's own pipes.

use std::collections::HashMap;
use std::sync::LazyLock;

use anyhow::{Result, bail};
use base64::Engine as _;

use super::{OUTPUT_READY_MARKER, RemoteArch, RemoteOs, RemotePlatform};

/// Which machines are Windows, by target, as found by the first command sent to each.
static WINDOWS_TARGETS: LazyLock<parking_lot::Mutex<HashMap<String, bool>>> =
    LazyLock::new(Default::default);

pub(super) fn known(target: &str) -> Option<bool> {
    WINDOWS_TARGETS.lock().get(target).copied()
}

pub(super) fn remember(target: &str, is_windows: bool) {
    WINDOWS_TARGETS
        .lock()
        .insert(target.to_string(), is_windows);
}

/// What `uname -s` says in Git Bash, MSYS2 or Cygwin on Windows: a Windows machine, whose
/// server is a Windows program.
pub(super) fn looks_like_windows_uname(os: &str) -> bool {
    let os = os.trim().to_ascii_uppercase();
    ["MINGW", "MSYS", "CYGWIN"]
        .iter()
        .any(|prefix| os.starts_with(prefix))
}

/// The command that runs `script` in Windows PowerShell, after the marker, whatever the shell
/// sshd starts. Progress records would arrive on stderr as CLIXML, so they're off.
pub(super) fn command(script: &str) -> String {
    let script = format!(
        "[Console]::Out.WriteLine(); [Console]::Out.WriteLine('{OUTPUT_READY_MARKER}'); \
         [Console]::Out.Flush(); $ProgressPreference = 'SilentlyContinue'; \
         $ErrorActionPreference = 'Stop'\n\
         try {{\n{script}\n}} catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}"
    );
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = base64::engine::general_purpose::STANDARD.encode(utf16);
    format!("powershell.exe -NoLogo -NoProfile -NonInteractive -EncodedCommand {encoded}")
}

/// Quotes a word for PowerShell: single quotes, with those inside doubled.
pub(super) fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// Sets `$dir` and `$exe` to the install folder and the server in it.
const INSTALL_PATHS: &str = "$dir = Join-Path $env:USERPROFILE '.agentz\\server'\n\
     $exe = Join-Path $dir 'agentz-server.exe'";

/// Prints `Windows`, the architecture, and the installed server's hash and size, each on a
/// line (empty when there's none), as the Unix probe prints `uname`'s and theirs.
pub(super) fn probe_script() -> String {
    format!(
        "{INSTALL_PATHS}\n\
         $arch = if ($env:PROCESSOR_ARCHITEW6432) {{ $env:PROCESSOR_ARCHITEW6432 }} \
         else {{ $env:PROCESSOR_ARCHITECTURE }}\n\
         $hash = ''\n\
         $sums = Join-Path $dir 'agentz-server.sha256'\n\
         if (Test-Path -LiteralPath $sums) {{ $hash = [string](Get-Content -LiteralPath $sums \
         -TotalCount 1) }}\n\
         $size = ''\n\
         if (Test-Path -LiteralPath $exe) {{ $size = [string](Get-Item -LiteralPath $exe).Length }}\n\
         [Console]::Out.WriteLine('Windows')\n\
         [Console]::Out.WriteLine($arch)\n\
         [Console]::Out.WriteLine($hash.Trim())\n\
         [Console]::Out.WriteLine($size)"
    )
}

/// The platform of a machine whose probe printed `Windows` and `arch`.
pub(super) fn platform(arch: &str) -> Result<RemotePlatform> {
    let arch = match arch.trim().to_ascii_uppercase().as_str() {
        "AMD64" | "X86_64" => RemoteArch::X86_64,
        "ARM64" => RemoteArch::Aarch64,
        other => bail!("unsupported remote platform: Windows {other}"),
    };
    Ok(RemotePlatform {
        os: RemoteOs::Windows,
        arch,
    })
}

/// Takes `size` bytes from ssh's input into a temporary file, checks them against `hash`, and
/// renames them in as `agentz-server.exe`, the binary there moved aside to
/// `.agentz-server.exe.previous` (as `previous_binary` does), which the next server to start
/// deletes. A copy aside still in use (the server running from it) can't be replaced; the
/// binary in place is then one nothing runs from, and is deleted instead. The input is read as
/// a file from its handle: `[Console]::OpenStandardInput()` stopped after about 130 KB under
/// Windows' sshd and never saw the end, whichever client sent it.
pub(super) fn install_script(size: usize, hash: &str) -> String {
    let hash = quote(hash);
    format!(
        "{INSTALL_PATHS}\n\
         [IO.Directory]::CreateDirectory($dir) | Out-Null\n\
         $tmp = Join-Path $dir ('agentz-server.tmp.' + $PID)\n\
         $size = {size}\n\
         $left = $size\n\
         Add-Type -Namespace AgentZ -Name Input -MemberDefinition \
         '[DllImport(\"kernel32.dll\")] public static extern IntPtr GetStdHandle(int which);'\n\
         $handle = New-Object Microsoft.Win32.SafeHandles.SafeFileHandle([AgentZ.Input]::GetStdHandle(-10), $false)\n\
         $in = New-Object IO.FileStream($handle, [IO.FileAccess]::Read, 65536, $false)\n\
         $file = [IO.File]::Create($tmp)\n\
         try {{\n\
           $buffer = New-Object byte[] 65536\n\
           while ($left -gt 0) {{\n\
             $read = $in.Read($buffer, 0, [Math]::Min($buffer.Length, $left))\n\
             if ($read -le 0) {{ break }}\n\
             $file.Write($buffer, 0, $read)\n\
             $left -= $read\n\
           }}\n\
         }} finally {{ $file.Close() }}\n\
         if ($left -ne 0) {{\n\
           Remove-Item -LiteralPath $tmp -Force\n\
           throw ('the upload was cut short (' + ($size - $left) + ' of ' + $size + ' bytes)')\n\
         }}\n\
         $sum = (Get-FileHash -Algorithm SHA256 -LiteralPath $tmp).Hash.ToLowerInvariant()\n\
         if ($sum -ne {hash}) {{\n\
           Remove-Item -LiteralPath $tmp -Force\n\
           throw 'the upload arrived damaged'\n\
         }}\n\
         if (Test-Path -LiteralPath $exe) {{\n\
           $previous = Join-Path $dir '.agentz-server.exe.previous'\n\
           Remove-Item -LiteralPath $previous -Force -ErrorAction SilentlyContinue\n\
           try {{ Move-Item -LiteralPath $exe -Destination $previous -Force }}\n\
           catch {{ Remove-Item -LiteralPath $exe -Force }}\n\
         }}\n\
         Move-Item -LiteralPath $tmp -Destination $exe\n\
         [IO.File]::WriteAllText((Join-Path $dir 'agentz-server.sha256'), {hash} + \"`n\")"
    )
}

/// Runs the installed server with `arguments`, its output and exit code passed on.
pub(super) fn server_script(arguments: &[&str]) -> String {
    let arguments: Vec<String> = arguments.iter().map(|argument| quote(argument)).collect();
    // Windows PowerShell turns a program's stderr into errors, which would stop the script.
    format!(
        "{INSTALL_PATHS}\n$ErrorActionPreference = 'Continue'\n& $exe {}\nexit $LASTEXITCODE",
        arguments.join(" ")
    )
}

/// Starts `agentz-server proxy` with ssh's own input and output, which `Start-Process`
/// hands it as they are: PowerShell reading a program's output itself would take it as
/// lines of text. Waiting on the process, not `-Wait`, which would wait for the server
/// `proxy` starts too.
pub(super) fn proxy_script() -> String {
    format!(
        "{INSTALL_PATHS}\n\
         $process = Start-Process -FilePath $exe -ArgumentList 'proxy' -NoNewWindow -PassThru\n\
         $null = $process.Handle\n\
         $process.WaitForExit()\n\
         exit $process.ExitCode"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_architecture() {
        assert_eq!(
            platform("AMD64").expect("x64").rust_target(),
            "x86_64-pc-windows-msvc"
        );
        assert_eq!(
            platform("ARM64\r").expect("arm64").rust_target(),
            "aarch64-pc-windows-msvc"
        );
        assert!(platform("x86").is_err());
    }

    #[test]
    fn knows_windows_from_msys_uname() {
        assert!(looks_like_windows_uname("MINGW64_NT-10.0-20348\n"));
        assert!(looks_like_windows_uname("MSYS_NT-10.0"));
        assert!(looks_like_windows_uname("CYGWIN_NT-10.0"));
        assert!(!looks_like_windows_uname("Linux"));
    }

    #[test]
    fn the_command_carries_the_script_encoded() {
        let command = command("[Console]::Out.WriteLine('it''s')");
        let encoded = command
            .strip_prefix("powershell.exe -NoLogo -NoProfile -NonInteractive -EncodedCommand ")
            .expect("runs Windows PowerShell");
        assert!(
            encoded
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "+/=".contains(character)),
            "nothing any shell would read: {encoded}"
        );
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .expect("base64");
        let units: Vec<u16> = bytes
            .chunks(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let script = String::from_utf16(&units).expect("UTF-16");
        assert!(script.contains(OUTPUT_READY_MARKER));
        assert!(script.contains("WriteLine('it''s')"));
        assert_eq!(quote("it's"), "'it''s'");
    }
}
