#!/bin/bash
# Runs on the Mac box: serve <webdir> over TLS on 127.0.0.1:8443, drive headless Chrome.
# Usage: mac-capture.sh <label-outdir> <webdir> <scale>
set -euo pipefail
out="$1"; webdir="$2"; scale="$3"
AZWR="$HOME/azwr-mac"
mkdir -p "$out" "$AZWR/logs"

# TLS shim for this webdir (restart when the dir changes).
if [ -f "$AZWR/https.pid" ] && kill -0 "$(cat "$AZWR/https.pid")" 2>/dev/null && [ "$(cat "$AZWR/https.dir" 2>/dev/null)" = "$webdir" ]; then
    :
else
    kill "$(cat "$AZWR/https.pid" 2>/dev/null)" 2>/dev/null || true
    sleep 0.5
    nohup python3 "$AZWR/tools/tls_server.py" "$webdir" "$AZWR/cert.pem" "$AZWR/key.pem" >"$AZWR/logs/https.log" 2>&1 &
    echo $! > "$AZWR/https.pid"
    echo "$webdir" > "$AZWR/https.dir"
    sleep 1
fi

if [ -f "$AZWR/chrome.pid" ] && kill -0 "$(cat "$AZWR/chrome.pid")" 2>/dev/null; then
    kill "$(cat "$AZWR/chrome.pid")" 2>/dev/null || true
    sleep 0.7
fi
rm -f "$AZWR/chrome-profile/DevToolsActivePort"
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --remote-debugging-port=0 \
    --user-data-dir="$AZWR/chrome-profile" \
    --host-resolver-rules="MAP agent.1lc.uz 127.0.0.1:8443" \
    --ignore-certificate-errors \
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
WEBCAP_DSF_ZERO=1 /opt/homebrew/bin/node "$AZWR/tools/mac-capture.js" "$port" "$out" "$scale" "$AZWR/pairing.txt" "remote-1/1" 2>&1 | tee "$AZWR/logs/capture-last.log"
kill "$(cat "$AZWR/chrome.pid")" 2>/dev/null || true
