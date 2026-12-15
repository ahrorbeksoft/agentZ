#!/bin/bash
# Runs the whole capture on the box: setup, then the native and web captures at scales
# 1, 1.5 and 2. Usage: box-capture.sh <label>   (shots land in ~/azwr/shots/<label>/)
set -euo pipefail

label="${1:?usage: box-capture.sh <label>}"
AZWR="$HOME/azwr"
TOOLS="$AZWR/tools"
export PATH="$HOME/.nvm/versions/node/v24.22.3/bin:$PATH"

bash "$TOOLS/box-setup.sh"

out="$AZWR/shots/$label"
mkdir -p "$out"

# Pairing for the web app, once: `agentz-server pair` prints the link, the harness's Chrome
# opens it on https://agent.1lc.uz (served by the TLS shim) and redeems the code.
if [ ! -f "$AZWR/paired.flag" ]; then
    export AGENTZ_DATA_DIR="$AZWR/data"
    export AGENTZ_TAILSCALE=""
    kill "$(cat "$AZWR/pair.pid" 2>/dev/null)" 2>/dev/null || true
    rm -f "$AZWR/pairing.txt"
    "$HOME/work/agentz-1ca56ae8/target/debug/agentz-server" pair >"$AZWR/logs/pair.log" 2>&1 &
    pair_pid=$!
    echo "$pair_pid" > "$AZWR/pair.pid"
    link=""
    for _ in $(seq 1 30); do
        link=$(sed -n 's/^ *or open \(https:\/\/agent\.1lc\.uz\/pair#\S*\).*/\1/p' "$AZWR/logs/pair.log" | head -1)
        [ -n "$link" ] && break
        sleep 0.5
    done
    if [ -n "$link" ]; then
        # The printed address is this network's, which a browser can't reach (and the listener
        # with Browsers alone is on loopback only): the pair flow reaches the same listener at
        # 127.0.0.1, the one address a browser may pair at (crates/app/src/pairing.rs).
        secret="${link##*/}"
        echo "127.0.0.1:9106/$secret" > "$AZWR/pairing.txt"
    else
        echo "no pair link in $AZWR/logs/pair.log" >&2
    fi
fi

# One web capture run: fresh headless Chrome (the profile keeps the device token), then
# web-capture.js at the scale. WEBCAP_HOST_MAC in the environment spoofs a Mac's browser.
run_web_capture() {
    local scale="$1" logtag="$2"
    if [ -f "$AZWR/chrome.pid" ] && kill -0 "$(cat "$AZWR/chrome.pid")" 2>/dev/null; then
        kill "$(cat "$AZWR/chrome.pid")" 2>/dev/null || true
        sleep 0.7
    fi
    # WebGPU's navigator.gpu isn't exposed in headless Chrome on this box with any flag
    # combination tried (see the harness's README note); SwiftShader WebGL2 is gpui_web's
    # automatic fallback path.
    rm -f "$AZWR/chrome-profile/DevToolsActivePort"
    # --force-device-scale-factor, not the CDP metrics override: only the flag makes the
    # canvas backing render at the scale (see web-capture.js). The window is taller than the
    # viewport to the compositor, but the override pins the viewport to 1280x800 regardless.
    /usr/bin/google-chrome --headless=new --remote-debugging-port=0 \
        --user-data-dir="$AZWR/chrome-profile" \
        --host-resolver-rules="MAP agent.1lc.uz 127.0.0.1" \
        --ignore-certificate-errors \
        --use-angle=swiftshader --enable-unsafe-swiftshader \
        --no-first-run --no-default-browser-check \
        --force-device-scale-factor="$scale" \
        --window-size=1280,800 \
        about:blank >"$AZWR/logs/chrome.log" 2>&1 &
    echo $! > "$AZWR/chrome.pid"
    port=""
    for _ in $(seq 1 40); do
        port=$(head -1 "$AZWR/chrome-profile/DevToolsActivePort" 2>/dev/null || true)
        [ -n "$port" ] && break
        sleep 0.5
    done
    [ -n "$port" ] || { echo "chrome didn't start; see $AZWR/logs/chrome.log" >&2; exit 1; }
    WEBCAP_DSF_ZERO=1 node "$TOOLS/web-capture.js" "$port" "$out" "$scale" "$AZWR/pairing.txt" "remote-1/1" \
        2>&1 | tee "$AZWR/logs/web-capture-$logtag.log"
    # Pairing done once survives in the profile.
    [ -f "$AZWR/pairing.txt" ] || touch "$AZWR/paired.flag"
    kill "$(cat "$AZWR/chrome.pid")" 2>/dev/null || true
}

if [ "${2:-}" = "as-mac-before" ]; then
    # As a Mac's browser, of the preserved pre-change build in ~/azwr/web-before: point the
    # TLS shim at it for these runs, then back at target/web.
    echo "as-mac-before: serving ~/azwr/web-before"
    sudo -n kill "$(cat "$AZWR/https443.pid" 2>/dev/null)" 2>/dev/null || true
    sleep 0.5
    sudo -n nohup sh -c "echo \$\$ > '$AZWR/https443.pid'; exec python3 '$TOOLS/tls_server.py' '$AZWR/web-before' '$AZWR/cert.pem' '$AZWR/key.pem' >>'$AZWR/logs/https443.log' 2>&1" >/dev/null 2>&1 &
    sleep 1
    for scale in 1 2; do
        WEBCAP_HOST_MAC=1 run_web_capture "$scale" "as-mac-before-$scale"
    done
    sudo -n kill "$(cat "$AZWR/https443.pid" 2>/dev/null)" 2>/dev/null || true
    sleep 0.5
    web="$HOME/work/agentz-1ca56ae8/target/web"
    sudo -n nohup sh -c "echo \$\$ > '$AZWR/https443.pid'; exec python3 '$TOOLS/tls_server.py' '$web' '$AZWR/cert.pem' '$AZWR/key.pem' >>'$AZWR/logs/https443.log' 2>&1" >/dev/null 2>&1 &
    echo "capture done: $out"
    ls -la "$out"
    exit 0
fi

# Web captures.
for scale in 1 1.5 2; do
    run_web_capture "$scale" "$scale"
done

# As a Mac's browser would draw them, at 1x and 2x.
for scale in 1 2; do
    WEBCAP_HOST_MAC=1 run_web_capture "$scale" "as-mac-$scale"
done

# Native captures.
for scale in 1 1.5 2; do
    bash "$TOOLS/native-capture.sh" "$out" "$scale" 2>&1 | tee "$AZWR/logs/native-capture-$scale.log"
done

echo "capture done: $out"
ls -la "$out"
