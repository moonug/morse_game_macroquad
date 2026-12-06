---
id: SPEC-full-port
companions:
  - ../../../docs/armv6-build.md
sources:
  - ../../../docs/full-port-spec.md
---

> **Canonical contract.** This SPEC and the files in `companions:` are the complete, preservation-validated contract for what to build, test, and validate. Source documents listed in frontmatter are for traceability — consult them only if you need narrative rationale or prose color this contract intentionally omits.

# Full Morse BBS Port to Rust/Macroquad

## Why

A mandate the author set for the project: the Godot Morse BBS game must run on a Raspberry Pi 1B kiosk at LinkmeetupBBS #9, and the Godot runtime is too heavy for that board. The port to Rust/Macroquad claims the opportunity — same game, same look, same telegraph-key input — on hardware the original cannot drive. The Godot build at commit `3fea0489` is the single behavioral and visual authority; the port succeeds by matching it, not by reinterpreting it.

## Capabilities

- **CAP-1**
  - **intent:** A player sees all nine game states — main menu, difficulty select, nickname input, ready, playing, practice, game over/QSL, high scores, shift end — rendered like the reference at 1024x768 and wide 1280x720.
  - **success:** The masked golden comparison (`tools/compare_golden.sh`, clock/date/LED areas masked) passes for every state on both resolutions against references captured by `tools/capture_reference.gd`.
- **CAP-2**
  - **intent:** A player keys Morse on the unchanged UDP key bridge (BCM GPIO17) or the keyboard, with adaptive rhythm, prosign commands on every key-command screen, and long-press/ESC-ESC abort.
  - **success:** Given identical dot/dash fixtures, decoded letters, durations, rhythm adaptation, and error counts match the reference; decoding stays correct through multi-second render stalls.
- **CAP-3**
  - **intent:** A player completes full sessions of word and historic-telegram gameplay — including custom telegrams — with scoring, timers, streaks, QSL results, and persistent records.
  - **success:** A finished session updates high scores, telegram archive, and statistics in the existing JSON schemas; custom telegrams validate like the reference; saves written by the Godot build remain readable and vice versa.
- **CAP-4**
  - **intent:** A learner practices in Radio School: Koch, free, and ear modes.
  - **success:** Each mode progresses, scores, and reveals letters per the reference behavior under the same input fixtures.
- **CAP-5**
  - **intent:** The game sounds like the reference: synthesized CW/sidetone/ether, recorded machine sounds, pen scratch, stamp, typewriter keyboard, CRT power, easter-egg music.
  - **success:** Every reference sound event has an audible counterpart triggered at the same game moments; no audio-thread crash under Pi load (underruns recover).
- **CAP-6**
  - **intent:** The presentation matches the reference beyond static screens: CRT tube with power on/off and error glitch, paper/tape/QSL animations, license stamp and examiner signature, BTTF easter egg on keying 88 or OUTATIME.
  - **success:** Each animation plays at the reference moments with reference gating (input swallowed while stamping/signing); the easter egg triggers, plays music, and skips per the reference.
- **CAP-7**
  - **intent:** The Pi 1B runs the full game as a kiosk from power-on.
  - **success:** A five-minute hardware session stays responsive (input decodes during redraws), records frame p50/p95/max and RSS, and survives ALSA underruns and X restarts without a hang.

## Constraints

- The Godot reference checkouts and `hardware/key_bridge.py` are frozen; all changes land in this repository only.
- Every build for the device targets `arm1176jzf-s` explicitly; generic ARM output crashes with `Illegal instruction` on the Pi 1B.
- Parity is judged against Godot commit `3fea04896088b69bd3b5df8d62954090f1be3473` via golden PNG comparison with dynamic areas (clock, date, status LEDs) masked.
- Save-file and telegram-archive JSON schemas must not change; existing saves stay readable.
- quad-snd is vendored (`vendor/quad-snd`) with an ALSA underrun-recovery patch; audio-backend fixes go there, and a macroquad upgrade must re-apply it.
- Font layout uses the reference's exact per-size metrics (`golden/reference/font_metrics.json`); `golden/reference/` changes only via the capture harness.

## Non-goals

- Megohmmeter hardware support — its GPIO12/13 coil pins do not exist on the Pi 1B 26-pin header; revisit only after the port, without changing the key bridge.
- Any redesign of UI, gameplay, or sounds beyond what the reference shows.
- Modifying Godot sources or the UDP bridge protocol.
- Pixel-identical antialiasing — FreeType (Godot) and fontdue (Macroquad) edge coverage differ; parity is structural and positional, not per-pixel AA.

## Success signal

- Every screen's masked golden comparison passes at 1024x768 and 1280x720, and a full session — menu to QSL card — is played on the Pi 1B with the real telegraph key, with frame and RSS metrics recorded.

## Assumptions

- The current per-screen masked RMSE/AE(2%) levels (main 1588 … ready 2526) are the accepted visual baseline; the source's "pixel-for-pixel" wording is superseded by the masked-comparison practice.
- Golden pass is decidable: per-screen-per-resolution RMSE/AE(2%) maxima live in `golden/thresholds.tsv` (baseline +10% rounded up); `tools/compare_golden.sh` exits 0 on pass, 1 on breach, 2 on usage errors, and re-baselining is a deliberate TSV edit.
- Interactive-mode caches (render-target scene cache, CRT wrap) may diverge from golden bytes as long as screenshot mode stays raw sRGB.

## Open Questions

- When the port is accepted, does `docs/full-port-spec.md` get retired in favor of this spec folder, or kept as the narrative record?
