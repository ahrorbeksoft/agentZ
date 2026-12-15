#!/bin/bash
# Captures the before/after matrix with a content check: the welcome screen is a small PNG
# (~26 KB), the thread with content is much larger. Retries each combo until real content.
set -uo pipefail
AZWR="$HOME/azwr-mac"
ok() {
    local f="$1/mac-web-thread-$2x.png"
    [ -f "$f" ] && [ "$(stat -f%z "$f")" -gt 45000 ]
}
for spec in "before web-before" "after web-after"; do
    set -- $spec
    label=$1; webdir=$2
    for scale in 1 2; do
        out="$AZWR/shots/final-$label-$scale"
        for attempt in 1 2 3; do
            bash "$AZWR/tools/mac-capture.sh" "$out" "$AZWR/$webdir" "$scale" >/dev/null 2>&1
            if ok "$out" "$scale"; then
                echo "$label ${scale}x: content (attempt $attempt)"
                break
            fi
            echo "$label ${scale}x: attempt $attempt looks empty, retrying"
        done
        ok "$out" "$scale" || echo "$label ${scale}x: FAILED to get content"
    done
done
