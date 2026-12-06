---
status: in-progress
baseline: 3fea04896088b69bd3b5df8d62954090f1be3473
target: Raspberry Pi 1B / arm1176jzf-s
---

# Full Morse BBS Macroquad port

## Goal

Port the complete Morse BBS game to Rust/Macroquad in this repository, using the
Godot reference commit above as the behavioral and visual source. The port must
run on Raspberry Pi 1B, preserve the existing UDP key bridge protocol, and match
reference screenshots at 1024x768 and wide 1280x720.

## Scope

- All nine game states: main menu, difficulty select, nickname input, ready,
  playing, practice, game over/QSL, high scores, and shift end.
- Word and historic telegram gameplay, adaptive Rhythm timing, Morse prosigns,
  keyboard input, and BCM GPIO17 telegraph key input through the unchanged UDP
  bridge.
- Radio School modes: Koch, free, and ear.
- High scores, telegram archive, custom telegram validation, and existing JSON
  schemas.
- Procedural and recorded audio: sidetone, ether, CW playback, machine sounds,
  pen, stamp, and easter-egg music.
- CRT presentation, paper tape, QSL animations, logos, and the Back to the
  Future easter egg.
- ARMv6 build with explicit arm1176jzf-s CPU code generation.

## Deferred

- Megohmmeter hardware support. The original GPIO12/GPIO13 coil pins do not
  exist on the Pi 1B 26-pin header. Return to this after the game port; do not
  change the key bridge for it in this work.

## Acceptance criteria

- Given the reference Godot build and the Rust build, when the same state and
  input fixture is rendered at 1024x768 or 1280x720, then the PNG output
  matches the golden fixture pixel-for-pixel.
- Given dot and dash presses through the unchanged key bridge, when the ready
  check and gameplay run, then durations, adaptive rhythm, decoded letters,
  scores, and errors match the Godot reference behavior.
- Given a full session in each difficulty, when it ends, then high scores,
  telegram archive, QSL result, and session statistics are persisted and
  rendered like the reference.
- Given Raspberry Pi 1B, when the ARMv6 binary runs the full game for five
  minutes, then it remains responsive and records frame p50/p95/max and RSS.

## Implementation tasks

- [ ] Port Config, Morse table/prosigns, Rhythm, GameState, WordGenerator,
      HighScores, and GameController into focused Rust modules.
- [ ] Add deterministic tests for ready key check, scoring, timers, adaptive
      rhythm, telegram delivery, Koch/free/ear practice, and save schemas.
- [ ] Build the character-grid renderer with reference font metrics, colors,
      caching, and 1024x768 plus wide layouts.
- [ ] Add a screenshot CLI and golden harness for static states and fixed
      animation frames.
- [ ] Port all screens and overlays in reference draw order.
- [ ] Port keyboard and UDP input, including prosign commands and long-press
      abort behavior.
- [ ] Port audio generation/playback and recorded WAV assets.
- [ ] Port saves and custom telegram loading without changing schemas.
- [ ] Port CRT shader behavior, paper tape, QSL animation, and easter egg.
- [ ] Cross-build for arm1176jzf-s, deploy to morse1, and record hardware
      metrics and key accuracy.

## Notes

- Godot sources are not modified; the reference checkout remains external.
- The existing key bridge remains unchanged and is launched separately.
- The first Pi 1B build proved that generic ARM code generation is invalid on
  this board; all builds must use arm1176jzf-s.
