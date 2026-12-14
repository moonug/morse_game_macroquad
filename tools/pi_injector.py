"""Shared Pi-side morse injector and morse tables for the Pi drivers.

Single source for the timing contract: the UP datagram carries the
element duration (0.08s dot / 0.5s dash, 0.05s press gap, 0.25s element
gap, 0.9s letter settle), so decoding does not depend on ssh latency.
Previously hand-copied into four drivers (crt/practice/playing/profile)
with drift warnings in comments.
"""

# Runs on the Pi; one morse code per stdin line, "ok" per line on stdout.
# A "HOLD <seconds>" line keys one long press (the Ready screen's
# back-to-menu gesture needs duration >= 2.0s).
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

# One-shot variant for profile_egg_pi.py: keys "8" (---..) twice, then
# exits (the ssh heredoc carries the script itself, no input lines).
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

MORSE = {
    "A": ".-", "B": "-...", "C": "-.-.", "D": "-..", "E": ".", "F": "..-.",
    "G": "--.", "H": "....", "I": "..", "J": ".---", "K": "-.-", "L": ".-..",
    "M": "--", "N": "-.", "O": "---", "P": ".--.", "Q": "--.-", "R": ".-.",
    "S": "...", "T": "-", "U": "..-", "V": "...-", "W": ".--", "X": "-..-",
    "Y": "-.--", "Z": "--..",
}

# Matches morse.rs: HH is the 8-dot error prosign, SK is ...-.-.
PROSIGN = {
    "AR": ".-.-.", "AS": ".-...", "BT": "-...-", "HH": "........", "SK": "...-.-",
}
