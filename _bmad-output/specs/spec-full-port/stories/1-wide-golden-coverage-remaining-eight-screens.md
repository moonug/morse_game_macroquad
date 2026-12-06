---
title: 'Wide golden coverage for remaining eight screens'
type: 'chore'
created: '2026-12-06'
status: 'done'
baseline_revision: 'NO_VCS'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred:
  - summary: >-
      Numeric golden pass/fail thresholds (RMSE and AE(2%) per screen) are not
      defined; the baseline table is measurement-only.
    evidence: >-
      Deferred by design: story 2 of stories.yaml owns threshold definition;
      recorded here so the baseline's lack of acceptance criterion is not lost.
    location: README.md golden baseline table
    severity: low
---

<intent-contract>

## Intent

**Problem:** CAP-1 of SPEC-full-port requires every game state to pass the masked golden comparison at both 1024x768 and 1280x720, but only `main` has a 1280x720 reference/actual pair; the other eight states are verified at 1024x768 only.

**Approach:** Capture Godot references and Macroquad actuals at 1280x720 for the eight missing states using the existing harnesses unchanged, run the masked compare for each pair, and record the resulting RMSE/AE(2%) numbers as the wide baseline.

## Boundaries & Constraints

**Always:**
- Reference PNGs come only from `tools/capture_reference.gd` run against `../morse_game_godot_github` with the isolated HOME (`HOME="${TMPDIR%/}/opencode/morse-golden-home"`).
- Actual PNGs come from the existing screenshot CLI: `cargo run -- --no-bridge --frames 3 --screenshot golden/actual/<state>-1280x720.png --width 1280 --height 720 --screen <state>`.
- Comparison goes through `tools/compare_golden.sh` (masking is width/cols-relative and already resolution-generic).
- The eight states: difficulty, nickname, ready, playing, practice, high_scores, game_over, shift_end.

**Never:**
- Never modify Godot sources, `hardware/key_bridge.py`, or hand-edit/copy PNGs into `golden/reference/`.
- Never change renderers or the screenshot path to make a wide capture look better — a wide mismatch is recorded, not fixed, in this story (fixes are follow-up stories judged against the story-2 thresholds).
- Never weaken masks to hide real content differences; mask geometry may be adjusted only if a dynamic element (clock/date/LED) demonstrably leaks outside the current mask at 1280x720, and only that rectangle changes.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Wide reference capture | `--state <s> --size 1280x720` | 1280x720 PNG per state in golden/reference/ | Harness errors (missing --out, save_png failure) abort; capture is retried, not hand-fixed |
| Wide actual capture | `--width 1280 --height 720 --screen <s>` | 1280x720 PNG per state in golden/actual/ | Size-mismatch in compare exits 2 — indicates wrong capture flags, re-capture |
| Mask leak at wide | dynamic pixel outside mask rect | Diff clusters only at clock/date/LED positions | Adjust only that mask rectangle in compare_golden.sh, re-run both resolutions to confirm no regression at 1024x768 |
| Renderer wide bug | structural diff (mispositioned blocks, wrong cols) | RMSE/AE recorded with note; NOT fixed here | Logged in Auto Run Result as follow-up input for story 2 thresholds |

</intent-contract>

## Code Map

- `tools/capture_reference.gd` -- reference harness; `--state`/`--size`/`--out` flags (lines 12-22), sets window+content scale to `--size` (lines 30-32), `_setup_state` builds each screen state
- `tools/compare_golden.sh` -- masked diff; computes cols/offset_x from image width, masks status LEDs (bottom-right), main duty line, nickname clock, game_over QSL header, tape area for ready/practice/playing/shift_end; prints RMSE and AE(2%)
- `src/main.rs` -- CLI: `--width`/`--height` (lines 102-113), `--screen` state setup (lines 194-342); screenshot mode bypasses cache and CRT
- `src/render.rs` -- all renderers cols-driven: `resize()` sets `cols = max(width/12, 80)`, `offset_x` centers the grid (lines 218-220); no 1024-only assumptions
- `golden/reference/main-1280x720.png`, `golden/actual/main-1280x720.png` -- existing wide pair proving the pipeline (RMSE 1479)
- `README.md` -- golden capture/compare command reference
- Read-only: `../morse_game_godot_github` (Godot reference), `hardware/key_bridge.py`

## Tasks & Acceptance

**Execution:**
- `golden/reference/` -- capture the eight missing 1280x720 references via `tools/capture_reference.gd` (loop over states, isolated HOME) -- completes the wide reference set
- `golden/actual/` -- capture the eight matching 1280x720 actuals via the screenshot CLI -- provides the comparison inputs
- `tools/compare_golden.sh` -- run per pair, record RMSE and AE(2%) per state; only if a dynamic-area leak is visible in the diff, adjust that mask rectangle and re-verify both resolutions -- produces the wide baseline without hiding real diffs
- `README.md` -- extend the golden status note with the wide per-screen numbers next to the existing 1024x768 ones -- keeps the recorded baseline where the commands live

**Acceptance Criteria:**
- Given the eight states, when references are captured at 1280x720, then `golden/reference/<state>-1280x720.png` exists for each and is 1280x720 pixels.
- Given the eight states, when actuals are captured with `--width 1280 --height 720`, then `golden/actual/<state>-1280x720.png` exists for each at the same size.
- Given all eight wide pairs, when `tools/compare_golden.sh` runs on each, then every run prints RMSE and AE(2%) without a size-mismatch exit, and the numbers are recorded in README.md alongside the 1024x768 baseline.
- Given any wide diff dominated by a dynamic element outside its mask, when the mask rectangle is adjusted, then re-running 1024x768 compares for that state shows unchanged metrics.
- Given the full run, when goldens are inspected, then no file in `golden/reference/` was written by anything other than the harness.

## Spec Change Log

## Review Triage Log

### 2026-12-06 — Review pass
- verdicts: 10 findings — high 0, medium 0, low 3, false 7, maybe-false 0
- findings:
  - `false` `reject` actual/diff PNGs gitignored so 18 of 27 listed files uncommittable (blind-hunter, verification-gap) — intentional design: actuals/diffs are regenerable artifacts, only references are committable per policy; the "27 new files" impression came from the review diff listing, not the change
  - `false` `reject` main-1280x720 reference listed as new implying possible hand edit (blind-hunter) — mtime 2026-12-05 16:42 predates the story; not recaptured, listing was a glob artifact of the NO_VCS diff
  - `false` `reject` masks not resolution-safe, content shifts ~24px at 720 (blind-hunter) — mechanism disproven: rows=(height/24) so offset_y=0 at both 768 and 720; outcome disproven: all wide AE in family with 1024 (8 of 9 lower), inspected nickname/shift_end/main wide diffs show no unmasked dynamic clusters
  - `low` `patch` no reproduction path for the wide baseline in README (blind-hunter) — fixed: golden example block parameterized (s/size/w/h + state list) covering all 18 pairs
  - `low` `patch` stale flat diff-output path in README example (blind-hunter, verification-gap) — fixed: example writes golden/diff/$s-$size.png matching the real convention
  - `low` `patch` baseline table lacks units and threshold pointer (blind-hunter) — fixed: note under table (RMSE on 0-65535 quantum range; thresholds land with story 2); the threshold half itself is deferred to story 2 per the approved stories.yaml split
  - `false` `reject` shift_end wide worse than 1024 suggests mask misalignment (blind-hunter) — diff inspection: delta is the dynamic QSL progress bar fill at capture time, unmasked at both resolutions by design; +2.7% timing noise, honestly recorded
  - `false` `reject` font_metrics.json validity at wide unstated (blind-hunter) — char_w/char_h (12/24) and font_size are resolution-independent constants in Renderer::recompute; metrics are per point size, no wide variant exists or is needed

## Design Notes

The mask geometry in `compare_golden.sh` is already expressed in image-width/cols terms, so 1280x720 should mask correctly without edits; the only known wide-unknown is whether Godot's wide layout shifts a dynamic element (e.g. the nickname clock) outside its current rectangle. The main-wide pair (RMSE 1479, in family with the 1024 numbers 1322-2526) suggests the renderers scale cleanly, so large wide outliers more likely indicate a mask leak than a renderer bug — check the diff image first.

## Verification

**Commands:**
- `identify -format '%wx%h' golden/reference/<s>-1280x720.png golden/actual/<s>-1280x720.png` (per state) -- expected: `1280x720` for all sixteen files
- `tools/compare_golden.sh golden/reference/<s>-1280x720.png golden/actual/<s>-1280x720.png golden/diff/<s>-1280x720.png` (per state) -- expected: prints RMSE and AE(2%), exit 0
- `cargo fmt --check && cargo test` -- expected: pass (guard against accidental source edits; this story should not touch src/)

## Auto Run Result

Status: done

**Summary:** Wide (1280x720) golden coverage completed for the eight remaining screens. References captured via the Godot harness, actuals via the screenshot CLI, masked compare run for all nine wide pairs, and the per-screen RMSE/AE(2%) baseline recorded in README.md next to the 1024x768 numbers. No renderer, mask, harness, or bridge changes.

**Files changed:**
- `golden/reference/{difficulty,nickname,ready,playing,practice,high_scores,game_over,shift_end}-1280x720.png` — new wide references (harness-only)
- `golden/actual/*-1280x720.png`, `golden/diff/*-1280x720.png` — regenerable comparison artifacts (gitignored by design)
- `README.md` — nine-screen both-resolutions status, baseline table, parameterized repro commands, RMSE units note

**Review:** 10 findings — 3 low patched (README docs), 7 false rejected with evidence, 0 medium/high. Deferred: numeric golden pass thresholds (owned by story 2 per the approved stories.yaml).

**Follow-up review:** not recommended (no high, fewer than two medium patches).

**Verification:** all 18 wide PNGs exactly 1280x720 (identify); compare_golden.sh exit 0 with RMSE+AE for all 9 wide pairs (re-run by orchestrator, numbers match README); 1024x768 metrics re-run unchanged; cargo fmt --check and cargo test (28 passed) green after the doc patch.

**Residual risks:** wide diffs carry the same FreeType-vs-fontdue edge noise as 1024 (recorded, judged by story 2 thresholds); the dynamic QSL progress bar and status bar are unmasked at both resolutions by design and contribute capture-timing noise (shift_end +2.7% wide vs 1024).

**Commit:** skipped — standing user rule requires explicit approval for git mutations; the repo still has no commits, first commit is the user's call.

