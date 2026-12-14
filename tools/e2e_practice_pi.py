#!/usr/bin/env python3
"""Practice E2E on the Pi 1B with the real UDP key path.

Drives the game on the Pi (Xorg, MORSE_TRACE=1) by injecting key datagrams
(DOWN / UP <seconds>) to UDP 127.0.0.1:5005 — the same protocol the GPIO key
bridge speaks — and asserts state transitions, scoring, ear-mode reveal and
ether save/restore from the trace log. No test-only code paths in the game.

Scenario (story 3-practice-e2e-on-pi):
  menu --R--> practice (koch) --shown letter--> completed+1, green
  --wrong letter--> errors+1, red --BT--> free --BT--> ear (letter masked)
  --key a letter--> reveal per reference, result counted
  --AR--> replay --HH--> clear
  ether desync sequence: --BT--> koch --AS(off)--> --BT BT--> ear (muted)
  --SK--> menu, ether restored to off per reference
Artifacts (target/e2e-practice/): trace.log from the tested session, and
practice-boot.png — a fresh deterministic boot capture of the practice
screen, not the tested session's framebuffer.

Usage: python3 tools/e2e_practice_pi.py [--host PI_HOST] [--user PI_USER]
       (host from MORSE_PI_HOST if --host is omitted)
Exits 0 on pass, 1 on failure (preflight errors are explicit, never a hang).
"""

import argparse
import base64
import os
import re
import select
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

# Persistent kiosk path (story 7): /tmp is tmpfs and is wiped on
# reboot; deploy via tools/deploy_pi.sh. The manual /tmp flow stays a
# dev-only path.
GAME = "/home/moonug/morse-pi1/morse-pi1"
GAME_LOG = "/tmp/morse-e2e.log"
GAME_SHOT = "/tmp/morse-e2e-practice.png"

MORSE = {
    "A": ".-", "B": "-...", "C": "-.-.", "D": "-..", "E": ".", "F": "..-.",
    "G": "--.", "H": "....", "I": "..", "J": ".---", "K": "-.-", "L": ".-..",
    "M": "--", "N": "-.", "O": "---", "P": ".--.", "Q": "--.-", "R": ".-.",
    "S": "...", "T": "-", "U": "..-", "V": "...-", "W": ".--", "X": "-..-",
    "Y": "-.--", "Z": "--..",
}
# Matches morse.rs: HH is the 8-dot error prosign, SK is ...-.-.
PROSIGN = {"BT": "-...-", "SK": "...-.-", "AR": ".-.-.", "HH": "........", "AS": ".-..."}

# Runs on the Pi; one morse code per stdin line, "ok" per line on stdout.
# Timings match /tmp/inject_start_pi.py: the UP datagram carries the element
# duration, so decode does not depend on ssh latency.
# Timing contract shared with tools/e2e_crt_pi.py — update both.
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
    time.sleep(0.9)  # letter gap, so the decoder settles the letter
    print("ok", flush=True)
"""


class Fail(Exception):
    pass


def run(cmd, timeout, what):
    """subprocess.run that raises Fail instead of leaking tracebacks."""
    try:
        result = subprocess.run(
            cmd, capture_output=True, text=True, timeout=timeout
        )
    except subprocess.TimeoutExpired:
        raise Fail(f"{what} timed out after {timeout}s")
    except OSError as error:
        raise Fail(f"{what} could not start: {error}")
    if result.returncode != 0:
        raise Fail(f"{what} failed ({result.returncode}): {result.stderr.strip()}")
    return result


class Pi:
    def __init__(self, host, user):
        self.target = f"{user}@{host}" if user else host

    def ssh(self, cmd, check=True, timeout=90):
        # The Pi 1B's sshd can take tens of seconds to answer while the
        # kiosk game and Xorg keep the single core busy, and the ethernet
        # link drops ~10% of packets under that load.
        argv = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=60",
                self.target, cmd]
        if check:
            return run(argv, timeout, f"ssh {cmd!r}")
        try:
            return subprocess.run(
                argv, capture_output=True, text=True, timeout=timeout
            )
        except (subprocess.TimeoutExpired, OSError) as error:
            return subprocess.CompletedProcess(argv, 1, "", str(error))

    def scp_from(self, remote, local, timeout=60):
        run(["scp", "-o", "BatchMode=yes", f"{self.target}:{remote}",
             str(local)], timeout, f"scp {remote}")


class TraceLog:
    """Follows the game log over a persistent ssh tail -F."""

    def __init__(self, pi):
        self.pi = pi
        self.lines = []
        self.lock = threading.Lock()
        self.proc = subprocess.Popen(
            ["ssh", "-o", "BatchMode=yes", pi.target,
             f"tail -n +1 -F {GAME_LOG} 2>/dev/null"],
            stdout=subprocess.PIPE, text=True,
        )
        self.pos = 0
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.proc.stdout:
            with self.lock:
                self.lines.append(line.rstrip())

    def wait_for(self, pattern, timeout, what):
        deadline = time.monotonic() + timeout
        regex = re.compile(pattern)
        while time.monotonic() < deadline:
            with self.lock:
                while self.pos < len(self.lines):
                    line = self.lines[self.pos]
                    self.pos += 1
                    match = regex.search(line)
                    if match:
                        return match, line
            time.sleep(0.2)
        raise Fail(f"timed out ({timeout}s) waiting for {what} ({pattern!r})")

    def stop(self):
        self.proc.terminate()
        # terminate() kills the local ssh; the remote tail -F survives it.
        self.pi.ssh(f"pkill -f 'tail -n .1 -F {GAME_LOG}' 2>/dev/null; true",
                    check=False)


class Keyer:
    def __init__(self, pi):
        source = base64.b64encode(INJECTOR.encode()).decode()
        self.proc = subprocess.Popen(
            ["ssh", "-o", "BatchMode=yes", pi.target,
             "python3 -u -c \"import base64;exec(base64.b64decode('"
             + source + "'))\""],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0,
        )

    def key(self, code, what):
        self.proc.stdin.write(code.encode() + b"\n")
        self.proc.stdin.flush()
        deadline = time.monotonic() + 30
        buf = b""
        while time.monotonic() < deadline:
            ready, _, _ = select.select([self.proc.stdout], [], [], 1)
            if not ready:
                continue
            # os.read on the raw fd: no TextIOWrapper buffering to hide
            # the ack from select.
            chunk = os.read(self.proc.stdout.fileno(), 4096)
            if not chunk:
                break
            buf += chunk
            if b"ok" in buf:
                return
        raise Fail(f"injector did not ack keying {what} ({code!r})")

    def stop(self):
        self.proc.terminate()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default=os.environ.get("MORSE_PI_HOST"))
    parser.add_argument("--user", default=os.environ.get("MORSE_PI_USER"))
    parser.add_argument("--artifacts", default="target/e2e-practice")
    args = parser.parse_args()
    if not args.host:
        sys.exit("set MORSE_PI_HOST or pass --host")
    artifacts = Path(args.artifacts)
    artifacts.mkdir(parents=True, exist_ok=True)

    pi = Pi(args.host, args.user)
    # SIGTERM (timeout/agent kill) must unwind through the finally below
    # so the kiosk restore runs; SIGINT already raises KeyboardInterrupt.
    signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(SystemExit(143)))
    log = keyer = None
    kiosk_was_active = False
    try:
        # Preflight: fail fast with a clear error, never a hang. Retried:
        # a busy Pi 1B routinely refuses the first connection attempts.
        reachable = False
        for _ in range(5):
            if pi.ssh("true", check=False).returncode == 0:
                reachable = True
                break
            time.sleep(10)
        if not reachable:
            raise Fail(f"cannot reach {args.user}@{args.host} over ssh "
                       "(BatchMode; check the host is up)")
        # Prior kiosk state AFTER reachability is confirmed (a transient
        # first-probe failure would read as 'down'), so the finally
        # restores exactly what it found. A kiosk whose boot probes still
        # run reports 'activating', not 'active' — counting it as down
        # both races UDP 5005 and leaves the killed kiosk un-restarted.
        state = pi.ssh("systemctl show -p ActiveState --value "
                       "morse-game.service",
                       check=False).stdout.strip()
        kiosk_was_active = state in ("active", "activating")
        if pi.ssh("systemctl is-active morse-bridge.service",
                  check=False).returncode != 0:
            raise Fail(f"key bridge not running on {args.host} "
                       "(start: sudo systemctl start morse-bridge.service)")
        if pi.ssh("pgrep -x Xorg", check=False).returncode != 0:
            raise Fail(f"Xorg not running on {args.host} (morse-xorg.service)")
        if pi.ssh(f"test -x {GAME}", check=False).returncode != 0:
            raise Fail(f"{GAME} missing on {args.host} — build per "
                       "docs/armv6-build.md and deploy with "
                       "tools/deploy_pi.sh")

        # Fresh game under Xorg with tracing, detached from this ssh
        # session. The kiosk unit is stopped first so exactly one
        # instance binds UDP 5005; finally restores its prior state.
        if kiosk_was_active:
            pi.ssh("sudo systemctl stop morse-game.service")
            if pi.ssh("systemctl is-active --quiet morse-game.service",
                      check=False).returncode == 0:
                raise Fail("morse-game.service still active after stop — "
                           "kiosk instance would race UDP 5005")
        # exec so the process cmdline is the bare GAME path: the anchored
        # pkill ^GAME in cleanup must match THIS game. (With an `env`-led
        # cmdline the pkill missed it, the game leaked past the run holding
        # UDP 5005, and the kiosk restarted with a dead bridge.)
        pi.ssh(f"pkill -f '^{GAME}' 2>/dev/null; rm -f {GAME_LOG}; true")
        pi.ssh(f"setsid nohup bash -c 'DISPLAY=:0 MORSE_TRACE=1 exec {GAME}' "
               f"</dev/null >{GAME_LOG} 2>&1 & sleep 0.5; echo started")

        log = TraceLog(pi)
        keyer = Keyer(pi)

        log.wait_for(r"trace: state MainMenu", 120, "main menu after startup")
        # Audio init is sliced across frames; Done must fire or the tube
        # stays dark and audio dead while later waits still pass.
        log.wait_for(r"trace: audio init done", 120, "audio init complete")

        # Enter practice with R.
        keyer.key(MORSE["R"], "R")
        log.wait_for(r"trace: state Practice", 60, "practice state")

        # Koch: the shown letter (deterministic, seed 7) keyed right scores.
        match, line = log.wait_for(
            r"trace: practice koch:(\S):[a-z]+:0:0:\w+", 60, "first koch letter")
        first = match.group(1)
        if first == "?":
            raise Fail(f"koch letter masked in trace: {line}")
        keyer.key(MORSE[first], f"koch letter {first}")
        log.wait_for(r"trace: practice koch:\S:[a-z]+:1:0:green", 60,
                     "practice_completed=1 after correct answer")

        # A deliberately wrong letter scores an error.
        match, _ = log.wait_for(r"trace: practice koch:(\S):[a-z]+:1:0:\w+",
                                30, "next koch letter")
        wrong = "A" if match.group(1) != "A" else "B"
        keyer.key(MORSE[wrong], f"wrong letter {wrong}")
        log.wait_for(r"trace: practice koch:\S:[a-z]+:1:1:red", 60,
                     "practice_errors=1 after wrong answer")

        # BT cycles koch -> free -> ear.
        keyer.key(PROSIGN["BT"], "BT")
        log.wait_for(r"trace: game command 'next' on Practice", 60,
                     "BT command dispatch")
        log.wait_for(r"trace: practice free:", 60, "free mode")
        keyer.key(PROSIGN["BT"], "BT")
        # 120s: the ssh log tail stalls seconds per lost packet on the
        # loaded Pi link; the game event itself lands ~1s after the key.
        match, line = log.wait_for(r"trace: practice ear:(\S):false:0:0:\w+",
                                   120, "ear mode")
        if match.group(1) != "?":
            raise Fail(f"unrevealed ear letter leaked in trace: {line}")

        # Keying a letter in ear reveals per the reference and counts
        # (a correct answer reveals at once; two misses reveal). The waits
        # must be short: the game idles back to the menu after 90 s
        # without input (IDLE_RETURN_SECONDS), so answers have to land
        # well inside that window.
        for attempt in range(3):
            keyer.key(MORSE["A"], "ear answer")
            try:
                log.wait_for(r"trace: practice ear:\S:true:", 20,
                             "ear reveal")
                break
            except Fail:
                if attempt == 2:
                    raise Fail("ear letter never revealed after 3 answers")

        # Replay and clear dispatch in ear.
        keyer.key(PROSIGN["AR"], "AR")
        log.wait_for(r"trace: game command 'replay' on Practice", 60,
                     "AR replay dispatch")
        keyer.key(PROSIGN["HH"], "HH")
        log.wait_for(r"trace: game command 'clear' on Practice", 60,
                     "HH clear dispatch")

        # Ether desync sequence: AS off in koch, BT BT into ear, SK out.
        # Leaving ear must restore the user's ether state (off), not a
        # hardcoded on.
        keyer.key(PROSIGN["BT"], "BT")
        log.wait_for(r"trace: practice koch:", 60, "back to koch mode")
        keyer.key(PROSIGN["AS"], "AS")
        log.wait_for(r"trace: ether off", 60, "AS toggles ether off")
        keyer.key(PROSIGN["BT"], "BT")
        log.wait_for(r"trace: practice free:", 60, "free mode again")
        keyer.key(PROSIGN["BT"], "BT")
        # The mute effect traces before the new mode's first practice line.
        log.wait_for(r"trace: ether set false", 60, "ear mutes the ether")
        log.wait_for(r"trace: practice ear:", 60, "ear mode again")
        keyer.key(PROSIGN["SK"], "SK")
        log.wait_for(r"trace: game command 'back' on Practice", 60,
                     "SK back dispatch")
        # The restore effect traces before the state-change line.
        log.wait_for(r"trace: ether set false", 60,
                     "leaving ear restores ether off")
        log.wait_for(r"trace: state MainMenu", 60, "main menu after SK")

        # Artifacts: the tested session's trace, and a fresh deterministic
        # boot capture of the practice screen (not the session framebuffer).
        pi.ssh(f"pkill -f '^{GAME}'; sleep 1; true")
        pi.scp_from(GAME_LOG, artifacts / "trace.log", timeout=30)
        pi.ssh(f"DISPLAY=:0 {GAME} --no-bridge --frames 3 "
               f"--screenshot {GAME_SHOT} --screen practice", timeout=60)
        pi.scp_from(GAME_SHOT, artifacts / "practice-boot.png")
        print(f"PASS: practice E2E on {args.host}; artifacts in {artifacts}/")
        return 0
    except Fail as failure:
        print(f"FAIL: {failure}", file=sys.stderr)
        # Keep the session log for post-mortem even on failure.
        try:
            pi.scp_from(GAME_LOG, artifacts / "trace.log", timeout=30)
        except Fail:
            pass
        return 1
    finally:
        if keyer:
            keyer.stop()
        if log:
            log.stop()
        # Kill only the game we started; the key bridge stays up.
        # Wait for the process to exit so it cannot still hold UDP 5005
        # when the kiosk game starts back.
        pi.ssh(f"pkill -f '^{GAME}' 2>/dev/null; true", check=False)
        pi.ssh("for i in $(seq 1 15); do pgrep -x morse-pi1 >/dev/null || "
               "break; sleep 1; done; true", check=False)
        if pi.ssh("pgrep -x morse-pi1", check=False).returncode == 0:
            print("FAIL: test game still alive after 15s — UDP 5005 may "
                  "race the kiosk restart", file=sys.stderr)
        # Restore the kiosk only if it was running before our stop, and
        # verify: a single unchecked start was the old failure mode (the
        # Pi's sshd can deny exactly this call under load).
        if kiosk_was_active:
            pi.ssh("sudo systemctl start morse-game.service", check=False)
            for _ in range(24):
                if pi.ssh("systemctl is-active --quiet morse-game.service",
                          check=False).returncode == 0:
                    break
                time.sleep(5)
            else:
                print("FAIL: morse-game.service did not reach active "
                      "after restore — start it manually",
                      file=sys.stderr)


if __name__ == "__main__":
    sys.exit(main())
