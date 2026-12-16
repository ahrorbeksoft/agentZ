#!/bin/bash
# Measures the web app's connection over a slow path, as from an internet cafe through Cloud
# Relay (crates/agentz_server/tests/web_latency.rs), on Linux: first with the test's own
# delaying proxy, then in network namespaces whose loopback `tc netem` delays only the
# proxy's port, so TCP's handshake, slow start and acknowledgements are delayed too.
# Unprivileged: it needs only user namespaces (`unshare -rn`) and `tc`. Prints the reports
# and leaves them in target/web-latency/.
#
#   tooling/web-latency.sh [rtt_ms] [rate]     # 300 and 2mbit by default
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
rtt=${1:-300}
rate=${2:-2mbit}
out=$PWD/target/web-latency
mkdir -p "$out"
# A real server has the ACP registry in its session; a namespace can't fetch it.
curl -fsSL https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json \
  -o "$out/registry.json"
export AGENTZ_LATENCY_REGISTRY=$out/registry.json
test=(cargo test --release --offline -p agentz_server --test web_latency -- --ignored --nocapture)
cargo test --release -p agentz_server --test web_latency --no-run

AGENTZ_LATENCY_REPORT=$out/proxy.md "${test[@]}"

port=47400
netem() {
  local label=$1 shaping=$2 report=$3
  AGENTZ_LATENCY_SCENARIOS=netem AGENTZ_LATENCY_NETEM_PORT=$port \
    AGENTZ_LATENCY_NETEM_LABEL=$label AGENTZ_LATENCY_REPORT=$report \
    unshare -rn bash -c "
      set -e
      ip link set lo up
      # An internet path's packets, not loopback's 64 KB ones, for slow start's sake.
      ip link set lo mtu 1500
      tc qdisc add dev lo root handle 1: prio
      tc qdisc add dev lo parent 1:3 handle 30: netem delay $((rtt / 2))ms $shaping limit 100000
      tc filter add dev lo parent 1: protocol ip prio 1 u32 match ip dport $port 0xffff flowid 1:3
      tc filter add dev lo parent 1: protocol ip prio 1 u32 match ip sport $port 0xffff flowid 1:3
      $(printf '%q ' "${test[@]}")
    "
}
netem "tc netem ${rtt} ms" "" "$out/netem.md"
netem "tc netem ${rtt} ms, ${rate}" "rate $rate" "$out/netem-rate.md"
