# ARMv6 build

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
  target/e2e-crt/ for eyeball verdicts.

- `MORSE_TRACE=1` logs state changes, decoded key commands and cache redraw
  times to stderr.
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
