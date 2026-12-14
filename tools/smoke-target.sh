#!/bin/sh
# Smoke-run a built binary on the current machine (native arch or
# qemu binfmt): seeded main screen, 3 frames, screenshot PNG.
# In CI this runs inside a per-arch container (see build workflow).
set -eu

key=${1:?usage: smoke-target.sh <pi1|pi2|pi345|rv64>}
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

case $key in
    pi1)   triple=arm-unknown-linux-gnueabihf ;;
    pi2)   triple=armv7-unknown-linux-gnueabihf ;;
    pi345) triple=aarch64-unknown-linux-gnu ;;
    rv64)  triple=riscv64gc-unknown-linux-gnu ;;
    *) echo "unknown target key: $key (pi1|pi2|pi345|rv64)" >&2; exit 2 ;;
esac

bin="$ROOT/target/$triple/release/morse-pi1"
[ -x "$bin" ] || { echo "$bin missing - build first (just build $key)" >&2; exit 1; }
out="$ROOT/target/smoke-$key.png"

if command -v xvfb-run >/dev/null 2>&1; then
    xvfb-run -a timeout 120 "$bin" --no-bridge --screen main --frames 3 --screenshot "$out"
elif [ -n "${DISPLAY:-}" ]; then
    timeout 120 "$bin" --no-bridge --screen main --frames 3 --screenshot "$out"
else
    echo "need xvfb-run or a live DISPLAY to smoke $key" >&2
    exit 2
fi
[ -s "$out" ] || { echo "smoke screenshot missing: $out" >&2; exit 1; }
echo "smoke ok: $out"
