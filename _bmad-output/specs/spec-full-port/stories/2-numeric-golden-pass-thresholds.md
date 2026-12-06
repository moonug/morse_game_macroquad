---
title: 'Numeric golden pass thresholds in compare_golden.sh'
type: 'feature'
created: '2026-12-06'
status: 'done'
followup_pass: true
baseline_revision: 'e86bc20d02beaefc78ce7da6eb269af8b54bc4db'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** The golden baseline (README table, story 1) is measurement-only — "lower is better" with no pass/fail, so a regression and an accepted diff look identical. SPEC-full-port Open Question 1 asks for the numeric threshold that formally counts as a pass.

**Approach:** Give `tools/compare_golden.sh` per-screen, per-resolution thresholds (baseline + headroom, stored as data next to the references) and make it exit non-zero on breach, so golden verification becomes a decidable check.

## Boundaries & Constraints

**Always:**
- Thresholds derive from the story-1 baseline table (18 pairs, both resolutions) plus a stated headroom margin.
- Thresholds live as data in `golden/thresholds.tsv` (committable, next to the references they judge), one row per screen+resolution: RMSE max and AE(2%) max.
- Exit codes: 0 pass, 1 metric breach, 2 usage/size/lookup errors (size mismatch already exits 2).
- Metrics printing stays unchanged (RMSE and AE(2%) lines) so existing logs/eyeballing keep working.
- All 18 current pairs must pass under the new thresholds.

**Never:**
- Never change mask geometry, capture harnesses, or renderers in this story.
- Never silently pass an unknown screen/resolution — a missing threshold row is an explicit error, not a skip.
- Never auto-update thresholds from current actuals (no --update mode); re-baselining is a deliberate edit (story 6 will do it).

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Pass | actual within thresholds | prints RMSE/AE, exit 0 | — |
| Breach | metric above threshold (e.g. wrong-screen actual) | prints RMSE/AE and which threshold breached, exit 1 | diff PNG still written for inspection |
| Unknown pair | no threshold row for basename | error naming the missing row, exit 2 | — |
| Size mismatch | ref/actual dimensions differ | existing message, exit 2 | unchanged |
| Malformed thresholds file | missing/unparseable TSV | error, exit 2 | never silently pass |

</intent-contract>

## Code Map

- `tools/compare_golden.sh` -- the only file with logic changes: after computing RMSE/AE, look up `<screen>-<size>` in `golden/thresholds.tsv` and compare; basename parsing already exists (`name=$(basename "$ref")`)
- `golden/thresholds.tsv` -- new data file: screen, size, rmse_max, ae_max per row (18 rows from the README baseline + margin)
- `README.md` -- golden section: replace "thresholds land with story 2" note with the pass/fail semantics and how to re-baseline deliberately
- `golden/reference/`, `golden/actual/` -- read-only inputs; the 18 existing pairs are the acceptance fixture
- Read-only: `src/` (no code changes), `../morse_game_godot_github`, `hardware/key_bridge.py`

## Tasks & Acceptance

**Execution:**
- `golden/thresholds.tsv` -- create with 18 rows: per screen+resolution RMSE max and AE(2%) max from the README baseline plus the approved headroom margin -- the decidable contract
- `tools/compare_golden.sh` -- after printing metrics, look up the row by `<screen>-<size>` from the ref basename, compare RMSE and AE against the maxima, exit 1 with a breach message naming the metric; exit 2 on missing row or malformed file -- makes golden verification decidable
- `README.md` -- document pass/fail semantics, exit codes, and that re-baselining is a deliberate thresholds.tsv edit -- keeps the commands where the workflow lives
- `tools/compare_golden.sh` self-check -- run all 18 pairs (expect pass) and one deliberately wrong pair, e.g. main reference vs difficulty actual (expect exit 1) -- proves both directions

**Acceptance Criteria:**
- Given the 18 committed baseline pairs, when compare runs on each, then every run prints RMSE/AE and exits 0.
- Given a mismatched pair (main reference vs difficulty actual at the same size), when compare runs, then it exits 1 and names the breached metric(s).
- Given a screen/size with no threshold row, when compare runs, then it exits 2 naming the missing row and does not report pass.
- Given the thresholds file removed or malformed, when compare runs, then it exits 2 rather than passing silently.
- Given the story is complete, when `git status` is inspected, then `golden/thresholds.tsv` is tracked (not gitignored) and SPEC-full-port Open Question 1 is answered in the README.

## Spec Change Log

## Review Triage Log

### 2026-12-06 — Follow-up review pass
- verdicts: 20 findings — high 0, medium 5, low 13, false 1, maybe-false 0 (grouped by root cause; duplicates kept as rows)
- findings:
  - `medium` `patch` selftest mutates tracked thresholds.tsv (SIGKILL/concurrency/cp-fail leaves bogus file, all-pass illusion) (blind-hunter x2, edge-case-hunter, verification-gap) — fixed: GOLDEN_TSV env override; selftest works on a temp copy, no restore trap
  - `medium` `patch` AE-only/RMSE-only breach paths never isolated — deleting one awk leg stayed green (verification-gap) — fixed: two dedicated selftest cases
  - `medium` `patch` compare-failure-to-exit-2 guard untested (the first pass's high) (verification-gap) — fixed: PATH-stubbed garbage compare case asserts exit 2
  - `medium` `patch` custom fuzz compared against AE(2%)-calibrated thresholds — meaningless verdict (blind-hunter) — fixed: non-default fuzz exits 2
  - `low` `patch` misnamed-image, malformed-row, size-mismatch exit-2 paths uncovered (verification-gap x2, blind-hunter) — fixed: three selftest cases
  - `low` `patch` duplicate TSV rows silently first-match (blind-hunter, edge-case-hunter) — fixed: duplicate key exits 2
  - `low` `patch` multi-frame identify breaks arithmetic, exits 1 masquerading as breach (edge-case-hunter) — fixed: numeric geometry check exits 2
  - `low` `patch` metric parse brittle to ImageMagick warning lines (blind-hunter) — fixed: parse from last output line
  - `low` `patch` only matched TSV row validated; spec matrix wants whole-file malformed -> exit 2 (edge-case-hunter) — fixed: whole-file validation pass naming the bad line
  - `low` `patch` README "on every run" claims false for early exit-2 paths (blind-hunter, edge-case-hunter) — fixed: scoped to runs reaching comparison; GOLDEN_TSV and fuzz restriction documented
  - `low` `defer` concurrent compare runs clobber fixed tmp mask paths (edge-case-hunter) — pre-existing before this story; no concurrent caller exists
  - `false` `reject` CRLF-saved TSV misparses (blind-hunter) — LF-only workflow on macOS; failure mode is a safe exit 2
  - `low` `defer→resolved` AGENTS.md golden workflow line stale (blind-hunter) — workflow defers agent-context edits; orchestrator updated AGENTS.md directly per standing instructions

### 2026-12-06 — Review pass
- verdicts: 14 findings — high 1, medium 2, low 8, false 1, maybe-false 0 (2 grouped pairs counted per finding; totals by row below)
- findings:
  - `high` `patch` failed compare yields non-numeric metrics coerced to 0 — silent pass (blind-hunter, edge-case-hunter, verification-gap; reproduced with a stub) — fixed: rmse_val/ae_val validated against ^[0-9]+([.][0-9]+)?$, parse failure exits 2
  - `medium` `patch` identify/magick failures under set -e exit 1, indistinguishable from a breach (blind-hunter, verification-gap) — fixed: explicit guards on all identify/magick calls exit 2; exit 1 now means breach only
  - `medium` `patch` threshold lookup trusts filename size suffix, never cross-checked with measured dimensions (blind-hunter, edge-case-hunter; reproduced with misnamed pair) — fixed: filename size vs measured ${width}x${height} mismatch exits 2
  - `low` `patch` non-numeric threshold row passes the empty-field check, awk coerces to 0, exit 1 instead of specified exit 2 (blind-hunter, edge-case-hunter) — fixed: numeric regex on rmse_max/ae_max in the malformed check
  - `low` `patch` README "metrics lines print unchanged" inaccurate — old format was one run-on line (blind-hunter, edge-case-hunter, verification-gap) — fixed: README reworded to describe actual behavior
  - `low` `patch` README "diff PNG is still written" implied breach-only writing (blind-hunter) — fixed: README states the diff is written on every run
  - `low` `patch` no explicit exit 0 on the pass path (blind-hunter) — fixed: exit 0 appended
  - `low` `defer→resolved` no persistent self-test for the exit-0/1/2 decision paths (blind-hunter, verification-gap) — user approved the harness; tools/compare_golden_selftest.sh added (4 synthetic checks, all passing), deferred item closed
  - `false` `reject` breach message goes only to stderr, invisible to stdout-capturing CI (blind-hunter) — no stdout consumer exists in the repo; the contract is the exit code, stderr is the correct channel
  - `low` `reject` re-baseline rule exists only as a TSV comment (blind-hunter) — the rule lives next to the data it governs; story 6 owns the re-baseline mechanics

## Design Notes

Headroom margin: **+10% over baseline for both RMSE and AE(2%)**, rounded up to integers (approved at the spec checkpoint). Rationale: observed cross-resolution noise was ~3% (shift_end), capture-timing noise (QSL bar, status LEDs partially masked) adds a few percent more; 10% absorbs run-to-run variance without letting a structural regression (mispositioned block, wrong cols) through — those moved metrics by 25-60% historically. Story 6 (glow) re-baselines deliberately by editing the TSV after eyeballing diffs.

Threshold lookup keys off the reference basename (`<screen>-<size>.png`), so ad-hoc files outside the naming convention get the explicit exit-2 path, not a silent pass.

## Verification

**Commands:**
- `for s in main difficulty nickname ready playing practice high_scores game_over shift_end; do for z in 1024x768 1280x720; do tools/compare_golden.sh golden/reference/$s-$z.png golden/actual/$s-$z.png golden/diff/$s-$z.png || echo "FAIL $s $z"; done; done` -- expected: no FAIL lines, all exit 0
- `tools/compare_golden.sh golden/reference/main-1024x768.png golden/actual/difficulty-1024x768.png /tmp/neg.png; echo "exit=$?"` -- expected: exit=1 with breach message
- `tools/compare_golden.sh golden/reference/main-1024x768.png golden/actual/main-1280x720.png /tmp/neg2.png; echo "exit=$?"` -- expected: exit=2 (size mismatch, unchanged behavior)
- `cargo fmt --check && cargo test` -- expected: pass (guard; no src/ changes)

## Auto Run Result

Status: done

**Summary:** Golden verification is now decidable. `golden/thresholds.tsv` holds per-screen-per-resolution RMSE/AE(2%) maxima (story-1 baseline +10% rounded up, margin approved by the user); `tools/compare_golden.sh` looks up the row by reference basename and exits 0 pass / 1 breach / 2 usage-or-tooling error. SPEC-full-port Open Question 1 is resolved (README + SPEC.md updated).

**Files changed:**
- `golden/thresholds.tsv` — new tracked data file, 18 rows
- `tools/compare_golden.sh` — threshold lookup, numeric validation of metrics and thresholds, filename/measured size cross-check, guarded tool calls, explicit exit codes
- `README.md` — pass/fail semantics, exit codes, deliberate re-baseline procedure
- `SPEC.md` + `.memlog.md` — OQ1 closed, decision recorded

**Review:** 14 findings — 7 patched (1 high silent-pass hole, 2 medium, 4 low), 1 deferred (self-test harness — needs explicit user approval per test-proportionality rules), 2 rejected (1 false, 1 documented-elsewhere), 4 grouped duplicates folded into their root-cause rows.

**Follow-up review:** pass 2 completed (user-approved). 20 findings triaged, 11 patched including the pass-1 named risk (garbage-compare guard now covered by a PATH-stub selftest case). No high patched in this pass — converged; further follow-up not recommended. Selftest grew to 10 cases; compare_golden.sh gained GOLDEN_TSV override, whole-file TSV validation, duplicate-row detection, multi-frame guard, last-line metric parse, custom-fuzz rejection.

**Verification (orchestrator, after patches):** all 18 baseline pairs exit 0; wrong-screen pair exit 1 naming both metrics; ref/actual size mismatch exit 2; filename/measured size mismatch exit 2 with both sizes named; corrupt input exit 2; missing/garbage thresholds file exit 2 (implementer-verified, spot-checked); cargo fmt --check and cargo test (28) green; bash -n clean.

**Residual risks:** ImageMagick 6 vs 7 compare-output format variance untested (this workflow runs IM7 on the Mac only); AE value assumed integer (IM prints integer AE — held across all 18 pairs).

**Commit:** pending user approval (standing rule: no git mutations without explicit confirmation).

