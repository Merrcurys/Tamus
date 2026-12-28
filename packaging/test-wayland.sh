#!/usr/bin/env bash
# Run only against an isolated headless compositor, even on a developer machine.
set -euo pipefail
export XDG_RUNTIME_DIR="$(mktemp -d)"
export WAYLAND_DISPLAY=tamus-check
unset DISPLAY
weston --backend=headless-backend.so --shell=kiosk-shell.so --width=1600 --height=1000 --idle-time=0 \
    --no-config --socket="$WAYLAND_DISPLAY" --log=target/weston.log &
compositor=$!
cleanup_compositor() {
    kill "$compositor" 2>/dev/null || true
    wait "$compositor" || true
    rmdir "$XDG_RUNTIME_DIR" 2>/dev/null || true
}
trap cleanup_compositor EXIT
for pass in $(seq 1 100); do
    if [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]]; then break; fi
    if ! kill -0 "$compositor" 2>/dev/null; then cat target/weston.log; exit 1; fi
    sleep 0.1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
timeout 60 target/debug/tamus target/sample.rsf
test -s "$TAMUS_SCREENSHOT_TO"
