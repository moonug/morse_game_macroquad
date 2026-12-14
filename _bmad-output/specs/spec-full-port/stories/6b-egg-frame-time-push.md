---
title: 'Egg frame-time push, profile first'
type: 'refactor'
created: '2026-12-07'
status: 'done'
baseline_revision: '92a6ed0'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred:
  - summary: >-
      Egg frame-cache pixels have no automated golden verification; seeding
      a --screen egg state (deterministic circuits phase, departed-clock row
      masked) would make the egg decidable.
    evidence: >-
      Goldens cannot reach the egg (interactive-only, real-clock row); the
      cache's correctness rests on the shared-predicate construction and one
      eyeballed tube grab. Deferred by the done checkpoint 2026-12-07.
    location: src/render.rs egg_frame_key / src/main.rs egg_cache
    severity: medium
---

<intent-contract>

## Intent

**Problem:** After the halo atlas (story 6), the easter egg still runs ~108.5ms median per frame on the Pi 1B — a slideshow during the game's showcase moment. The remaining cost is the egg scene plus the CRT pass; which share each contributor (CRT shader, fire trails, neon cores/halo fill, egg phases) actually holds is unmeasured.

**Approach:** Profile first on the Pi — quantify CRT vs scene, then the scene's parts — and optimize the measured top contributor(s), judged against the story-6c CRT golden (tube look must not move) and the flat goldens.

## Boundaries & Constraints

**Always:**
- Measurements come from the Pi with same-binary A/B (env toggles), short runs (the Pi hard-crashed once under sustained measurement load — keep sessions brief, watch for recurrence).
- The CRT golden pairs (story 6c) and flat goldens must pass after every visual-path change; a deliberate look change requires the user's done checkpoint.
- Wall-time scheduling, animation durations, and the egg's behavior/timeline are unchanged — this is frame cost, not choreography.

**Never:**
- Never reduce animation quality by design (fewer particles, lower glow) without the done checkpoint explicitly approving the visible change.
- Never touch the egg timeline, trigger, or skip logic.
- Never optimize unmeasured paths — the profile decides the order.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Profile run | Pi, MORSE_TRACE + toggles (MORSE_NO_CRT, MORSE_NO_HALO, trail toggle if added for measurement) | recorded ms shares: CRT pass, scene minus CRT, trails, neon, per-phase (accel/circuits/flash) | Pi crash mid-run → record, retry once, shorten runs |
| CRT LUT optimization (if chosen) | static curvature/scanline/vignette precomputed into a mask texture | CRT pass cost drops; 18 CRT goldens exit 0; glitch stays dynamic | golden breach → rework or done-checkpoint decision |
| Scene optimization (if chosen) | top scene contributor addressed | egg median drops accordingly | golden breach → same |
| Acceptance | final Pi A/B | egg median recorded vs 108.5ms baseline; Playing unaffected or better | — |

</intent-contract>

## Code Map

- `src/egg.rs` + `src/render.rs:draw_easter_egg` (535+) -- egg phases: acceleration (flux capacitor, speedometer), time circuits + fire trails + jump flash; neon text via the halo path; trails are per-frame particle draws
- `src/crt.rs` -- the tube shader: curvature (per-pixel division/sqrt), scanlines (sin), vignette (length) — all static per resolution; glitch branch dynamic; ~34ms of every dynamic Pi frame (idle menu baseline)
- `src/main.rs` -- MORSE_TRACE timing lines (`egg frame took`, `playing dynamic took`); env toggles MORSE_NO_CRT / MORSE_NO_HALO exist
- `golden/reference/*-crt-*.png` + `golden/thresholds.tsv` -- the story-6c tube gate (RMSE-only rows)
- `docs/armv6-build.md` -- frame-cost table (egg 108.5ms median, Playing ~62ms, idle ~34ms) and the draw-call-cost lesson
- Pi: $MORSE_PI_HOST-placeholder, morse-xorg inactive after reboot (start it), bridge running, /tmp/morse-pi1 = story-6 build
- Read-only: Godot checkouts, `hardware/key_bridge.py`

## Tasks & Acceptance

**Execution:**
- Pi prep: start morse-xorg.service, verify bridge, deploy current HEAD build -- measurement baseline matches committed code
- profile: instrument (temporary or trace-gated) per-phase and per-pass timing; run short A/B sessions (CRT on/off, halo on/off, trails on/off); record the ms breakdown table in the story file -- the profile decides
- optimize the measured top contributor(s) within the boundaries (leading candidates: CRT static LUT mask texture; trail particle cost; static-phase caching) -- each step re-runs the CRT + flat goldens
- Pi A/B: egg median/p95 before/after, Playing sanity -- the acceptance numbers
- `docs/armv6-build.md` -- update frame-cost table and add the profile findings -- docs stay true

**Acceptance Criteria:**
- Given the profile, when recorded in the story file, then it names the ms share of: CRT pass, neon (halo+core), fire trails, rest of scene — measured on the Pi with same-binary toggles.
- Given the optimizations, when the CRT golden compares run, then all 18 exit 0 (tube look unchanged); all 18 flat compares exit 0.
- Given the final Pi A/B, when recorded, then the egg median is materially below 108.5ms with the improvement attributed to the optimized contributor(s); the story file states the new number and the done checkpoint judges whether it is enough.
- Given `cargo test` + clippy + fmt, when run, then all pass.
- Given any visible change beyond measurement noise, when detected, then it is flagged for the done checkpoint, not shipped silently.

## Profile (2026-12-07, Pi $MORSE_PI_HOST-placeholder, same binary, env toggles)

Environment after the reboot: morse-xorg restarted, key bridge restarted
(pid 914, ~18% CPU steady — same script as story 6), X at 1920x1080
(/etc/X11/xorg.conf.d/90-monitor.conf pins it; dated 2026-12-05, so it
predates the story-6 numbers). Binary = HEAD (92a6ed0) + measurement-only
toggles (MORSE_EGG_BLANK / _NO_NEON / _NO_TRAILS / _NO_FLUX, read once at
startup; trace line gained t= for phase bucketing). Driver:
tools/profile_egg_pi.py (starts game, injects 88 over UDP 5005, parses
`egg frame took ... t=...`).

Baseline discrepancy vs story 6: overall CPU median is 163.7ms here vs the
108.5ms recorded on 2026-12-06, same committed code. Per-phase split shows
why the number moved: the accel phase runs ~83ms median but the circuits
phase (10 neon strings) runs ~171ms and dominates the 13s window. The
story-6 figure and this one are different sessions; per the story-6 lesson
only same-binary, same-session A/B deltas are comparable. All shares below
are from ONE session.

| run | frames | cpu med | cpu p95 | wall med | wall p95 | accel med | circuits med |
|-----|--------|---------|---------|----------|----------|-----------|--------------|
| baseline | 70 | 163.7 | 195.8 | 200.0 | 230.0 | 83.2 | 171.4 |
| no-crt | 266 | 9.7 | 16.7 | 50.0 | 70.0 | 6.7 | 10.5 |
| blank-crt-only | 371 | 7.8 | 11.9 | 30.0 | 40.0 | 8.5 | 7.7 |
| no-neon | 365 | 8.6 | 12.9 | 30.0 | 40.0 | 10.5 | 8.3 |
| no-trails | 116 | 94.3 | 117.2 | 120.0 | 140.0 | 49.0 | 103.8 |
| no-flux | 121 | 93.8 | 116.5 | 120.0 | 140.0 | 42.7 | 102.6 |

Round-1 reading (each row is one 13s egg, same binary, env toggles):

- The CRT pass machinery is NOT the cost: blank-crt-only (tube over an
  empty scene) is 7.8ms — the story's leading suspect (CRT LUT) is dead.
- The scene without neon text is NOT the cost either: no-neon is 8.6ms
  with the tube on; the whole scene without the tube (no-crt) is 9.7ms.
- The cost is the INTERACTION: neon text drawn into the CRT render
  target. Runs with neon + tube: 94-164ms; every run missing either
  factor: 8-10ms. no-trails/no-flux (neon kept) land at ~94ms and their
  accel-phase medians (49/43ms vs baseline 83) show ~40% run-to-run
  environment noise on top — only the ~10x bimodal split is signal.
- Consequence: optimize the neon-into-render-target interaction, not the
  shader math and not the scene content. Round 2 splits neon into halo
  blits vs core glyphs and swaps the tube shader for a flat blit
  (MORSE_CRT_FLAT, MORSE_EGG_NO_HALO_BLIT, MORSE_EGG_NO_CORE toggles).

Round 2 (warm Pi; the round-1 baseline of 163.7 was cold-start inflated —
the warm baseline reproduces at ~95-97ms, consistent with story 6's 108.5):

| run | frames | cpu med | cpu p95 | wall med | wall p95 | accel med | circuits med |
|-----|--------|---------|---------|----------|----------|-----------|--------------|
| baseline (warm) | 119 | 97.3 | 119.7 | 120.0 | 140.0 | 51.1 | 103.6 |
| flat-crt | 138 | 91.6 | 116.3 | 110.0 | 130.0 | 46.6 | 102.4 |
| core-only | 295 | 17.1 | 29.7 | 40.0 | 60.0 | 23.6 | 16.3 |
| halo-only | 180 | 49.6 | 61.4 | 70.0 | 90.0 | 29.4 | 52.5 |

Round-2 reading:

- flat-crt == baseline: the tube shader's ALU is irrelevant. The story's
  CRT-LUT candidate is dead for good.
- core-only (halos off) 17.1 vs halo-only (cores off) 49.6: both neon
  layers pay, halos ~4x more — they are ~5-10x the glyph area.
- Per-pixel accounting across all runs: ANY textured fill into an app
  render target costs ~21ns/px on this stack (~48Mpx/s), vs ~3ns/px into
  the glamor window framebuffer. Halos ~2Mpx/frame = ~41ms, cores ~0.24Mpx
  = ~5-9ms, 33-draw fallback ~8Mpx = ~170ms (story 6's number) — all fit.
- Round 3 falsified the "render-target texture sampling" hypothesis: a
  plain-texture mirror of the halo atlas (readback + reupload, byte-exact
  v-layout) changed nothing (102.5 vs 97.3 warm baseline) and added sync
  hitches (wall p95 390ms). Reverted. The penalty is the render-target
  DESTINATION, not the sampled texture.

## Optimization (profile-decided)

Textured fills into render targets are the hardware's slow path, so the
win is to stop re-drawing the egg scene into the CRT target every frame.
During the post-jump window (t2 >= TRAILS: no accel, flash or trails) the
egg picture is a pure function of a small key: the GREAT SCOTT / prompt
blink phases, the one-way ROADS reveal, and the departed-clock minute
(Renderer::egg_frame_key, sharing its predicates with the draw code).
main.rs bakes the scene into a dedicated egg_cache render target only when
that key changes (~3 bakes/s) and lets the tube re-shade the cached
texture on every other frame — the same pattern the static screens
already use (redraw_cache + finish_crt over an unchanged texture), so a
cache-hit egg frame draws no scene at all. Freshly rendered glow halos
invalidate the key (ensure_glow_halos now reports renders). The animated
window (accel/flash/trails) keeps the live path by design; MORSE_EGG_NO_CACHE=1
forces it for same-binary A/B. Wall-time scheduling, timeline, trigger and
skip logic are untouched; the baked picture is pixel-identical to a live
draw at the same key by construction (same draw calls, same parameters).

Round 3 acceptance A/B (same binary, warm Pi):

| run | frames | cpu med | cpu p95 | wall med | wall p95 | accel med | circuits med |
|-----|--------|---------|---------|----------|----------|-----------|--------------|
| baseline (cache on) | 221 | 1.6 | 104.1 | 40.0 | 140.0 | 49.0 | 0.6 |
| egg-no-cache | 119 | 95.5 | 118.1 | 120.0 | 140.0 | 51.0 | 104.1 |

Egg median 95.5 -> 1.6ms CPU (-98%), circuits phase 104 -> 0.6ms, wall
median 120 -> 40ms (the 1920x1080 X present floor — no-crt runs bottom
out there too). p95 is the ~3/s bake frames at ~104ms (one live-frame
cost each). Frames per 13s egg: 119 -> 221. vs the story's 108.5ms
reference: materially below on every measure.

## Playing sanity + tube look (same binary, 2026-12-07)

- tools/e2e_practice_pi.py: PASS (practice flow, mode cycling, scoring,
  ether save/restore — artifacts in target/e2e-practice/).
- tools/playing_sanity_pi.py (new, unloaded 15s idle shift, no
  framebuffer streaming): Playing reached via the full license flow;
  "playing dynamic took" n=509, median 0.70ms, p95 4.56ms — the Playing
  path is untouched by the diff (finish_crt signature only) and healthy.
  (The CRT driver's 469ms playing figures are grabber-streaming load,
  not a regression: xwd+gzip over ssh saturates the single core.)
- tools/e2e_crt_pi.py --scenario glitch: DONE, 21 events; eyeball
  verdicts: base_01 (Playing through the tube: scanlines, vignette,
  curvature, neon glow on the word letters — unchanged), gl_03 (ready
  screen tube look — unchanged). Full-scenario run flaked once at the
  callsign AR (input processing lagged ~2.5s under grabber load and the
  letter deadline split the prosign — the driver's own "lottery ticket
  under load" comment; retry with the reduced scenario passed).
- Egg-through-tube live grab (xwd during a triggered egg, cached
  circuits window, t2 > 2.4): time circuits in correct red/green/amber
  neon with halos, GREAT SCOTT!, ROADS line, departed clock showing the
  current minute, scanlines/vignette/curvature intact — the cached path
  is visually correct on hardware. Trace from the same run: bakes
  125-160ms, cached frames 0.2-2ms.

## Visible-change flag for the done checkpoint

One transitional frame at the ROADS reveal (t2 ~= 2.4s): glyphs new to
the halo cache ('?' ',' etc.) draw one frame with the 33-stack fallback
inside the bake, then the pending-halo invalidation re-bakes with atlas
halos. Story 6 established stack/atlas visual equivalence (goldens),
so this is within measurement noise, but it is the only frame whose
content differs from the pre-change build. Everything else is
pixel-identical by construction (cached frames replay the exact live
draw calls for the same key).

## Acceptance record

- Profile table names the shares: CRT pass ~free (7.8ms whole-frame
  blank), neon-into-RT the dominant share (~42ms halos + ~9ms cores of
  the 97ms warm baseline), trails/flux within noise, rest ~46ms
  (overhead + unmodeled FBO effects) — measured same-binary on the Pi.
- Goldens: 36/36 exit 0 after the change (18 flat + 18 CRT;
  shift_end-1024x768's known time-phase capture noise passed; its RMSE
  value set is byte-identical pre/post change).
- Pi A/B: egg median 95.5 -> 1.6ms CPU / wall 120 -> 40ms, attributed to
  the egg frame cache (same binary, MORSE_EGG_NO_CACHE toggles it).
- cargo fmt --check, clippy -D warnings, cargo test (34): all pass.
- Pi left healthy: game stopped, key bridge + morse-xorg running.

## Spec Change Log

## Review Triage Log

### 2026-12-07 — Review pass
- verdicts: 12 findings — high 0, medium 1, low 11, false 0, maybe-false 0
- findings:
  - `medium` `defer→checkpoint` the egg frame cache's pixels have no automated verification: goldens cannot reach the egg, e2e_crt never triggers it, the profile tool compares timings only — a frozen blink or missing halo ships green (verification-gap, intent-alignment) — construction argument is strong (shared predicates, one time source after the patch) and one live tube grab was eyeballed correct; the systematic fix (seeded --screen egg state → real egg goldens) is new test infrastructure and goes to the done checkpoint as a user decision
  - `low` `patch` docs contradicted themselves (10ms vs 1.6 vs 40; 108 vs 95.5 baselines) (blind-hunter) — fixed: one baseline, CPU/wall labels
  - `low` `patch` key purity rested on a hidden second now_local() in the draw (blind-hunter) — fixed: egg_departed_label computed once, shared by key and draw; INVARIANT comment at egg_time_circuits
  - `low` `patch` egg_cache ~8MB allocated even without CRT (blind-hunter) — fixed: Option gated on crt.is_some()
  - `low` `patch` profile driver: ns frames silently dropped (bias grows as CPU→0), undocumented toggles, magic numbers, silent empty filter (blind-hunter, edge-case-hunter) — fixed: ns unit, docstring, source citations, exit-1 on unknown names
  - `low` `patch` drivers leaked a running game on mid-run failure (blind-hunter) — fixed: try/finally pkill in both
  - `low` `patch` wall metric quantized to 10ms by t={:.2} against a ~40ms wall frame (blind-hunter) — fixed: {:.3}
  - `low` `note` ROADS-reveal transitional frame draws with the fallback stack inside one bake, then re-bakes (implementer-flagged) — stack/atlas equivalence per story 6; visible-change flag for the done checkpoint

## Design Notes

The CRT pass is the leading suspect for a shared win: ~34ms of every dynamic frame, entirely static math per resolution (curvature UV remap, scanline modulation, vignette). Precomputing those into a one-time mask texture (multiplicative RGB + static UV offset via a second lookup or baked into one RGBA+UV pair) turns the per-pixel work into two texture fetches; the glitch stays a dynamic branch that only runs while glitch_intensity > 0. The 6c CRT golden exists precisely to judge this. If the profile instead shows the egg scene dominating, the trail/phase caching candidates come first and the CRT LUT may be deferred as a separate win for Playing.

Pi safety: the story-6 crash correlates with sustained measurement; runs are kept to ~30s with cooldowns, and a second hard-offline event halts the story for a hardware look.

## Verification

**Commands:**
- profile table in the story file -- expected: four named shares measured on the Pi
- `tools/compare_golden.sh` over all 18 CRT + 18 flat pairs -- expected: exit 0
- Pi A/B trace: egg median before/after -- expected: material improvement, numbers recorded
- `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` -- expected: pass

## Auto Run Result

Status: done-checkpoint pending (user acceptance)

**Summary:** Profile-first worked: it REFUTED the leading CRT-LUT candidate (CRT machinery ~free: blank-tube 7.8ms; shader ALU irrelevant: flat==full) and attributed the cost to textured fill into a render target (~21ns/px into app FBO vs ~3ns/px into the glamor window; egg neon ≈ 2.2Mpx/frame ≈ 50ms; the old 33-draw path's ~8Mpx explains story-6's 170ms). The profile-selected fix: an egg frame cache — the post-jump picture is a pure function of a small key (shared blink predicates, one departed-clock label, halo-invalidation), baked into a render target only on key change (~3 bakes/s); the tube re-shades the cache otherwise. Animated window (accel/flash/trails) stays live.

**Numbers (Pi, same-binary A/B):** egg median 95.5 → 1.6ms CPU (−98%), wall 120 → 40ms (the 1920x1080 X present floor); p95 104ms = bake frames; frames/egg 119 → 221. Playing untouched (0.70ms median dynamic). Goldens 36/36 exit 0. fmt/clippy/34 tests green. New committed tools: profile_egg_pi.py (7 env-toggled cost centers, phase bucketing, cooldowns, offline abort), playing_sanity_pi.py.

**Review:** 12 findings — 7 patched (all low), 1 medium deferred to this checkpoint (egg pixel verification), 1 visible-change flag (ROADS transitional bake frame). Pi healthy after all runs (56°C).

**Done checkpoint outcome (2026-12-07): accepted.** User: "пока норм". Result accepted; the seeded --screen egg goldens DEFERRED (construction argument + eyeball accepted for now — recorded as a deferred item, reopenable); the ROADS transitional bake frame accepted as invisible.
1. Accept the egg result (1.6ms CPU / 40ms wall median; the wall floor is X present, not the game).
2. Egg pixel verification: approve a seeded `--screen egg` state (deterministic circuits-phase frame, departed-clock row masked) so the egg gets real goldens — also closes story 6's deferred egg-coverage item — or accept construction+eyeball and defer automation.
3. The ROADS transitional frame (one bake with fallback-stack glyphs, re-baked next key) — accept as invisible-by-story-6-equivalence.
4. Pi binary at /tmp/morse-pi1 predates the review patches (departed-string refactor, no pixel change) — redeploy with story 7/8.

**Commit:** approved, committed with the story.

