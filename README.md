# Morse BBS Macroquad port

Rust/Macroquad port of [Morse BBS (`woohung/morse_game_godot`)](https://github.com/woohung/morse_game_godot)
for Raspberry Pi 1B (plus Pi 2/3/4/5 and RISC-V builds), using Godot commit
[`3fea048`](https://github.com/woohung/morse_game_godot/commit/3fea04896088b69bd3b5df8d62954090f1be3473)
as the behavior and visual reference.

All game screens (main menu, difficulty, nickname, ready, playing, practice,
high scores, game over/QSL, shift end, plus a Settings screen opened with `P` /
`.--.`), CRT shader, paper tape, procedural/recorded audio, ether stations,
UDP key bridge, and Pi 1B kiosk autostart are implemented.

![Gameplay](docs/demo.gif)
([MP4](docs/demo.mp4) — recorded locally with `--record-frames`, driven by the morse key over UDP; see `tools/record_demo.py`.)

## Builds

Prebuilt tarballs (+ sha256) are attached to [GitHub Releases](../../releases)
on `v*` tags and as CI artifacts on every push/PR.

Local cross-builds go through `just` (needs `just`, `zig` and `rustup` on
PATH). Target keys: `pi1` (Pi 1B), `pi2` (Pi 2), `pi345` (Pi 3/4/5 64-bit),
`rv64` (RISC-V VisionFive 2). The binary lands in
`target/<triple>/release/morse-pi1`.

| Recipe | What it does |
|---|---|
| `just` / `just build [target]` | Build one target (default `pi1`, the kiosk build) |
| `just build-all` | Build all four board targets |
| `just package [target]` | Build + `target/dist/morse-pi1-<target>-<version>.tar.xz` (+ sha256) |
| `just test` | Host unit tests (`cargo test --lib --bins`) |
| `just smoke [target]` | Screenshot smoke-run of a built binary (needs `xvfb-run` or `DISPLAY`; CI runs it in per-arch containers) |

See `docs/armv6-build.md` for manual build flags, Pi 1B kiosk systemd units,
deploy, frame budget, and debugging.

## Checks

```sh
cargo fmt --check
just test
cargo clippy --all-targets -- -D warnings
```

## Deferred hardware

The megohmmeter is intentionally deferred. Its original coils use GPIO12/GPIO13,
which are not available on the Raspberry Pi 1B 26-pin header. The telegraph key
remains on BCM GPIO17 (physical pin 11) to GND (for example physical pin 6).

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

CRT rows are RMSE-gated only: AE(2%) saturates on scanline imagery, so its
threshold column is the `-` sentinel.

Pass/fail: `tools/compare_golden.sh` is decidable. It looks up the
`<screen>-<size>` row in `golden/thresholds.tsv` (CRT pairs key as
`<screen>-crt`; RMSE is on ImageMagick's 0-65535 quantum range; an `ae_max`
of `-` skips the AE check) and exits 0 on pass, 1 on a metric breach, and 2
on usage or tool errors (size mismatch, missing row, tool failure). Set
`GOLDEN_TSV` to judge against an alternate thresholds file.

Re-baselining is a deliberate edit of `golden/thresholds.tsv` after
eyeballing the diffs (no auto-update mode). Run
`tools/compare_golden_selftest.sh` after touching `compare_golden.sh`.
