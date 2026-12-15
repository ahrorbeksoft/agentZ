#!/bin/bash
# The harness's entry point, run from the pasture on the Mac:
#
#   tools/capture.sh <label> [box]
#
# Copies the harness to the box (default linux2, where `remote` builds), runs the capture
# there and copies the screenshots back into img/<label>/. Needs the native and web builds
# already made with ~/Library/Caches/agentz-task-target/remote.
set -euo pipefail

label="${1:?usage: capture.sh <label> [box]}"
box="${2:-linux2}"
here="$(cd "$(dirname "$0")" && pwd)"
img="$(cd "$here/.." && pwd)/img/$label"
host="ubuntu@devin-${box}.tail7f203f.ts.net"
sshopts="-o UserKnownHostsFile=/tmp/devin-${box}-known"

# The tools, the mock agent and the TLS shim, refreshed on the box on every run.
ssh $sshopts "$host" 'mkdir -p ~/azwr/tools ~/azwr/shots ~/azwr/logs'
scp -q $sshopts "$here"/box-setup.sh "$here"/box-capture.sh "$here"/native-capture.sh \
    "$here"/web-capture.js "$here"/tls_server.py "$here"/seed-data.js "$host":azwr/tools/
scp -q $sshopts "$here"/../../../../crates/agent_thread/test_support/mock_agent.py "$host":azwr/mock_agent.py

ssh $sshopts "$host" "bash ~/azwr/tools/box-capture.sh '$label' '${3:-}'"

mkdir -p "$img"
scp -q $sshopts "$host":"azwr/shots/$label/*.png" "$img"/
echo "screenshots in $img"
ls -la "$img"
