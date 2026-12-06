#!/usr/bin/env python3
"""
Telegraph key + megohmmeter <-> Godot bridge.

Telegraph key: a straight (vertical) key wired between a GPIO pin and GND
(internal pull-up, same wiring as the original pygame game: GPIO17 + GND).
Key events go to the game over UDP on localhost.

Megohmmeter: the analog needle from the original game, driven by two PWM
coils — the main coil (GPIO13) deflects the needle, the pullback coil (GPIO12)
holds it at rest. The game tells the bridge where the needle should be.

Protocol (one ASCII datagram each):
  bridge -> game (port --port, default 5005)
    HELLO <pin>        bridge started and owns the key pin
    PING               heartbeat, every second
    DOWN               key closed
    UP <seconds>       key opened; press duration measured here with a
                       monotonic clock, so Godot's frame rate doesn't add jitter
  game -> bridge (port --port + 1, default 5006)
    NEEDLE <0..1>      0 = rest (pullback coil on), >0 = deflect main coil

The game (autoload/TelegraphKey.gd) launches this script itself when it runs
on Linux, so normally you never start it by hand. To check the wiring without
the game, run:   python3 hardware/key_bridge.py --test
(key events are printed; each press also swings the needle).

Uses only the system python3 + gpiozero/lgpio that ship with Raspberry Pi OS.
"""
import argparse
import os
import socket
import sys
import threading
import time


def log(msg: str) -> None:
    print(f"key_bridge: {msg}", file=sys.stderr, flush=True)


class Megohmmeter:
    """Port of morse_game/src/hardware/megohmmeter_control.py, reduced to what
    the original actually did on screen: deflect while the key is held, rest
    on the pullback coil otherwise."""

    # The original waits this long after dropping the pullback coil so its
    # field collapses before the main coil kicks in.
    PULLBACK_RELEASE_DELAY = 0.05

    def __init__(self, meter_pin: int, pullback_pin: int, frequency: int, baseline: float):
        from gpiozero import PWMOutputDevice
        self.baseline = baseline
        self.meter = PWMOutputDevice(meter_pin, frequency=frequency, initial_value=0.0)
        self.pullback = PWMOutputDevice(pullback_pin, frequency=frequency, initial_value=0.0)
        self.lock = threading.Lock()
        self.pending = None
        self.value = None
        self.set(0.0)

    def set(self, value: float) -> None:
        value = max(0.0, min(1.0, value))
        with self.lock:
            if value == self.value:
                return
            self.value = value
            if self.pending:
                self.pending.cancel()
                self.pending = None
            if value <= 0.0:
                self.meter.value = 0.0
                self.pullback.value = self.baseline
            else:
                self.pullback.value = 0.0
                self.pending = threading.Timer(self.PULLBACK_RELEASE_DELAY, self._deflect, (value,))
                self.pending.start()

    def _deflect(self, value: float) -> None:
        with self.lock:
            if self.value == value:
                self.meter.value = value

    def close(self) -> None:
        with self.lock:
            if self.pending:
                self.pending.cancel()
            self.meter.value = 0.0
            self.pullback.value = 0.0
        self.meter.close()
        self.pullback.close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--pin", type=int, default=17, help="BCM pin the key is wired to (default 17)")
    parser.add_argument("--port", type=int, default=5005, help="UDP port Godot listens on (default 5005); bridge listens on port+1")
    parser.add_argument("--bounce", type=float, default=0.02, help="debounce time in seconds (default 0.02)")
    parser.add_argument("--meter-pin", type=int, default=13, help="megohmmeter main coil PWM pin (default 13)")
    parser.add_argument("--pullback-pin", type=int, default=12, help="megohmmeter pullback coil PWM pin (default 12)")
    parser.add_argument("--pwm-frequency", type=int, default=1000, help="coil PWM frequency in Hz (default 1000)")
    parser.add_argument("--baseline", type=float, default=0.25, help="pullback coil strength at rest (default 0.25)")
    parser.add_argument("--no-meter", action="store_true", help="don't drive the megohmmeter")
    parser.add_argument("--test", action="store_true", help="print key events to stdout; needle follows the key")
    args = parser.parse_args()

    try:
        from gpiozero import Button
    except ImportError:
        log("gpiozero is not installed (sudo apt install python3-gpiozero)")
        return 1

    try:
        key = Button(args.pin, pull_up=True, bounce_time=args.bounce)
    except Exception as e:
        log(f"cannot open GPIO{args.pin}: {e}")
        return 1

    meter = None
    if not args.no_meter:
        try:
            meter = Megohmmeter(args.meter_pin, args.pullback_pin, args.pwm_frequency, args.baseline)
        except Exception as e:
            log(f"megohmmeter disabled, cannot open GPIO{args.meter_pin}/{args.pullback_pin}: {e}")

    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("127.0.0.1", args.port + 1))
    sock.settimeout(0.2)
    game_addr = ("127.0.0.1", args.port)
    lock = threading.Lock()
    press_start = None

    def send(msg: str) -> None:
        try:
            sock.sendto(msg.encode("ascii"), game_addr)
        except OSError:
            pass  # Godot not listening yet; nothing to do

    def on_press() -> None:
        nonlocal press_start
        with lock:
            press_start = time.monotonic()
        send("DOWN")
        log("DOWN")
        if args.test:
            print("DOWN", flush=True)
            if meter:
                meter.set(0.6)

    def on_release() -> None:
        nonlocal press_start
        with lock:
            if press_start is None:
                return
            duration = time.monotonic() - press_start
            press_start = None
        send(f"UP {duration:.4f}")
        log(f"UP {duration:.4f}")
        if args.test:
            print(f"UP {duration:.4f}", flush=True)
            if meter:
                meter.set(0.0)

    key.when_pressed = on_press
    key.when_released = on_release

    send(f"HELLO {args.pin}")
    log(f"GPIO{args.pin} -> udp://{game_addr[0]}:{game_addr[1]}, needle commands on :{args.port + 1}"
        + (f", megohmmeter GPIO{args.meter_pin}/{args.pullback_pin}" if meter else ""))

    # When launched by Godot, exit as soon as Godot goes away (even if it
    # crashed) so the GPIO lines are released for the next run.
    parent = os.getppid()
    last_ping = 0.0
    try:
        while True:
            try:
                data = sock.recv(64).decode("ascii", "replace").split()
                if meter and len(data) == 2 and data[0] == "NEEDLE":
                    meter.set(float(data[1]))
            except socket.timeout:
                pass
            except ValueError:
                pass
            now = time.monotonic()
            if now - last_ping >= 1.0:
                last_ping = now
                if not args.test and os.getppid() != parent:
                    break
                send("PING")
    except KeyboardInterrupt:
        pass
    finally:
        if meter:
            meter.close()
        key.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
