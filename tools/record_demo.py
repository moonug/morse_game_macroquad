#!/usr/bin/env python3
"""Capture a live demo sequence locally for docs/demo.gif (+mp4).

Runs the game windowed on this machine with --record-frames (PNG per
second frame), drives it with the morse key over local UDP 5005:
menu ether life -> Radio School practice, keying the shown letters
correctly (read from the trace, like tools/e2e_practice_pi.py).
The game exits by itself at --seconds; frames land in
target/demo-frames/.

The local injector HOLDS the key for the real element duration
(DOWN, sleep(dur), UP <dur>) unlike the Pi drivers' pi_injector
(DOWN, sleep .05, UP <dur>): decoding uses the carried duration
either way, but tape ink marks are drawn from wall-clock press /
release times — with a .05s hold every dash renders as a dot.

At 1365x768 windowed (the kiosk's logical size — at 1280x720 the
renderer derives fewer rows and the ether monitor collapses).
Frames come from a render target at the exact logical size (the
--record-frames hook re-draws the tube pass there), so they are
always 1365x768 regardless of macOS window backing-store resizes.
Encode afterwards (first 21s: power-on, menu, practice letters):
  ffmpeg -y -framerate 30 -i target/demo-frames/f%05d.png -filter_complex "[0:v]fps=12,scale=960:-1:flags=lanczos,split[x][y];[x]palettegen=stats_mode=diff[p];[y][p]paletteuse=dither=bayer:bayer_scale=5" -frames:v 252 docs/demo.gif
  ffmpeg -y -framerate 30 -i target/demo-frames/f%05d.png -vf "fps=15,scale=960:-1:flags=lanczos" -frames:v 315 docs/demo.mp4
"""

import base64
import os
import re
import select
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
sys.path.insert(0, HERE)
from pi_injector import MORSE  # noqa: E402

BIN = os.path.join(REPO, "target", "release", "morse-pi1")
FRAMES = os.path.join(REPO, "target", "demo-frames")
LOG = os.path.join(REPO, "target", "demo.log")
SECONDS = 40

# Local real-hold injector (see module docstring for why it differs
# from pi_injector.INJECTOR). One morse code per stdin line, "ok" ack.
INJECTOR = r"""
import socket, sys, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
def key(d):
    s.sendto(b"DOWN", ("127.0.0.1", 5005)); time.sleep(d)
    s.sendto(("UP %s" % d).encode(), ("127.0.0.1", 5005)); time.sleep(0.25)
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    for el in line:
        key(0.08 if el == "." else 0.5)
    time.sleep(0.9)  # letter gap, so the decoder settles the letter
    print("ok", flush=True)
"""

KOCH_RE = re.compile(r"trace: practice koch:(\S):[a-z]+:(\d+):(\d+):(\w+)")


class Fail(Exception):
    pass


def log_text():
    try:
        with open(LOG) as fh:
            return fh.read()
    except FileNotFoundError:
        return ""


def wait_log(pattern, timeout_s, what):
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        if pattern in log_text():
            return
        time.sleep(0.5)
    raise Fail(f"timed out ({timeout_s}s) waiting for {what}; see {LOG}")


def wait_koch(completed, timeout_s, what):
    """Wait for a koch trace line showing `completed` correct letters;
    return the letter it shows next. Only white lines count: green is
    the just-answered letter (next letter arrives 0.75s later) — keying
    from it replays the old letter against the new one."""
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        hits = [m for m in KOCH_RE.finditer(log_text())
                if int(m.group(2)) == completed and m.group(4) == "white"]
        if hits:
            return hits[-1].group(1)
        time.sleep(0.5)
    raise Fail(f"timed out ({timeout_s}s) waiting for {what}; see {LOG}")


class Keyer:
    """Local morse injector over UDP 5005 (real-hold variant above)."""

    def __init__(self):
        source = base64.b64encode(INJECTOR.encode()).decode()
        self.proc = subprocess.Popen(
            [sys.executable, "-u", "-c",
             "import base64;exec(base64.b64decode('" + source + "'))"],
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
    if not os.path.exists(BIN):
        raise Fail(f"{BIN} missing; run cargo build --release --bin morse-pi1 first")
    subprocess.run(["rm", "-rf", FRAMES])
    os.makedirs(FRAMES)
    env = dict(os.environ, MORSE_WINDOWED="1", MORSE_TRACE="1")
    with open(LOG, "w") as log:
        game = subprocess.Popen(
            [BIN, "--record-frames", FRAMES, "--seconds", str(SECONDS),
             "--width", "1365", "--height", "768"],
            env=env, stdout=log, stderr=subprocess.STDOUT, cwd=REPO,
        )
    keyer = Keyer()
    try:
        wait_log("audio init done", 90, "audio init")
        time.sleep(3)  # menu ether life: stations, teleprinter, lamps
        keyer.key(".-.", "R practice")
        wait_log("state Practice", 30, "practice screen")
        # Koch: read the shown letter from the trace, key it right.
        for done in range(4):
            letter = wait_koch(done, 30, f"koch letter after {done}")
            if letter == "?":
                raise Fail("koch letter masked in trace")
            keyer.key(MORSE[letter], f"koch letter {letter}")
            wait_koch(done + 1, 30, f"koch completed={done + 1}")
        time.sleep(3)  # tape creep with the marks we just keyed
    finally:
        keyer.stop()
    try:
        game.wait(timeout=SECONDS + 30)
    except subprocess.TimeoutExpired:
        game.kill()
        raise Fail(f"game did not exit within --seconds+30; see {LOG}")
    frames = sorted(f for f in os.listdir(FRAMES) if f.endswith(".png"))
    if len(frames) < 100:
        raise Fail(f"only {len(frames)} frames recorded; see {LOG}")
    print(f"recorded {len(frames)} frames -> {FRAMES}")


if __name__ == "__main__":
    try:
        main()
    except Fail as error:
        print(f"FAIL: {error}", file=sys.stderr)
        sys.exit(1)
