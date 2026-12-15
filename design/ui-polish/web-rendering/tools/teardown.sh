#!/bin/bash
# Stops everything the harness started on the box and removes its scratch dirs.
# Run from the pasture: tools/teardown.sh [box]. Kills only the harness's own pids.
set -euo pipefail

box="${1:-linux2}"
host="ubuntu@devin-${box}.tail7f203f.ts.net"
sshopts="-o UserKnownHostsFile=/tmp/devin-${box}-known"

ssh $sshopts "$host" 'bash -s' <<'REMOTE'
set +e
for f in chrome app xvfb http8106 pair; do
    pid=$(cat "$HOME/azwr/$f.pid" 2>/dev/null)
    [ -n "$pid" ] && kill "$pid" 2>/dev/null
done
pid=$(cat "$HOME/azwr/https443.pid" 2>/dev/null)
[ -n "$pid" ] && sudo -n kill "$pid" 2>/dev/null
# The pid file's sudo wrapper is not the shim itself, and Chrome's helper processes outlive
# its main process: kill both by their azwr paths, then what is left of the server.
pkill -f "azwr/tools/tls_server.py" 2>/dev/null
sudo -n pkill -f "azwr/tools/tls_server.py" 2>/dev/null
pkill -f "user-data-dir=.*/azwr" 2>/dev/null
pkill -f "azwr/wchrome-profile" 2>/dev/null
pkill -f "azwr/mock_agent.py" 2>/dev/null
export AGENTZ_DATA_DIR="$HOME/azwr/data" AGENTZ_TAILSCALE=""
"$HOME/work/agentz-1ca56ae8/target/debug/agentz-server" stop >/dev/null 2>&1
sleep 1
rm -rf "$HOME/azwr"
echo "torn down"
REMOTE
