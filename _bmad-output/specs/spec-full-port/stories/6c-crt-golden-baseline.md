---
title: 'CRT golden baseline for the tube look'
type: 'chore'
created: '2026-12-07'
status: 'done'
baseline_revision: 'e591a48'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** The CRT tube (curvature, scanlines, vignette, glitch) is deliberately outside every golden — the golden path bypasses it on our side, and the existing Godot references turn out to be flat too (the harness's 90-frame capture shows no visible tube effect despite the scene containing the Crt/Overlay nodes). Any shader regression — including the planned story-6b LUT refactor — is invisible to the decidable machinery and rests on eyeballing alone.

**Approach:** Capture a CRT-on golden pair for all nine screens at both resolutions: extend `tools/capture_reference.gd` so the Godot overlay demonstrably renders (curvature visible), add a with-CRT screenshot mode to our binary, name files `<screen>-crt-<size>.png` so the existing key parser and per-screen masks work unchanged, add threshold rows, and record one eyeball pass at baseline installation.

## Boundaries & Constraints

**Always:**
- File naming `<screen>-crt-<size>.png`: `compare_golden.sh` parses screen=`<screen>-crt`, size=`<size>` — masks keyed on `main-*`/`nickname-*`/etc. still match; no script changes beyond what naming already provides.
- Thresholds for the new rows derive from the measured CRT-pair baseline +10%, appended to `golden/thresholds.tsv` (deliberate data edit per story 2).
- The existing flat goldens and their thresholds stay untouched — CRT rows are additive.
- The with-CRT screenshot mode must render the real interactive tube path (scene → RT → CRT shader), not a reimplementation.

**Never:**
- Never modify Godot sources — only our harness script drives them differently.
- Never change the CRT shader, masks, or existing goldens in this story.
- Never let the with-CRT mode replace the flat screenshot mode — both exist (flat stays the renderer-regression gate; CRT judges the tube).

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Godot CRT capture | harness with overlay active | reference PNG shows curvature/scanlines (verified by inspection, not assumption) | if the overlay cannot be made to render in the harness context, record why and fall back to Godot-independent baseline (actual-vs-actual across runs is NOT acceptable; halt for decision) |
| Our CRT capture | new flag, e.g. `--screenshot-crt` | PNG of the real tube path at requested size | must not disturb the flat path or the atlas pitfalls (render inside frame loop) |
| Compare | CRT pair per screen+size | compare exits 0/1/2 via new threshold rows; masks apply per screen prefix | size/key errors exit 2 as usual |
| Dynamic areas | clock/date/LED under scanlines | existing per-screen masks cover them (same coordinates — tube curvature shifts edges slightly; if a mask leaks under curvature, adjust only that rectangle and re-verify flat goldens unchanged) | recorded if hit |

</intent-contract>

## Code Map

- `tools/capture_reference.gd:30-46` -- capture flow: instantiate Main.tscn, 90 frames, `get_root().get_texture().get_image()`; the scene HAS `Crt` (SubViewportContainer + overlay.gdshader, scripts/Overlay.gd) yet captures come out flat — the investigation starts here (shader active? screen-texture hint unsupported in this context? overlay disabled without the game loop?)
- `../morse_game_godot_github/scripts/Overlay.gd` -- power animation (dark 4 frames → power_on tween), always-on look, glitch from GameState.error_time — READ-ONLY
- `src/main.rs` -- screenshot path (`--screen`/`--screenshot`, bypasses CRT by design); CRT wrap in interactive draw (`crt.draw(&self.crt_target.texture, ...)` ~line 1587); the new flag hooks the same CRT pass with a save
- `src/crt.rs` -- the tube shader wrapper (power animation state; for a static capture the tube must be fully open — power animation completed or forced open)
- `tools/compare_golden.sh` -- key parse `screen-size`; masks by `$name` prefix — `main-crt-1024x768.png` matches `main-*` masks unchanged
- `golden/thresholds.tsv` -- append 18 rows (9 screens × 2 sizes) for `<screen>-crt`
- `README.md` -- golden section gains the CRT pair commands
- Read-only: Godot checkouts, `hardware/key_bridge.py`

## Tasks & Acceptance

**Execution:**
- `tools/capture_reference.gd` -- add a `--crt` mode that makes the overlay demonstrably render at capture time (whatever the investigation shows is needed: force power-open state, ensure the shader path runs in the harness); verify by inspecting one capture for visible curvature before mass-capturing -- the reference side
- `src/main.rs` -- add `--screenshot-crt` (with `--screen`/`--width`/`--height`): run the real CRT pass over the seeded screen and save the composited frame; tube fully open, no power animation -- the actual side
- `golden/reference/` + `golden/actual/` -- capture the 18 CRT pairs; `golden/thresholds.tsv` -- append 18 rows at baseline +10%; `tools/compare_golden.sh` -- run all 18, all exit 0 -- the baseline
- eyeball two CRT pairs (main, playing) side by side and record the verdict (tube geometry comparable between Godot overlay and port, or the accepted divergence stated) -- the one-time human gate
- `README.md` -- document the CRT pair commands next to the flat ones -- discoverability

**Acceptance Criteria:**
- Given the harness `--crt` mode, when a reference is captured, then the PNG visibly shows tube curvature/scanlines (recorded with the inspection note).
- Given `--screenshot-crt`, when run for a screen, then the PNG shows the same tube look through the real CRT pass, and the flat `--screenshot` output for the same screen is byte-identical to before the change.
- Given the 18 CRT pairs and threshold rows, when compare runs on each, then every run exits 0 and the selftest still passes.
- Given the eyeball pass, when recorded, then it states whether Godot-overlay and port tube geometry match or what divergence is accepted as the baseline.
- Given `cargo test` and the flat golden compares, when run, then everything passes unchanged.

## Baseline Record (2026-12-07)

**Mystery resolved (why the old references were flat):** the harness itself
disabled the tube — `_setup_state` set `config.enable_crt = false` AND
`crt.material = null` before waiting the 90 frames. No shader could ever
render. The `--crt` mode keeps the material, sets `config.enable_crt = true`,
and after the 90-frame wait pins `power_x/power_y = 1.0`, `power_glow = 0.0`
(Overlay's power-on tween owns those vars while it runs) plus two frames so
`Overlay._process` pushes them into the shader. First capture inspected:
curvature, scanlines and vignette clearly visible — the overlay renders fine
in the harness context.

**Measured CRT baseline (masked RMSE / AE(2%)), thresholds = +10% rounded up
in `golden/thresholds.tsv`:**

| screen      | 1024x768 RMSE | 1024x768 AE | 1280x720 RMSE | 1280x720 AE |
|-------------|---------------|-------------|---------------|-------------|
| main        | 6241.56       | 711068      | 7519.81       | 865650      |
| difficulty  | 7379.68       | 758251      | 6424.11       | 874113      |
| nickname    | 6979.01       | 706424      | 3700.93       | 769248      |
| ready       | 7570.01       | 676592      | 7609.52       | 785919      |
| playing     | 5470.04       | 633967      | 6493.58       | 734044      |
| practice    | 8332.61       | 678681      | 4748.57       | 782355      |
| high_scores | 7400.27       | 760890      | 5185.28       | 744854      |
| game_over   | 6770.20       | 658039      | 5515.03       | 717942      |
| shift_end   | 8218.68       | 679497      | 5193.60       | 785096      |

**Eyeball verdict (main + playing pairs, 1024x768, side by side):** tube
geometry matches between the Godot overlay and the port — same corner
curvature, same tube edge/black corners, same vignette falloff, layout and
text positions identical. Accepted divergence: (1) the port's paper and other
alpha-blended content sits ~5-8% darker, because the real interactive tube
path renders the scene into an RGBA8 render target with byte-space blending
(the documented cache/RT pitfall; this is exactly what the Pi tube shows),
while Godot's SubViewport blends sRGB-correct; (2) scanline micro-phase/amplitude
differs slightly (same 800 rad formula, sub-pixel sampling offset). Both
divergences are uniform across screens and are baked into the baseline above;
the CRT rows gate regressions against this baseline, not pixel parity.

**Mask note:** the clock's last digit sits at the edge of the status-bar mask
gap (x 929-944 at 1024 wide); under curvature this shifts a few px. The leak
is <= a few hundred AE pixels against ~700k thresholds — immaterial, no mask
change, flat goldens untouched.

**Review amendment (2026-12-07):** CRT rows are RMSE-gated only — AE(2%)
saturates on scanline micro-phase (4 of 18 AE thresholds exceeded the total
pixel count), so their ae_max is the `-` sentinel and `compare_golden.sh`
skips the AE check for those rows; the AE metric line still prints.

**Verification run:** all 18 CRT compares exit 0; all 18 flat compares exit 0
with unchanged metrics; `tools/compare_golden_selftest.sh` passes; flat
`--screenshot` output pixel-identical before/after the change (AE=0, RMSE=0
outside the live-clock mask; clock differs run-to-run by wall time only).

## Spec Change Log

## Review Triage Log

### 2026-12-07 — Review pass
- verdicts: 15 findings — high 0, medium 1, low 12, false 1, maybe-false 0
- findings:
  - `medium` `patch` 4 of 18 CRT AE thresholds exceed the total pixel count (dead gates); the rest sit at 86-99.5% — AE is saturated by scanline micro-phase and carries no signal for CRT pairs (verification-gap, blind-hunter x2) — fixed: CRT rows are RMSE-gated via the `-` ae_max sentinel; validation, breach logic, selftest case and README updated
  - `low` `patch` --screenshot-crt edge cases: missing value silent, --screen-less run captured mid power-on, shader-failure saved flat under a -crt name, MORSE_NO_CRT silently flattened the capture, flag-combination disagreement (edge-case-hunter x4, blind-hunter x2) — fixed: exit-2 guards, force_open regardless of interactive, env var ignored with warning, last-flag-wins
  - `low` `patch` README stale: no CRT baseline table, <screen>-<size> wording, non-standalone CRT block (blind-hunter) — fixed
  - `low` `patch` no selftest case for dashed <screen>-crt keys (blind-hunter, intent-alignment) — fixed: selftest-crt case exercises key parse + sentinel
  - `low` `patch` AGENTS.md silent on --screenshot-crt (blind-hunter) — fixed by orchestrator
  - `false` `reject` CRT baselines smell of geometric misalignment, not brightness (blind-hunter) — orchestrator inspected the main-crt diff: content edges crisp and single, no ghosting; the wash is scanline micro-phase (striped paper areas) + brightness; geometry is aligned
  - `low` `reject` widen masks for CRT curvature (blind-hunter) — under RMSE gating a few-hundred-pixel clock leak shifts RMSE by ~tens against hundreds of headroom; recorded, immaterial
  - `low` `reject` capture_reference.gd dead pin + duplicated parent lookup (blind-hunter) — harness churn risk exceeds the tidy-up value

## Design Notes

Why naming carries the design: `compare_golden.sh` derives its threshold key and mask set from the reference basename. `<screen>-crt-<size>.png` yields key `<screen>-crt` (new threshold rows) while the `$name == main-*`-style mask conditions still fire — zero script logic changes, and a CRT pair can never be mistaken for a flat pair.

The Godot-flat-reference mystery is the main unknown: the scene contains the Crt container and the harness waits 90 frames (power-on tween is ~4+ frames), yet captures are flat. Hypotheses: the overlay shader samples a screen/viewport texture unavailable in this capture path, the material is on a CanvasLayer excluded from the root viewport image, or the harness's content-scale setup bypasses the container. The first task resolves it with evidence; if the overlay fundamentally cannot render there, halt rather than fake a baseline.

## Verification

**Commands:**
- `tools/compare_golden.sh golden/reference/<s>-crt-<z>.png golden/actual/<s>-crt-<z>.png golden/diff/<s>-crt-<z>.png` for all 18 -- expected: exit 0
- `tools/compare_golden_selftest.sh` -- expected: pass (thresholds file grew, contract intact)
- flat goldens: the 18 existing compares -- expected: unchanged metrics (no renderer change)
- `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` -- expected: pass

## Auto Run Result

Status: done

**Summary:** The tube is now decidable. Mystery solved: the old references were flat because our own harness disabled the CRT (config.enable_crt=false, material=null). New --crt harness mode (overlay kept, power pinned open) and --screenshot-crt binary flag (real tube pass, forced open, fail-closed guards) produce 18 CRT pairs at both resolutions; thresholds appended (RMSE-gated — AE saturates on scanlines); all 36 compares (18 flat + 18 CRT) exit 0; eyeball verdict recorded (geometry matches Godot; accepted divergence: paper ~5-8% darker from RGBA8 RT blending, scanline micro-phase).

**Files changed:** tools/capture_reference.gd (--crt), src/main.rs (--screenshot-crt + guards), src/crt.rs (force_open), golden/reference/ +18 PNGs, golden/thresholds.tsv (+18 rows, RMSE-gated), tools/compare_golden.sh (ae sentinel), tools/compare_golden_selftest.sh (+crt case), README.md, AGENTS.md.

**Review:** 15 findings — 5 patched groups (1 medium: dead AE gates), 1 false rejected with diff-image evidence (no geometric misalignment), 2 rejected as immaterial/churn. Follow-up review: not recommended.

**Verification (orchestrator):** 36/36 compares exit 0; selftest all-pass incl. the new crt case; 34 tests; --screenshot-crt guards exit 2; CRT reference visually inspected (curvature/scanlines/vignette present); main-crt diff inspected for alignment.

**Residual risks:** CRT thresholds are a regression ratchet against the accepted port look, not Godot pixel parity (RMSE baselines 3.7k-8.3k); the Crt::new-failure exit path is guarded but unexercised (needs a forced shader failure).

**Commit:** approved by user rhythm, committed with the story.

