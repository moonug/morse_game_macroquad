#!/usr/bin/env python3
"""Story-6b egg frame-time profile driver.

Runs same-binary A/B sessions on the Pi: starts /tmp/morse-pi1 under Xorg
with MORSE_TRACE=1 plus per-run env toggles, injects the "88" egg trigger
over UDP 5005, then reports median/p95 of the CPU-side "egg frame took"
trace lines plus wall-clock frame deltas (from the t= field), split by egg
phase (accel t<3.2s, circuits t>=3.2s).

Toggles (all read once at game startup):
  MORSE_NO_CRT          - no tube pass (scene straight to screen)
  MORSE_EGG_BLANK       - egg draws only its background (isolates CRT+overhead)
  MORSE_EGG_NO_NEON     - skip egg neon text (halo + core)
  MORSE_EGG_NO_TRAILS   - skip the fire trails
  MORSE_EGG_NO_FLUX     - skip the flux capacitor animation
  MORSE_CRT_FLAT        - plain blit shader through the same CRT machinery
  MORSE_EGG_NO_HALO_BLIT- neon cores only (no halo blits, no fallback stack)
  MORSE_EGG_NO_CORE     - neon halo blits only (no core glyphs)
  MORSE_EGG_NO_CACHE    - force the live egg path (egg frame cache off)

Usage: profile_egg_pi.py [run-name ...]  (default: all RUNS)

Runs are kept short (~45s) with cooldowns; a lost Pi aborts the profile
(story-6b Pi-safety rule).
"""

import os
import re
import signal
import statistics
import subprocess
import sys
import time

PI = "%s@%s" % (os.environ["MORSE_PI_USER"], os.environ["MORSE_PI_HOST"]) \
    if "MORSE_PI_USER" in os.environ else os.environ.get("MORSE_PI_HOST", "")
GAME = "/home/moonug/morse-pi1/morse-pi1"
LOG = "/tmp/morse-egg-profile.log"

RUNS = [
    ("baseline", {}),
    ("no-crt", {"MORSE_NO_CRT": "1"}),
    ("blank-crt-only", {"MORSE_EGG_BLANK": "1"}),
    ("no-neon", {"MORSE_EGG_NO_NEON": "1"}),
    ("no-trails", {"MORSE_EGG_NO_TRAILS": "1"}),
    ("no-flux", {"MORSE_EGG_NO_FLUX": "1"}),
    # Round 2: the interaction runs (round 1 showed CRT alone and scene
    # alone are each ~10ms, neon+CRT together 94-164ms).
    ("flat-crt", {"MORSE_CRT_FLAT": "1"}),
    ("core-only", {"MORSE_EGG_NO_HALO_BLIT": "1"}),
    ("halo-only", {"MORSE_EGG_NO_CORE": "1"}),
    # Round 3: the fix A/B — egg frame cache on (baseline) vs off.
    ("egg-no-cache", {"MORSE_EGG_NO_CACHE": "1"}),
]

COOLDOWN_S = 15
# src/egg.rs DURATION = 13.0 (egg lifetime is wall-clock); +3s margin.
EGG_WAIT_S = 16

INJECT_88 = r"""
import socket, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
def key(d):
    s.sendto(b"DOWN", ("127.0.0.1", 5005)); time.sleep(0.05)
    s.sendto(("UP %s" % d).encode(), ("127.0.0.1", 5005)); time.sleep(0.25)
for _ in range(2):  # "8" = ---.. , twice
    for el in "---..":
        key(0.08 if el == "." else 0.5)
    time.sleep(0.9)
"""

# Rust Duration debug units: ns below 1us (the cache-hit path approaches
# zero), then us/ms/s.
EGG_LINE = re.compile(r"trace: egg frame took ([\d.]+)(m?s|\u00b5s|ns|s) t=([\d.]+)")


def ssh(cmd, timeout=40, check=True):
    argv = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", PI, cmd]
    try:
        r = subprocess.run(argv, capture_output=True, text=True,
                           timeout=timeout)
    except subprocess.TimeoutExpired:
        r = subprocess.CompletedProcess(argv, 124, "", "ssh timed out")
    if check and r.returncode != 0:
        raise SystemExit(f"ssh failed ({r.returncode}): {cmd}\n{r.stderr.strip()}")
    return r


def to_ms(value, unit):
    v = float(value)
    if unit == "s":
        return v * 1000.0
    if unit.startswith("\u00b5") or unit == "us":
        return v / 1000.0
    if unit == "ns":
        return v / 1_000_000.0
    return v


def pct(data, p):
    if not data:
        return float("nan")
    data = sorted(data)
    k = (len(data) - 1) * p
    lo, hi = int(k), min(int(k) + 1, len(data) - 1)
    return data[lo] + (data[hi] - data[lo]) * (k - lo)


def parse(log):
    frames = []  # (cpu_ms, t)
    for line in log.splitlines():
        m = EGG_LINE.search(line)
        if m:
            frames.append((to_ms(m.group(1), m.group(2)), float(m.group(3))))
    if len(frames) < 10:
        return None
    walls = [round((b[1] - a[1]) * 1000.0, 1)
             for a, b in zip(frames, frames[1:]) if b[1] > a[1]]
    def med(xs):
        return statistics.median(xs) if xs else float("nan")
    # Phase boundary = src/egg.rs ACCEL (3.2s): below is the flux
    # capacitor, at/above the time circuits (+trails/flash at the start).
    accel = [c for c, t in frames if t < 3.2]
    circ = [c for c, t in frames if t >= 3.2]
    return {
        "frames": len(frames),
        "cpu_med": med([c for c, _ in frames]),
        "cpu_p95": pct([c for c, _ in frames], 0.95),
        "wall_med": med(walls),
        "wall_p95": pct(walls, 0.95),
        "accel_med": med(accel),
        "circ_med": med(circ),
    }


def one_run(name, env):
    envs = " ".join(f"{k}={v}" for k, v in env.items())
    ssh(f"pkill -f '^{GAME}' 2>/dev/null; rm -f {LOG}; true")
    # exec so the cmdline is the bare GAME path matching the anchored
    # pkill cleanup (an env-led cmdline leaks past it).
    ssh(f"setsid nohup bash -c 'DISPLAY=:0 MORSE_TRACE=1 {envs} exec {GAME}' "
        f"</dev/null >{LOG} 2>&1 & sleep 0.5; echo started")
    # Boot: audio init + power-on. Poll for the menu being up.
    for _ in range(24):
        time.sleep(2.5)
        if "audio init done" in ssh(f"cat {LOG} 2>/dev/null", check=False).stdout:
            break
    else:
        raise SystemExit(f"{name}: game did not finish audio init in 60s")
    time.sleep(5)  # power-on animation + settle
    ssh(f"python3 - <<'EOF'{INJECT_88}EOF", timeout=30)
    time.sleep(EGG_WAIT_S)
    ssh(f"pkill -f '^{GAME}'; sleep 1; true", check=False)
    log = ssh(f"cat {LOG}", check=False).stdout
    temp = ssh("vcgencmd measure_temp", check=False).stdout.strip()
    stats = parse(log)
    if stats is None:
        raise SystemExit(f"{name}: too few egg frames in log:\n{log[-800:]}")
    print(f"{name:15s} frames={stats['frames']:3d} "
          f"cpu med={stats['cpu_med']:6.1f} p95={stats['cpu_p95']:6.1f} | "
          f"wall med={stats['wall_med']:6.1f} p95={stats['wall_p95']:6.1f} | "
          f"accel={stats['accel_med']:6.1f} circ={stats['circ_med']:6.1f}  [{temp}]",
          flush=True)
    return stats


def restore_kiosk(was_active):
    if not was_active:
        return
    ssh("sudo systemctl start morse-game.service", check=False)
    for _ in range(24):
        if ssh("systemctl is-active --quiet morse-game.service",
               check=False).returncode == 0:
            return
        time.sleep(5)
    print("FAIL: morse-game.service did not reach active after restore "
          "— start it manually", file=sys.stderr)


def main():
    if not PI or PI.endswith("@"):
        raise SystemExit("set MORSE_PI_HOST (and optionally MORSE_PI_USER)")
    signal.signal(signal.SIGTERM,
                  lambda *_: (_ for _ in ()).throw(SystemExit(143)))
    only = sys.argv[1:] or None
    if only:
        unknown = [n for n in only if n not in {name for name, _ in RUNS}]
        if unknown:
            raise SystemExit(f"unknown run names: {', '.join(unknown)} "
                             f"(known: {', '.join(name for name, _ in RUNS)})")
    if ssh("pgrep -f key_bridge.py", check=False).returncode != 0:
        raise SystemExit("key bridge not running on the Pi")
    if ssh("systemctl is-active morse-xorg", check=False).stdout.strip() != "active":
        raise SystemExit("morse-xorg not active on the Pi")
    if ssh(f"test -x {GAME}", check=False).returncode != 0:
        raise SystemExit(f"{GAME} missing on the Pi")
    kiosk_was_active = ssh(
        "systemctl show -p ActiveState --value morse-game.service",
        check=False).stdout.strip() in ("active", "activating")
    results = {}
    try:
        # Stop the kiosk unit so exactly one instance binds UDP 5005
        # (the profile game must receive the injected "88").
        if kiosk_was_active:
            ssh("sudo systemctl stop morse-game.service")
        for name, env in RUNS:
            if only and name not in only:
                continue
            results[name] = one_run(name, env)
            if ssh("true", check=False).returncode != 0:
                raise SystemExit("Pi went offline mid-profile — STOP, hardware look (story rule)")
            time.sleep(COOLDOWN_S)
    finally:
        # Never leave the game running on the Pi after a failed run;
        # hand UDP 5005 back to the kiosk unit it came from.
        ssh(f"pkill -f '^{GAME}' 2>/dev/null; true", check=False)
        ssh("for i in $(seq 1 15); do pgrep -x morse-pi1 >/dev/null || "
            "break; sleep 1; done; true", check=False)
        restore_kiosk(kiosk_was_active)
    base = results.get("baseline")
    if base and len(results) > 1:
        print("\nshares vs baseline (wall median, ms):")
        for name, st in results.items():
            if name != "baseline":
                print(f"  {name:15s} delta={base['wall_med'] - st['wall_med']:+6.1f}")


if __name__ == "__main__":
    main()
