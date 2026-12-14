#!/usr/bin/env python3
"""Capture a live demo sequence locally for docs/demo.gif (+mp4).

Runs the game windowed on this machine with --record-frames (PNG per
second frame), drives it with the morse key over local UDP 5005
(the shared pi_injector snippet, unchanged): menu ether life ->
START -> stamp -> callsign -> Ready -> key check -> Playing with a
few keyed letters. The game exits by itself at --seconds; frames
land in target/demo-frames/.

Encode afterwards (verify the frames are all 1280x720 first —
the macOS window backing store occasionally resizes a few frames
in, which needs a crop + -start_number past the resize):
  ffmpeg -y -framerate 30 -i target/demo-frames/f%05d.png -filter_complex "[0:v]fps=12,scale=960:-1:flags=lanczos,split[x][y];[x]palettegen=stats_mode=diff[p];[y][p]paletteuse=dither=bayer:bayer_scale=5" docs/demo.gif
  ffmpeg -y -framerate 30 -i target/demo-frames/f%05d.png -vf "fps=15,scale=960:-1:flags=lanczos" -c:v libx264 -crf 23 -pix_fmt yuv420p docs/demo.mp4
"""

import base64
import os
import select
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
sys.path.insert(0, HERE)
from pi_injector import INJECTOR, MORSE  # noqa: E402

BIN = os.path.join(REPO, "target", "release", "morse-pi1")
FRAMES = os.path.join(REPO, "target", "demo-frames")
LOG = os.path.join(REPO, "target", "demo.log")
SECONDS = 40


class Fail(Exception):
    pass


def wait_log(pattern, timeout_s, what):
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        try:
            with open(LOG) as fh:
                if pattern in fh.read():
                    return
        except FileNotFoundError:
            pass
        time.sleep(0.5)
    raise Fail(f"timed out ({timeout_s}s) waiting for {what}; see {LOG}")


class Keyer:
    """Local morse injector: same snippet/timing as the Pi drivers,
    talking to the game's UDP 5005 on this machine."""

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
        # Windowed at the kiosk's logical 1365x768 (not 1280x720):
        # renderer rows derive from logical height, and at 720 the
        # ether monitor collapses to one teleprinter line and the
        # MORSE INPUT label rides onto the dial. 1365x768 windowed
        # reproduces the fullscreen kiosk layout pixel-for-pixel.
        game = subprocess.Popen(
            [BIN, "--record-frames", FRAMES, "--seconds", str(SECONDS),
             "--width", "1365", "--height", "768"],
            env=env, stdout=log, stderr=subprocess.STDOUT, cwd=REPO,
        )
    keyer = Keyer()
    try:
        wait_log("audio init done", 90, "audio init")
        time.sleep(4)  # menu ether life: stations, teleprinter, lamps
        keyer.key("...", "S start")
        wait_log("state DifficultySelect", 30, "difficulty select")
        keyer.key("-.", "N easy")
        wait_log("state NicknameInput", 30, "callsign screen")
        time.sleep(2)  # stamp animation
        keyer.key(".", "callsign char")
        keyer.key(".-.-.", "AR confirm")
        wait_log("state Ready", 30, "ready screen")
        keyer.key(".", "key check dot")
        keyer.key("-", "key check dash")
        keyer.key(".", "key check dot 2")
        wait_log("state Playing", 60, "playing")
        for ch in "MORSE":
            keyer.key(MORSE[ch], f"letter {ch}")
        # No HH error prosign: its tube glitch tears frame edges for
        # several frames and reads as cropping damage in a GIF.
        time.sleep(4)  # tape creep + fuse burn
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
