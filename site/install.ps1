# Installs the agentZ app on Windows from its GitHub releases, or with --server only its server,
# for a machine with no app: the Windows counterpart of install.sh (round topic 4 A in
# design/windows/). Nothing needs admin rights.
#
#   irm https://ahrorbeksoft.github.io/agentZ/install.ps1 | iex
#   & ([scriptblock]::Create((irm https://ahrorbeksoft.github.io/agentZ/install.ps1))) --server
#
# Run it again to update. AGENTZ_VERSION=0.6.0 installs that release instead of the latest one.
#
# The app is the release's setup (agentZ-windows-<arch>-setup.exe), run silently: it goes in
# %LOCALAPPDATA%\Programs\agentZ, where it updates itself, or AGENTZ_APP_DIR. A running app and
# server go on from their old files; the app restarts its server into the new one.
#
# The server alone goes in ~\.agentz\server\agentz-server.exe, where the app's SSH upload puts
# it, with that folder on your PATH, as herdr's install.ps1 puts its own. A server running there
# then restarts into the new binary (`agentz-server update`), continuing its turns.
#
# Releases are read from GitHub's site, as install.sh reads them (its API allows 60 requests an
# hour), or from AGENTZ_RELEASES_URL as agentz-server reads them.

function Install-AgentZ {
    param([string[]]$Arguments)

    Set-StrictMode -Version Latest
    $ErrorActionPreference = "Stop"
    # Invoke-WebRequest is many times slower while it draws its progress.
    $ProgressPreference = "SilentlyContinue"

    function Fail([string]$Message) {
        throw "agentZ: $Message"
    }

    $serverOnly = $false
    foreach ($argument in $Arguments) {
        switch ($argument) {
            { $_ -in @("--server", "-server", "-Server") } { $serverOnly = $true }
            default { Fail "unknown option $argument (--server installs only the server)" }
        }
    }

    $arch = switch ($env:PROCESSOR_ARCHITECTURE) {
        "AMD64" { "x86_64" }
        "ARM64" { "aarch64" }
        default { Fail "$($env:PROCESSOR_ARCHITECTURE) processors aren't supported" }
    }

    $releases = if ($env:AGENTZ_RELEASES_URL) {
        $env:AGENTZ_RELEASES_URL.TrimEnd("/")
    } else {
        "https://github.com/ahrorbeksoft/agentZ"
    }
    if ($env:AGENTZ_VERSION) {
        $version = $env:AGENTZ_VERSION.TrimStart("v")
    } else {
        # releases/latest redirects to the newest release's tag.
        $url = "$releases/releases/latest"
        try {
            $response = Invoke-WebRequest -Uri $url -Method Head -UseBasicParsing
        } catch {
            Fail "couldn't reach $url ($($_.Exception.Message))"
        }
        # Windows PowerShell names where it ended in ResponseUri, PowerShell 7 in RequestMessage.
        $base = $response.BaseResponse
        $latest = if ($base.PSObject.Properties["ResponseUri"]) {
            [string]$base.ResponseUri
        } else {
            [string]$base.RequestMessage.RequestUri
        }
        if ($latest -notmatch '/releases/tag/v([^/]+)/?$') {
            Fail "there are no releases yet"
        }
        $version = $Matches[1]
    }
    if ($version -notmatch '^[0-9A-Za-z.+-]+$') {
        Fail "`"$version`" isn't a version"
    }

    $temporary = Join-Path ([IO.Path]::GetTempPath()) ("agentz-install-" + [Guid]::NewGuid())
    New-Item -ItemType Directory -Path $temporary | Out-Null
    try {
        function Save-Asset([string]$Name) {
            $assetUrl = "$releases/releases/download/v$version/$Name"
            $path = Join-Path $temporary $Name
            try {
                Invoke-WebRequest -Uri $assetUrl -OutFile $path -UseBasicParsing
            } catch {
                Fail "couldn't download $assetUrl ($($_.Exception.Message))"
            }
            return $path
        }

        $checksums = Get-Content -LiteralPath (Save-Asset "SHA256SUMS")
        # The release's SHA-256 of an asset, as sha256sum lists it.
        function Get-Checksum([string]$Name) {
            foreach ($line in $checksums) {
                $parts = $line -split '\s+', 2
                if ($parts.Count -eq 2 -and $parts[1].TrimStart("*") -eq $Name) {
                    return $parts[0]
                }
            }
            return $null
        }

        # Downloads an asset and checks it against the release's SHA256SUMS.
        function Save-CheckedAsset([string]$Name) {
            $expected = Get-Checksum $Name
            if (-not $expected) {
                Fail "the release has no checksum for $Name"
            }
            $path = Save-Asset $Name
            $actual = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
            if ($actual -ne $expected) {
                Fail "$Name arrived damaged (its checksum doesn't match)"
            }
            return $path
        }

        if ($serverOnly) {
            Install-Server
        } else {
            Install-App
        }
    } finally {
        Remove-Item -LiteralPath $temporary -Recurse -Force -ErrorAction SilentlyContinue
    }
}

# The release's setup, run as the app's own update runs it: no questions, no windows.
function Install-App {
    $asset = "agentZ-windows-$arch-setup.exe"
    if (-not (Get-Checksum $asset)) {
        Fail "agentZ $version has no app for $arch Windows"
    }
    Write-Host "Downloading agentZ $version for Windows..."
    $setup = Save-CheckedAsset $asset
    $setupArguments = @("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CURRENTUSER")
    if ($env:AGENTZ_APP_DIR) {
        $setupArguments += "/DIR=`"$($env:AGENTZ_APP_DIR)`""
    }
    $process = Start-Process -FilePath $setup -ArgumentList $setupArguments -Wait -PassThru
    if ($process.ExitCode -ne 0) {
        Fail "the setup failed (exit code $($process.ExitCode))"
    }
    # Where the setup put it: its own record, as Settings > Apps reads it.
    $uninstall = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{AFC02152-2CE2-4AC4-802A-8A5E9C83D1E4}_is1"
    $directory = (Get-ItemProperty -LiteralPath $uninstall -ErrorAction SilentlyContinue).InstallLocation
    if (-not $directory) {
        $directory = Join-Path $env:LOCALAPPDATA "Programs\agentZ"
    }
    $directory = $directory.TrimEnd("\")
    Write-Host "Installed agentZ $version in $directory"
    Write-Host "Open it from the Start menu, or run: & `"$directory\agentz.exe`""
    Write-Host "If agentZ was running, quit and reopen it to use the new version."
}

# The server alone, at the app's SSH upload path with its SHA-256 beside it as the upload
# records it, so the app sees the same file.
function Install-Server {
    $asset = "agentz-server-$arch-pc-windows-msvc.gz"
    if (-not (Get-Checksum $asset)) {
        Fail "agentZ $version has no server for $arch Windows"
    }
    Write-Host "Downloading the agentZ server $version..."
    $compressed = Save-CheckedAsset $asset

    $serverDirectory = Join-Path $env:USERPROFILE ".agentz\server"
    New-Item -ItemType Directory -Force -Path $serverDirectory | Out-Null
    $server = Join-Path $serverDirectory "agentz-server.exe"
    $staged = Join-Path $serverDirectory ".agentz-server.new"
    try {
        $source = [IO.File]::OpenRead($compressed)
        try {
            $gzip = New-Object IO.Compression.GZipStream($source, [IO.Compression.CompressionMode]::Decompress)
            $output = [IO.File]::Create($staged)
            try {
                $gzip.CopyTo($output)
            } finally {
                $output.Dispose()
                $gzip.Dispose()
            }
        } finally {
            $source.Dispose()
        }
    } catch {
        Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
        Fail "$asset arrived damaged ($($_.Exception.Message))"
    }
    $hash = (Get-FileHash -LiteralPath $staged -Algorithm SHA256).Hash.ToLowerInvariant()

    # Windows can't overwrite a running .exe, only rename it: the one there goes aside to
    # .agentz-server.exe.previous, which the next server to start deletes.
    if (Test-Path -LiteralPath $server) {
        $previous = Join-Path $serverDirectory ".agentz-server.exe.previous"
        try {
            if (Test-Path -LiteralPath $previous) {
                Remove-Item -LiteralPath $previous -Force
            }
            Move-Item -LiteralPath $server -Destination $previous
        } catch {
            Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
            Fail "couldn't set $server aside ($($_.Exception.Message)); an older server may still run from $previous"
        }
    }
    try {
        Move-Item -LiteralPath $staged -Destination $server
    } catch {
        Fail "couldn't put the server in $serverDirectory ($($_.Exception.Message))"
    }
    [IO.File]::WriteAllText((Join-Path $serverDirectory "agentz-server.sha256"), "$hash`n")
    Write-Host "Installed the agentZ server $version in $server"

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $onPath = @(($userPath -split ";") | Where-Object { $_.TrimEnd("\") -ieq $serverDirectory })
    if ($onPath.Count -eq 0) {
        $newPath = if ($userPath) { "$($userPath.TrimEnd(';'));$serverDirectory" } else { $serverDirectory }
        [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
        $env:Path = "$($env:Path.TrimEnd(';'));$serverDirectory"
        Write-Host "Added $serverDirectory to your PATH; terminals opened from now on find agentz-server."
    }

    # A running server restarts into the new binary; when that would stop turns or terminals,
    # it keeps running and `update` says how to finish.
    Write-Host ""
    & $server update
    if ($LASTEXITCODE -ne 0) {
        Fail "the running server wasn't updated (see above)"
    }
    Write-Host ""
    Write-Host "Next:"
    Write-Host "    agentz-server service install   # start the server as you log in"
    Write-Host "    agentz-server status            # see whether it runs and what runs in it"
}

Install-AgentZ -Arguments $args
