#!/bin/sh
# Installs the agentZ app from its GitHub releases, on a Mac or a Linux desktop, or with
# --server only its server, for a machine with no app. A machine you reach from the app over
# SSH needs nothing installed: the app installs its server there.
#
#   curl -fsSL https://ahrorbeksoft.github.io/agentZ/install.sh | sh
#   curl -fsSL https://ahrorbeksoft.github.io/agentZ/install.sh | sh -s -- --server
#
# Run it again to update; a server that's running is then handed over to the new one with its
# terminals and agents (`agentz-server update`). AGENTZ_VERSION=0.1.0 installs that release
# instead of the latest one. On a Mac, AGENTZ_APP_DIR picks where the app goes (/Applications by
# default, or ~/Applications when /Applications isn't writable). On Linux, the app goes in
# ~/.local, when this runs in a desktop session or with AGENTZ_APP=1; without a desktop session
# it installs the server.
#
# The server goes in ~/.agentz/server/agentz-server, where the app's SSH upload puts it, linked
# from ~/.local/bin/agentz-server. On a Mac with agentZ.app, the link goes to the app's own
# server instead, and nothing is downloaded.
set -eu

repository=ahrorbeksoft/agentZ
releases="https://github.com/$repository/releases"

say() {
    printf '%s\n' "$*"
}

fail() {
    printf 'agentZ: %s\n' "$*" >&2
    exit 1
}

need() {
    command -v "$1" > /dev/null 2>&1 || fail "this needs $1"
}

download() {
    curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location --retry 3 \
        --output "$2" "$1" || fail "couldn't download $1"
}

sha256() {
    if command -v sha256sum > /dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif command -v shasum > /dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    else
        fail "this needs sha256sum or shasum"
    fi
}

# Checks a download against the release's SHA256SUMS.
verify() {
    expected=$(awk -v name="$2" '$2 == name || $2 == "*" name { print $1 }' "$temporary/SHA256SUMS")
    [ -n "$expected" ] || fail "the release has no checksum for $2"
    [ "$(sha256 "$1")" = "$expected" ] || fail "$2 arrived damaged (its checksum doesn't match)"
}

# Whether the release has the asset.
has_asset() {
    awk -v name="$1" '$2 == name || $2 == "*" name { found = 1 } END { exit !found }' \
        "$temporary/SHA256SUMS"
}

install_mac() {
    need ditto
    asset="agentZ-macos-$arch.dmg"
    if ! has_asset "$asset"; then
        # Releases up to 0.3.0 had one universal zip.
        asset=agentZ-macos.zip
        has_asset "$asset" || fail "agentZ $version has no app for $arch Macs"
    fi
    say "Downloading agentZ $version for macOS..."
    download "$base/$asset" "$temporary/$asset"
    verify "$temporary/$asset" "$asset"
    mkdir -p "$temporary/unpacked"
    case "$asset" in
        *.dmg)
            need hdiutil
            hdiutil attach -quiet -nobrowse -noautoopen -readonly \
                -mountpoint "$temporary/mount" "$temporary/$asset" || fail "couldn't open $asset"
            mounted="$temporary/mount"
            ditto "$mounted/agentZ.app" "$temporary/unpacked/agentZ.app" ||
                fail "$asset has no agentZ.app in it"
            hdiutil detach -quiet "$mounted" || true
            mounted=
            ;;
        *) ditto -x -k "$temporary/$asset" "$temporary/unpacked" ;;
    esac
    [ -d "$temporary/unpacked/agentZ.app" ] || fail "$asset has no agentZ.app in it"
    # curl doesn't quarantine what it downloads, but a zip carried over from a browser would be.
    xattr -dr com.apple.quarantine "$temporary/unpacked/agentZ.app" 2> /dev/null || true

    directory=${AGENTZ_APP_DIR:-}
    if [ -z "$directory" ]; then
        if [ -w /Applications ]; then
            directory=/Applications
        else
            directory="$HOME/Applications"
        fi
    fi
    mkdir -p "$directory"
    destination="$directory/agentZ.app"
    if [ -e "$destination" ]; then
        mv "$destination" "$temporary/previous.app" || fail "couldn't replace $destination"
    fi
    if ! mv "$temporary/unpacked/agentZ.app" "$destination"; then
        if [ -e "$temporary/previous.app" ]; then
            mv "$temporary/previous.app" "$destination"
        fi
        fail "couldn't put agentZ in $directory"
    fi

    say "Installed agentZ $version in $destination"
    say "Open it from $directory, or run: open \"$destination\""
    say "If agentZ was running, quit and reopen it to use the new version."
}

# The server alone, at the app's SSH upload path with the SHA-256 beside it as the upload
# records it, so the app sees the same file. Linked from ~/.local/bin, as t3code's and herdr's
# scripts link theirs.
install_server() {
    bin_directory="$HOME/.local/bin"
    link="$bin_directory/agentz-server"
    server_directory="$HOME/.agentz/server"
    app_directory=${AGENTZ_APP_DIR:-/Applications}
    app_server="$app_directory/agentZ.app/Contents/MacOS/agentz-server"
    if [ "$(uname -s)" = Darwin ] && [ -x "$app_server" ]; then
        # The app's own server, which macOS permissions are granted to; it updates with the app.
        # A link to its helper's (Contents/Helpers/agentz-server.app), which runs the server.
        target=$app_server
    else
        target="$server_directory/agentz-server"
    fi
    # Something else of that name is there: leave it to the user, as t3code does.
    if [ -e "$link" ] || [ -L "$link" ]; then
        case "$(readlink "$link" 2> /dev/null || true)" in
            "$server_directory/agentz-server" | */agentZ.app/Contents/MacOS/agentz-server | \
                */agentZ.app/Contents/Helpers/agentz-server.app/Contents/MacOS/agentz-server) ;;
            *) fail "$link is there and isn't agentZ's link; remove it and run this again" ;;
        esac
    fi

    if [ "$target" != "$app_server" ]; then
        case "$(uname -s)" in
            Darwin) rust_target="$arch-apple-darwin" ;;
            *) rust_target="$arch-unknown-linux-musl" ;;
        esac
        asset="agentz-server-$rust_target.gz"
        has_asset "$asset" || fail "agentZ $version has no server for $(uname -s) $arch"
        need gzip
        say "Downloading the agentZ server $version..."
        download "$base/$asset" "$temporary/$asset"
        verify "$temporary/$asset" "$asset"
        gzip -dc "$temporary/$asset" > "$temporary/agentz-server" || fail "$asset arrived damaged"
        hash=$(sha256 "$temporary/agentz-server")
        mkdir -p "$server_directory"
        # Renamed into place, so a server running from the old file keeps running.
        staged="$server_directory/agentz-server.tmp.$$"
        cp "$temporary/agentz-server" "$staged" || fail "couldn't write to $server_directory"
        chmod 755 "$staged"
        mv "$staged" "$target" || fail "couldn't put the server in $server_directory"
        printf '%s\n' "$hash" > "$server_directory/agentz-server.sha256"
        say "Installed the agentZ server $version in $target"
    else
        say "Using the server of $app_directory/agentZ.app, which updates with the app."
    fi
    mkdir -p "$bin_directory"
    ln -sfn "$target" "$link"
    say "Linked $link"
    case ":$PATH:" in
        *":$bin_directory:"*) ;;
        *)
            say ""
            say "$bin_directory isn't on your PATH. Add it with this line in your shell's profile:"
            say "    export PATH=\"\$HOME/.local/bin:\$PATH\""
            ;;
    esac

    # A running server hands its terminals and agents to the new binary; when something can't
    # be handed over, it keeps running and `update` says how to finish.
    if [ "$target" != "$app_server" ]; then
        say ""
        "$target" update || exit $?
    fi
    say ""
    say "Next:"
    say "    agentz-server service install   # start the server at boot and keep it running"
    say "    agentz-server status            # see whether it runs and what runs in it"
}

# The app, as Zed's install.sh puts Zed in ~/.local: agentz.app there, agentz in ~/.local/bin,
# and its desktop entry pointing at both.
install_linux_app() {
    asset="agentZ-linux-$arch.tar.xz"
    if ! has_asset "$asset"; then
        # Releases up to 0.3.0 were gzipped.
        asset="agentZ-linux-$arch.tar.gz"
        has_asset "$asset" || fail "agentZ $version has no app for $arch Linux"
    fi
    case "$asset" in
        *.xz) need xz ;;
    esac
    say "Downloading agentZ $version for Linux..."
    download "$base/$asset" "$temporary/$asset"
    verify "$temporary/$asset" "$asset"
    mkdir -p "$temporary/unpacked"
    tar -xf "$temporary/$asset" -C "$temporary/unpacked"
    [ -x "$temporary/unpacked/agentz.app/bin/agentz" ] || fail "$asset has no agentz.app in it"

    mkdir -p "$HOME/.local"
    destination="$HOME/.local/agentz.app"
    if [ -e "$destination" ]; then
        mv "$destination" "$temporary/previous.app" || fail "couldn't replace $destination"
    fi
    if ! mv "$temporary/unpacked/agentz.app" "$destination"; then
        if [ -e "$temporary/previous.app" ]; then
            mv "$temporary/previous.app" "$destination"
        fi
        fail "couldn't put agentZ in $HOME/.local"
    fi

    if command -v ldd > /dev/null 2>&1; then
        missing=$(ldd "$destination/bin/agentz" 2> /dev/null | sed -n 's/^[[:space:]]*\(.*\) => not found$/\1/p')
        if [ -n "$missing" ]; then
            say "Your system is missing libraries that agentZ needs:"
            say "$missing" | sed 's/^/    /'
            say "Install them with your package manager, or agentZ won't start."
        fi
    fi

    bin_directory="$HOME/.local/bin"
    applications="$HOME/.local/share/applications"
    mkdir -p "$bin_directory" "$applications"
    ln -sf "$destination/bin/agentz" "$bin_directory/agentz"
    app_id=dev.agentz.agentZ
    sed -e "s|^TryExec=agentz$|TryExec=$destination/bin/agentz|" \
        -e "s|^Exec=agentz$|Exec=$destination/bin/agentz|" \
        -e "s|^Icon=$app_id$|Icon=$destination/share/icons/hicolor/1024x1024/apps/$app_id.png|" \
        "$destination/share/applications/$app_id.desktop" > "$applications/$app_id.desktop"

    say "Installed agentZ $version in $destination"
    say "Open it from your applications, or run: $bin_directory/agentz"
    say "If agentZ was running, quit and reopen it to use the new version."
}

server_only=
for argument in "$@"; do
    case "$argument" in
        --server) server_only=1 ;;
        *) fail "unknown option $argument (--server installs only the server)" ;;
    esac
done

need curl
need uname
need awk

case "$(uname -m)" in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) fail "$(uname -m) processors aren't supported" ;;
esac

if [ -n "${AGENTZ_VERSION:-}" ]; then
    version=${AGENTZ_VERSION#v}
else
    latest=$(curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
        --head --output /dev/null --write-out '%{url_effective}' "$releases/latest") ||
        fail "couldn't reach $releases"
    case "$latest" in
        */tag/v*) version=${latest##*/tag/v} ;;
        *) fail "there are no releases yet" ;;
    esac
fi
case "$version" in
    "" | *[!0-9A-Za-z.+-]*) fail "\"$version\" isn't a version" ;;
esac
base="$releases/download/v$version"

temporary=$(mktemp -d)
mounted=
# A DMG still attached when this fails is detached first, or its folder couldn't be removed.
trap 'if [ -n "$mounted" ]; then hdiutil detach -quiet -force "$mounted" || true; fi; rm -rf "$temporary"' EXIT
trap 'exit 1' INT TERM
download "$base/SHA256SUMS" "$temporary/SHA256SUMS"

case "$(uname -s)" in
    Darwin)
        if [ -n "$server_only" ]; then
            install_server
        else
            install_mac
        fi
        ;;
    Linux)
        if [ "$(uname -o 2> /dev/null)" = Android ]; then
            fail "Android isn't supported"
        fi
        if [ -z "$server_only" ] && [ "${AGENTZ_APP:-}" != 1 ] &&
            [ -z "${WAYLAND_DISPLAY:-}" ] && [ -z "${DISPLAY:-}" ]; then
            say "This isn't a desktop session, so this installs the agentZ server (AGENTZ_APP=1"
            say "installs the app instead). A machine you reach from agentZ over SSH needs nothing"
            say "installed: add it under Settings > Machines, and the app installs its server there."
            say ""
            server_only=1
        fi
        if [ -n "$server_only" ]; then
            install_server
        else
            install_linux_app
        fi
        ;;
    *) fail "this installs on macOS and Linux, not $(uname -s)" ;;
esac
