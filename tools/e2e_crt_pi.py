#!/usr/bin/env python3
"""CRT visual check on the Pi 1B: capture what the tube actually shows.

Grabs the live X framebuffer (xwd on DISPLAY=:0) during a normal
interactive run with the CRT pass on — never the screenshot/golden path —
while the game is driven over the real UDP key path (the same DOWN /
UP <seconds> datagrams the GPIO key bridge speaks). xwd frames are gzipped
on the Pi (its SD is nearly full) and streamed over one ssh per burst;
PNGs land in target/e2e-crt/ for the agent to eyeball. The XWD->PNG
conversion is stdlib-only (this Mac's ImageMagick has no XWD delegate).

Scenarios (story 4-crt-glitch-animations-visual-check):
  power-on    frames streamed from before game launch until the tube
              opens; per-frame brightness is logged to find the window
  idle tube   steady main-menu frames (scanlines/curvature/vignette)
  stamp       three menu->difficulty->stamp cycles around keying N
              (0.8s slam vs ~10-20s frame cadence under load: every
              cycle is a lottery ticket, so the cycle repeats)
  signature   the same cycles key a callsign char + AR (1.8s draw +
              0.6s hold), then a long hold returns to the menu
  glitch      one long burst in Playing keying E continuously (~37%
              of wall time sits inside some 0.5s RGB-split window)

A scenario with no frame inside its animation window is a recorded miss,
not a driver failure; the frames are kept either way. Infra problems
(Pi unreachable, Xorg/bridge/game/xwd missing) exit 1 with a clear
error, never a hang or traceback.

Usage: python3 tools/e2e_crt_pi.py [--host PI_HOST] [--user PI_USER]
       (host from MORSE_PI_HOST if --host is omitted)
           [--artifacts target/e2e-crt]
           [--scenario poweron|idle|stamp|signature|glitch]...
           [--selftest]
Exits 0 when the capture run completed, 1 on infrastructure failure.
"""

import argparse
import base64
import gzip
import os
import re
import select
import signal
import struct
import subprocess
import sys
import threading
import time
import zlib
from pathlib import Path

# Persistent kiosk path (story 7): /tmp is tmpfs and is wiped
# on reboot; deploy via tools/deploy_pi.sh. The manual /tmp flow stays
# a dev-only path.
GAME = "/home/moonug/morse-pi1/morse-pi1"
GAME_LOG = "/tmp/morse-crt-e2e.log"
STOP_FILE = "/dev/shm/crt_stop"
CUR_FRAME = "/dev/shm/crt_cur.gz"

MORSE = {
    "E": ".", "N": "-.", "S": "...", "T": "-",
}
PROSIGN = {"AR": ".-.-.", "SK": "...-.-"}

# Runs on the Pi; one morse code per stdin line, "ok" per line on stdout.
# Timing contract shared with tools/e2e_practice_pi.py — update both: the
# UP datagram carries the element duration, so decode does not depend on
# ssh latency. A "HOLD <seconds>" line keys one long press (the Ready
# screen's back-to-menu gesture needs duration >= 2.0s).
INJECTOR = r"""
import socket, sys, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
def key(d):
    s.sendto(b"DOWN", ("127.0.0.1", 5005)); time.sleep(0.05)
    s.sendto(("UP %s" % d).encode(), ("127.0.0.1", 5005)); time.sleep(0.25)
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    if line.startswith("HOLD "):
        key(line.split()[1])
    else:
        for el in line:
            key(0.08 if el == "." else 0.5)
        time.sleep(0.9)  # letter gap, so the decoder settles the letter
    print("ok", flush=True)
"""

# Runs on the Pi; streams frames as "<size>\n<gzipped xwd bytes>" until
# the stop file appears. The gz lands in /dev/shm (tmpfs): the SD root is
# ~98% full, and one transient ~1MB frame is all that ever touches disk.
GRAB_LOOP = f"""
rm -f {STOP_FILE}
while [ ! -f {STOP_FILE} ]; do
  xwd -root -silent -display :0 2>/dev/null | gzip -1 > {CUR_FRAME} || continue
  # A failed xwd leaves a tiny empty-stream gz; skip it instead of
  # streaming a frame the converter cannot read.
  [ "$(stat -c%s {CUR_FRAME})" -gt 100 ] || continue
  stat -c%s {CUR_FRAME}
  cat {CUR_FRAME}
done
"""


class Fail(Exception):
    pass


def xwd_to_png(data, path):
    """Minimal XWD (TrueColor, 24/32bpp, 8-bit RGB masks) -> PNG, stdlib
    only: this Mac's ImageMagick has no XWD delegate. Returns the mean
    pixel value 0..1 (black pre-power-on frames sit near 0)."""
    if len(data) < 100:
        raise Fail(f"xwd frame too short ({len(data)}B)")
    (header_size, version, fmt, _depth, width, height, _xoff, byte_order,
     _bunit, _bbitorder, _bpad, bpp, bpl, vclass,
     rmask, gmask, bmask, _bits_rgb, _cmap, ncolors,
     _ww, _wh, _wx, _wy, _wb) = struct.unpack(">25I", data[:100])
    if version != 7:
        raise Fail(f"unsupported xwd header version {version}")
    if fmt != 2:
        raise Fail(f"unsupported xwd pixmap format {fmt} (not ZPixmap)")
    if rmask != 0xFF0000 or gmask != 0xFF00 or bmask != 0xFF:
        raise Fail(f"unsupported xwd channel masks "
                   f"{rmask:#x}/{gmask:#x}/{bmask:#x}")
    if bpp == 32:
        step = 4
        idx = (2, 1, 0) if byte_order == 0 else (1, 2, 3)  # BGRX / XRGB
    elif bpp == 24:
        # The Pi's xwd reports depth 24 but stores 32-bit cells
        # (bpl = width*4, trailing X byte); the cell width decides.
        if bpl >= width * 4 and bpl % width == 0 and bpl // width == 4:
            step = 4
            idx = (2, 1, 0) if byte_order == 0 else (0, 1, 2)  # BGRX / RGBX
        else:
            step = 3
            idx = (2, 1, 0) if byte_order == 0 else (0, 1, 2)  # BGR / RGB
    else:
        raise Fail(f"unsupported xwd bits-per-pixel {bpp}")
    if bpl < width * step:
        raise Fail(f"xwd bytes-per-line {bpl} < width*step {width * step}")
    # TrueColor (vclass 4/5) ZPixmap dumps carry pixel data right after
    # the header even when ncolors claims otherwise: the Pi's xwd reports
    # ncolors=256 with the 256-entry colormap TRAILING the pixels (verified
    # by decoding both layouts — only header_size gives a sane picture).
    offset = header_size if vclass in (4, 5) else header_size + ncolors * 12
    if width <= 0 or height <= 0 or len(data) < offset + bpl * height:
        raise Fail("truncated xwd pixel data")
    rows = []
    total = 0
    for y in range(height):
        row = data[offset + y * bpl: offset + y * bpl + width * step]
        out = bytearray(width * 3)
        out[0::3] = row[idx[0]::step]
        out[1::3] = row[idx[1]::step]
        out[2::3] = row[idx[2]::step]
        rows.append(b"\x00" + bytes(out))
        total += sum(out)
    mean = total / (width * height * 3 * 255)

    def chunk(tag, payload):
        return (struct.pack(">I", len(payload)) + tag + payload
                + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF))

    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(b"".join(rows), 6))
        + chunk(b"IEND", b""))
    return mean



def selftest():
    """--selftest: verify xwd_to_png on synthetic XWD buffers (no Pi).
    Asserts exact RGB triples per pixel for LSBFirst/MSBFirst at 24 and
    32 bpp (a channel swap would pass the brightness mean, so pixels are
    compared individually), the colormap offset, and the header guards."""
    import tempfile

    pixels = [[(0x12, 0x34, 0x56), (0xFF, 0x00, 0x80), (0x01, 0x02, 0x03)],
              [(0xFA, 0xFB, 0xFC), (0x00, 0xFF, 0x00), (0xAB, 0xCD, 0xEF)]]

    def make_xwd(bpp, byte_order, ncolors=0, pad32=False, vclass=4,
                 cmap_after=False):
        height, width = len(pixels), len(pixels[0])
        step = 4 if pad32 else bpp // 8
        bpl = width * step
        header = struct.pack(
            ">25I", 100, 7, 2, 24, width, height, 0, byte_order,
            32, 0, 32, bpp, bpl, vclass, 0xFF0000, 0xFF00, 0xFF, 8,
            ncolors, ncolors, width, height, 0, 0, 0)
        cmap = b"\xAA" * (ncolors * 12)  # dummy colormap
        pix = bytearray()
        for row in pixels:
            for r, g, b in row:
                value = (r << 16) | (g << 8) | b
                if pad32 and byte_order == 1:
                    value <<= 8  # 32-bit cell on big-endian: RGBX
                pix += value.to_bytes(
                    step, "little" if byte_order == 0 else "big")
        if cmap_after:
            return header + bytes(pix) + cmap  # the Pi's xwd layout
        return header + cmap + bytes(pix)

    def read_back(path):
        data = path.read_bytes()
        pos = 8
        idat = b""
        while pos < len(data):
            length, tag = struct.unpack(">I4s", data[pos:pos + 8])
            if tag == b"IHDR":
                width, height = struct.unpack(">II", data[pos + 8:pos + 16])
            elif tag == b"IDAT":
                idat += data[pos + 8:pos + 8 + length]
            pos += 12 + length
        raw = zlib.decompress(idat)
        stride = width * 3 + 1
        rows = []
        for y in range(height):
            if raw[y * stride] != 0:
                raise Fail(f"selftest PNG row {y} filter is not 0")
            rows.append(raw[y * stride + 1:(y + 1) * stride])
        return rows

    tmp = Path(tempfile.mkdtemp(prefix="crt-selftest-"))
    try:
        cases = [(24, {}), (32, {})]
        # Depth-24 pixmap stored in 32-bit cells, as the Pi's xwd dumps it.
        cases.append((24, {"pad32": True}))
        # Colormap BEFORE pixels is only valid for PseudoColor (vclass 3);
        # TrueColor (vclass 4/5) dumps start pixels at header_size even
        # when ncolors > 0 (the Pi's xwd: ncolors=256, colormap trailing).
        cases.append((24, {"pad32": True, "ncolors": 2, "vclass": 3}))
        cases.append((24, {"pad32": True, "ncolors": 256,
                           "cmap_after": True}))
        for bpp, extra in cases:
            for byte_order, order in ((0, "LSBFirst"), (1, "MSBFirst")):
                # TrueColor ignores ncolors (pixels start at header_size),
                # so the cmap-skip path is exercised by the PseudoColor case.
                for ncolors in ((0,) if "ncolors" not in extra
                                else (extra["ncolors"],)):
                    kw = dict(extra)
                    kw.pop("ncolors", None)
                    suffix = "-pad32" if kw.get("pad32") else ""
                    if kw.get("cmap_after"):
                        suffix += "-cmapafter"
                    if kw.get("vclass") == 3:
                        suffix += "-pseudo"
                    name = f"{bpp}bpp{suffix}-{order}-cmap{ncolors}"
                    out = tmp / f"{name}.png"
                    xwd_to_png(make_xwd(bpp, byte_order, ncolors, **kw), out)
                    for y, row in enumerate(read_back(out)):
                        for x in range(len(row) // 3):
                            got = tuple(row[x * 3:x * 3 + 3])
                            if got != pixels[y][x]:
                                raise Fail(f"selftest {name} pixel ({x},{y}):"
                                           f" got {got}, want {pixels[y][x]}")
        good = make_xwd(32, 0)
        bad_version = bytearray(good)
        bad_version[4:8] = struct.pack(">I", 6)
        bad_fmt = bytearray(good)
        bad_fmt[8:12] = struct.pack(">I", 1)
        bad_bpl = bytearray(good)
        bad_bpl[48:52] = struct.pack(">I", 8)  # < width*step (12)
        cases = [
            ("version", bytes(bad_version), "version"),
            ("pixmap format", bytes(bad_fmt), "pixmap format"),
            ("bytes-per-line", bytes(bad_bpl), "bytes-per-line"),
            ("truncated", good[:110], "truncated"),
        ]
        for name, blob, needle in cases:
            try:
                xwd_to_png(blob, tmp / "bad.png")
            except Fail as error:
                if needle not in str(error):
                    raise Fail(f"selftest {name} guard message "
                               f"lacks {needle!r}: {error}")
            else:
                raise Fail(f"selftest: {name} input was accepted")
    except Fail as failure:
        print(f"SELFTEST FAIL: {failure}", file=sys.stderr)
        return 1
    print("SELFTEST OK: 24/32bpp x LSBFirst/MSBFirst exact pixels, "
          "colormap offset, header guards")
    return 0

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

    def ssh(self, cmd, check=True, timeout=30):
        argv = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10",
                self.target, cmd]
        if check:
            return run(argv, timeout, f"ssh {cmd!r}")
        try:
            return subprocess.run(
                argv, capture_output=True, text=True, timeout=timeout
            )
        except (subprocess.TimeoutExpired, OSError) as error:
            return subprocess.CompletedProcess(argv, 1, "", str(error))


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
        self._send(code, what)

    def hold(self, seconds, what):
        self._send(f"HOLD {seconds}", what)

    def _send(self, line, what):
        try:
            self.proc.stdin.write(line.encode() + b"\n")
            self.proc.stdin.flush()
        except OSError as error:
            raise Fail(f"injector ssh dead while sending {what}: {error}")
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
        raise Fail(f"injector did not ack {what} ({line!r})")

    def stop(self):
        self.proc.terminate()


ACTIVE_GRABBERS = []


class Grabber:
    """Streams gzipped xwd frames from the Pi over one ssh and converts
    each to PNG in the artifacts dir as it arrives."""

    def __init__(self, pi, artifacts, prefix, events):
        self.pi = pi
        self.prefix = prefix
        self.artifacts = artifacts
        self.events = events
        self.frames = []
        self.means = {}
        self.error = None
        self.proc = subprocess.Popen(
            ["ssh", "-o", "BatchMode=yes", pi.target, GRAB_LOOP],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
        )
        ACTIVE_GRABBERS.append(self)
        self.thread = threading.Thread(target=self._read, daemon=True)
        self.thread.start()

    def _read(self):
        index = 0
        stream = self.proc.stdout
        while True:
            line = stream.readline()
            if not line:
                break
            try:
                size = int(line.strip())
            except ValueError:
                continue
            data = b""
            while len(data) < size:
                chunk = stream.read(size - len(data))
                if not chunk:
                    break
                data += chunk
            if len(data) < size:
                break
            name = f"{self.prefix}_{index:02d}.png"
            try:
                raw = gzip.decompress(data)
                self.means[name] = xwd_to_png(raw, self.artifacts / name)
            except (Fail, OSError, ValueError, zlib.error,
                    struct.error) as error:
                self.error = f"xwd->png conversion failed for {name}: {error}"
                break
            self.frames.append(name)
            self.events.append(
                (time.monotonic(), f"frame {name} ({size}B gzipped)"))
            index += 1

    def wait_frames(self, count, timeout, what):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.error:
                raise Fail(self.error)
            if len(self.frames) >= count:
                return
            time.sleep(0.2)
        raise Fail(f"timed out ({timeout}s) waiting for {count} {what} "
                   f"frames (got {len(self.frames)})")

    def stop(self):
        if self in ACTIVE_GRABBERS:
            ACTIVE_GRABBERS.remove(self)
        self.pi.ssh(f"touch {STOP_FILE}", check=False)
        try:
            self.proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            self.proc.kill()
        self.thread.join(timeout=15)
        self.pi.ssh(f"rm -f {CUR_FRAME} {STOP_FILE}", check=False)


def grab(pi, artifacts, events, prefix, count, timeout, what):
    """One bounded burst: count frames, then stop the stream."""
    grabber = Grabber(pi, artifacts, prefix, events)
    try:
        grabber.wait_frames(count, timeout, what)
    finally:
        grabber.stop()
    return grabber.frames


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", default=os.environ.get("MORSE_PI_HOST"))
    parser.add_argument("--user", default=os.environ.get("MORSE_PI_USER"))
    parser.add_argument("--artifacts", default="target/e2e-crt")
    parser.add_argument("--scenario", action="append",
                        choices=["poweron", "idle", "stamp", "signature",
                                 "glitch"],
                        help="run only the named scenario(s); default: all")
    parser.add_argument("--selftest", action="store_true",
                        help="verify the XWD decoder on synthetic buffers "
                             "and exit (no Pi needed)")
    args = parser.parse_args()
    if args.selftest:
        return selftest()
    if not args.host:
        sys.exit("set MORSE_PI_HOST or pass --host")
    artifacts = Path(args.artifacts)
    try:
        artifacts.mkdir(parents=True, exist_ok=True)
    except OSError as error:
        print(f"FAIL: cannot create artifacts dir {artifacts}: {error}",
              file=sys.stderr)
        return 1
    selected = set(args.scenario
                   or ["poweron", "idle", "stamp", "signature", "glitch"])

    events = []

    def note(message):
        events.append((time.monotonic(), message))

    # Wall clock alongside the monotonic stamps, so capture.log can be
    # correlated with the Pi-side trace.log.
    note("run started " + time.strftime("%Y-%m-%d %H:%M:%S %z"))

    pi = Pi(args.host, args.user)
    signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(SystemExit(143)))
    log = keyer = None
    kiosk_was_active = False
    try:
        # Preflight: fail fast with a clear error, never a hang. Retried:
        # a busy Pi 1B routinely refuses the first attempts.
        reachable = False
        for _ in range(5):
            if pi.ssh("true", check=False).returncode == 0:
                reachable = True
                break
            time.sleep(10)
        if not reachable:
            raise Fail(f"cannot reach {args.user}@{args.host} over ssh "
                       "(BatchMode; check the host is up)")
        # Prior kiosk state after reachability, 'activating' counts as
        # running (boot probes) — same rule as the practice driver.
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
        if pi.ssh("command -v xwd", check=False).returncode != 0:
            raise Fail(f"xwd missing on {args.host} — "
                       "sudo apt-get install -y x11-apps")

        # Fresh game under Xorg with tracing, detached from this ssh
        # session. The power-on grabber starts first so the tube's
        # switch-on cannot slip between launch and the first frame.
        # The kiosk unit is stopped first so exactly one instance
        # binds UDP 5005; finally restores its prior state.
        if kiosk_was_active:
            pi.ssh("sudo systemctl stop morse-game.service")
            if pi.ssh("systemctl is-active --quiet morse-game.service",
                      check=False).returncode == 0:
                raise Fail("morse-game.service still active after stop — "
                           "kiosk instance would race UDP 5005")
        pi.ssh(f"pkill -f '^{GAME}' 2>/dev/null; rm -f {GAME_LOG}; true")
        poweron = None
        if "poweron" in selected:
            poweron = Grabber(pi, artifacts, "po", events)
        pi.ssh(f"setsid nohup bash -c 'DISPLAY=:0 MORSE_TRACE=1 exec {GAME}' "
               f"</dev/null >{GAME_LOG} 2>&1 & sleep 0.5; echo started")
        note("game started" + (" (power-on grabber already streaming)"
                               if poweron else ""))
        # A game that crashes on launch must not surface as a 150s
        # main-menu timeout.
        time.sleep(2)
        if pi.ssh(f"pgrep -f '^{GAME}'", check=False).returncode != 0:
            tail = pi.ssh(f"tail -5 {GAME_LOG} 2>/dev/null", check=False)
            raise Fail(f"game died on launch; {GAME_LOG} tail:\n"
                       f"{tail.stdout.strip()}")

        log = TraceLog(pi)
        keyer = Keyer(pi)

        log.wait_for(r"trace: state MainMenu", 150, "main menu after startup")
        note("trace: MainMenu")
        if poweron:
            # The trace fires on the first tick, long before the tube
            # opens (power-on waits for audio init + 2.5s wall); keep
            # grabbing.
            deadline = time.monotonic() + 120
            target = len(poweron.frames) + 12
            while (time.monotonic() < deadline
                   and len(poweron.frames) < target):
                if poweron.error:
                    raise Fail(poweron.error)
                time.sleep(0.5)
            poweron.stop()
            note(f"power-on burst: {len(poweron.frames)} frames")
            # Brightness log: black pre-power-on frames sit near 0, the
            # switch-on dot/line and the opened menu rise above it.
            note("power-on brightness: " + " ".join(
                f"{name}={poweron.means.get(name, -1):.3f}"
                for name in poweron.frames))
        else:
            # No power-on capture: let the tube finish opening before
            # driving on.
            time.sleep(15)

        # Static tube sanity: steady main-menu frames.
        if "idle" in selected:
            idle = grab(pi, artifacts, events, "idle", 3, 90, "idle menu")
            note(f"idle menu: {len(idle)} frames")

        # Stamp + signature: cycles of menu -> difficulty -> stamp (N)
        # -> callsign (E, AR) -> ready -> long hold back to menu. The
        # 0.8s stamp and 1.8+0.6s signature windows vs the ~10-20s frame
        # cadence under load make every cycle a lottery ticket; the
        # grabber starts ~2s before the triggering key so its first
        # sample lands near the window. The glitch needs one navigation
        # to Playing; stamp-only cycles bail out at the callsign screen.
        do_stamp = "stamp" in selected
        do_sign = "signature" in selected
        do_glitch = "glitch" in selected
        cycles = 3 if (do_stamp or do_sign) else (1 if do_glitch else 0)
        for cycle in range(1, cycles + 1):
            keyer.key(MORSE["S"], f"S (cycle {cycle})")
            log.wait_for(r"trace: state DifficultySelect", 60,
                         f"difficulty select (cycle {cycle})")
            note(f"trace: DifficultySelect (cycle {cycle})")

            stamp = None
            if do_stamp:
                stamp = Grabber(pi, artifacts, f"st{cycle}", events)
                time.sleep(2)
            keyer.key(MORSE["N"], f"N stamp (cycle {cycle})")
            log.wait_for(r"trace: state NicknameInput", 60,
                         f"callsign screen (cycle {cycle})")
            note(f"trace: NicknameInput (cycle {cycle}, stamp over)")
            if stamp:
                stamp.wait_frames(3, 120, f"stamp burst {cycle}")
                stamp.stop()
                note(f"stamp cycle {cycle}: {len(stamp.frames)} frames")

            if not (do_sign or do_glitch):
                # Stamp-only cycle: back to the menu from the callsign
                # screen.
                keyer.key(PROSIGN["SK"], f"SK back (cycle {cycle})")
                log.wait_for(r"trace: state MainMenu", 60,
                             f"main menu (cycle {cycle})")
                note(f"trace: MainMenu (cycle {cycle})")
                continue

            sign = None
            if do_sign:
                sign = Grabber(pi, artifacts, f"sg{cycle}", events)
                time.sleep(2)
            keyer.key(MORSE["E"], f"callsign char (cycle {cycle})")
            keyer.key(PROSIGN["AR"], f"AR confirm (cycle {cycle})")
            log.wait_for(r"trace: state Ready", 90,
                         f"ready screen (cycle {cycle})")
            note(f"trace: Ready (cycle {cycle}, signature over)")
            if sign:
                sign.wait_frames(3, 120, f"signature burst {cycle}")
                sign.stop()
                note(f"signature cycle {cycle}: "
                     f"{len(sign.frames)} frames")

            if do_glitch and cycle == cycles:
                break  # stay in Ready for the key check below
            keyer.hold(2.5, f"long hold to menu (cycle {cycle})")
            log.wait_for(r"trace: state MainMenu", 60,
                         f"main menu (cycle {cycle})")
            note(f"trace: MainMenu (cycle {cycle})")

        if do_glitch:
            # Ready key check: a dot, a dash, then any key starts the
            # shift.
            keyer.key(MORSE["E"], "key check dot")
            keyer.key(MORSE["T"], "key check dash")
            keyer.key(MORSE["E"], "key check start")
            log.wait_for(r"trace: state Playing", 90,
                         "playing after key check")
            note("trace: Playing")

            # Clean Playing baseline for the glitch comparison.
            base = grab(pi, artifacts, events, "base", 2, 90,
                        "playing baseline")
            note(f"playing baseline: {len(base)} frames")

            # Error glitch: key E continuously for the whole burst. A
            # repeated E is wrong for almost every expected letter, and
            # at one letter per ~1.3s roughly a third of wall time sits
            # inside some 0.5s RGB-split window, so a steady grab stream
            # is likely to land in one. Zero hits after this many errors
            # is a recorded suspect.
            glitch = Grabber(pi, artifacts, "gl", events)
            keyed = 0
            while len(glitch.frames) < 8 and keyed < 60:
                if glitch.error:
                    raise Fail(glitch.error)
                keyer.key(MORSE["E"], f"glitch letter {keyed + 1}")
                keyed += 1
            glitch.wait_frames(8, 240, "glitch burst")
            glitch.stop()
            note(f"glitch burst: {len(glitch.frames)} frames, "
                 f"{keyed} letters keyed")

        # Artifacts: the session trace alongside the frames.
        pi.ssh(f"pkill -f '^{GAME}'; sleep 1; true")
        run(["scp", "-o", "BatchMode=yes", f"{pi.target}:{GAME_LOG}",
             str(artifacts / "trace.log")], 30, "scp trace.log")

        (artifacts / "capture.log").write_text(
            "".join(f"{stamp:9.2f}  {message}\n"
                    for stamp, message in events))
        print(f"DONE: CRT captures in {artifacts}/ "
              f"({len(events)} logged events); eyeball the frames and "
              "record per-scenario verdicts")
        return 0
    except Fail as failure:
        print(f"FAIL: {failure}", file=sys.stderr)
        (artifacts / "capture.log").write_text(
            "".join(f"{stamp:9.2f}  {message}\n"
                    for stamp, message in events))
        try:
            subprocess.run(["scp", "-o", "BatchMode=yes",
                            "-o", "ConnectTimeout=10",
                            f"{pi.target}:{GAME_LOG}",
                            str(artifacts / "trace.log")],
                           capture_output=True, timeout=45)
        except (subprocess.TimeoutExpired, OSError):
            pass  # post-mortem log is best-effort; the Fail above stands
        return 1
    finally:
        for grabber in list(ACTIVE_GRABBERS):
            grabber.stop()
        if keyer:
            keyer.stop()
        if log:
            log.stop()
        # Kill only the game we started; the key bridge stays up. Wait
        # for it to exit so it cannot still hold UDP 5005 when the kiosk
        # game starts back (the kiosk bind failure is silent).
        pi.ssh(f"pkill -f '^{GAME}' 2>/dev/null; true", check=False)
        pi.ssh("for i in $(seq 1 15); do pgrep -x morse-pi1 >/dev/null || "
               "break; sleep 1; done; true", check=False)
        if pi.ssh("pgrep -x morse-pi1", check=False).returncode == 0:
            print("FAIL: test game still alive after 15s — UDP 5005 may "
                  "race the kiosk restart", file=sys.stderr)
        # Restore the kiosk only if it was running before our stop, and
        # verify it actually came up.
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
