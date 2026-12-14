<!-- bmad:context -->
<!-- Verified 2026-12-06 against the uncommitted working tree (no commits yet). Managed by bmad-project-context; edits inside this block are replaced on refresh. Keep anything you want preserved outside the markers. -->

## morse_game_macroquad

Rust/Macroquad port of the Morse BBS game for Raspberry Pi 1B, using a Godot build as the behavioral and visual reference. Port spec: `docs/full-port-spec.md`; Pi build/ops/debugging: `docs/armv6-build.md`; BMAD planning artifacts: `_bmad-output/`.

## Policy

- Never modify the Godot reference checkouts `../morse_game_godot_github` and `../morse_game_godot`, and never modify `hardware/key_bridge.py` — the UDP bridge protocol is a fixed contract. Port changes go in this repo only.
- `golden/reference/` changes only by re-running the Godot capture harness (`tools/capture_reference.gd`); never hand-edit or copy actual captures over references.

## Where things are

- Game loop, input, screen cache, CRT wiring: `src/main.rs`; all screen renderers and font metrics: `src/render.rs`; domain logic: `src/state.rs`, `src/controller.rs`, `src/rhythm.rs`; the receiver's paper-tape register state (port of PaperTape.gd): `src/tape.rs`.
- Golden harness: `tools/capture_reference.gd` (reference), `tools/compare_golden.sh` (masked diff); screenshot CLI flags are in `README.md`.
- The Pi key bridge (`hardware/key_bridge.py`) runs on the Pi, not here.

## Running and verifying

- Building for the Pi: follow `docs/armv6-build.md` — a generic ARM target builds but crashes with `Illegal instruction`; the explicit `-C target-cpu=arm1176jzf-s` flags there are required.
- Deploy target: Pi at $MORSE_PI_HOST (kiosk address), user `$MORSE_PI_USER` (falls back to your login); start `key_bridge.py` with `setsid nohup ... &` so it survives SSH disconnects.
- Golden verification is a pair: capture actual with `cargo run -- --no-bridge --frames 3 --screenshot ... --screen <state>`, then `tools/compare_golden.sh` (full commands in `README.md`). The compare is decidable: it exits 0/1/2 against per-screen thresholds in `golden/thresholds.tsv` (baseline +10%); re-baselining is a deliberate TSV edit. Run `tools/compare_golden_selftest.sh` after touching `compare_golden.sh`.

## Conventions that differ from defaults

- `[patch.crates-io]` redirects quad-snd to `vendor/quad-snd` (ALSA underrun recovery for the Pi) — audio-backend fixes go there; a macroquad upgrade must re-apply the patch.
- Screenshot mode (`--screen`) deliberately bypasses the render-target cache and the CRT shader so goldens see the raw sRGB picture — do not "optimize" that path. `--screenshot-crt` is the explicit exception: it routes the seeded screen through the real tube pass for the `<screen>-crt-<size>` golden pairs (RMSE-gated; AE saturates on scanlines).
- Text layout uses Godot's exact per-size metrics table (`font_metrics()` in `src/render.rs`, dumped into `golden/reference/font_metrics.json`), not `measure_text` — regenerate via the harness `--export-assets` when sizes change.
- The paper tape's live layer (Playing/Practice, `draw_paper_tape_live`) animates only the ink marks, decoded labels and the TX lamp; reels, rollers, stylus arm and fibre speckles stay on the cached static layer — per-frame arc redraws are the Pi 1B's slow path and the rest picture is golden-frozen.

## Known pitfalls

- Never draw text into a render target before the first frame: it corrupts the font atlas and all later text renders as solid boxes (observed). Render offscreen faces lazily inside the frame loop.
- Never switch cameras mid-scene: the CRT pass owns the camera; an inner `set_camera`/`set_default_camera` silently drops the rest of the scene to the wrong target. Pre-render instead (observed).
- Start audio only after the first scene draw and pre-render every deterministic sound during init (`AudioInit::step`, one load per frame; the power-on gate waits for completion) — a `load_sound_from_bytes` on a transition frame stalled the Pi ~13s on the starved audio thread (observed).
- The first glyph at a new font size costs 1-2s on the Pi 1B — extend `font_atlas_warmup_list` when the UI gains sizes.
- `--screenshot-crt` captures used to randomly come out with every glyph missing (shapes survived, text did not; RMSE ~10-11k). Cause: the ether panel/paper bake ran on every screen and its mid-pass font-atlas upload raced the CRT render-target pass. Fix: the bakes are gated to MainMenu, the only screen that shows the monitor (App::draw). If a new mid-pass text bake is added, keep it off the CRT path or expect the same corruption.

<!-- /bmad:context -->

## Kiosk on the Pi

Boot-time autostart lives in committed systemd units: `pi/morse-bridge.service`, `pi/morse-game.service`, `pi/morse-xorg.service` (+ the DRM-ordering drop-in and `xorg-kiosk.conf`). The startx session (`~/.xinitrc` on the Pi) pins the **1280x720** kiosk mode (1080p caps the CRT frame at ~20fps — see `docs/armv6-build.md`) and runs `exec openbox`: miniquad fullscreen is an EWMH hint that only a WM applies, and the game follows post-startup resizes via `App::resize_if_needed`. Install recipe and service management: `docs/armv6-build.md`. Deploy an ARMv6 build with `tools/deploy_pi.sh` (rsync to the persistent path, restarts only the game unit); the old `/tmp/morse-pi1` flow is dev-only.

## Practice E2E on the Pi

`python3 tools/e2e_practice_pi.py` starts the game under Xorg with MORSE_TRACE=1, injects prosigns/letters over UDP 5005 and asserts mode cycling, scoring, ear reveal and ether save/restore from the trace; targets the kiosk binary at /home/moonug/morse-pi1/morse-pi1 (stops/restores `morse-game.service` around its run) and needs the key bridge running; artifacts in `target/e2e-practice/`.

## CRT visual check on the Pi

`python3 tools/e2e_crt_pi.py` captures what the CRT tube shows during interactive play: streams gzipped xwd framebuffer grabs over ssh (decoded to PNG on the Mac, stdlib-only — this Mac's ImageMagick has no XWD delegate), drives the game over UDP 5005 through power-on, menu, stamp, signature and error-glitch moments; artifacts in `target/e2e-crt/`; verdicts are agent-eyeball, recorded in the story file.

## Ether stations (stage 2, 2026-12-07)

- `src/ether.rs`: the Radio.gd port's station scheduling — two stations send
  pre-rendered HISTORIC_TRAFFIC phrases from a pool baked during AudioInit
  (one render per step; the pool rides `AudioStep::Done`). The S-meter level
  is analytic (no AudioServer): hiss at its measured -25 dB peak plus each
  playing station's QSB-faded level through a fixed tilt around the
  band-pass's 900 Hz cutoff. The dial retune whistle and the teleprinter
  strike/line-feed sounds are deliberately not ported; the megohmmeter
  hardware needle stays deferred (GPIO13/12 unusable on the Pi 1B).
- The main menu is now a split screen like Playing: `draw_main_menu_static`
  bakes into the cache (the ether panel is NOT in it), `draw_menu_dynamic`
  composites the panel, modem lamps and the menu morse line whenever
  `Ether::menu_frame_key` changes (plus one frame to clear). The status-bar
  lamps are dynamic on every screen (`draw_status_leds`, column recorded by
  `draw_status_bar`); ShiftEnd draws them in `draw_scene` (it bypasses the
  cache). Screenshot/golden runs disable the ether (`Ether::new(.., false)`)
  exactly like the reference capture harness, and the flat path draws the
  panel directly (sRGB); the kiosk/--screenshot-crt path blits a baked panel
  base (`ensure_ether_panel_base`, frame-top safe point) so the menu dynamic
  layer stays single-digit-ms on the Pi.
