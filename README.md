# Morse BBS Macroquad port

Rust/Macroquad port of Morse BBS for Raspberry Pi 1B, using Godot commit
`3fea04896088b69bd3b5df8d62954090f1be3473` as the behavior and visual reference.

Current state: the Pi 1B vertical slice starts on ARMv6, renders the menu and
SOS practice, accepts the existing UDP key bridge, and plays audio. The new
Macroquad renderer is being checked against Godot reference PNGs; all nine
screens are captured in 1024x768 and 1280x720 with dynamic clock/date/LED areas
masked.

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

Golden baseline (masked RMSE / AE(2%) pixels, lower is better):

| screen      | 1024x768 RMSE | 1024x768 AE(2%) | 1280x720 RMSE | 1280x720 AE(2%) |
|-------------|---------------|-----------------|---------------|-----------------|
| main        | 1588          | 21339           | 1479          | 21299           |
| difficulty  | 1696          | 24266           | 1594          | 24443           |
| nickname    | 1553          | 17754           | 1353          | 17686           |
| ready       | 2526          | 25240           | 2294          | 23786           |
| playing     | 1805          | 15599           | 1657          | 15581           |
| practice    | 1793          | 15461           | 1647          | 15443           |
| high_scores | 1322          | 13869           | 1218          | 13874           |
| game_over   | 1634          | 22959           | 1491          | 23340           |
| shift_end   | 1088          | 17833           | 1117          | 18062           |

RMSE is on ImageMagick's 0-65535 quantum range; numeric pass/fail thresholds land with the threshold story (story 2 of the full-port spec).

## ARMv6 build

See `docs/armv6-build.md`.
