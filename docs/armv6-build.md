# ARMv6 build

## Build targets (just)

All board builds go through `tools/build-target.sh` (zig cross-link +
per-arch ALSA sysroot), exposed as just recipes:

| Key | Board | Rust target | CPU |
|---|---|---|---|
| `pi1` | Pi 1B | `arm-unknown-linux-gnueabihf` | `arm1176jzf-s` |
| `pi2` | Pi 2 | `armv7-unknown-linux-gnueabihf` | `cortex-a7` |
| `pi345` | Pi 3/4/5 (64-bit OS) | `aarch64-unknown-linux-gnu` | generic |
| `rv64` | VisionFive 2 (RISC-V) | `riscv64gc-unknown-linux-gnu` | generic |

```sh
just build pi1        # one target (default)
just build-all        # all four
just package pi345    # target/dist/morse-pi1-pi345-<version>.tar.xz + sha256
just smoke pi345      # qemu/native screenshot smoke (xvfb-run or DISPLAY)
just test             # host unit tests
```

GitHub Actions (`.github/workflows/build.yml`) runs `just test`,
packages all four targets on every push/PR, smoke-runs them in
per-arch containers (rv64 best-effort), and publishes release assets
on `v*` tags. Runtime glibc floors measured on the shipped binaries:
arm/armv7 and rv64 need GLIBC_2.34, aarch64 GLIBC_2.35 — Debian
bookworm+ (the zig linker targets `.2.36`/`.2.38` for aarch64/rv64
because their libasound references newer versioned symbols;
bookworm/trixie glibc satisfies them). The RISC-V build is
compile/QEMU-verified only — on-device GL on the VisionFive 2
(BXE-4-32/mesa powervr) is unproven.

The manual Pi 1 recipe below is what `just build pi1` runs.

Requirements: Rust target `arm-unknown-linux-gnueabihf`, Zig, and an ARMv6
ALSA sysroot for `libasound.so.2`.

```sh
rustup target add arm-unknown-linux-gnueabihf
SYSROOT="${TMPDIR:-/tmp}/morse-pi1-sysroot"
mkdir -p "$SYSROOT"
curl -fL -o "$SYSROOT/libasound2.deb" \
  https://deb.debian.org/debian/pool/main/a/alsa-lib/libasound2_1.2.8-1+b1_armhf.deb
(cd "$SYSROOT" && ar -x libasound2.deb)
tar -xf "$SYSROOT/data.tar.xz" -C "$SYSROOT"
ln -sf libasound.so.2.0.0 "$SYSROOT/usr/lib/arm-linux-gnueabihf/libasound.so"
RUSTC="$(rustup which rustc)" \
RUSTFLAGS="-C target-cpu=arm1176jzf-s -L native=$SYSROOT/usr/lib/arm-linux-gnueabihf" \
  cargo build --release --target arm-unknown-linux-gnueabihf
```

The explicit `arm1176jzf-s` CPU is required for Raspberry Pi 1B; the generic
ARM target produced `Illegal instruction` on the board.

`vendor/quad-snd` is a patched copy of quad-snd 0.2.8 (see `[patch.crates-io]`
in Cargo.toml): ALSA underruns on the Pi 1B recover instead of panicking the
audio thread, which otherwise leaves the game silent for the session.

## Deploy and kiosk autostart

The canonical kiosk deploy target is the Pi's wifi address
`$MORSE_PI_USER@$MORSE_PI_HOST`; the ethernet address `$MORSE_PI_HOST` is the
secondary/flaky path. The kiosk binary lives persistently at
`/home/moonug/morse-pi1/morse-pi1`
(`/tmp` is tmpfs and is wiped on reboot; a manual `/tmp/morse-pi1` run
stays the dev flow). After the release build:

```sh
tools/deploy_pi.sh            # rsync --partial to a temp name, mv into
                              # place, restart only morse-game.service
```

Autostart is two system units in `pi/` (system-wide, `User=moonug`,
matching `morse-xorg.service`), enabled at boot with no network or SSH
dependency:

- `pi/morse-bridge.service` — `key_bridge.py` from `~/morse-pi1`,
  `Restart=on-failure`, `RestartSec=2`. An `ExecStartPre` polls for
  `/dev/gpiochip0`: without it gpiozero falls back to root-only
  `/dev/mem` at boot and the bridge exits.
- `pi/morse-game.service` — the persistent binary with `DISPLAY=:0`,
  `Requires`/`After` both `morse-bridge.service` and `morse-xorg.service`,
  `Restart=on-failure`, `RestartSec=3` (a crash loop is bounded). An
  `ExecStartPre` polls until X actually accepts clients (`xset q`)
  and a sound card is usable (`aplay -l` — `/proc/asound/card0`
  appears ~90s before the card answers, so the proc entry is not a
  valid signal) — `startx` under a `Type=simple` unit reports
  "started" long before X accepts clients (early GLX clients crashed
  this Xorg at boot, see `pi/xorg-kiosk.conf`), the bcm2835 cards
  appear ~2min into a Pi 1B boot (starting earlier panics the audio
  thread on "cannot find card '0'" and the tube never powers on),
  and the DRI render node appears ~10s after X accepts clients
  (starting earlier makes mesa fall back to llvmpipe: one frame takes
  minutes at 1920x1080). X also answers clients ~2min before its GLX
  finishes initializing (cold glamor shader compiles); a client that
  creates its GL context in that window gets a corrupted font atlas
  (all text renders as boxes), so the probe also waits for
  `GLX: Initialized` in `/var/log/Xorg.0.log`. `TimeoutStartSec=600`
  bounds the poll; the menu is on screen ~4min after power-on on a
  Pi 1B, most of it waiting for the sound card and X GLX init.
  `StartLimitIntervalSec=0` under `[Unit]`: a crash streak restarts
  forever (RestartSec paces it) instead of exhausting the default
  5-starts-per-10s burst and leaving the unit failed until a manual
  reset.

- `pi/xorg-kiosk.conf` — Xorg drop-in: `Option "AutoAddGPU" "off"`.
  The vc4/v3d GPU nodes appear ~2min into a Pi 1B boot (slow udev
  coldplug); Xorg hotplugs the late device as a secondary GPU
  (`modeset(G0)`), glamor re-registers its private keys and the server
  aborts on `dixRegisterPrivateKey` — taking the kiosk down with it.
  One display, so secondary GPU hotplug is disabled.

- `pi/morse-xorg.service` — copy of the live Xorg unit
  (`/etc/systemd/system/morse-xorg.service`), so the repo fully
  reconstructs the kiosk; the game unit `Requires` it. The DRM-ordering
  drop-in below is what keeps the unit file itself untouched at install
  time. The unit runs `startx`, whose session script is the Pi user's
  `~/.xinitrc` (kept on the Pi, not in the repo):

  ```sh
  #!/bin/sh
  xsetroot -solid black
  # 720p is the kiosk resolution: at 1080p the steady CRT tube pass
  # (1920x1080 write + fetch) eats a full vsync slot with zero headroom
  # and the game runs at ~20fps; at 720p it holds 37-43fps on the menu
  # (measured 2026-12-13, target/hdmi-dec12/report.md). The game follows
  # the resize live via App::resize_if_needed.
  xrandr --output HDMI-1 --mode 1280x720 --rate 60 2>/dev/null || true
  exec openbox
  ```

  openbox (installed with `apt-get install openbox`, ~30 MB) is required:
  miniquad's fullscreen is only an EWMH hint, and with no window manager
  the hint never engages — the game ran in a 1024x768 window on the
  1920x1080 X screen with its geometry computed for the wrong size
  (found in the 2026-12 acceptance; xwininfo showed the window only
  reached 1920x1080 after openbox applied the hint). The game also
  polls the screen size each frame and rebuilds its render targets,
  layout and CRT quad when a WM resizes the window post-startup
  (`App::resize_if_needed`), so the late EWMH resize no longer leaves a
  misplaced picture. A bare `exec xterm` .xinitrc (the pre-openbox
  version) works but keeps the windowed 1024x768 picture.

### Frame budget on the Pi 1B (measured 2026-12-14)

Steady Playing (incremental composite, fullscreen 1280x720): tick-gap
median **33.4ms = 30fps**, and the period quantizes to vsync multiples
(33.4 = 2, full composite 49.9 = 3). Deep-trace `glFinish` probes
(`MORSE_TRACE=2`, `seg crtpass submit/exec`, `seg present` in
`present_scene`) split the frame: scene-pass submission 6.1ms CPU,
scene execution+resolve 7.8ms, tube/present pass 14.4ms GPU (read the
1365x768 crt_target, write the 1280x720 framebuffer — the size delta
is the logical-canvas expansion in `App::new`, a uniform x0.9375).
GL_RENDERER is `VC4 V3D 2.1` (hardware; the DRM-ordering drop-in
below is what keeps it off swrast). A/B exonerated the obvious
suspects: `MORSE_NO_CRT` (tube shader ALU), `swap_interval=0`
(vsync wait just moves into draw), windowed 1280x720 targets
(31.8ms) — all land on the same ~33ms period. The bound is
render-target traffic/resolve on VC4+FKMS at full fidelity, not
scene work: the incremental composite already redraws only the
tape/fuse delta (full redraw costs +16ms). Consequence for gating:
a p95 frame gate at 33.4ms is unachievable by construction (the
period quantizes); judge by median tick gap (<=33.4ms) plus the
share of 3-period frames on cache redraws.

### Settings screen (P)

The SETTINGS row in the main menu (or keying `P`, .--.) opens
Settings (paddle is the
primary control: `.`/`-` move, `.-.-.` applies, SK leaves; arrow
keys + Enter mirror it). Rows: CRT TUBE, KEY SOUND (sidetone),
ETHER (same flag as the AS prosign), MUSIC (egg fanfare), SOUND
(master gate). Persisted to `~/.local/share/morse-pi1/settings.json`
on every toggle; missing/corrupt file falls back to all-on, and
`MORSE_NO_CRT=1` seeds CRT off only when no file exists yet.

- `pi/morse-xorg-wait-for-drm.conf` — systemd drop-in for
  `morse-xorg.service` (the unit file itself stays untouched):
  `After`/`Wants` `dev-dri-card0.device` + `dev-dri-renderD128.device`.
  Without it Xorg probes `/dev/dri/card0` before udev creates it,
  falls back to fbdev ("Screen 0 is not DRI2 capable") and every GL
  client degrades to swrast (~13s/frame at 1920x1080 — the "Xorg must
  run with glamor" pitfall above, but caused by boot ordering).

Install on a fresh Pi:

```sh
scp pi/morse-bridge.service pi/morse-game.service \
    pi/morse-xorg.service $MORSE_PI_USER@$MORSE_PI_HOST:
scp pi/xorg-kiosk.conf pi/morse-xorg-wait-for-drm.conf $MORSE_PI_USER@$MORSE_PI_HOST:
ssh $MORSE_PI_USER@$MORSE_PI_HOST 'sudo mv ~/morse-*.service /etc/systemd/system/ \
    && sudo chown root:root /etc/systemd/system/morse-*.service \
    && sudo chmod 644 /etc/systemd/system/morse-*.service \
    && sudo mv ~/xorg-kiosk.conf /etc/X11/xorg.conf.d/99-morse-kiosk.conf \
    && sudo chown root:root /etc/X11/xorg.conf.d/99-morse-kiosk.conf \
    && sudo chmod 644 /etc/X11/xorg.conf.d/99-morse-kiosk.conf \
    && sudo mkdir -p /etc/systemd/system/morse-xorg.service.d \
    && sudo mv ~/morse-xorg-wait-for-drm.conf \
        /etc/systemd/system/morse-xorg.service.d/wait-for-drm.conf \
    && sudo chown root:root \
        /etc/systemd/system/morse-xorg.service.d/wait-for-drm.conf \
    && sudo chmod 644 \
        /etc/systemd/system/morse-xorg.service.d/wait-for-drm.conf \
    && sudo systemctl daemon-reload \
    && sudo systemctl enable --now morse-bridge.service morse-game.service'
```

Manage with `systemctl status/restart morse-game.service` (sudo) and
`journalctl -u morse-game.service`. `tools/e2e_practice_pi.py` stops the
unit before its traced run and starts it back afterwards; it never
touches the bridge or Xorg units.

On the Pi, Xorg must run with glamor enabled (GPU). The stock
`/usr/share/X11/xorg.conf.d/20-noglamor.conf` forces software rendering and
drops the game to ~1 fps; with glamor on VC4 the menu renders at ~60 fps
(static screens are cached into a render target) and playing/practice at
~8 fps (full redraw every frame). `MORSE_NO_CACHE=1` disables the cache for
A/B debugging. The cache is interactive-only: render-target blending happens
in byte space vs the screen framebuffer's sRGB, which shifts alpha-blended
pixels, so golden screenshots always use the direct path.

## Debugging on the Pi

- `python3 tools/e2e_practice_pi.py` runs the practice E2E against the Pi:
  starts the game under Xorg with MORSE_TRACE=1, injects prosigns/letters
  over UDP 5005 and asserts mode cycling, scoring and ear reveal from the
  trace; artifacts land in target/e2e-practice/.

- `python3 tools/e2e_crt_pi.py` runs the CRT visual check against the Pi:
  streams xwd framebuffer grabs (gzipped on the Pi, decoded to PNG on the
  Mac) during an interactive UDP-driven run and captures the power-on,
  idle tube, license stamp, signature and error-glitch moments into
  target/e2e-crt/ for eyeball verdicts. The Pi's `xwd` needs special
  handling (fixed in this tool's decoder, self-tested via `--selftest`):
  the header says depth 24 but rows are 32-bit cells (bpl = width*4, BGRX),
  ncolors claims 256 with the colormap TRAILING the pixels, and byte 0 of
  the stream can be polluted if any command ran before xwd in the same ssh
  line — pipe `xwd` alone. `tools/xwd32_to_png.py` is the standalone
  variant of the same decoder for one-off grabs.

- `MORSE_TRACE=1` logs state changes, decoded key commands and cache redraw
  times to stderr.
- For fullscreen benchmarks, check `DISPLAY=:0 xrandr --query` and the
  game's latest `resize screen` trace. The startup line can show the requested
  window size before Openbox applies fullscreen. `Composite-1/FIXED_MODE`
  can leave the game at 720x480 even when the capture requests 1920x1080.
- The game binds UDP 127.0.0.1:5005 for the key bridge. To drive it without
  the GPIO key, send the same datagrams the bridge sends (`DOWN`,
  `UP <seconds>`); a reader thread timestamps arrivals, so injected or real
  key timing survives slow redraw frames. `--seconds N --screenshot out.png`
  captures the state at exit.
- The first cache redraw of a screen costs ~0.1-0.6s on the Pi 1B; later
  visits hit the cache. The font atlas is pre-warmed (sizes 32/42/63 plus
  the base-size UI/box glyphs) in one early frame while the tube is still
  dark — spreading the warmup re-uploads the whole atlas every frame and is
  slower. Audio init and the CRT power-on are scheduled by wall time
  (1.5s/2.5s), not frame count: the first Pi frames take seconds each.
  Audio init is sliced (AudioInit in src/audio.rs): one sound load per
  frame, so the loop keeps processing bridge input and draws between
  loads instead of freezing in one multi-second frame. Synth steps also
  render their WAV in-step (sine_loop_wav, crt_on_wav, pen_sign_wav,
  render_cw_wav), so a load's trace time includes that CPU. MORSE_TRACE
  logs each load as `trace: audio load <index> <name> took <s> at <t>`
  plus `audio init done` (total init time), so per-load and per-frame
  init timings are measurable on the Pi. The tube still lights only after every sound is
  loaded and the 2.5s floor passed — nothing is lazy-loaded after init.
- Text layout uses Godot's exact per-size font metrics (advance/height/
  ascent) from golden/reference/font_metrics.json, dumped by
  tools/capture_reference.gd --export-assets; see font_metrics() in
  src/render.rs. This was the single biggest golden-RMSE win (all screens
  dropped 25-60%). The remaining diff is FreeType-vs-fontdue edge coverage
  (hinting) — positions and bounding boxes match pixel-exactly. Keying during any freeze still decodes correctly: bridge datagrams
  carry arrival timestamps, and a key press past the letter deadline flushes
  the pending letter before joining the next one.
- The CRT tube (src/crt.rs, port of shaders/overlay.gdshader) wraps
  interactive drawing: scene -> texture -> shader (curvature, scanlines,
  vignette, error glitch, power on/off). Ctrl+Alt+Q switches the tube off
  and quits. An unchanged static scene is not re-rendered — the tube
  re-shades the texture it already holds. Frame cost on the Pi 1B: ~34ms
  idle menu, ~61ms Playing (dynamic bars force a scene pass every frame),
  easter egg 1.6ms CPU / 40ms wall median after the story-6b egg frame
  cache (same-session baseline before it: 95.5ms CPU / 120ms wall; see
  the frame-cost profile below). Story-6 same-binary A/B on
  2026-12-06 (MORSE_NO_HALO vs halo path): egg 169.8 -> 108.5ms median,
  Playing 60.8 vs 62.7ms (+3%, within run-to-run noise). The older ~52ms
  Playing / ~135ms egg figures came from earlier sessions under other
  conditions and are not comparable. The MORSE_TRACE egg/playing timings
  bracket the scene draw only, not the halo-render step at the frame top.
  MORSE_NO_CRT=1 disables the tube.
- Frame-cost profile (story 6b, 2026-12-07, tools/profile_egg_pi.py —
  same-binary env-toggle A/B on the Pi): the dominant Pi 1B cost is
  TEXTURED FILL INTO A RENDER TARGET: ~21ns/px (~48Mpx/s) into an app
  FBO vs ~3ns/px into the glamor window framebuffer, independent of the
  sampled texture (plain vs render-target source, Nearest vs Linear) and
  of shader complexity (a flat blit shader measures the same as the full
  tube shader). The CRT pass machinery itself is ~free (tube over an
  empty scene: 7.8ms CPU whole-frame); the egg's cost was its neon halos+
  cores (~2.2Mpx of textured fill) drawn into the CRT target every
  frame. Fixes follow the static screens' pattern: don't re-draw into
  the target when the picture is unchanged. For the egg, the post-jump
  picture is a pure function of Renderer::egg_frame_key (blink phases,
  one-way reveals, the departed-clock label), so main.rs bakes it into
  egg_cache on key change (~3 bakes/s, ~100ms CPU each) and the tube
  re-shades the cached texture otherwise — cached egg frames draw no
  scene. Same-binary A/B: egg median 95.5ms -> 1.6ms CPU and 120ms ->
  40ms wall; 40ms is the 1920x1080 X present floor.
  Egg A/B toggles: MORSE_EGG_NO_CACHE (live path),
  MORSE_EGG_BLANK/_NO_NEON/_NO_TRAILS/_NO_FLUX/_NO_HALO_BLIT/_NO_CORE and
  MORSE_CRT_FLAT (profile probes).
- Neon glow renders via a shared halo atlas (Renderer::ensure_glow_halos):
  each (char, size) glow is pre-rendered once into a 1024x1024 render
  target (the 32-ring stack at full strength, composed coverage in rgb —
  the alpha channel composes wrong inside render targets), and per frame
  the halos are blitted with the strength in the vertex alpha; the glow
  material's shader rescales coverage as 1-(1-A)^strength so half-strength
  halos keep their shape. All halo blits batch into one draw call: on the
  Pi 1B per-draw-call cost dominates, so per-glyph textures or material
  switches are slower than the 33-draw stack they replace (measured 3x
  slower in the egg). Halos render lazily at the top of the frame, before
  any camera is set — the same safe point as the stamp face. Halos now
  draw under all cores and the interleaved morse hint codes of the same
  text run instead of interleaved; invisible in practice, goldens
  confirm. MORSE_NO_HALO=1 forces the old 33-draw path for A/B.
- The BTTF easter egg (src/egg.rs + Renderer::draw_easter_egg) triggers on
  keying 88 or OUTATIME on the main menu (menu_decoded accumulation, port
  of Main._menu_key_command); any key or a key press skips it after the
  jump. Screenshot/golden mode has no CRT and no cache, so goldens are
  unaffected by both.
- License flow animations (Main.gd): the difficulty cards lift
  (card_lift), the chosen class's sample word sounds with letter highlight,
  ENTER stamps APPROVED (0.8s, input gated), and on the callsign screen
  the examiner signs "S. Morse" (src/signature.rs, 1.8s + 0.6s hold,
  input gated) before the shift starts. While animating, the screen
  bypasses the cache and redraws each frame. Pi traps solved here:
  - never draw text into a render target before the first frame (corrupts
    the font atlas; the stamp face renders lazily at warmup instead);
  - never switch cameras mid-scene (the stamp face blit is camera-free,
    its face pre-rendered);
  - start audio only after the first scene draw, and pre-render every
    deterministic sound during init (a CW load on the transition frame
    stalled the loop ~13s on the starved audio thread). Init runs one
    load per frame via AudioInit::step; the power-on gate waits for its
    completion, so the full pre-render still happens while the tube is
    dark.
