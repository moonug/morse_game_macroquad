---
title: 'CRT glitch and animations visual check on the Pi'
type: 'chore'
created: '2026-12-06'
status: 'done'
baseline_revision: 'a999d99'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** CAP-6 presentation behaviors — CRT error glitch, license stamp, examiner signature — are verified only through the screenshot path, which deliberately bypasses the CRT tube. What the tube actually shows during the Playing error glitch (0.5s RGB-split), the stamp slam (0.8s), and the signature draw (1.8s + 0.6s hold) has never been observed; a CRT-pass regression (wrong uniforms, cache interaction, timing) would be invisible to every current check.

**Approach:** Grab the live X framebuffer on the Pi during interactive runs at the animation moments — the framebuffer IS what the tube shows — and eyeball the captures. A committed driver automates boot, UDP-driven navigation to each moment, and xwd grabs; the agent judges the PNGs.

## Boundaries & Constraints

**Always:**
- Captures come from the live X display (xwd on DISPLAY=:0) during a normal interactive run with the CRT on — never from the screenshot/golden path.
- The game is driven by the real UDP key path (same injection protocol as tools/e2e_practice_pi.py).
- x11-apps (xwd) may be installed on the Pi via passwordless sudo apt-get; xwd files convert to PNG on the Mac (ImageMagick reads xwd) — no Pi-side imaging stack.
- Captures and verdicts are recorded as story artifacts (target/e2e-crt/).

**Never:**
- Never add test-only hooks to the game (no "hold the glitch" flags); the 0.5s window is hit by burst-grabbing after a real error.
- Never modify the CRT shader, animations, or golden path in this story — a misrender is recorded, fixes are follow-up.
- Never modify Godot sources or hardware/key_bridge.py.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| CRT power-on | game start | captures during the ~2.5s power-on show the tube turn-on animation (collapsed line expanding) | missing animation = record, not fix |
| Playing error glitch | wrong letter keyed in Playing | at least one burst frame inside the 0.5s window shows RGB-split/band jitter vs a clean baseline frame | zero hits after 3 errors = record as suspect, attach all frames |
| License stamp | ENTER on difficulty select | frames inside the 0.8s window show the APPROVED stamp mid-slam (rotated, scaling) | stamp absent = record |
| Signature | callsign confirm | frames during 1.8s draw show partial "S. Morse" strokes | absent = record |
| Static tube sanity | idle menu | one frame shows scanlines/curvature/vignette applied | plain frame = CRT pass broken, record |

</intent-contract>

## Code Map

- `src/crt.rs` -- glitch: `glitch_intensity` uniform from `error_time` (< GLITCH_FADE = 0.5s, line 7); power on/off animation (`POWER_OFF_SECONDS` 1.1, power-on ~2.5s scheduled from main)
- `src/main.rs:1274` -- `error_time` set on a wrong letter; `crt.draw(..., error_time)` at 1587; stamp_start/sign_start flow at 500-501
- `tools/e2e_practice_pi.py` -- the pattern to reuse: ssh preflight, detached game start with MORSE_TRACE, UDP injector, run()/Fail wrapper; a sibling driver, not an edit of it
- `target/e2e-practice/trace.log` -- example of trace timing on the Pi (state transitions ~1-2s after injection; frame stalls up to 28s cold)
- Pi: $MORSE_PI_HOST-placeholder (wifi; ethernet .141 flaky), Xorg via morse-xorg.service at 1920x1080, key bridge running, game binary /tmp/morse-pi1 (current after story 3)
- Read-only: `../morse_game_godot_github` (reference visuals), `hardware/key_bridge.py`

## Tasks & Acceptance

**Execution:**
- Pi: `sudo apt-get install -y x11-apps` -- xwd for framebuffer grabs -- the capture tool
- `tools/e2e_crt_pi.py` -- new driver reusing the practice driver's plumbing: boot the game (CRT on), grab an idle-menu frame; drive MainMenu → DifficultySelect (S), capture stamp frames around ENTER; complete callsign, capture signature frames; reach Playing, inject wrong letters, burst-grab the glitch window; power-on frames at boot; convert xwd→png locally into target/e2e-crt/ -- the automated capture run
- eyeball every capture, record a per-scenario verdict (matches reference behavior / suspect / broken) with the frame filenames -- the visual check itself
- `docs/armv6-build.md` -- one line documenting the driver -- discoverability

**Acceptance Criteria:**
- Given the driver run, when it finishes, then target/e2e-crt/ contains PNG frames for: power-on, idle menu tube, stamp mid-animation, signature mid-draw, and post-error burst; each scenario has at least one frame inside its animation window (or an explicit recorded miss with all burst frames kept).
- Given the captured frames, when inspected, then each of the five I/O-matrix scenarios has a recorded verdict; glitch/stamp/signature verdicts state what is visible (RGB split, rotated stamp, partial strokes) or that the frame is a miss.
- Given any verdict of "broken", when the story closes, then the misrender is recorded in Auto Run Result with frames — not silently fixed.
- Given the driver, when the game is not running or the Pi unreachable, then it fails with a clear error, not a hang or traceback.


## Auto Run Result

Run date: 2026-12-06, Pi at $MORSE_PI_HOST-placeholder (wifi), game /tmp/morse-pi1 (story-3 build).
Driver: `tools/e2e_crt_pi.py` (new, committed) — exit 0 on the full runs;
clean `FAIL: cannot reach ...` on an unreachable host (tested).
Guard: `cargo fmt --check` ok, `cargo test` 34 passed (no src/ changes).

Environment notes discovered during the run:
- The Mac's ImageMagick has **no XWD delegate** (the ops note was wrong), so
  the driver decodes XWD→PNG itself (stdlib gzip/struct/zlib, TrueColor
  24/32bpp). Pi-side: x11-apps installed per spec; frames gzip to /dev/shm
  because the SD root is 98% full; /dev/fb0 is a 16bpp legacy console, not
  the X screen — unusable.
- Effective capture cadence under game+Xorg load is ~8-20s/frame (xwd
  XGetImage + gzip on the starved single core). A 0.5-0.8s animation window
  is a lottery ticket per frame; the driver repeats cycles and the verdicts
  below tally all runs.
- The "tube off" state renders a constant ~10x4px micro-image at the window
  center (the whole scene squeezed through power_x=0.01/power_y=0.004) —
  visible in every dark frame; it is NOT the power-on dot.

Per-scenario verdicts (frames under target/):

| Scenario | Verdict | Evidence |
|----------|---------|----------|
| CRT power-on | **miss (recorded)** | 3 boots, 40+ frames: dark tube-off frames then fully-open menu; the 0.83s switch-on never landed in a sample gap (e2e-crt/po_02..05 -> po_06, e2e-crt-rerun/po_02..03 -> po_04, e2e-crt-glitch/po_*). With ~1 rendered frame per second at boot the animation spans 0-2 framebuffer generations; not observable at this cadence. Per the matrix: record, not fix. |
| Static tube sanity | **matches reference** | e2e-crt/idle_00.png (+100% crop): scanlines, barrel curvature (bowed green borders), vignette (darkened corners) all present on the live tube. Same tube look on every captured screen. |
| Playing error glitch | **matches reference** | e2e-crt-glitch/gl_02.png and gl_06.png: RGB channel split (red/cyan fringes on letters, borders, log text) plus horizontal band displacement (smeared/shifted header and log rows) — exactly the shader's glitch. Clean baseline e2e-crt/base_01.png; errors counted up to 60 in the trace. Two earlier runs sampled 5 in-Playing frames with no hit (sampling luck at ~31% duty); the focused run keying E continuously from shift start caught 2 frames in-window. |
| License stamp | **miss (recorded)** | 10 stamp cycles across 4 runs; every st* frame shows the post-stamp callsign screen (e.g. e2e-crt/st3_02.png, e2e-crt-stampsign/st2_01.png). The 0.8s slam vs ~8-20s jittered sample latency was never sampled. All burst frames kept. |
| Signature | **miss (recorded)** | 10 signature cycles; every sg* frame shows the post-signing Ready key-check screen (e.g. e2e-crt/sg1_00.png, e2e-crt-stampsign/sg1_03.png). The 1.8s+0.6s draw fell between samples every cycle. All burst frames kept. |

No "broken" verdicts: nothing misrendered in any captured frame; the three
misses are capture-timing limits on the Pi 1B, not observed defects. The
glitch — the only CAP-6 behavior with a sub-second window that could be
hit repeatedly — is confirmed working on the tube.

Artifact dirs: `target/e2e-crt/` (full run), `target/e2e-crt-rerun/`
(second full run), `target/e2e-crt-glitch/` (focused glitch run — the
in-window frames), `target/e2e-crt-stampsign/` (focused stamp/signature
run). Each has a capture.log with per-frame arrival times and trace events;
the full runs also keep the session trace.log.

## Spec Change Log

## Review Triage Log

### 2026-12-06 — Review pass
- verdicts: 16 findings — high 0, medium 1, low 15, false 0, maybe-false 0
- findings:
  - `medium` `patch` XWD decoder unverified: a channel swap ships silently (brightness mean is channel-sum invariant; no independent decoder on the Mac) (verification-gap) — fixed: --selftest mode with synthetic LSB/MSB x 24/32bpp buffers asserting exact RGB triples + header guards; orchestrator re-ran, SELFTEST OK
  - `low` `patch` malformed frame ValueError kills the reader thread silently, surfacing as a misleading timeout (blind-hunter, edge-case-hunter) — fixed: ValueError caught, error set
  - `low` `patch` no XWD version/pixmap_format/bpl validation — foreign input decodes to plausible garbage (blind-hunter, edge-case-hunter) — fixed: guards raise Fail naming the value
  - `low` `patch` dead injector ssh leaks BrokenPipeError traceback (blind-hunter, edge-case-hunter x2) — fixed: wrapped, Fail("injector ssh dead")
  - `low` `patch` artifacts.mkdir outside try tracebacks (edge-case-hunter) — fixed: Fail path
  - `low` `patch` crashed-on-launch game surfaces as a 150s menu timeout (blind-hunter) — fixed: 2s liveness check with GAME_LOG tail
  - `low` `patch` GRAB_LOOP hardcoded /dev/shm paths vs Python constants (blind-hunter) — fixed: f-string interpolation
  - `low` `patch` no --scenario selector; focused reruns already needed in this story (blind-hunter) — fixed: repeatable --scenario flag
  - `low` `patch` Usage omits --artifacts; capture.log lacks wall-clock anchor (blind-hunter) — fixed
  - `low` `patch` injector timing duplicated across drivers without a link (blind-hunter, verification-gap) — fixed: cross-reference comments in both files
  - `low` `defer` stamp/signature/power-on tube confirmation not achieved (capture window vs Pi grab latency) — recorded misses per the story AC; deferred to story 8 where the acceptance session observes the tube live (intent-alignment)
  - `low` `defer` shared injector module instead of two copies — cross-comments now; a module when a third driver appears

## Design Notes

The 0.5s glitch window vs ~1s xwd latency on a Pi 1B is the timing risk: the driver injects several wrong letters spaced a few seconds apart and grabs continuously after each, so some frames land inside windows; a recorded all-miss is an acceptable outcome only after 3+ error bursts. Verdicts are agent-eyeball judgments against the reference behavior descriptions (glitch = RGB split + band jitter per the shader; stamp = rotated APPROVED face; signature = Catmull-Rom strokes), not pixel diffs — there is no tube-path golden to compare against, and creating one is out of scope.

## Verification

**Commands:**
- `python3 tools/e2e_crt_pi.py` -- expected: exit 0, frames in target/e2e-crt/, per-scenario capture log
- `cargo fmt --check && cargo test` -- expected: pass (guard; no src/ changes expected in this story)

### Review round (orchestrator)

9 patches applied from the review pass (decoder selftest + guards, robustness bundle, --scenario, docs). Orchestrator verification: `--selftest` exit 0, py_compile both drivers, unreachable host exits 1 with a clean FAIL, cargo fmt/test green (34). Verdicts above stand: glitch and idle tube verified from live framebuffer frames (orchestrator spot-checked gl_02.png: RGB split, band jitter, scanlines, curvature); power-on/stamp/signature remain recorded misses deferred to story 8's live acceptance session. Follow-up review: not recommended (no high, one medium patched and verified).

**Commit:** pending user approval.

