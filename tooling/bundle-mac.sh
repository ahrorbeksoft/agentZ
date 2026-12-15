#!/bin/sh
# Builds target/bundle/agentZ.app: the app and its recording helper agentz-dictation in
# Contents/MacOS, agentz-server in the
# background-only helper Contents/Helpers/agentz-server.app with a link to it in Contents/MacOS,
# the servers from tooling/build-remote-servers.sh (if built) in Contents/Resources, the icon,
# and a signature with agentZ's certificate. Run from a bundle, macOS shows agentZ's notifications, and
# `open -g` starts it without taking focus.
#
# The certificate (tooling/make-signing-identity.sh) is what keeps macOS's privacy grants (Full
# Disk Access, Local Network) across builds: an ad-hoc signature names the binary's hash, so
# each build was a new app to macOS. It's read from ~/.agentz-signing, or AGENTZ_SIGNING_P12
# and AGENTZ_SIGNING_PASSWORD as in the release workflow. Without it a local build is signed ad
# hoc, with a warning, and --dmg fails.
#
#   tooling/bundle-mac.sh [--debug | --dmg <rust target>]
#
# With AGENTZ_PREBUILT set, --dmg builds nothing: it bundles target/<rust target>/release/agentz
# and target/remote-servers/agentz-server-<rust target>, as release.yml builds them.
#
# Without arguments it builds the `release-fast` profile: optimized, quick to rebuild, unstripped.
# --debug bundles the debug builds instead of making release ones. --dmg makes the release
# that's published for one kind of Mac (aarch64-apple-darwin or x86_64-apple-darwin),
# target/bundle/agentZ-macos-<arch>.dmg: that Mac's app and server only, since the published
# app downloads other machines' servers from its release.
set -eu

usage() {
    echo "usage: $0 [--debug | --dmg aarch64-apple-darwin | --dmg x86_64-apple-darwin]" >&2
    exit 1
}

cd "$(dirname "$0")/.."
profile=release-fast
target=
case "${1:-}" in
    --debug) profile=debug ;;
    --dmg)
        target=${2:-}
        case "$target" in
            aarch64-apple-darwin | x86_64-apple-darwin) ;;
            *) usage ;;
        esac
        ;;
    "") ;;
    *) usage ;;
esac

if [ -n "$target" ]; then
    # AGENTZ_PREBUILT: the app and server are built already (release.yml builds them in jobs
    # of their own, in parallel), so this only puts them together.
    if [ -z "${AGENTZ_PREBUILT:-}" ]; then
        # The release profile's debug info would more than double the download, and the symbol
        # table is a large part of the rest (Zed strips local symbols from its bundles for the
        # same reason); a panic's backtrace then has addresses only.
        CARGO_PROFILE_RELEASE_STRIP=symbols \
            cargo build --release -p app --bin agentz --target "$target"
        if [ ! -f "target/remote-servers/agentz-server-$target" ]; then
            tooling/build-remote-servers.sh "$target"
        fi
    fi
elif [ "$profile" = release-fast ]; then
    cargo build --profile release-fast -p app -p agentz_server --bin agentz --bin agentz-server
else
    cargo build -p app -p agentz_server --bin agentz --bin agentz-server
fi

version=$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
app=target/bundle/agentZ.app
# The server runs as an app of its own, opened by `agentz-server start` so it's outside the
# app's coalition, which would keep agentZ in the Dock "Running in Background" after it quits
# (crates/agentz_server/src/helper_app.rs). Contents/MacOS/agentz-server links to it, where
# the app, ~/.local/bin and the boot service find it.
helper="$app/Contents/Helpers/agentz-server.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$helper/Contents/MacOS"
ln -s ../Helpers/agentz-server.app/Contents/MacOS/agentz-server "$app/Contents/MacOS/agentz-server"
if [ -n "$target" ]; then
    cp "target/$target/release/agentz" "$app/Contents/MacOS/agentz"
    cp "target/$target/release/agentz-dictation" "$app/Contents/MacOS/agentz-dictation"
    cp "target/remote-servers/agentz-server-$target" "$helper/Contents/MacOS/agentz-server"
else
    # Clones on APFS, so the copies take no space until they change.
    cp -c "target/$profile/agentz" "target/$profile/agentz-dictation" "$app/Contents/MacOS/"
    cp -c "target/$profile/agentz-server" "$helper/Contents/MacOS/"
    for server in target/remote-servers/agentz-server-*; do
        if [ -f "$server" ]; then
            cp -c "$server" "$app/Contents/Resources/"
        fi
    done
fi

iconset=target/bundle/AppIcon.iconset
rm -rf "$iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" crates/app/resources/app-icon.png \
        --out "$iconset/icon_${size}x${size}.png" > /dev/null
    sips -z "$((size * 2))" "$((size * 2))" crates/app/resources/app-icon.png \
        --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns -o "$app/Contents/Resources/AppIcon.icns" "$iconset"
rm -rf "$iconset"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleDisplayName</key>
	<string>agentZ</string>
	<key>CFBundleExecutable</key>
	<string>agentz</string>
	<key>CFBundleIconFile</key>
	<string>AppIcon</string>
	<key>CFBundleIdentifier</key>
	<string>dev.agentz.agentZ</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>agentZ</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$version</string>
	<key>CFBundleVersion</key>
	<string>$version</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.developer-tools</string>
	<key>NSLocalNetworkUsageDescription</key>
	<string>agentZ connects to your machines on this network, and the commands its terminals and agents run reach devices on it.</string>
	<key>NSMicrophoneUsageDescription</key>
	<string>agentZ uses the microphone for voice input when you start dictation.</string>
	<key>NSBonjourServices</key>
	<array>
		<string>_agentz._tcp</string>
	</array>
	<key>LSMinimumSystemVersion</key>
	<string>10.15.7</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSSupportsAutomaticGraphicsSwitching</key>
	<true/>
</dict>
</plist>
EOF
plutil -lint "$app/Contents/Info.plist" > /dev/null

# The server's own Info.plist, which its binary embeds too, as a background-only app's: never
# in the Dock or the app switcher.
sed "s/@VERSION@/$version/g" crates/agentz_server/resources/Info.plist > "$helper/Contents/Info.plist"
plutil -insert CFBundleExecutable -string agentz-server "$helper/Contents/Info.plist"
plutil -insert CFBundlePackageType -string APPL "$helper/Contents/Info.plist"
plutil -insert LSBackgroundOnly -bool YES "$helper/Contents/Info.plist"
plutil -lint "$helper/Contents/Info.plist" > /dev/null

signing_dir=${AGENTZ_SIGNING_DIR:-$HOME/.agentz-signing}
p12=${AGENTZ_SIGNING_P12:-$signing_dir/agentZ.p12}
keychain=
if [ -f "$p12" ]; then
    password=${AGENTZ_SIGNING_PASSWORD:-$(cat "$signing_dir/password")}
    # A keychain of its own for this build, never in the search list, so codesign uses the key
    # without asking and the user's keychains stay as they are.
    keychain_dir=$(mktemp -d)
    keychain="$keychain_dir/signing.keychain-db"
    keychain_password=$(openssl rand -hex 16)
    trap 'security delete-keychain "$keychain" 2> /dev/null; rm -rf "$keychain_dir"' EXIT
    security create-keychain -p "$keychain_password" "$keychain"
    security set-keychain-settings "$keychain"
    security unlock-keychain -p "$keychain_password" "$keychain"
    security import "$p12" -k "$keychain" -P "$password" -T /usr/bin/codesign > /dev/null
    security set-key-partition-list -S apple-tool:,apple: -s -k "$keychain_password" \
        "$keychain" > /dev/null
    # macOS 15's codesign (the release runner's) finds no identity in a keychain outside the
    # search list, even one named with --keychain ("The specified item could not be found in
    # the keychain"); macOS 27's does. In CI, where nobody's keychains are at stake, add it
    # for the build and put the list back after.
    if [ -n "${CI:-}" ]; then
        previous_keychains=$(security list-keychains -d user | tr '\n' ' ')
        trap 'eval "security list-keychains -d user -s $previous_keychains"; security delete-keychain "$keychain" 2> /dev/null; rm -rf "$keychain_dir"' EXIT
        eval "security list-keychains -d user -s \"\$keychain\" $previous_keychains"
    fi
elif [ -n "$target" ]; then
    echo "error: no $p12: a release signed ad hoc would lose every user's privacy grants" >&2
    exit 1
else
    echo "warning: no $p12 (tooling/make-signing-identity.sh makes it), so this build is" \
        "signed ad hoc and macOS forgets its privacy grants" >&2
fi

sign() {
    if [ -n "$keychain" ]; then
        codesign --force --keychain "$keychain" --sign "agentZ Code Signing" "$@"
    else
        codesign --force --sign - "$@"
    fi
}

# Inside out: the helper and the servers, then the bundle, which seals the app, its helper and
# its resources. The server is its own app to macOS, with its own identifier (the helper's
# CFBundleIdentifier, dev.agentz.agentZ.server).
sign "$helper"
sign --identifier dev.agentz.agentZ.dictation "$app/Contents/MacOS/agentz-dictation"
for server in "$app"/Contents/Resources/agentz-server-*-apple-darwin; do
    if [ -f "$server" ]; then
        sign --identifier dev.agentz.agentZ.server "$server"
    fi
done
sign "$app"
# Opened as the helper or started by the login item, the server is the responsible process for
# every agent and terminal command, and macOS asks it for Local Network access by its Info.plist
# (the helper's, or for a server installed by itself the one its build.rs embeds). Without one
# bound to its signature, macOS refuses every connection to this network unasked.
for server in "$helper/Contents/MacOS/agentz-server" "$app"/Contents/Resources/agentz-server-*-apple-darwin; do
    if [ -f "$server" ] && ! codesign -dvv "$server" 2>&1 | grep -q '^Info.plist entries='; then
        echo "error: $server has no Info.plist bound to its signature" >&2
        exit 1
    fi
done
codesign --verify --strict "$app"

if [ -z "$target" ]; then
    echo "$app"
    exit
fi
dmg="target/bundle/agentZ-macos-${target%%-*}.dmg"
contents=target/bundle/dmg
rm -rf "$contents" "$dmg"
mkdir -p "$contents"
ditto "$app" "$contents/agentZ.app"
# To drag the app to, as in Zed's DMG.
ln -s /Applications "$contents/Applications"
# LZFSE (ULFO, macOS 10.11 and later), Apple's own: quicker to make and to open than LZMA (ULMO),
# and smaller than the zlib of Zed's DMG (UDZO).
hdiutil create -volname agentZ -srcfolder "$contents" -ov -format ULFO "$dmg"
rm -rf "$contents"
echo "$dmg"
