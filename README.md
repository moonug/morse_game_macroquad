# Morse BBS Macroquad port

Rust/Macroquad port of Morse BBS for Raspberry Pi 1B, using Godot commit
`3fea04896088b69bd3b5df8d62954090f1be3473` as the behavior and visual reference.

Current state: the Pi 1B vertical slice starts on ARMv6, renders the menu and
SOS practice, accepts the existing UDP key bridge, and plays audio. The new
Macroquad renderer is being checked against Godot reference PNGs; all nine
screens are captured in 1024x768 and 1280x720 with dynamic clock/date/LED areas
masked for regression checks. Passing those checks does not imply parity.

![Gameplay](docs/demo.gif)
([MP4](docs/demo.mp4) — recorded locally with `--record-frames`, driven by the morse key over UDP; see `tools/record_demo.py`.)

## Deferred hardware

The megohmmeter is intentionally deferred. Its original coils use GPIO12/GPIO13,
which are not available on the Raspberry Pi 1B 26-pin header. The telegraph key
remains on BCM GPIO17 (physical pin 11) to GND (for example physical pin 6).

## Checks

```sh
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
```

## Golden screenshots

For pixel parity, capture the same viewport, state, time and animation phase
in both engines, without cropping or resizing either frame. The exact
comparator ignores `golden/thresholds.tsv`, applies no masks, and fails
if any pixel differs (AE must be zero):

```sh
tools/compare_golden.sh ref.png actual.png diff.png --exact
```

Use `--state telegram` in the Godot harness and `--screen telegram` in
Macroquad to capture the same telegram strip. A seeded screenshot is not
a substitute for the interactive fullscreen check on the Pi.

```sh
# states: main difficulty nickname ready playing practice high_scores game_over shift_end
s=main; size=1024x768; w=1024; h=768

# reference (Godot, external harness; does not modify Godot sources)
HOME="${TMPDIR%/}/opencode/morse-golden-home" godot --path ../morse_game_godot_github \
  --script "$PWD/tools/capture_reference.gd" -- --state "$s" --size "$size" \
  --out "$PWD/golden/reference/$s-$size.png"

# actual (Macroquad)
cargo run -- --no-bridge --frames 3 --screenshot "golden/actual/$s-$size.png" \
  --width "$w" --height "$h" --screen "$s"

# masked diff (clock/date/status LEDs)
tools/compare_golden.sh "golden/reference/$s-$size.png" "golden/actual/$s-$size.png" "golden/diff/$s-$size.png"
```

Menu morse line pair (`main-morse`): the flat main-menu capture with the
MORSE INPUT line seeded to decoded "SK" + pending marks ".-" (the line
is empty in a plain `main` capture). The reference harness takes
`--menu-morse "SK|.-"`; the port takes the same value as
`--seed-menu-morse` (screenshot/golden modes only):

```sh
size=1024x768
HOME="${TMPDIR%/}/opencode/morse-golden-home" godot --path ../morse_game_godot_github \
  --script "$PWD/tools/capture_reference.gd" -- --state main --size "$size" \
  --menu-morse 'SK|.-' --out "$PWD/golden/reference/main-morse-$size.png"
cargo run -- --no-bridge --frames 3 --screenshot "golden/actual/main-morse-$size.png" \
  --width 1024 --height 768 --screen main --seed-menu-morse 'SK|.-'
tools/compare_golden.sh "golden/reference/main-morse-$size.png" \
  "golden/actual/main-morse-$size.png" "golden/diff/main-morse-$size.png"
```

(run the same three commands with size=1280x720 for the second pair.)

CRT (tube) pairs — same flow with the tube on. The files are named
`<screen>-crt-<size>.png`, so the compare parses screen=`<screen>-crt` (its
own threshold rows) while the per-screen masks still apply:

```sh
# states: main difficulty nickname ready playing practice high_scores game_over shift_end
s=main; size=1024x768; w=1024; h=768

# reference (Godot, harness --crt keeps the overlay shader and pins the tube open)
HOME="${TMPDIR%/}/opencode/morse-golden-home" godot --path ../morse_game_godot_github \
  --script "$PWD/tools/capture_reference.gd" -- --state "$s" --size "$size" --crt \
  --out "$PWD/golden/reference/$s-crt-$size.png"

# actual (Macroquad, real interactive tube path: scene -> RT -> CRT shader, tube forced open)
cargo run -- --no-bridge --frames 3 --screenshot-crt "golden/actual/$s-crt-$size.png" \
  --width "$w" --height "$h" --screen "$s"

tools/compare_golden.sh "golden/reference/$s-crt-$size.png" "golden/actual/$s-crt-$size.png" "golden/diff/$s-crt-$size.png"
```

CRT rows are RMSE-gated only: AE(2%) saturates on scanline imagery (the
scanline micro-phase between Godot's overlay and the port's tube shifts most
pixels beyond the fuzz, so AE carries no signal) and its threshold column is
the `-` sentinel. The thresholds measure pixel parity against the settled
tube (2026-12-14 re-baseline): the 92a6ed0 baseline caught the Overlay
power-on tween mid-fade and stored washed references (~+40 on darks), which
the e63767e harness fix (wait for the tween) no longer reproduces.

CRT golden baseline (masked RMSE, lower is better; AE(2%) not gated;
references re-captured 2026-12-14 with the settled tube):

| screen      | 1024x768 RMSE | 1280x720 RMSE |
|-------------|---------------|---------------|
| main        | 251           | 255           |
| difficulty  | 294           | 276           |
| nickname    | 530           | 483           |
| ready       | 150           | 127           |
| playing     | 163           | 164           |
| practice    | 136           | 135           |
| high_scores | 167           | 159           |
| game_over   | 110           | 148           |
| shift_end   | 318           | 291           |

Golden baseline (masked RMSE / AE(2%) pixels, lower is better):

| screen      | 1024x768 RMSE | 1024x768 AE(2%) | 1280x720 RMSE | 1280x720 AE(2%) |
|-------------|---------------|-----------------|---------------|-----------------|
| main        | 1588          | 21339           | 1479          | 21299           |
| main-morse  | 1479          | 20996           | 1365          | 20910           |
| difficulty  | 1696          | 24266           | 1594          | 24443           |
| nickname    | 1553          | 17754           | 1353          | 17686           |
| ready       | 2526          | 25240           | 2294          | 23786           |
| playing     | 1805          | 15599           | 1657          | 15581           |
| practice    | 1793          | 15461           | 1647          | 15443           |
| high_scores | 1322          | 13869           | 1218          | 13874           |
| game_over   | 1634          | 22959           | 1491          | 23340           |
| shift_end   | 1088          | 17833           | 1117          | 18062           |

RMSE is on ImageMagick's 0-65535 quantum range.

Pass/fail: `tools/compare_golden.sh` is decidable. It looks up the
`<screen>-<size>` row in `golden/thresholds.tsv` (CRT pairs key as
`<screen>-crt`) — per-screen RMSE max and AE(2%) max = the matching baseline
table above +10%, rounded up; an ae_max of `-` skips the AE check (CRT rows)
— and exits 0 on pass, 1 on a metric breach, and 2 on usage or tool errors:
ref/actual size mismatch,
filename size suffix not matching the measured size, missing/malformed
thresholds file, a screen/size with no threshold row, non-numeric threshold or
metric values (compare/identify/magick failure) — an unknown pair or a failed
tool never passes silently. Runs that reach the comparison print the RMSE and
AE(2%) lines and write the masked diff PNG regardless of verdict; the early
exit-2 paths (geometry/size errors, identify/magick failures) print only the
error. Set GOLDEN_TSV to judge against an alternate thresholds file (used by
`tools/compare_golden_selftest.sh`). A custom 4th fuzz argument is rejected:
thresholds are calibrated for AE(2%) only.

Re-baselining is a deliberate edit of `golden/thresholds.tsv` after
eyeballing the diffs (there is no auto-update mode); the glow story (story 6
of the full-port spec) will do it.

`tools/compare_golden_selftest.sh` checks the exit-code contract (0/1/2) with
synthetic images and temporary threshold rows — run it after touching
`compare_golden.sh`.

## Builds

Cross-builds go through `just` (needs `just`, `zig` and `rustup` on
PATH). Target keys: `pi1` (Pi 1B), `pi2` (Pi 2), `pi345` (Pi 3/4/5
64-bit), `rv64` (RISC-V VisionFive 2). The binary lands in
`target/<triple>/release/morse-pi1`.

| Recipe | What it does |
|---|---|
| `just` / `just build [target]` | Build one target (default `pi1`, the kiosk build) |
| `just build-all` | Build all four board targets |
| `just package [target]` | Build + `target/dist/morse-pi1-<target>-<version>.tar.xz` (+ sha256) |
| `just test` | Host unit tests (`cargo test --lib --bins`) |
| `just smoke [target]` | Screenshot smoke-run of a built binary (needs `xvfb-run` or `DISPLAY`; CI runs it in per-arch containers) |

CI builds the same recipes on every push/PR (artifacts) and
publishes release assets on `v*` tags. See `docs/armv6-build.md`.
