# Pi acceptance session — 2026-12-07

CAP-7 success signal: five-minute session on the real telegraph key via kiosk autostart.

## Preconditions

- HEAD: 5413f43 (deployed binary is code-identical; commits since the deploy touch docs only)
- Kiosk: morse-xorg / morse-bridge / morse-game all active, game MainPID 1606 since 13:56 MSK
- Menu through the CRT tube confirmed by xwd grab: target/e2e-acceptance/menu-prep.png
- Trace lines in journal (MORSE_TRACE=1 via unit): `journalctl -u morse-game`
- RSS baseline: VmHWM 86 572 kB (VmRSS read at session start)

## Session (played by user on the real key)

- Start time: 2026-12-07 14:07:49 MSK (game MainPID 1606); VmRSS baseline 84 956 kB
- Modes exercised: TBD
- Observable defects (visual / audio / input):
  - **HDMI black screen** (found during session): Xorg DPMS turned the monitor off after 600s while xwd grabs kept reading the framebuffer — invisible to all prior verification. Live session forced on via `xset dpms force on; xset -dpms; xset s off`; fixed persistently in `pi/xorg-kiosk.conf` (BlankTime/Standby/Suspend/Off = 0, DPMS false), installed to /etc/X11/xorg.conf.d/99-morse-kiosk.conf (applies on next X start).
- Mid-session RSS sample: TBD

## Metrics (extracted from journal window)

| frame kind | n | p50 | p95 | max |
|-----------|---|-----|-----|-----|
| playing dynamic | | | | |
| practice/key handling | | | | |
| cache redraws | | | | |
| egg (if triggered) | | | | |

- RSS before / after: TBD / TBD
- Wall-clock session span: TBD

## Verdict

TBD — done checkpoint.

## Extraction commands

```sh
# session window (example):
journalctl -u morse-game --since "2026-12-07 14:10" --until "2026-12-07 14:20" --no-pager | grep took
# percentiles with the existing parser style (tools/profile_egg_pi.py to_ms)
# RSS: grep VmRSS /proc/$(systemctl show morse-game -p MainPID --value)/status
```

## CRT distortion A/B (stage 5, 2026-12-07 evening)

Goal: compare the Godot 1080p CRT harness captures against the Pi kiosk tube
output on matching content bands (scanline period, bottom-row curvature,
brightness delta, upscale blockiness).

### Tooling fix that unblocked this (and explains all prior "garbage" grabs)

The Pi's `xwd -root` dump is 32 bpp BGRX (8294400 pixel bytes + 3072 pad)
regardless of the 24 bpp header fields; the ad-hoc decoder sliced 3 bytes/px
from a 4-byte-stride buffer, shearing every row by 640 px and producing the
three-column tiling that made every earlier framebuffer grab unreadable
(menu-prep.png, stage2/stage3 grabs incl.). The fixed, self-tested decoder
lives in `tools/e2e_crt_pi.py` (`--selftest`; standalone variant:
`tools/xwd32_to_png.py`). The Pi's dump: depth-24 header, 32-bit cells
(bpl=width*4, BGRX), ncolors=256 with the colormap trailing the pixels.
Also: `ssh host 'cmd1; DISPLAY=:0 xwd'` prepends cmd1's stdout to the xwd
stream — pipe xwd alone.

### Verdict: CRT shader is correct; the interactive presentation is broken

- The tube itself is verified pixel-correct: a local `--screenshot-crt`
  capture at the kiosk's logical size (1365x768,
  `target/e2e-acceptance/stage5/local-1365-crt.png`) shows exactly the Godot
  reference layout (godot-main-1920x1080-crt.png) with the designed
  scanlines, curvature and vignette. `src/crt.rs` is NOT the problem; no
  golden changes needed (all golden paths render correctly).
- The Pi INTERACTIVE presentation is genuinely diverged, in the
  window/compositing layer, not the shader:
  - miniquad X11 `fullscreen=true` only sets the EWMH
    `_NET_WM_STATE_FULLSCREEN` hint (linux_x11.rs set_fullscreen); with no
    window manager on the kiosk VT the hint is a no-op, so the service game
    runs in a 1024x768 window at (0,0) (default args) under the xinitrc
    xterm (1684x1019, also at (0,0)).
  - The game's EGL buffer never lands in the scanout at the window's
    position: the visible tube picture sits at ~(774,6) with stale
    white/black X root around it; `XRaiseWindow` on the game window changes
    nothing in the scanout (target/e2e-acceptance/stage5/pi-trace.png vs
    v-pi-raised.png).
  - Run manually at --width 1920 --height 1080 (window then covers the
    screen), the game's OWN buffer (xwd -id, no compositor involved) shows
    the menu redrawn at drifting x-offsets on a never-cleared buffer:
    title bar at +742 px, logo at +151 px in the same frame
    (pi-nocrt.png, NO_CRT run; pi-trace.png with tube). MORSE_NO_CACHE=1
    run collapses to a tiny speck (pi-nocrt-... s5-nocache stab1-3.png:
    layout stable across grabs, RMSE ~1.5%).
  - Startup trace confirms intended values on the Pi: `screen 1920x1080
    logical 1365x768 crt true` — the code computes the right geometry;
    the GL/GLES camera state on the vc4/glamor stack misplaces the draws.
- Because the on-screen geometry is unstable, the planned band-by-band A/B
  (scanline period, MORSE INPUT row curvature, brightness delta) against the
  Godot 1080p captures is only meaningful after the presentation bug is
  fixed. Godot references incl. the seeded MORSE INPUT "SK" line are at
  target/e2e-acceptance/stage5/godot-main-1920x1080-crt.png and
  godot-main-morse-1920x1080-crt.png; the Pi seeded-row grab was not taken
  (UDP injection is unaffected by the presentation bug but the grab would
  show the same misplaced picture).

### MORSE_NO_CRT check (stage-3 risk note)

`crt_on` in src/main.rs draw() honors MORSE_NO_CRT (std::env::var_os, gated
out only in --screenshot-crt mode). The kiosk unit does not set the var —
by design (a debug escape hatch, verified working via the manual NO_CRT run
above, which rendered without the tube). No change needed.

### Follow-up needed

Interactive fullscreen presentation bug: window never becomes fullscreen
without a WM (unit could pass --width 1920 --height 1080 as a partial
workaround) AND the camera/offset drift in the game's own buffer on the
vc4 stack. Debug interactively with tools/xwd32_to_png.py as the eyes;
first suspects: macroquad Camera2D/render-target state when surface
(1920x1080) != logical (1365x768) on GLES2, and the never-cleared
backbuffer accumulating stale frames.

## Stage 6 resolution (2026-12-08)

The follow-up above is FIXED, without a deep GL debug session:

- Root cause split in two: (1) miniquad fullscreen is an EWMH hint that
  only a window manager applies — the bare `startx` session (xterm-only
  .xinitrc) left the game windowed at 1024x768; (2) the game computed
  layout, render targets and the CRT quad once at startup, so the late
  WM resize left a misplaced picture.
- Fix: `~/.xinitrc` now ends with `exec openbox` (apt install openbox,
  ~30 MB — the Lite image has no desktop and the 3.1 GB card cannot take
  a full DE), and the game polls the screen size each frame and rebuilds
  its surfaces via `App::resize_if_needed` (Renderer::recompute + new
  cache/CRT/egg targets + Crt rebuild keeping the power state).
- The mouse cursor is hidden in interactive mode (Godot parity,
  `show_mouse(false)` in App::new) — the X root default black cross sat
  at screen center.
- Verified on the kiosk (binary md5 68ef828c..., deployed 2026-12-08
  over the flaky wifi in 256 KB chunks): xwininfo shows the window at
  1920x1080+0+0; two xwd root grabs ~20 s apart
  (target/e2e-acceptance/final/verify1.png, verify2.png, decoded with
  tools/xwd32_to_png.py) are bit-identical (RMSE 0) in the top 520 px —
  the geometry is stable and fills the screen; the bottom band differs
  only in the live ether panel/S-meter content, as designed. No cursor,
  KEY ONLINE present, no overscan borders (no config.txt change needed).
- regressions: 38/38 golden compares (both sizes) + compare_golden
  selftest; the shift_end QSL-card progress bar (real-time fill) is now
  masked in compare_golden.sh so the row stops flapping on the bar
  phase; practice E2E PASS; all three kiosk units active.
- The planned full-DE switch was dropped: the image is Raspberry Pi OS
  Lite (no desktop out of the box, no lightdm/xsessions, rootfs was 98%
  full before cleanup to 82%); openbox gives the WM that fullscreen
  needs at ~30 MB.

## Port gaps closed (2026-12-08, plan stage 2-4 + 6a)

Audit against the Godot reference found four real gaps the static goldens
could never show (all now fixed, deployed, and verified):

- Banner layer (Playing + Practice): the reference shows ten transient
  one-line banners (`Main._banner`, row rows-6, 15% tint): abort armed (2
  variants), level up/down, QRQ/QRS speed with the live letter pause, four
  telegram verdicts, TIME LOW/CRITICAL, and NEW CHARACTER LEARNED. The port
  had all the state timestamps but no rendering. Now: `Renderer::draw_banner`
  + `playing_banner`/`practice_banner` queues with the reference priorities
  and windows (3.0/2.5/3.5/3.0 s, constants in config.rs). Practice banners
  ride the cache; its cache key now carries the banner windows so a window
  expiring forces a rebuild.
- `abort_by_morse`: SK twice in Playing arms (10 s) and confirms the abort,
  ESC keeps its 2.5 s, and a confirming press must come from the same source
  (`abort_step`, Main._request_abort parity). The Playing hint row already
  promised this; on a key-only kiosk it is the only way out of a shift.
- Live paper tape on Ready: `tape.key()` was fed on Ready but the live layer
  only drew on Playing/Practice; the key check now shows marks (row 12).
- Key timing study instrumentation: `trace: key skew <ms>` per bridged
  key-up in key_up — (up_at - down_at) - bridge duration. NOTE: only
  meaningful with the real GPIO bridge; the e2e injector hardcodes element
  durations, so injected presses show a fixed ~-450 ms artifact.

Also fixed while here: the ether panel/paper bakes ran on every screen and
their mid-pass font-atlas upload could corrupt all text in a CRT capture
(macOS, epoch-dependent); the bakes are gated to MainMenu, the only screen
that shows the monitor. Full golden suite green 3x in a row after the fix.

e2e tooling: kiosk state `activating` now counts as running (the boot
probes made the e2e blind to the kiosk, racing UDP 5005 and leaving it
dead); the e2e game starts via `exec` so the anchored pkill matches it;
ssh/log timeouts raised for the loaded Pi link.


## Cache audit: key <-> static layer per screen (2026-12-08)

Invariant introduced: the cache key contains exactly the fields the static
layer reads; anything that changes per key press is drawn in the dynamic
(composite) layer. The outer key no longer carries `minute` (the status-bar
clock moves to the composite), and the state name stays in the key, so every
screen switch rebuilds once.

| Screen | Per-press fields baked today (defect) | Static key after fix |
|---|---|---|
| Practice (School) | letter, letter_color, revealed, completed, errors, recent count/len, speed/new-letter banner windows (rebake ~1.09 s per press) | practice_mode, practice_level |
| Playing | current_word, letter_colors, current_letter_index via draw_word; streak_count/bonus_time_received lamps; words_completed, total_errors, transmission_log header + log lines (rebake per letter) | difficulty, nickname, speed_wpm |
| MainMenu | selected_menu_index in draw_duty_sheet (rebake 209-528 ms per selection); duty-sheet date (was covered by minute) | bridge_online |
| Ready | key_check_text, key_check_ok (rebake per key-check press) | connection_phase |
| NicknameInput | nickname_input text + scores.has_played/best_for renewal panel (rebake per keyed char) | difficulty |
| DifficultySelect | selected_difficulty_index in cards; license_animating returned None -> full redraw every frame during animation | (none - cards move to dynamic) |
| HighScores | table rows depend on high_score_difficulty (rebake per TAB); nickname in key not read by static | (none - table moves to dynamic) |
| GameOver | static reads returning, key lacks it (stale verdict text) | difficulty, returning |
| ShiftEnd | none (always dynamic) | n/a |

Composite predicate: Practice, Ready join Playing/NicknameInput as
composite-every-frame screens; MainMenu/DifficultySelect/HighScores composite
on ether/morse/tape activity (existing) plus a per-screen overlay key change
(selection, difficulty-table index, license animation state).


### Pi measurements after the cache fix (stage 9, 2026-12-08 evening)

From tools/e2e_practice_pi.py trace.log (deployed binary, kiosk hardware):

- School (Practice): 23 bridged key events in the session, exactly 3
  redraw_cache Practice rebuilds (mode entry + koch->free + free->ear,
  1.02-1.85 s each) - zero rebuilds per key press. Before the fix every
  press and every next-letter transition rebuilt the screen (1.09 s each).
- Composite dynamic layers: practice dynamic 1.1-7 ms per frame typical
  (spikes 13-46 ms on mode switches and first glyph at a new size);
  menu dynamic 11-38 ms on the loaded link.
- MainMenu rebuilds now only on bridge-online flips and screen entry
  (483 ms on return); selection changes ride the composite.
- e2e: PASS after fixing the ear-reveal loop (it waited up to 120 s between
  answers while the game idles back to the menu after 90 s without input -
  IDLE_RETURN_SECONDS reference parity; the waits are 20 s now, so the two
  misses land inside the window).


### Pi frame-pacing diagnosis and fixes (stage 9 continued, 2026-12-09 night)

New instrumentation (deployed): heartbeat now counts real frames and prints
fps per 5 s window; MORSE_TRACE=2 opts into per-frame pacing lines
(tick gap, blit took, layer tooks) - MORSE_TRACE=1 (kiosk) keeps the journal
to a few lines per 5 s. The tape composite trigger is gated to the screens
that draw the tape (Playing/Practice/Ready); on menus it no longer forces a
full composite every frame.

CORRECTION (2026-12-09): the heartbeat fps figures above were 2x
inflated - a second per-frame increment (in tick, trace-gated) doubled the
counter and the kiosk fps read it after reset. Fixed: one monotonic frame
counter (app.frames), heartbeat reads the delta, nothing resets it; a
--frames 3 screenshot run is byte-identical with MORSE_TRACE=1 and without.
Retracted with it: the "CRT shader ~100 ms on V3D 2.1" attribution and the
27-40 fps Practice claim - they came from the same 2x-inflated heartbeats.

What stands (gap-derived, not heartbeat-derived), flat no-CRT Practice
(diag3.log, 703 frame intervals): median 52.2 ms, p95 78.3 ms, max 9.98 s;
14/703 intervals over 100 ms. That is ~13 fps effective, not 27-40.

Minimal swap-rate probe on the same Xorg/fkms stack (fullscreen 1365x768):

- clear only: 51.8 fps - X11 swap path is healthy;
- one fullscreen RT blit per frame: 29.8 fps - one extra fullscreen pass
  costs half the frame budget on V3D 2.1.

Prior art (story 6b, same Pi, same stack, egg scene): full CRT tube vs a
flat blit through the same pass machinery differed by ~10 ms of wall
median (120 vs 110) - the tube shader ALU was NOT the cost there; the
measured slow path was any textured fill into an app render target
(~21 ns/px) vs ~3 ns/px into the glamor window. The current CRT-vs-flat
attribution is unmeasured until the same-binary three-mode matrix
(full CRT / MORSE_CRT_FLAT / MORSE_NO_CRT) runs on the practice scene.

Findings kept for the CRT stage:

- vc4 fkms "Async flips aren't allowed" rejects continue in dmesg even with
  the game killed - they are Xorg/glamor composition noise, not per-game-frame
  (0 rejects in a 20 s measured window while the game ran at 79 frames).
- One 10.0 s main-loop stall was observed on flat Practice (one-off; next
  frame resumed normally). bcm2835_audio VCHI close failures appear in
  dmesg around the session; ALSA underruns remain background noise
  (3 per run). Needs a longer soak before treating as fixed.
- Bridged key skew: 2.88-3.36 ms on injected presses (p95 target <=3 ms is
  met on the 2 clean samples).

Fixes in the port while here:

- MORSE INPUT label moved from the cached static layer into the per-frame
  menu layer (Godot draws it after the duty sheet's shadow rects; the old
  order darkened its top - the "shadow on MORSE INPUT" defect). The residual
  darkening over the label is authentic Godot behaviour (the duty sheet
  shadow passes over that line in the reference too).
- Menu morse seed now applies in interactive mode and survives the first
  key-command screen sync (captures needed it).
- Golden regression after the changes: practice AE 29832, main AE 178528
  (was 179011) - no degradation; e2e PASS twice on the deployed binary.


### Incremental CRT composite (stage 9 continued, 2026-12-09 night II)

The stage-2 matrix (same-binary, forward + reverse order) attributed the
Pi 1B's frame cost: the scene fill into the CRT render target dominated
(finish_crt p50 164 ms, identical whether the tube shader ran or a flat
blit ran - MORSE_CRT_FLAT 204 ms vs full CRT 234 ms vs no-CRT 52 ms
Practice p50), while the pacing sleep was inert (MORSE_NO_PACE pair
identical). Chosen fix per plan: partial re-synthesis - Godot's own
architecture (Main.gd's dynamic Control + last_dynamic_key).

- App::draw keeps the CRT target composed; a frame restores only the
  rects whose dynamic content changed (counters row, letter window
  incl. glow generation, banner, status LEDs, status clock) and redraws
  them; the tape region lives every frame (scroll is a pure function of
  now). composite_dirty forces a full re-lay on state entry, cache
  rebuild and resize. MORSE_CRT_FULL=1 forces the old full path.
  Other screens keep the full composite.
- Two verified pixel-parity defects while building it: blit_cache_rect
  must flip the source band in V (macroquad maps source y from the GL
  bottom-left origin; sy=0 fullscreen hid this - the counters row came
  out as mirrored background), and the letter key rides the glow halo
  generation (a halo baked a frame after its letter would otherwise stay
  absent forever).
- Local pixel proof (examples harness, windowed 1024x768, dumps of the
  CRT target at a fixed mark): full-vs-full and full-vs-incremental
  static-region AE total 0; counters/letter/banner AE 0; the remaining
  band deltas are run-to-run tape phase and a minute rollover of the
  status clock (both draws correct).

Pi numbers (kiosk hardware, CRT on, School):

| metric | full composite | incremental |
|--------|---------------:|------------:|
| Practice tick gap p50 / p95 | 234 / 300 ms | 155 / 229 ms |
| finish_crt p50 | 164 ms | 86.7 ms |
| heartbeat fps p50 | 4.2 | 6.2-6.9 |
| next_frame p50 | 57 ms | 60 ms |

Goldens: 18/18 exit 0 (9 screens x 1024x768 + 1280x720, --width/--height;
note: --size is not a flag - the 1024x768 default masked that in an
earlier loop). e2e_practice_pi.py: PASS on the incremental binary.
Kiosk restored and active after every hardware run.

5-minute School soak (CRT on, MORSE_TRACE=2, 13 injected letters via the
one-ssh-per-letter injector - below the 30-50 target, ssh setup dominated
the cadence): Practice gap p50 155 ms, p95 229 ms, max 4.9 s; MainMenu
gap p50 517 ms (menu still full-composites on the ether needle drift);
key skew n=41 p50 5.9 ms p95 15.4 ms (target <=3 ms NOT met - the recv
thread is starved by the saturated single core; measured at kiosk load);
stalls 9 (2.0-9.5 s, all on MainMenu, cause still open); ALSA underruns
13 in the session.

Verdict: the p95<=33.4 ms (30 fps) target is not reachable on V3D 2.1
with the full-screen CRT pass at 1920x1080 - the floor is the tube pass
plus the fkms/X11 present (~60 ms next_frame even with no scene work
left). Options that stay inside "keep CRT" are a reduced-resolution tube
pass or a cheaper steady-state shader; both change the tube look and
need a user decision. Flat (MORSE_NO_CRT) remains ~52 ms p50 for
reference.

## Incremental composite on every screen (2026-12-09 night III)

The Practice-only incremental composite became the generic path: one
live_keys map (Godot's last_dynamic_key, per screen) and a per-state
arm in the composite block. Practice kept its split; Playing gained
band-split methods (panel row, fuse row, header/word/log/banner keyed
regions); MainMenu lives on the ether region + keyed morse/selection;
Ready on the tape + keyed check line; HighScores on keyed morse/table;
NicknameInput on the living card + keyed marks; DifficultySelect on the
cards (live while the license animation runs, keyed flip otherwise);
GameOver/ShiftEnd stay on the old paths (full redraw by design).

Local A/B (1024x768 CRT-target dumps, full vs incremental): Practice
static bands matched in the initial check. MainMenu did not match in
the duty sheet and status bar. The full path blends the cache over a
black clear; the incremental path was blending translucent cache pixels
over the previous picture, progressively lightening the paper. Restore
rects now start from black, like the full path. The V-flip in
blit_cache_rect and the glow-generation letter key still apply.

Pi status at the time of writing: the all-screens build (sha
1516824a...) deployed, e2e_practice PASS, local goldens 9/9 at
1024x768. First hardware numbers for the all-screens build (single
probe, TRACE=2): inc frames confirmed on Playing (870 inc vs 8 full
composites), but the frame gap there was p50 ~524 ms against measured
components finish_crt ~129 ms + next_frame ~59 ms - ~334 ms per frame
unaccounted; stage timers (logic/draw took) were added to the loop and
deployed. Direct SSH stopped working; the Pi was reachable through
the jump host. MainMenu was still slow: the first incremental implementation
cleared the region keys on every frame, so it still drew the duty-sheet
selection, Morse row, and status overlays unnecessarily. Keys now survive
until a full composite, cache rebuild, or state transition. The receiver
still animates and CRT remains on. Playing timings and the input/audio
soak need to be rerun with the corrected build.

Pi 1B MainMenu A/B via the jump host (1920x1080 output, logical 1365x768,
TRACE=2, wall time 40-65 s after start):

| mode | frame gap p50 / p95 | finish_crt p50 | next_frame p50 |
|------|--------------------:|---------------:|---------------:|
| region keys reset every frame | 583 / 671 ms | 400 ms | 55 ms |
| persistent region keys, tube on | 320 / 393 ms | 81 ms | 57 ms |
| persistent region keys, flat replacement shader | 257 / 353 ms | 87 ms | 23 ms |

With persistent keys and the CRT, frames with a teleprinter paper bake
had a 332 ms median gap (66 samples), against 153 ms without a bake (16
samples). These are different frames, not an isolated cost measurement.
The 30 fps target remains unmet. The kiosk unit was restored after the
run. Local captures with the black rect restore returned AE=0 on the
tested static menu regions at 1024x768 and 1365x768; 18/18 flat goldens
passed. This build was installed on the kiosk (SHA-256 `0093e4a4`;
the service reported active with PID 2298).

The glyph atlas scan found that ink bounds occupy about 28% of the
17 px teleprinter glyph cells. The tight-quad experiment renders those
bounds without changing glyph coordinates, masks, or filtering. At
1365x768, before/after captures with a fixed tape phase matched exactly
on eight screens; the only ShiftEnd difference was its live progress
bar. All 18 flat golden comparisons still passed. The experiment did
not improve the 65 s run median (239 ms before, 245 ms after), so it
was not kept. The paint-area reduction did not reduce draw-call count.

Macroquad 0.4.15 begins and ends the render pass for every draw batch.
Miniquad's OpenGL end-pass unbinds the framebuffer. A separate prototype
groups consecutive batches targeting the same framebuffer and still
ends the pass before any screen-texture snapshot. This did not change
the tested CRT captures (MainMenu, Practice, Playing, 1365x768; AE=0).
On the Pi, a warmed 1080p CRT run reduced MainMenu frame gaps from
304/370 ms to 98/153 ms (p50/p95), and finish_crt from 91 ms to 16 ms
at p50. The 25 s measurement window had no frame gap over 195 ms.
The change is now in the library-only copy at vendor/macroquad and
limited to 32-bit ARM Linux. Separately, off-atlas spaces now skip the
fallback font's invisible draw, which split the glyph batch at every
word. That fix on its own measured 160/194 ms in the same 1080p
scenario and 136/168 ms in a 1280x720 window. The kiosk resolution was
not changed. The 30 FPS gate is still open; the full-size CRT plus
present stage alone was about 60 ms at p50 on the grouped prototype.

Combined build deployed over the jump host (SHA-256 prefix 79c5f32c); systemd
reported the game active with the new PID 2589. Cargo tests (44 total),
Clippy, 18 flat goldens and 18 CRT goldens passed on the Mac. The
hardware run checks the ARM-only grouping and the real game states
with the installed binary, not a local simulation.

Combined-build hardware acceptance (1920x1080, CRT on, TRACE=2):

| State | Samples | Frame gap p50 / p95 | Maximum |
|-------|--------:|--------------------:|--------:|
| MainMenu (warmed) | 147 | 92.6 / 104.9 ms | 112.3 ms |
| Playing | 193 | 92.3 / 103.1 ms | 141.4 ms |
| Practice (5 minutes) | 3155 | 91.4 / 112.4 ms | 1761.4 ms |

The UDP injector sent 40 presses and the game saw all 40 releases.
Absolute skew p50/p95/max was 1.31/6.69/11.43 ms: the 3 ms p95 gate
remains unmet. This exercises the UDP input path, not physical GPIO.
The soak logged no ALSA underruns or gaps exceeding the 2 s stall
threshold. The kiosk restored itself correctly (active, PID 2714).

Pi flat goldens: 18/18 passed. Xorg readback returned a 1920x1080
drawable for both requested sizes. The game was drawn at (0, 0) in
the requested logical viewport, with uniform padding to the right
and below. Compared the exact top-left viewport without resampling
or changing the references.

A same-binary 1080p Pi trial specialized the steady CRT shader by
omitting the power halo and glitch branches while retaining curvature,
scanlines, vignette and texture coordinates. Warm MainMenu p50/p95
improved from 92.3/107.3 ms to 73.9/89.9 ms. The post-submit/present
median dropped from 59.8 to 41.2 ms. The test binary was not installed
as the kiosk build, and the kiosk returned to active (PID 2794).

The paired Pi CRT captures differed only in 62 pixels of the clock
(the captures were 90 seconds apart); the remaining viewport had
AE=0. The release uses the steady shader only for the fully open tube
with no active glitch. Power transitions and glitches keep the full
shader, which also serves as a fallback if the steady shader fails to
compile. All 18 CRT goldens passed with the release defaults.

Deployed the steady-shader release via the jump host (SHA-256 prefix 4b37d11d).
The kiosk was active with PID 2850 and reported 13.7 FPS on the
MainMenu heartbeat at 41.2 s uptime. The 30 FPS gate remains unmet.

## Fullscreen preview and exact comparison (2026-12-10)

The earlier masked/cropped comparisons were regression checks, not
Godot parity. The Pi window was already 1920x1080, but disabling CRT
also bypassed presentation of the 1365x768 logical canvas. The flat
fullscreen path now presents the same composed canvas across the
window without running the tube shader. Full Xorg captures in
`target/visual-parity/` show the black unused area before the fix and the
filled screen after it. The game and GPIO bridge services were active
after the UDP-driven Telegram run; CRT stayed off for the preview.

Telegram mode lacked the reference's year and paper strip. It now
draws completed, current (blue and underlined), and upcoming words
using the reference glyph atlas, including for the large neon glyph
cores. At 1024x768 in the seeded strip, all 912 solid ink pixels of
the year, sent word, current word and underline matched color and
position. The complete strip still differs, mostly by one RGB level
in the paper and translucent ink; this is not a full-frame pass.

The stock Godot project's keep-aspect stretch at 1920x1080 keeps a
1024x768 logical layout and outputs a centered 1440x1080 game area.
The current port fills the 1920x1080 display. Exact fullscreen parity
needs an explicit choice of which geometry to use. The CRT shader now
evaluates the scanlines in Godot's top-origin coordinates and uses
linear sampling for the composed texture, like Godot's container.
These corrections reduce the visual error but do not make AE zero.

All ten 1024x768 seeded screen pairs still differ without CRT, and
all ten still differ with CRT. These are local captures, not a
comparison of the live Pi against Godot at 1080p. For example, the
flat menu differs at 178,443 pixels and flat Telegram at 113,414
pixels (out of 786,432). The full frames, difference images and
exact counts are in `target/visual-parity/`. The remaining
differences include paper blending, Telegram log contents and
live effects, not only layout. No masks or pass thresholds were
used to decide parity.

The final preview build (SHA-256 prefix `113f1f02`, PID 1470) was
confirmed active with the bridge service and `MORSE_NO_CRT=1`. The
warmed 1920x1080 menu capture is `target/visual-parity/pi-menu-final.png`.
The Telegram capture is from the preceding preview build, before the
final presentation-filter change.

### Widescreen receiver and paper

The 16:9 review revealed broken teleprinter glyph strokes and paper
that was much coarser on the live Pi than in the Godot comparison.
The default batch pipeline used RGB blend factors for alpha, making
opaque cached paper partly transparent wherever grain or faded ink
was drawn. The paper cache also composited its text over a transparent
target and both receiver bakes used half-pixel origins on the odd-width
1365x768 canvas. Source-over alpha, baking ink on opaque paper, and
pixel-aligned bake and blit origins address these causes.

On the Mac at 1365x768, the cached receiver crop vs. the direct render
improved from RMSE 2246.50 to 170.33 (ImageMagick Q16), with 792 of
57,330 pixels differing after the fix. All 461 dark ink pixels of
`RECEIVER OFF` have the same positions as the direct render; the old
cache differed at 135 positions using the same RGB cutoff. This isolates
the cache, not full Godot parity. The 44 Rust tests and 36 historical
masked golden checks passed with the existing thresholds and references.

Pi build `285858ff` was verified active with the bridge service and CRT
off. In an unprinted 100x66 patch of the full 1080p receiver capture,
the mean red channel was 200.1 before, 211.7 after, and 212.4 in Godot;
its standard deviation fell from 7.7 to 3.0 (Godot: 2.2). See
`target/visual-parity/receiver-paper-before-after.png`. The two live Pi
captures have different transmissions, and are not an AE=0 test.

## School entry and frame pacing on Pi 1B (2026-12-10)

Measured on the Pi kiosk through the jump host with the CRT enabled. The game
startup lines show a resize to 720x480 (1152x768 logical) before play;
these results are not 1080p measurements. The native bridge stayed
installed. Each five-minute run used the same
seeded Koch exercise and sent 41 UDP presses. Detailed trace went to
/dev/shm, not the full root partition. The original kiosk executable
(285858ff) was restored after each experiment.

| Build | First / repeat entry frame | First / repeat static cache | Practice p50 / p95 / max | Pauses >100 ms / >2 s | UDP skew p95 |
|---|---:|---:|---:|---:|---:|
| Original | 771.9 / 154.2 ms | 644.5 / 58.1 ms | 27.8 / 33.8 / 865.7 ms | 5 / 0 | 2.74 ms |
| Grouped chart, mixer/ALSA fixes | 110.9 / 123.0 ms | 25.2 / 24.6 ms | 27.4 / 32.9 / 483.8 ms | 1 / 0 | 4.14 ms |
| Also pre-loaded K/M and moved PCM copy | 76.4 / 69.6 ms | 35.9 / 30.0 ms | 27.5 / 33.0 / 82.7 ms | 0 / 0 | 4.11 ms |

All three runs scored 16 correct, zero wrong, and observed all 41 releases.
None logged an ALSA underrun during the timed five minutes. Startup logged
7, 6, and 0 true underruns respectively; one clean startup does not prove
the problem cannot recur. The largest pauses on the first two builds were
in end-of-frame submission/presentation, not in CW preparation. System
swap read/write counters stayed unchanged during measured play. The latest
game used 45.1% CPU and the full system 86.8% with detailed tracing; these
changes reduced stalls, not overall CPU use in this test.

A separate 72-second diagnostic run attributed School CW preparation to
rendering/decoding (28.7–65.7 ms per letter), not the multi-second stalls.
The mixer also returned ALSA EPIPE during boot, alongside long mixer calls
while loading pre-rendered station phrases, before entering School. The
changes pre-load K/M through AudioInit and move sample allocation/copy off
the mixer thread. The mixer now fills the tail of a buffer across loop
wraparound, and the ALSA writer continues a positive short write instead
of sending the frame count to the error-recovery API.

Chart batching was pixel-identical before/after in the raw 1024x768 and
1280x720 Practice captures. The mixer regression test reproduced the
misplaced loop samples and passes with the fix. None of these tests
exercises the physical GPIO contacts or measures acoustic key-off latency.

Raw logs: target/pi-key-sticking/perf/ (baseline.tar.gz, candidate.tar.gz,
optimized.tar.gz, diagnostic.tar.gz and summary.py).

### UDP arrival timing

In a two-minute paired diagnostic (41 synthetic presses), absolute duration
skew p95 was 5.84 ms using userspace receive times and 1.36 ms using Linux
socket timestamps for the same packets. The gap between kernel arrival and
the reader taking its timestamp was 4.21 ms p95. The game now uses kernel
arrival times on Linux, falling back to userspace when the socket or clock
sample cannot supply one. The bridge and wire format are unchanged.

The five-minute rerun with kernel timestamps and frame timing collected in
memory met both targets at 720x480 with CRT on. Frame intervals (11,958
samples) were 25.69 ms p50, 29.35 ms p95 (target: ≤33.4 ms), and 111.09 ms
max; one interval exceeded 100 ms and none exceeded two seconds. Duration
skew was 2.45 ms p95 and 4.81 ms max (target: p95 ≤3 ms). All 41 releases arrived, with
16 correct letters and zero mistakes. No ALSA XRUN was logged at boot or
during play. System CPU averaged 70.23%, including 42.17% for the game
and 0.05% for the bridge. This run used the scratch measurement build
`ccfd771d`; it does not certify performance of the release build at
1080p. Report and game log: `final-quiet.tar.gz`.

This corrects how packet timing is measured, not when the game can respond
to a release. In the earlier physical sticking episode, the Python bridge
itself sent `UP 2.5779`; the game measured only 0.73 ms of duration skew.
That episode had no independent electrical trace. A real-key trial with
30–50 taps and holds is still required to check for sticking and quantify
key-off latency. The paired diagnostic is in `input-clock.tar.gz`.

### Widescreen audit setup

Xorg reported only `Composite-1/FIXED_MODE` at 720x480, confirmed by both
the Morse BBS window geometry and the game's post-startup resize trace.
The 720x480 capture set was rejected against the 1920x1080 Expand reference;
no rejected frame was resized for comparison. An offscreen 1920x1080
comparison exercises the game's compositor, not HDMI or the physical CRT.
The stock Godot image uses 1024x768 logical coordinates and occupies
1440x1080 centered in the 1920x1080 display (240 px side bars). It is not
part of the Expand matrix.

The on-screen 720x480 Telegram A/B is still useful at its native size:
the log changes from `#001 MAIL LOST - TIME OUT` to the grouped
`1844 MAIL` with red ink for an undelivered word. The full-frame A/B
changed 669 pixels (0.19%). See
`target/visual-parity/audit-1080p/telegram-pi-before-after.png`.
The Shift End screen now uses the same elapsed clock as its controller
and hides the receiver tape, as Godot does. Both legacy flat and CRT
Shift End checks passed without changing their thresholds.

### Pi offscreen results

On the Pi, a scratch build ran the widescreen compositor into a 1920x1080
render target. Godot Expand and the port used a 1365x768 logical canvas.
The audit used seeded content and matching clock text, with CRT off.
It checked the PNG dimensions on the Pi and compared the whole frames at
zero fuzz, without masks, cropping, resizing, or pass thresholds. All
ten pairs differ (2,073,600 pixels per frame):

| Screen | AE(0%) | Different pixels |
|---|---:|---:|
| Main menu | 719,904 | 34.72% |
| Difficulty | 1,063,212 | 51.27% |
| Nickname | 836,797 | 40.35% |
| Ready | 147,624 | 7.12% |
| Playing | 487,791 | 23.52% |
| Telegram | 548,060 | 26.43% |
| Practice | 143,267 | 6.91% |
| High scores | 1,464,231 | 70.61% |
| Game over | 1,164,222 | 56.14% |
| Shift end | 1,590,150 | 76.69% |

The flat pairs have matching overall layout, with visible differences in
paper tone, glyph edges and rendered details. The separate CRT-on menu
has similar curvature, vignette and visible scanlines. Its whole-frame
RMSE is 1074.39 on the Q16 scale (normalized 0.01639); it was not included
in the flat matrix. Neither check verifies physical 1080p scanout.
See `target/visual-parity/audit-1080p/` for the TSV, labeled pairs,
difference maps and overview. All 38 legacy golden checks and the exact
comparator self-test passed; they do not imply exact visual parity.

After the experiments the Pi was back in MainMenu at 720x480, with both
the game and native bridge units active. The installed game remained
`285858ff` and the native bridge `1a261d79`. The ARMv6 release candidate
`c8f292a5` was built but not installed. The UDP arrival test passed on
the Pi; the physical-key trial and 1080p HDMI verification are still open.
