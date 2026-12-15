#!/bin/bash
# Starts the capture rig's long-running pieces on the box (all paths there):
#   rig.sh server   — the scratch agentz-server (data dir /tmp/az-data-104, port 8105)
#   rig.sh serve    — the static servers (http 8104, https 443 as agent.1lc.uz)
#   rig.sh chrome   — headless Chrome on 127.0.0.1:9224 with agent.1lc.uz mapped to loopback
#   rig.sh all      — the three of them
#   rig.sh stop     — stops them all
# Each is a no-op when already running. `sudo` is needed only for 443.
set -u
cd /tmp/az-rig-104

case "${1:-all}" in
server)
  pgrep -f "agentz-55d97ad1/target/debug/agentz-serve[r] run" >/dev/null && exit 0
  AGENTZ_DATA_DIR=/tmp/az-data-104 AGENTZ_TAILSCALE= nohup \
    /home/ubuntu/work/agentz-55d97ad1/target/debug/agentz-server run \
    > /tmp/az-data-104/server-out.log 2>&1 &
  echo "server pid $!"
  ;;
serve)
  pgrep -f "serve.p[y]" >/dev/null && exit 0
  sudo nohup python3 /tmp/az-rig-104/serve.py > /tmp/az-rig-104/serve.log 2>&1 &
  echo "serve pid $!"
  ;;
chrome)
  pgrep -f "remote-debugging-port=922[4]" >/dev/null && exit 0
  nohup /usr/bin/google-chrome --headless=new --remote-debugging-port=9224 \
    --user-data-dir=/tmp/az-chrome-104 --no-first-run --no-default-browser-check \
    --ignore-certificate-errors \
    "--host-resolver-rules=MAP agent.1lc.uz 127.0.0.1" \
    --disable-features=LocalNetworkAccessChecks \
    --use-angle=swiftshader-webgl --enable-unsafe-swiftshader \
    --disable-dev-shm-usage --hide-scrollbars --mute-audio \
    about:blank > /tmp/az-rig-104/chrome.log 2>&1 &
  echo "chrome pid $!"
  ;;
all)
  "$0" server
  "$0" serve
  "$0" chrome
  ;;
stop)
  pkill -f "agentz-55d97ad1/target/debug/agentz-serve[r] run"
  sudo pkill -f "serve.p[y]"
  pkill -f "remote-debugging-port=922[4]"
  ;;
*)
  echo "usage: rig.sh server|serve|chrome|all|stop" >&2
  exit 2
  ;;
esac
