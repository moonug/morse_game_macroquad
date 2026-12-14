---
title: 'Measure 1080p presentation with Macroquad 0.4.16'
type: 'chore'
created: '2026-12-13'
status: 'done'
route: 'oneshot'
review_loop_iteration: 0
context: []
---

<frozen-after-approval reason="human-owned intent — do not modify unless human renegotiates">

## Intent

**Problem:** On the Pi 1B, the steady 1080p CRT frame takes roughly three refresh periods. Macroquad 0.4.15 unconditionally waits for GPU completion on Linux.

**Approach:** Update the vendored release to 0.4.16 with the pinned Miniquad, keeping the local render and audio changes. Compare warmed 1080p frame intervals, clear and texture costs and gameplay against the previous stack. Preserve the kiosk installation, CRT image and input protocol.

</frozen-after-approval>

## Implementation Notes

- Baseline `d1018c029d90eb75d140e0cde6c0b918dc49ab4e`. No external deployment. The only modified source in vendored 0.4.15 is `quad_gl.rs`, identical upstream across both releases.
- `cargo tree` confirms Macroquad 0.4.16, Miniquad 0.4.11, local quad-snd 0.2.8. Source comparison against the registry shows only the existing `quad_gl.rs` patch. All 44 tests and 38 golden checks passed. ARM1176 release built, ARM Clippy completed with vendor warnings.
- Mac full-frame 1920x1080 A/B with fixed tape phase: all ten screens flat and CRT reached AE=0. One difficulty pair crossed a minute boundary (9x13 at 1884,1036, the clock); recapture matched. These are upgrade comparisons, not evidence of Godot parity.

## Review Triage Log

- False for game: `track_drawcall` requires capture, which the game never requests.
- Maybe-false, inherited: atlas replacement while draws are pending needs an atlas growth reproduction. Warm-up and visual comparisons passed.
- False for game: no application shader requests `_ScreenTexture`, so `MagicSnapshotter` isn't used.
- Low: screenshot alpha normalization cannot independently verify raw cache opacity; documented the separate check. Blend code unchanged.
- Medium, inherited: `MORSE_NO_CACHE` skips dynamic menu content. Not used for the benchmark.
- Low, inherited: atlas resize already uploads the image twice. Not per-frame.
- False for game: application `measure_text` calls use one character, not kerned pairs.
- False for game: telemetry frame capture is not requested; capture allocation paths do not run.
- Low, rejected: the trimmed vendored tree is not a standalone examples package; adding sample assets isn't needed for game builds.
- Low, fixed: added the alpha retention criterion to `PATCHES.md`.
