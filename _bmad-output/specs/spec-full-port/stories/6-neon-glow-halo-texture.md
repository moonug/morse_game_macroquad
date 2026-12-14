---
title: 'Neon glow via halo texture instead of 33 draws per glyph'
type: 'refactor'
created: '2026-12-06'
status: 'done'
baseline_revision: '94928af'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** `draw_neon_glyph` draws 32 offset glow copies + 1 core per glyph (4 rings × 8 directions). On the Pi 1B the easter egg runs ~135ms/frame and Playing pays the same cost for its big letters every frame — the known glow-optimization candidate from CAP-6/7.

**Approach:** Pre-render each glyph's glow halo once into a small cached texture (per char+size+glow color, strength applied as draw-time tint), then draw one textured quad + one core glyph: 2 draws instead of 33, and one quad's fill instead of 32 overlapping ones.

## Boundaries & Constraints

**Always:**
- Halo textures render lazily inside the frame loop (the font-atlas corruption pitfall: never draw text into a render target before the first frame — same pattern as the stamp face).
- Visual acceptance: the playing golden (big letters carry glow) must pass the story-2 thresholds at both resolutions; the egg is eyeballed on the Pi (no golden covers it).
- The 32-ring geometry constants (GLOW_RINGS/GLOW_DIRS/GLOW_ALPHA) stay — the halo is the same picture, pre-rendered.

**Never:**
- Never change the glow's look deliberately (ring radii, colors, falloff) — this is a performance refactor; any visible change is judged at the done checkpoint, not designed in.
- Never cache per-frame animated strength into textures (strength pulses in the egg) — strength modulates at draw time.
- Never touch the CRT pass or golden capture path.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| First glow glyph of a kind | new (char, size, color) | halo rendered once into a texture mid-frame, cached; subsequent frames blit | render happens inside the frame loop only |
| Egg pulse | strength varies per frame | same halo texture drawn with scaled alpha tint | no per-strength textures |
| Memory bound | many distinct glyphs | cache bounded to the glyphs actually used (egg words + big letters + nickname big letters ≈ dozens); no eviction needed if bounded by construction | document the bound |
| Golden playing | big letters with glow | masked compare exits 0 under story-2 thresholds at 1024x768 and 1280x720 | breach → eyeball diff, decide at done checkpoint |

</intent-contract>

## Code Map

- `src/render.rs:1964-1981` -- `draw_neon_glyph`: the 33-draw loop (GLOW_RINGS × GLOW_DIRS + core)
- `src/render.rs:58-60,76-78` -- glow constants and colors
- `src/render.rs:448,571,2008` -- call sites: menu logo, egg text, Playing big letters
- `src/render.rs` stamp face -- the lazy render-target pattern to copy (`stamp_rt`, `stamp_ready: Cell<bool>`, rendered inside the frame loop)
- `src/egg.rs` -- egg animation: strength pulses (cache must not key on strength)
- `docs/armv6-build.md` -- Pi frame costs (~135ms egg, ~52ms Playing), the glow-optimization note
- Read-only: Godot checkouts, `hardware/key_bridge.py`, `golden/reference/` (re-baseline only via deliberate thresholds.tsv edit after eyeball, per story 2)

## Tasks & Acceptance

**Execution:**
- `src/render.rs` -- halo cache: `HashMap<(char, u16, [u8;4]), Texture2D>` (or equivalent) + lazy per-glyph halo render (the existing 32-offset loop drawn once into a tight render target) + `draw_neon_glyph` rewritten to blit halo (tinted by strength) + core glyph -- 2 draws per glyph
- Mac: capture playing + main actuals, run story-2 compare at both resolutions -- the golden gate
- Pi: rebuild ARMv6, redeploy, measure egg and Playing frame times (MORSE_TRACE / stats), eyeball the egg glow vs before -- the performance claim
- `docs/armv6-build.md` -- update the frame-cost numbers and remove the glow-optimization note -- docs stay true

**Acceptance Criteria:**
- Given the new renderer, when the playing golden compare runs at both resolutions, then it exits 0 (thresholds from story 2; if it breaches, the diff is eyeballed and the done checkpoint decides: accept + deliberate thresholds.tsv re-baseline, or rework).
- Given the Pi, when the egg runs, then frame time drops materially from ~135ms (target ~60ms or better) and Playing improves from ~52ms; numbers recorded.
- Given the egg's pulsing glow, when watched on the Pi or Mac, then no visible flicker/stepping from the tint approximation; verdict recorded at the done checkpoint.
- Given `cargo test`, when run, then all tests pass; no cache render happens before the first frame (pitfall respected by construction).

## Spec Change Log

## Review Triage Log

### 2026-12-06 — Review pass
- verdicts: 18 findings — high 0, medium 0, low 16, false 1, maybe-false 0 (descriptive rows folded)
- findings:
  - `low` `patch` shader comment presented the strength rescale as exact; it is an approximation for non-uniform ring alphas (blind-hunter, edge-case-hunter) — fixed: comment states approximation + ~1pp error
  - `low` `patch` docs mixed measurement sessions (135 vs 170 egg, 52 vs 61-63 Playing) (blind-hunter x2, edge-case-hunter x2) — fixed: conditions stated, same-binary A/B numbers cited, historical figures flagged
  - `low` `patch` README promised a story-6 re-baseline that turned out unneeded (blind-hunter) — fixed: note + 90%-headroom warning on playing-1024x768
  - `low` `patch` one oversized glyph permanently disabled halo caching for all later glyphs; batch continued after a None (edge-case-hunter x2) — fixed: full flag only when a minimal slot fits nowhere, break on failure
  - `low` `patch` double measure_text per cached glyph per frame (blind-hunter) — fixed: dims cached in GlowHalo, zero measures on the hot path
  - `low` `patch` draw_big_letters halo pass missing the space guard (blind-hunter) — fixed
  - `low` `patch` frame-1 camera switch + 1024² clear with an empty queue, and every frame under MORSE_NO_HALO (blind-hunter) — fixed: early returns; comment corrected
  - `low` `patch` MORSE_TRACE read from env per batch; trace timings exclude halo render (blind-hunter) — fixed: cached flag threaded; docs note the exclusion
  - `low` `patch` fallback wiring unexercised (blind-hunter) — orchestrator ran playing with MORSE_NO_HALO=1 through the compare: PASS
  - `false` `reject` "Playing regressed 20% (52→61-63ms)" (blind-hunter) — same-binary A/B on the Pi shows 60.8 vs 62.7ms (+3%, within noise); 52ms was a different session's figure
  - `low` `defer` egg has no automated coverage through the halo path (verification-gap) — no deterministic egg capture exists; mechanism pinned by goldens at strengths 0.6/1.0; egg-only 0.3 and scale-3 layout rest on the owed Pi eyeball (done checkpoint / story 8)
  - `low` `defer` egg target ~60ms not reached: 108.5ms median (edge-case-hunter) — remaining cost is the egg scene + CRT pass, not the glow; user decision at the done checkpoint

## Design Notes

Strength-as-tint approximation: the halo texture is rendered at full strength (the 32-ring alpha stack composed once); the per-frame strength scales the blit's alpha. Composited-alpha stacking is not linear in strength, so low-strength frames differ subtly from the 33-draw original — invisible for a pulsing glow, but the done checkpoint eyeballs it on the egg. The playing golden is the objective backstop: its letters sit at fixed strengths, and the thresholds absorb AA-level noise but not a halo reshape.

Cache bound: distinct (char, size, color) triples are the egg charset + big-letter charset at 2-3 sizes × 3 glow colors — dozens of small textures, bounded by construction; no eviction.

## Verification

**Commands:**
- `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` -- expected: pass
- `tools/compare_golden.sh golden/reference/playing-1024x768.png golden/actual/playing-1024x768.png golden/diff/playing-1024x768.png` (and 1280x720, and main both sizes) -- expected: exit 0, or eyeballed breach decision at the done checkpoint
- Pi: MORSE_TRACE frame timings for egg + Playing -- expected: egg materially under 135ms

## Auto Run Result

Status: done-checkpoint pending (user acceptance)

**Summary:** Neon glow moved from 33 draws/glyph to a shared 1024² halo atlas (white-on-black coverage, GLSL strength rescale via vertex alpha, one batched draw call) with the 33-draw stack kept as fallback (atlas full, shader failure, MORSE_NO_HALO=1). Egg: 169.8 → 108.5ms median on the Pi (−36%, ~1.7× frame rate). Playing: neutral (+3%, noise) — the spec's premise that Playing pays the glow cost was wrong (batching made the old path cheap there; the egg was slow on overdraw). Goldens pass with NO re-baseline (all four compares exit 0; fallback path also passes).

**Files changed:** src/render.rs (halo atlas + material + two-phase draws + fallbacks), src/main.rs (ensure_glow_halos call, trace lines), docs/armv6-build.md, README.md.

**Review:** 18 findings — 9 patched (all low), 1 false rejected with A/B data, 2 deferred (egg automation, 60ms target). Engineering lesson recorded: per-glyph textures were 3× SLOWER on the Pi (draw-call cost dominates) — the batched atlas is the load-bearing design choice.

**Done checkpoint — decisions owed by the user:**
1. Accept egg at 108.5ms median (−36%) or commission further egg-scene work (remaining cost is scene + CRT pass, not glow — a different story).
2. Eyeball the egg glow on the Pi tube once the Pi is back (evidence frames from Mac look correct: target/egg-evidence/).
3. The Pi ($MORSE_PI_HOST-placeholder/.141) went hard offline mid-story and needs a physical power check; /tmp/morse-pi1 there holds the final build.

**Verification:** goldens 4/4 exit 0 + fallback-path compare PASS (orchestrator); fmt/clippy/test green (34); Pi numbers from same-binary A/B sessions before the outage.

**Done checkpoint outcome (2026-12-07):** user accepted the glow work and ordered a performance push — decomposed into story 6c (CRT golden baseline, so the tube becomes decidable) and story 6b (egg frame-time push, profile-first). The owed Pi egg eyeball moves to 6b.

**Commit:** approved ("go").

