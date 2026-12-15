#!/bin/sh
pkill -f "agentz-server pair" 2>/dev/null
sleep 0.4
setsid nohup env AGENTZ_DATA_DIR=/tmp/az-touch-102/data AGENTZ_TAILSCALE= $HOME/work/agentz-cd90a82f/target/debug/agentz-server pair > /tmp/az-touch-102/pair.log 2>&1 < /dev/null &
sleep 3
grep -oE "pair#[^ ]*" /tmp/az-touch-102/pair.log | head -1
