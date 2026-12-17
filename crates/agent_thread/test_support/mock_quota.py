"""ACP's quota for mock_agent.py's MOCK_QUOTA, as Claude Agent and Codex ACP report it.

The agent advertises the `quota` capability in `initialize`, answers `quota/status` with a
snapshot of its home's 5-hour window (the one `--usage` reads), pushes the snapshot with
`quota/status_update` after each reply, and ends a prompt at the limit with the
quota-exceeded error (-32003), whose data names the pool, the meter and the reset. With
MOCK_QUOTA=empty its snapshot has no pools, as Claude Agent's has none before a session read
its usage.
"""

import datetime
import os

QUOTA = os.environ.get("MOCK_QUOTA")
QUOTA_EXCEEDED = -32003


def iso(seconds):
    return (datetime.datetime.fromtimestamp(seconds, datetime.timezone.utc)
            .strftime("%Y-%m-%dT%H:%M:%SZ"))


def snapshot(used_percent, resets_at):
    """The `pools` of a `quota/status` answer or update."""
    if QUOTA == "empty":
        return {"pools": []}
    meter = {"meterId": "five_hour", "label": "5-hour limit", "usedPercent": used_percent,
             "window": "PT5H", "resetsAt": iso(resets_at)}
    if used_percent >= 100:
        meter["status"] = "exceeded"
    pool = {"poolId": "plan", "label": "Plan usage",
            "state": "exhausted" if used_percent >= 100 else "available", "meters": [meter]}
    return {"pools": [pool]}


def update(used_percent, resets_at):
    return {"jsonrpc": "2.0", "method": "quota/status_update",
            "params": snapshot(used_percent, resets_at)}


def exceeded_error(resets_at):
    return {"code": QUOTA_EXCEEDED, "message": "Quota exceeded",
            "data": {"poolId": "plan", "meterId": "five_hour", "resetsAt": iso(resets_at)}}
