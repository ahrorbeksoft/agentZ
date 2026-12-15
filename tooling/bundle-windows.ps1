# Builds target\bundle\agentZ-windows-<arch>-setup.exe, agentZ's per-user Windows setup (round
# topic 4 A in design\windows\), after Zed's script/bundle-windows.ps1: the app with its server
# beside it, put together by Inno Setup 6 from crates\app\resources\windows\agentZ.iss.
# site\install.ps1 and the app's own update run it silently.
#
#   tooling\bundle-windows.ps1 [-Target x86_64-pc-windows-msvc] [-Profile release-fast]
#
# The server is the release build in target\remote-servers that
# tooling/build-remote-servers.sh makes, built here when it's missing. -Profile builds both the
# app and the server with that profile instead (the server always, beside the app in
# target\<target>\<profile>): `release-fast` rebuilds in minutes where `release`'s single
# codegen unit and `release-server`'s fat LTO take a quarter of an hour each, for trying a
# setup on a Windows machine. release.yml keeps the default. Both link the C runtime
# in, as Zed's Windows builds do, so they run where the Visual C++ runtime isn't installed.
# Needs Inno Setup 6 (`winget install JRSoftware.InnoSetup`). AGENTZ_RELEASE_TAG, as
# release.yml sets it, makes a published app, one that updates itself. With AGENTZ_PREBUILT set,
# it builds nothing and puts together the app and server release.yml built in jobs of their own.
param(
    [string]$Target = "x86_64-pc-windows-msvc",
    # Empty for the published profiles: `release` for the app, `release-server` for the server.
    [string]$Profile = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Invoke-Native {
    param([string]$Program, [string[]]$Arguments)
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Program $($Arguments -join ' ') failed with exit code $LASTEXITCODE"
    }
}

function Find-InnoSetup {
    $command = Get-Command iscc.exe -ErrorAction SilentlyContinue
    if ($null -ne $command) {
        return $command.Source
    }
    $candidates = @(
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe")
    )
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            return $candidate
        }
    }
    throw "Inno Setup 6 isn't installed; install it with: winget install JRSoftware.InnoSetup"
}

$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root
$arch = ($Target -split "-")[0]
# The workspace's version, as release.yml checks the tag against it.
$inWorkspacePackage = $false
$version = $null
foreach ($line in Get-Content Cargo.toml) {
    if ($line -match '^\[') {
        $inWorkspacePackage = $line -eq "[workspace.package]"
    } elseif ($inWorkspacePackage -and $line -match '^version = "(.*)"$') {
        $version = $Matches[1]
        break
    }
}
if (-not $version) {
    throw "Cargo.toml has no [workspace.package] version"
}
$innoSetup = Find-InnoSetup
$appProfile = if ($Profile) { $Profile } else { "release" }
# Cargo reads a profile's settings from CARGO_PROFILE_<NAME>_..., its name in capitals with
# underscores for dashes.
$stripVariable = "CARGO_PROFILE_$($appProfile.ToUpperInvariant().Replace('-', '_'))_STRIP"

$previousRustFlags = $env:RUSTFLAGS
$env:RUSTFLAGS = "-C target-feature=+crt-static"
try {
    # Without symbols, as bundle-linux.sh builds it; rebuild the same commit with
    # CARGO_PROFILE_RELEASE_DEBUG=limited and CARGO_PROFILE_RELEASE_STRIP=none to read a panic's
    # backtrace.
    Set-Item -Path "Env:\$stripVariable" -Value "symbols"
    # AGENTZ_PREBUILT: the app and server are built already (release.yml builds them in jobs of
    # their own, in parallel), so this only puts them together.
    if (-not $env:AGENTZ_PREBUILT) {
        Invoke-Native cargo @("build", "--profile", $appProfile, "-p", "app", "--bin", "agentz",
            "--target", $Target)
    }
    $server = "target\remote-servers\agentz-server-$Target"
    if ($env:AGENTZ_PREBUILT) {
        if (-not (Test-Path -LiteralPath $server)) {
            throw "AGENTZ_PREBUILT is set, but $server isn't there"
        }
    } elseif ($Profile) {
        Invoke-Native cargo @("build", "--profile", $Profile, "-p", "agentz_server",
            "--bin", "agentz-server", "--target", $Target)
        $server = "target\$Target\$Profile\agentz-server.exe"
    } elseif (-not (Test-Path -LiteralPath $server)) {
        Invoke-Native cargo @("build", "--profile", "release-server", "-p", "agentz_server",
            "--bin", "agentz-server", "--target", $Target)
        New-Item -ItemType Directory -Force -Path "target\remote-servers" | Out-Null
        Copy-Item -LiteralPath "target\$Target\release-server\agentz-server.exe" -Destination $server
    }
} finally {
    $env:RUSTFLAGS = $previousRustFlags
    Remove-Item -Path "Env:\$stripVariable" -ErrorAction SilentlyContinue
}

$stage = Join-Path $root "target\bundle\windows"
$output = Join-Path $root "target\bundle"
if (Test-Path -LiteralPath $stage) {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $stage | Out-Null
Copy-Item -LiteralPath "target\$Target\$appProfile\agentz.exe" -Destination (Join-Path $stage "agentz.exe")
Copy-Item -LiteralPath $server -Destination (Join-Path $stage "agentz-server.exe")
Copy-Item -LiteralPath "crates\app\resources\windows\agentZ.ico" -Destination (Join-Path $stage "agentZ.ico")

Invoke-Native $innoSetup @(
    "/Q",
    "/DVersion=$version",
    "/DArch=$arch",
    "/DSourceDir=$stage",
    "/DOutputDir=$output",
    (Join-Path $root "crates\app\resources\windows\agentZ.iss")
)
$setup = Join-Path $output "agentZ-windows-$arch-setup.exe"
if (-not (Test-Path -LiteralPath $setup)) {
    throw "Inno Setup didn't make $setup"
}
Write-Output $setup
