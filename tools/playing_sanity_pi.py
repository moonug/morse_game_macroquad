#!/usr/bin/env python3
"""Story-6b Playing sanity: one short unloaded Playing session on the Pi.

Navigates menu -> difficulty -> stamp -> callsign -> ready -> key check ->
Playing with the same UDP injection as the other Pi drivers, then lets the
shift idle ~15s (no framebuffer streaming — the CRT driver's grabber load
is what inflated its playing-dynamic numbers) and reports median/p95 of
the "playing dynamic took" trace lines.

Exit 0 when Playing was reached and samples were collected.
"""

import os
import re
import statistics
import subprocess
import sys
import time

PI = "%s@%s" % (os.environ["MORSE_PI_USER"], os.environ["MORSE_PI_HOST"]) \
    if "MORSE_PI_USER" in os.environ else os.environ.get("MORSE_PI_HOST", "")
GAME = "/home/moonug/morse-pi1/morse-pi1"
LOG = "/tmp/morse-playing-sanity.log"

# Runs on the Pi; one morse code per line on stdin, "ok" per line back.
INJECTOR = r"""
import socket, sys, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
def key(d):
    s.sendto(b"DOWN", ("127.0.0.1", 5005)); time.sleep(0.05)
    s.sendto(("UP %s" % d).encode(), ("127.0.0.1", 5005)); time.sleep(0.25)
for line in sys.stdin:
    code = line.strip()
    if not code:
        continue
    for el in code:
        key(0.08 if el == "." else 0.5)
    time.sleep(0.9)
    print("ok", flush=True)
"""

# Rust Duration debug units: ns below 1us, then us/ms/s.
# The visible-frame metric is the tick gap on Playing: the incremental
# composite bypassed the per-layer CPU lines by design.
PLAY_RE = re.compile("trace: tick t=[\d.]+ gap=([\d.]+) state=Playing")


def ssh(cmd, timeout=40, check=True):
    r = subprocess.run(
        ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", PI, cmd],
        capture_output=True, text=True, timeout=timeout,
    )
    if check and r.returncode != 0:
        raise SystemExit(f"ssh failed ({r.returncode}): {cmd}\n{r.stderr.strip()}")
    return r


def wait_log(pattern, timeout_s, what):
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        out = ssh(f"grep -c '{pattern}' {LOG} 2>/dev/null || true",
                  check=False).stdout.strip()
        if out and out != "0":
            return
        time.sleep(2)
    raise SystemExit(f"timed out ({timeout_s}s) waiting for {what}")


def key(code):
    ssh(f"printf '%s\n' '{code}' | python3 /tmp/morse-injector.py", timeout=30)


def main():
    if ssh("pgrep -f key_bridge.py", check=False).returncode != 0:
        raise SystemExit("key bridge not running on the Pi")
    if ssh("systemctl is-active morse-xorg", check=False).stdout.strip() != "active":
        raise SystemExit("morse-xorg not active on the Pi")
    ssh(f"pkill -f '^{GAME}' 2>/dev/null; rm -f {LOG}; true")
    ssh(f"cat > /tmp/morse-injector.py <<'EOF'{INJECTOR}EOF")
    ssh("sudo systemctl stop morse-game.service")
    ssh(f"setsid nohup env DISPLAY=:0 MORSE_TRACE=2 {GAME} "
        f"</dev/null >{LOG} 2>&1 & sleep 0.5; echo started")
    try:
        wait_log("audio init done", 90, "audio init")
        time.sleep(5)  # power-on + settle
        steps = [
            ("...", "state DifficultySelect", 60, "difficulty select"),
            ("-.", "state NicknameInput", 60, "callsign screen"),
            (".", None, 3, None),           # callsign char
            (".-.-.", "state Ready", 90, "ready screen"),  # AR confirm
            (".", None, 3, None),           # key check dot
            ("-", None, 3, None),           # key check dash
            (".", "state Playing", 90, "playing after key check"),
        ]
        for code, pattern, timeout_s, what in steps:
            key(code)
            if pattern:
                wait_log(pattern, timeout_s, what)
        print("Playing reached; idling 15s", flush=True)
        time.sleep(15)
    finally:
        # Never leave the game running on the Pi after a failed run, and
        # always hand UDP 5005 back to the kiosk unit.
        ssh(f"pkill -f '^{GAME}' 2>/dev/null; sleep 1; true", check=False)
        ssh("sudo systemctl start morse-game.service", check=False)
    log = ssh(f"cat {LOG}", check=False).stdout
    samples = [float(m.group(1)) * 1000.0 for m in PLAY_RE.finditer(log)]
    if len(samples) < 20:
        raise SystemExit(f"too few Playing frame samples: {len(samples)}")
    samples.sort()
    med = statistics.median(samples)
    p95 = samples[min(int(len(samples) * 0.95), len(samples) - 1)]
    stalls = sum(v > 100.0 for v in samples)
    print(f"Playing frame gap: n={len(samples)} median={med:.1f}ms "
          f"p95={p95:.1f}ms max={samples[-1]:.1f}ms >100ms:{stalls}")


if __name__ == "__main__":
    main()
