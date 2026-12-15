#!/bin/bash
# Captures the native Linux app's screens under Xvfb at one scale. Usage:
#
#   native-capture.sh <outdir> <scale>
#
# The X screen is the window's device pixels (1280x800 logical x scale), the scale itself
# from Xft.dpi in the X resource database, which GPUI's X11 backend reads
# (crates/gpui_linux/src/linux/x11/client.rs). Input coordinates in xdotool are device
# pixels, so logical positions are multiplied by the scale.
set -euo pipefail

outdir="$1"
scale="$2"
AZWR="$HOME/azwr"
WORK="$HOME/work/agentz-1ca56ae8"
export AGENTZ_DATA_DIR="$AZWR/data"
export DISPLAY=:106

# Device pixels, exactly 1280x800 logical times the scale.
W=$(python3 -c "print(int(1280 * $scale))")
H=$(python3 -c "print(int(800 * $scale))")
DPI=$(python3 -c "print(int(96 * $scale))")

# A fresh Xvfb. :106 is this harness's display: anything already on it is this harness's own
# leftover (or a squatter on the number assigned to it), never another agent's server.
if [ -f "$AZWR/xvfb.pid" ] && kill -0 "$(cat "$AZWR/xvfb.pid")" 2>/dev/null; then
    kill "$(cat "$AZWR/xvfb.pid")" 2>/dev/null || true
    sleep 0.5
fi
pgrep -f "Xvfb :106" | xargs -r kill 2>/dev/null || true
sleep 0.5
Xvfb :106 -screen 0 "${W}x${H}x24" >"$AZWR/logs/xvfb.log" 2>&1 &
echo $! > "$AZWR/xvfb.pid"
sleep 1

echo "Xft.dpi: $DPI" | xrdb -merge

# A fresh app.
if [ -f "$AZWR/app.pid" ] && kill -0 "$(cat "$AZWR/app.pid")" 2>/dev/null; then
    kill "$(cat "$AZWR/app.pid")" 2>/dev/null || true
    sleep 0.5
fi
GPUI_X11_SCALE_FACTOR="$scale" "$WORK/target/debug/agentz" >"$AZWR/logs/app.log" 2>&1 &
echo $! > "$AZWR/app.pid"

# Wait for its window.
win=""
for _ in $(seq 1 60); do
    win=$(xdotool search --onlyvisible --name "." 2>/dev/null | head -1 || true)
    [ -n "$win" ] && break
    sleep 0.5
done
[ -n "$win" ] || { echo "no window appeared; see $AZWR/logs/app.log" >&2; exit 1; }
xdotool windowmove "$win" 0 0 windowsize "$win" "$W" "$H"
sleep 6

# Input positions are logical times scale, since xdotool speaks device pixels.
lx() { python3 -c "print(int($1 * $scale))"; }

shoot() {
    import -window root "$outdir/$1"
    echo "wrote $1"
}

open_thread() {
    xdotool key --delay 80 ctrl+p
    sleep 1
    xdotool type --delay 30 "Checkout page"
    sleep 1.2
    xdotool key Return
    sleep 3
}

# thread
open_thread
shoot "linux-native-thread-${scale}x.png"

# settings
xdotool key --delay 80 ctrl+comma
sleep 3
shoot "linux-native-settings-${scale}x.png"

# composer: the thread again, click into the composer, type.
xdotool key Escape
sleep 1
open_thread
xdotool mousemove "$(lx 640)" "$(lx 720)" click 1
sleep 0.7
xdotool key --delay 80 ctrl+a
sleep 0.3
xdotool type --delay 25 "The quick brown fox jumps over the lazy dog 0123456789 -> != fi fl"
sleep 1.2
shoot "linux-native-composer-${scale}x.png"

# selection
xdotool key --delay 80 ctrl+a
sleep 0.8
shoot "linux-native-selection-${scale}x.png"

# menu: the composer's model picker.
xdotool key Escape
sleep 0.5
xdotool mousemove "$(lx 420)" "$(lx 763)" click 1
sleep 1.5
shoot "linux-native-menu-${scale}x.png"

# clean the composer for the next capture
xdotool key Escape
sleep 0.4
xdotool mousemove "$(lx 640)" "$(lx 720)" click 1
sleep 0.5
xdotool key --delay 80 ctrl+a
sleep 0.3
xdotool key Delete
sleep 0.5

kill "$(cat "$AZWR/app.pid")" 2>/dev/null || true
echo "native capture at ${scale}x done"
