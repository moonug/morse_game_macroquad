#!/usr/bin/env python3
"""Capture a live demo sequence locally for docs/demo.gif (+mp4).

Runs the game windowed on this machine with --record-frames (PNG per
second frame), drives it with the morse key over local UDP 5005:
menu ether life -> Radio School practice (shown letters keyed back
from the trace) -> SK to menu -> START SHIFT, Telegrapher class ->
callsign DEMO -> key check -> Playing: the whole telegram keyed
back word by word (from the trace) until delivered, then idle
keepalive letters until the real shift timer ends it -> ShiftEnd ->
QSL card. The telegram pick is entropy-random, so the DEMO archive
is staged before launch (every historic telegram except
"1844 S. MORSE, FIRST TELEGRAM" marked collected, leaving
WHAT HATH GOD WROUGHT as the fresh pick; ~76% per attempt, armed
SK-abort retries cover the rest) and restored afterwards along
with the score table. The driver stops the game after the card.
Frames land in target/demo-frames/; the encode (below) cuts the
idle tail out.

The local injector HOLDS the key for the real element duration
(dot .09s / dash .36s, DOWN, sleep(dur), UP <dur>) unlike the Pi
drivers' pi_injector (DOWN, sleep .05, UP <dur>): decoding uses
the carried duration either way, but tape ink marks are drawn
from wall-clock press / release times — with a .05s hold every
dash renders as a dot. Playing/Practice letters go out FAST
(short settle) with the driver waiting for the trace line that
proves each letter committed, which keeps fast keying correct
despite the rhythm's initial 0.96s letter gap.

At 1365x768 windowed (the kiosk's logical size — at 1280x720 the
renderer derives fewer rows and the ether monitor collapses).
Frames come from a render target at the exact logical size (the
--record-frames hook re-draws the tube pass there), so they are
always 1365x768 regardless of macOS window backing-store resizes.
Encode afterwards as segments (bounds from the trace state times
in target/demo.log; they drift a few seconds between runs with
attempt retries): power-on/menu/practice, Ready + telegram words
1-2, words 3-4 + delivered banner, ShiftEnd/QSL:
  ffmpeg -y -framerate 30 -i target/demo-frames/f%05d.png -filter_complex "[0:v]split=4[a][b][c][d];[a]trim=start=1:end=18.4,setpts=PTS-STARTPTS[a1];[b]trim=start=30:end=47,setpts=PTS-STARTPTS[b1];[c]trim=start=47:end=59,setpts=PTS-STARTPTS[c1];[d]trim=start=160.6:end=170,setpts=PTS-STARTPTS[d1];[a1][b1][c1][d1]concat=n=4:v=1:a=0,fps=12,scale=960:-1:flags=lanczos,split[x][y];[x]palettegen=stats_mode=diff[p];[y][p]paletteuse=dither=bayer:bayer_scale=5" docs/demo.gif
  ffmpeg -y -framerate 30 -i target/demo-frames/f%05d.png -filter_complex "[0:v]split=4[a][b][c][d];[a]trim=start=1:end=18.4,setpts=PTS-STARTPTS[a1];[b]trim=start=30:end=47,setpts=PTS-STARTPTS[b1];[c]trim=start=47:end=59,setpts=PTS-STARTPTS[c1];[d]trim=start=160.6:end=170,setpts=PTS-STARTPTS[d1];[a1][b1][c1][d1]concat=n=4:v=1:a=0,fps=15,scale=960:-1:flags=lanczos" -c:v libx264 -crf 23 -pix_fmt yuv420p docs/demo.mp4
"""

import base64
import json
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
SECONDS = 600  # safety cap only; the driver stops the game after QSL
DESIRED_ID = "1844 S. MORSE, FIRST TELEGRAM"
DESIRED_FIRST_WORD = "WHAT"
DESIRED_WORDS = 4

# Local real-hold injector (see module docstring for why it differs
# from pi_injector.INJECTOR). One morse code per stdin line, "ok" ack.
INJECTOR = r"""
import socket, sys, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
def key(d):
    s.sendto(b"DOWN", ("127.0.0.1", 5005)); time.sleep(d)
    s.sendto(("UP %s" % d).encode(), ("127.0.0.1", 5005)); time.sleep(0.10)
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    # FAST: short settle; the driver waits for the trace line that
    # proves the letter committed (letter_gap starts at 0.96s after
    # the Ready/Practice rhythm reset, so a blind short settle would
    # merge letters). Normal lines keep a settle past every gap.
    settle = 0.95
    if line.startswith("FAST "):
        line = line[5:]; settle = 0.25
    for el in line:
        key(0.09 if el == "." else 0.36)
    time.sleep(settle)
    print("ok", flush=True)
"""

KOCH_RE = re.compile(r"trace: practice koch:(\S):[a-z]+:(\d+):(\d+):(\w+)")
PLAYING_RE = re.compile(
    r"trace: playing (\S+):(\S+):(\d+):(\d+):(\d+):(\d+):(-?\d+):(\d+)")
# pi_injector.MORSE is letters-only; telegram words carry digits/dots.
CODES = {**MORSE,
         **{d: c for d, c in zip("0123456789", ["-----", ".----", "..---",
             "...--", "....-", ".....", "-....", "--...", "---..", "----."])},
         ".": ".-.-.-"}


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
        time.sleep(0.1)
    raise Fail(f"timed out ({timeout_s}s) waiting for {what}; see {LOG}")


def wait_log_count(pattern, count, timeout_s, what):
    """wait_log for a repeated state line (e.g. the second MainMenu)."""
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        if log_text().count(pattern) >= count:
            return
        time.sleep(0.5)
    raise Fail(f"timed out ({timeout_s}s) waiting for {what}; see {LOG}")


def wait_playing_word(completed, timeout_s, what):
    """Wait for a playing trace line at a fresh word (index 0) with
    `completed` words done; return that word."""
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        hits = [m for m in PLAYING_RE.finditer(log_text())
                if int(m.group(3)) == 0 and int(m.group(4)) == completed]
        if hits:
            return hits[-1].group(2)
        time.sleep(0.5)
    raise Fail(f"timed out ({timeout_s}s) waiting for {what}; see {LOG}")


def latest_playing():
    """Last playing trace match, or None."""
    hits = list(PLAYING_RE.finditer(log_text()))
    return hits[-1] if hits else None


def wait_playing_index(completed, index, timeout_s, what):
    """Wait until the trace shows letter `index` committed on the
    word in progress (`completed` words done). Fast poll: FAST
    keying relies on this instead of a blind letter-gap sleep."""
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        hit = latest_playing()
        if (hit is not None and int(hit.group(4)) == completed
                and int(hit.group(3)) == index):
            return
        time.sleep(0.05)
    raise Fail(f"timed out ({timeout_s}s) waiting for {what}; see {LOG}")


def wait_playing_first(mark, timeout_s, what):
    """First playing line at/after log offset `mark` (this attempt's
    Playing entry, not a previous attempt's): fresh word, index 0."""
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        hits = [m for m in PLAYING_RE.finditer(log_text()[mark:])
                if int(m.group(3)) == 0 and int(m.group(4)) == 0]
        if hits:
            return hits[0]
        time.sleep(0.5)
    raise Fail(f"timed out ({timeout_s}s) waiting for {what}; see {LOG}")


def data_dir():
    """Same resolution as the game's data_path (src/main.rs)."""
    xdg = os.environ.get("XDG_DATA_HOME", "")
    base = xdg if xdg and os.path.isabs(xdg) else os.path.join(
        os.path.expanduser("~"), ".local", "share")
    return os.path.join(base, "morse-pi1")


def historic_ids():
    """Telegram ids ("<year> <source>") parsed from src/words.rs."""
    with open(os.path.join(REPO, "src", "words.rs")) as fh:
        pairs = re.findall(r'\(\s*"(\d{4})",\s*"([^"]+)"', fh.read())
    ids = [f"{year} {source}" for year, source in pairs]
    if DESIRED_ID not in ids:
        raise Fail(f"{DESIRED_ID!r} not in src/words.rs historic telegrams")
    return ids


def stage_archive():
    """Back up the DEMO archive/score files and stage the archive so
    only DESIRED_ID is uncollected for nick "demo". Returns
    (paths, backups) for restore_archive."""
    directory = data_dir()
    os.makedirs(directory, exist_ok=True)
    names = ("telegram_archive.json", "high_scores.json")
    paths = {name: os.path.join(directory, name) for name in names}
    backups = {}
    for name, path in paths.items():
        if os.path.exists(path):
            with open(path, "rb") as fh:
                backups[name] = fh.read()
        else:
            backups[name] = None
    archive = {}
    if backups["telegram_archive.json"]:
        try:
            archive = json.loads(backups["telegram_archive.json"])
        except (ValueError, TypeError):
            archive = {}
    archive["demo"] = [i for i in historic_ids() if i != DESIRED_ID]
    with open(paths["telegram_archive.json"], "w") as fh:
        json.dump(archive, fh, indent=2)
    return paths, backups


def restore_archive(paths, backups):
    for name, path in paths.items():
        data = backups[name]
        if data is None:
            if os.path.exists(path):
                os.remove(path)
        else:
            with open(path, "wb") as fh:
                fh.write(data)


class Keyer:
    """Local morse injector over UDP 5005 (real-hold variant above)."""

    def __init__(self):
        source = base64.b64encode(INJECTOR.encode()).decode()
        self.proc = subprocess.Popen(
            [sys.executable, "-u", "-c",
             "import base64;exec(base64.b64decode('" + source + "'))"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0,
        )

    def key(self, code, what, fast=False):
        line = f"FAST {code}" if fast else code
        self.proc.stdin.write(line.encode() + b"\n")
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
    staged_paths, staged_backups = stage_archive()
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
        for done in range(2):
            letter = wait_koch(done, 30, f"koch letter after {done}")
            if letter == "?":
                raise Fail("koch letter masked in trace")
            keyer.key(MORSE[letter], f"koch letter {letter}", fast=True)
            wait_koch(done + 1, 30, f"koch completed={done + 1}")
        keyer.key("...-.-", "SK back to menu")
        wait_log_count("state MainMenu", 2, 30, "menu after practice")
        # Navigate to Playing. Per attempt the telegram pick is
        # ~76% the staged desired one; on a miss, SK twice aborts the
        # shift unsaved back to menu and we navigate again. State
        # waits count occurrences so retries do not match attempt 1.
        menu_count = 2
        seen = {"DifficultySelect": 0, "NicknameInput": 0,
                "Ready": 0, "Playing": 0}
        for _attempt in range(3):
            # Telegrapher class = one dash on the difficulty screen.
            keyer.key("...", "S start shift")
            seen["DifficultySelect"] += 1
            wait_log_count("state DifficultySelect",
                           seen["DifficultySelect"], 30,
                           "difficulty select")
            keyer.key("-", "telegram class")
            seen["NicknameInput"] += 1
            wait_log_count("state NicknameInput", seen["NicknameInput"],
                           30, "callsign screen")
            for ch in "DEMO":
                keyer.key(MORSE[ch], f"callsign {ch}")
            keyer.key(".-.-.", "AR confirm callsign")
            seen["Ready"] += 1
            wait_log_count("state Ready", seen["Ready"], 30,
                           "ready screen")
            mark = len(log_text())
            keyer.key(".", "key check dot")
            keyer.key("-", "key check dash")
            keyer.key(".", "key check start")
            seen["Playing"] += 1
            wait_log_count("state Playing", seen["Playing"], 30,
                           "playing")
            hit = wait_playing_first(mark, 30, "first telegram word")
            if (hit.group(2) == DESIRED_FIRST_WORD
                    and int(hit.group(8)) == DESIRED_WORDS):
                break
            keyer.key("...-.-", "SK abort wrong telegram")
            keyer.key("...-.-", "SK abort confirm")
            menu_count += 1
            wait_log_count("state MainMenu", menu_count, 30,
                           "menu after abort")
        else:
            raise Fail(f"{DESIRED_ID!r} not picked in 3 attempts")
        # Key the whole telegram back, word by word from the trace,
        # until one is delivered (group 6 of the playing line).
        completed = 0
        while completed < 14 and "state ShiftEnd" not in log_text():
            hit = latest_playing()
            if (hit is not None and int(hit.group(3)) == 0
                    and int(hit.group(4)) == completed
                    and int(hit.group(6)) >= 1):
                break
            word = wait_playing_word(completed, 30,
                                     f"telegram word {completed}")
            for pos, ch in enumerate(word):
                if "state ShiftEnd" in log_text():
                    break
                keyer.key(CODES[ch], f"telegram letter {ch}", fast=True)
                if pos + 1 < len(word):
                    wait_playing_index(completed, pos + 1, 15,
                                       f"telegram letter {ch} committed")
            if "state ShiftEnd" in log_text():
                break
            wait_playing_word(completed + 1, 60,
                              f"telegram word {completed} completed")
            completed += 1
        # Idle until the real shift timer ends it. The game returns
        # to menu after 90s without input, which can beat the timer,
        # so key the current shown letter every ~40s (correct, no
        # error); sending keys after ShiftEnd would skip it or, on
        # the QSL card, start a new shift / jump to menu.
        deadline = time.time() + 300
        last_keepalive = time.time()
        while "state ShiftEnd" not in log_text():
            if time.time() > deadline:
                raise Fail(f"timed out waiting for shift end; see {LOG}")
            if time.time() - last_keepalive >= 40:
                hit = latest_playing()
                if hit is not None:
                    word, index = hit.group(2), int(hit.group(3))
                    if index < len(word):
                        keyer.key(CODES[word[index]], "keepalive letter")
                last_keepalive = time.time()
            time.sleep(1)
        wait_log("state GameOver", 30, "QSL card")
        time.sleep(3)  # hold on the card for the edit
    finally:
        keyer.stop()
        game.terminate()
        try:
            game.wait(timeout=30)
        except subprocess.TimeoutExpired:
            game.kill()
        restore_archive(staged_paths, staged_backups)
    try:
        game.wait(timeout=30)
    except subprocess.TimeoutExpired:
        game.kill()
        raise Fail(f"game did not exit after terminate; see {LOG}")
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
