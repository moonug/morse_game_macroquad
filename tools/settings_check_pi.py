#!/usr/bin/env python3
"""Settings screen check on the Pi, driven only by the morse key (UDP).

Keys P (.--.) in the main menu to open Settings, toggles CRT / KEY
SOUND / ETHER with dot/dash navigation + AR apply, verifies the
trace lines and settings.json, toggles everything back, leaves via
SK. The pre-existing settings.json (if any) is restored afterwards.

Exit 0 when every step's trace line was seen and the file matches.
"""

import json
import os
import signal
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pi_injector import INJECTOR  # noqa: E402

PI = "%s@%s" % (os.environ["MORSE_PI_USER"], os.environ["MORSE_PI_HOST"]) \
    if "MORSE_PI_USER" in os.environ else os.environ.get("MORSE_PI_HOST", "")
GAME = "/home/moonug/morse-pi1/morse-pi1"
LOG = "/tmp/morse-settings-check.log"
SETTINGS = "~/.local/share/morse-pi1/settings.json"


def ssh(cmd, timeout=40, check=True):
    argv = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", PI, cmd]
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        r = subprocess.CompletedProcess(argv, 124, "", "ssh timed out")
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
    ssh(f"printf '%s\\n' '{code}' | python3 /tmp/morse-injector.py", timeout=30)


def read_settings():
    out = ssh(f"cat {SETTINGS} 2>/dev/null || true", check=False).stdout
    return out


def restore_kiosk(was_active):
    if not was_active:
        return
    ssh("sudo systemctl start morse-game.service", check=False)
    for _ in range(24):
        if ssh("systemctl is-active --quiet morse-game.service",
               check=False).returncode == 0:
            return
        time.sleep(5)
    print("FAIL: morse-game.service did not reach active after restore",
          file=sys.stderr)


def main():
    if not PI or PI.endswith("@"):
        raise SystemExit("set MORSE_PI_HOST (and optionally MORSE_PI_USER)")
    signal.signal(signal.SIGTERM,
                  lambda *_: (_ for _ in ()).throw(SystemExit(143)))
    if ssh("systemctl is-active morse-bridge.service",
           check=False).stdout.strip() != "active":
        raise SystemExit("key bridge not running on the Pi")
    if ssh("systemctl is-active morse-xorg", check=False).stdout.strip() != "active":
        raise SystemExit("morse-xorg not active on the Pi")
    if ssh(f"test -x {GAME}", check=False).returncode != 0:
        raise SystemExit(f"{GAME} missing on the Pi")
    kiosk_was_active = ssh(
        "systemctl show -p ActiveState --value morse-game.service",
        check=False).stdout.strip() in ("active", "activating")
    saved_settings = read_settings()
    try:
        ssh(f"cat > /tmp/morse-injector.py <<'EOF'{INJECTOR}EOF")
        if kiosk_was_active:
            ssh("sudo systemctl stop morse-game.service")
        ssh(f"pkill -f '^{GAME}' 2>/dev/null; rm -f {LOG}; true")
        ssh(f"setsid nohup bash -c 'DISPLAY=:0 MORSE_TRACE=1 exec {GAME}' "
            f"</dev/null >{LOG} 2>&1 & sleep 0.5; echo started")
        time.sleep(2)
        if ssh(f"pgrep -f '^{GAME}'", check=False).returncode != 0:
            raise SystemExit("game died on launch; tail:\n" +
                             ssh(f"tail -5 {LOG} 2>/dev/null",
                                 check=False).stdout.strip())
        wait_log("audio init done", 90, "audio init")
        # Settle: a ~10s post-init frame stall can split the keyed
        # letter (observed 2026-12-14 on the practice driver).
        time.sleep(10)

        key(".--.")  # P: open Settings
        wait_log("state Settings", 60, "settings screen")
        print("Settings opened by keying P", flush=True)

        # Expectations follow the snapshot: the operator may have
        # toggled rows by hand since the last check (persistence!).
        snap = json.loads(saved_settings) if saved_settings.strip() else {}
        base = {k: snap.get(k, True) for k in
                ("crt", "sidetone", "ether", "music", "sound")}
        onoff = lambda v: "on" if v else "off"

        key(".-.-.")  # AR: CRT flips (row 0 selected)
        wait_log(f"setting CRT TUBE={onoff(not base['crt'])}", 30, "CRT flip")
        key(".-.-.")  # AR: CRT back
        wait_log(f"setting CRT TUBE={onoff(base['crt'])}", 30, "CRT back")

        key(".")       # next row: KEY SOUND
        key(".-.-.")
        wait_log(f"setting KEY SOUND={onoff(not base['sidetone'])}", 30,
                 "KEY SOUND flip")

        key(".")       # next row: ETHER
        key(".-.-.")
        wait_log(f"setting ETHER={onoff(not base['ether'])}", 30, "ETHER flip")

        data = json.loads(read_settings())
        expected = dict(base, sidetone=not base["sidetone"],
                        ether=not base["ether"])
        assert data == expected, f"unexpected settings.json: {data}"
        print(f"settings.json persisted: {data}", flush=True)

        key(".-.-.")   # ETHER back
        wait_log(f"setting ETHER={onoff(base['ether'])}", 30, "ETHER back")
        key("-")       # previous row: KEY SOUND
        key(".-.-.")   # KEY SOUND back
        wait_log(f"setting KEY SOUND={onoff(base['sidetone'])}", 30,
                 "KEY SOUND back")

        key("...-.-")  # SK: back to menu
        wait_log("state MainMenu", 30, "menu after SK")
        print("Settings check PASS", flush=True)
    finally:
        ssh(f"pkill -f '^{GAME}' 2>/dev/null; sleep 1; true", check=False)
        # Restore the operator's previous settings file verbatim.
        if saved_settings.strip():
            ssh(f"printf '%s' '{saved_settings}' > {SETTINGS}", check=False)
        else:
            ssh(f"rm -f {SETTINGS}", check=False)
        restore_kiosk(kiosk_was_active)
    return 0


if __name__ == "__main__":
    sys.exit(main())
