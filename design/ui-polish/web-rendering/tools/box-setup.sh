#!/bin/bash
# Box-side setup for the rendering harness: scratch data dir with the mock agent and demo
# threads, one scratch server (shared by the native app and the web app), and the static file
# servers for target/web. Idempotent. Everything lives in ~/azwr on the box.
set -euo pipefail

AZWR="$HOME/azwr"
WORK="$HOME/work/agentz-1ca56ae8"
DATA="$AZWR/data"
PROJECT="$AZWR/project"
SERVER_BIN="$WORK/target/debug/agentz-server"
export AGENTZ_DATA_DIR="$DATA"
export AGENTZ_TAILSCALE=""

mkdir -p "$DATA/agents" "$DATA/network" "$PROJECT" "$AZWR/shots" "$AZWR/logs" "$AZWR/chrome-profile"

# The mock agent, on accounts agentZ keeps (AGENTS.md).
cat > "$DATA/agents/custom.json" <<EOF
{"mock": {"name": "Mock", "command": {"path": "/usr/bin/python3", "args": ["$AZWR/mock_agent.py"], "env": {}}, "accounts": {"home_variables": {"MOCK_HOME": ""}, "login_variables": ["MOCK_API_KEY"]}}}
EOF
if [ ! -f "$DATA/agents/accounts.json" ]; then
    echo '{"mock": {"accounts": [{"id": 1}], "last_id": 1}}' > "$DATA/agents/accounts.json"
fi

# Network access: browsers on loopback, on a fixed port of this harness (9106), no Tailscale.
cat > "$DATA/network/settings.json" <<EOF
{"this_network": false, "tailscale": false, "browsers": true, "trust_tailscale": false, "https_exit": false, "port": 9106}
EOF

# Dark theme pinned, so the native app (no system preference under Xvfb) and the web app agree.
if [ ! -f "$DATA/settings.json" ]; then
    echo '{"theme_mode": "dark"}' > "$DATA/settings.json"
fi

# A scratch git project.
if [ ! -d "$PROJECT/.git" ]; then
    git -C "$PROJECT" init -q
    git -C "$PROJECT" -c user.email=azwr@example.com -c user.name=azwr commit -q --allow-empty -m init
    echo "# demo project" > "$PROJECT/README.md"
    git -C "$PROJECT" add README.md
    git -C "$PROJECT" -c user.email=azwr@example.com -c user.name=azwr commit -q -m readme
fi

# The server, running in the background.
if ! "$SERVER_BIN" status >/dev/null 2>&1; then
    "$SERVER_BIN" start >/dev/null
fi
# Wait for the socket.
for _ in $(seq 1 50); do
    [ -S "$DATA/server.sock" ] && break
    sleep 0.2
done
[ -S "$DATA/server.sock" ] || { echo "server didn't start; see $DATA/logs/server.log" >&2; exit 1; }

# The demo data, seeded over the server's socket: the project, a thread that ran the mock's
# `demo` prompt and one that ran `hello`.
if [ ! -f "$AZWR/demo.json" ]; then
    "$HOME/.nvm/versions/node/v24.22.3/bin/node" "$(dirname "$0")/seed-data.js" \
        "$DATA/server.sock" "$PROJECT" "$AZWR/demo.json"
fi

# Static file servers for target/web: plain HTTP on 8106 (for inspection) and TLS on
# 127.0.0.1:443, because the server's WebSocket only lets in pages whose Origin is exactly
# https://agent.1lc.uz (crates/agentz_server/src/network/websocket.rs), and an Origin's port
# is part of it. Chrome maps agent.1lc.uz to loopback and ignores the self-signed cert.
web="$WORK/target/web"
if [ -d "$web" ]; then
    if ! kill -0 "$(cat "$AZWR/http8106.pid" 2>/dev/null)" 2>/dev/null; then
        (cd "$web" && nohup python3 -m http.server 8106 >"$AZWR/logs/http8106.log" 2>&1 & echo $! > "$AZWR/http8106.pid")
    fi
    if [ ! -f "$AZWR/cert.pem" ]; then
        openssl req -x509 -newkey rsa:2048 -keyout "$AZWR/key.pem" -out "$AZWR/cert.pem" \
            -days 3650 -nodes -subj "/CN=agent.1lc.uz" >/dev/null 2>&1
    fi
    if ! sudo -n kill -0 "$(cat "$AZWR/https443.pid" 2>/dev/null)" 2>/dev/null; then
        sudo -n nohup sh -c "echo \$\$ > '$AZWR/https443.pid'; exec python3 '$(dirname "$0")/tls_server.py' '$web' '$AZWR/cert.pem' '$AZWR/key.pem' >>'$AZWR/logs/https443.log' 2>&1" >/dev/null 2>&1 &
    fi
fi

echo "box-setup done"
