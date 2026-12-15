#!/bin/sh
# Builds target/bundle/agentZ-linux-<arch>.tar.xz, Zed's Linux bundle: agentz.app with the app in
# bin and agentz-server beside it, a desktop entry and the icon. site/install.sh puts it in
# ~/.local. The published app downloads other machines' servers from its release.
#
#   tooling/bundle-linux.sh
#
# The server is the static musl build, the one SSH machines run, so the app can install its own
# on a machine like this one. Unlike Zed's bundle, it carries no libraries: the app links only
# libc, xkbcommon and xcb, which every desktop has, and loads Wayland and Vulkan as it starts.
set -eu

cd "$(dirname "$0")/.."
arch=$(uname -m)
server_target="$arch-unknown-linux-musl"
app_id=dev.agentz.agentZ

# Stripped of its symbol table, a large part of the binary (Zed's "Strip local symbols from macOS
# and Linux release bundles": about 100 MB of its binary), which costs nothing in speed. A
# panic's backtrace then has addresses only; rebuild the same commit with
# `CARGO_PROFILE_RELEASE_DEBUG=limited CARGO_PROFILE_RELEASE_STRIP=none` to read one.
# AGENTZ_PREBUILT: target/release/agentz and the server are built already (release.yml builds
# them in jobs of their own, in parallel), so this only puts them together.
if [ -z "${AGENTZ_PREBUILT:-}" ]; then
    CARGO_PROFILE_RELEASE_STRIP=symbols cargo build --release -p app --bin agentz
    if [ ! -f "target/remote-servers/agentz-server-$server_target" ]; then
        tooling/build-remote-servers.sh "$server_target"
    fi
fi

bundle=target/bundle/linux
app="$bundle/agentz.app"
rm -rf "$bundle"
mkdir -p "$app/bin" "$app/share/applications" "$app/share/icons/hicolor/1024x1024/apps"
cp target/release/agentz "$app/bin/agentz"
cp "target/remote-servers/agentz-server-$server_target" "$app/bin/agentz-server"
# Artifacts lose their modes on the way between CI jobs.
chmod 755 "$app/bin/agentz" "$app/bin/agentz-server"
cp crates/app/resources/app-icon.png "$app/share/icons/hicolor/1024x1024/apps/$app_id.png"

# Exec and Icon are names here; install.sh points them at where it puts the app.
cat > "$app/share/applications/$app_id.desktop" <<EOF
[Desktop Entry]
Version=1.0
Type=Application
Name=agentZ
GenericName=Coding Agents
Comment=Work with coding agents across projects and machines
TryExec=agentz
Exec=agentz
Icon=$app_id
StartupNotify=true
StartupWMClass=$app_id
Categories=Development;
EOF

# xz rather than Zed's gzip: about a third smaller. At its default level, not -9, which took
# minutes longer for little.
archive="target/bundle/agentZ-linux-$arch.tar.xz"
rm -f "$archive"
XZ_OPT="-T0" tar -cJf "$archive" -C "$bundle" agentz.app
echo "$archive"
