---
title: 'Split audio init across boot frames'
type: 'refactor'
created: '2026-12-06'
status: 'done'
baseline_revision: '7c53f5e'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** `Audio::new` performs ~17 sound loads in a single awaited sequence; on the Pi 1B this is one ~9.4s frame during boot. The whole loop freezes — no bridge input processing, no traces, no draws — which reads as a hang and delays every wall-time gate behind it.

**Approach:** Turn audio init into an incremental stepper that performs one sound load per frame during startup. Wall-time scheduling (1.5s audio floor, first-scene gate, CRT power-on 2.5s after audio ready) stays exactly as is; the loop keeps cycling between loads.

## Boundaries & Constraints

**Always:**
- Every deterministic sound is still fully loaded before `app.audio` is set — the pre-render guarantee (no lazy loads on transition frames) is unchanged.
- Load order and the exact sound set are unchanged; `Audio`'s fields and playback semantics are unchanged.
- The power-on gate keeps its current meaning: CRT powers on only after audio init has fully completed and the 2.5s wall-time floor passed.
- Wall-time scheduling stays wall-time (no frame-count gates).

**Never:**
- Never make any sound lazy-loaded after init completes.
- Never reorder loads to light the tube earlier (attractive, but changes startup semantics — recorded as a follow-up idea, not this story).
- Never touch the vendored quad-snd or the audio thread.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Normal boot | Pi or Mac interactive start | init spreads over ~17 frames; no single frame exceeds ~1.5s during init on the Pi (vs 9.4s today); tube lights after completion per existing gates | — |
| Load failure | a sound fails to decode | same as today: init returns None, "audio init failed; continuing silent", game runs silent | unchanged semantics |
| Input during init | key datagrams arrive mid-init | bridge processing and state machine keep running between load frames (today: frozen) | — |
| Screenshot mode | --screen runs | audio init path not involved (interactive-only), unchanged | — |

</intent-contract>

## Code Map

- `src/audio.rs:292-345` -- `Audio::new`: ~17 sequential `load_sound_from_bytes` awaits (synth WAVs: sidetone, hiss, crt_on/off, stamp, pen; embedded WAVs: tape_in/tear, qsl, bell, egg_music, paper_in, key_click, carriage; 3 CW sample words); ends by starting sidetone+hiss loops
- `src/main.rs:1670-1682` -- the init trigger: `!audio_started && first_scene_drawn && elapsed >= 1500ms` → `app.audio = Audio::new().await` (the 9.4s frame)
- `src/main.rs:1683-1697` -- power-on gate: `audio_started && elapsed >= 2500ms` → crt.power_on + audio.crt_on()
- `docs/armv6-build.md` -- Pi traps: audio must start after first scene draw; deterministic sounds pre-rendered at init (the ~13s transition-frame stall)
- `tools/e2e_practice_pi.py` -- regression vehicle: exercises the audio path end-to-end on the Pi
- Read-only: `vendor/quad-snd/`, Godot checkouts, `hardware/key_bridge.py`

## Tasks & Acceptance

**Execution:**
- `src/audio.rs` -- add an incremental initializer (e.g. `AudioInit` with a `step()` performing exactly one load per call and returning `Option<Audio>` when done, starting the sidetone/hiss loops on completion); keep `Audio::new` as a thin loop over the stepper for any non-interactive caller, or remove it if main.rs is the only caller -- one load per frame
- `src/main.rs` -- replace the one-shot `Audio::new().await` with: create `AudioInit` at the existing gate, call `step()` once per frame, set `app.audio` + `audio_started` on completion; MORSE_TRACE logs init progress (index/name) so Pi timings are measurable -- the sliced boot
- Pi: rebuild ARMv6, redeploy, boot with MORSE_TRACE=1 and record per-frame init timings; run `tools/e2e_practice_pi.py` as the audio-path regression -- hardware verification
- `docs/armv6-build.md` -- update the startup description (sliced init, what the trace shows) -- docs stay true

**Acceptance Criteria:**
- Given a Pi boot with MORSE_TRACE=1, when audio init runs, then the trace shows init progressing across multiple frames and no single frame during init exceeds ~1.5s (baseline today: one ~9.4s frame).
- Given init completes, when the 2.5s floor has passed, then the tube powers on with the crt_on sound exactly as before.
- Given the e2e practice driver, when run against the new binary, then it exits 0 (audio-dependent flows unbroken).
- Given a sound that fails to load, when init hits it, then behavior matches today (silent continuation), verified by code inspection.
- Given `cargo test`, when run, then all existing tests pass unchanged.

## Spec Change Log

## Review Triage Log

### 2026-12-06 — Review pass
- verdicts: 14 findings — high 0, medium 1, low 11, false 2, maybe-false 0
- findings:
  - `medium` `patch` power-on depends on AudioStep::Done; a never-Done regression passes every existing check with a dark tube (verification-gap) — fixed: e2e_practice_pi.py waits for "trace: audio init done"; verified live (16:53 run passed the wait, full scenario green)
  - `low` `patch` 17th load never traced; done line reported last step's duration as "took" (blind-hunter, verification-gap) — fixed: every load returns Loaded (Done one frame later), done line reports total init elapsed
  - `low` `patch` LOAD_NAMES/match-arms/finish() triple hand-synced ordering (blind-hunter, edge-case-hunter, verification-gap) — fixed: compile-time length assert, debug_assert before take, shortcut comment on the positional mapping; full mapping test deferred (needs live audio context)
  - `low` `patch` AGENTS.md named the deleted Audio::new (blind-hunter) — fixed by orchestrator: AudioInit::step wording
  - `low` `patch` docs hid in-step WAV synthesis under "load" (blind-hunter) — fixed: clause added
  - `low` `patch` is_none+expect pair (blind-hunter) — fixed: get_or_insert_with
  - `false` `reject` time-to-power-on regression from 16 extra frame draws (blind-hunter) — measured opposite: init done at 8.53s new vs 14-15.2s old single frame (the environmental stall overlaps sliced frames instead of serializing)
  - `false` `reject` step() after Done restarts loading (blind-hunter, edge-case-hunter) — unreachable: audio_init is dropped at Done and the outer gate requires !audio_started
  - `low` `defer` automated frame-time assertion during init (blind-hunter) — story 8 records p50/p95/max per CAP-7; manual trace evidence accepted here

## Design Notes

Why not light the tube earlier by loading crt_on first: the power-on burst of redraws is exactly what starves the audio thread; the current design deliberately finishes all loads while the tube is dark (docs/armv6-build.md, Pi traps). Slicing keeps that safety — the loop is responsive during init, but the tube still lights only after the full pre-render. Reordering is a separate, riskier optimization.

One-load-per-frame (not a time budget) is the simplest correct slicing: every load is ~0.3-0.6s on the Pi, so a frame budget would degenerate to one load anyway, and a count is deterministic on both Mac and Pi.

## Verification

**Commands:**
- `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` -- expected: pass
- Pi boot trace: `MORSE_TRACE=1` log shows audio-init progress lines across frames; max frame gap during init well under the old 9.4s -- expected: responsive boot
- `python3 tools/e2e_practice_pi.py` -- expected: exit 0

## Auto Run Result

Status: done

**Summary:** Audio init is sliced: AudioInit::step loads one sound per frame (17 frames, 0.00-0.32s each on the Pi) instead of one ~9.4-15.2s frozen frame. Loop stays responsive during boot (bridge input, traces, draws). Wall-time scheduling and the pre-render guarantee unchanged; power-on still waits for full init + the 2.5s floor.

**Files changed:**
- `src/audio.rs` — AudioInit/AudioStep stepper replaces Audio::new; order guards (compile-time + debug_assert + shortcut comment)
- `src/main.rs` — per-frame step driving, init progress trace with total time, get_or_insert_with
- `tools/e2e_practice_pi.py` — waits for "audio init done" (the never-Done regression is now visible)
- `docs/armv6-build.md`, `AGENTS.md` — sliced-init description

**Measured (Pi 1B, MORSE_TRACE):** before — one init frame of 15.2s/14.2s (two A/B runs; historical 9.4s); after — 16 frames <=0.35s + one frame absorbing a pre-existing ~5-6.5s environmental stall (proven unrelated: reproduces with zero audio activity via an 8s-gated A/B; the old binary shows it as the 14-15s frame). Init completes ~8.5s after start — faster than the old path.

**Review:** 14 findings — 6 patched (1 medium), 2 false rejected with measurements, 2 deferred (frame-time automation → story 8; full sound-mapping test needs an audio context). Follow-up review: not recommended.

**Verification:** fmt/clippy/test green (34); Pi boot trace shows 17 loads across frames; e2e_practice_pi.py exit 0 twice (including a fresh run validating the new audio-init wait); load-failure path unchanged by inspection.

**Residual risks / follow-ups:** the environmental ~6s frame-boundary stall (X/GL present block, ~66% CPU in do_sys_poll) deserves its own investigation — it now dominates the boot's worst frame; the Pi binary at /tmp/morse-pi1 predates the trace-cosmetic review fixes (story 8 deploys the final build).

**Commit:** approved by user rhythm ("go"), committed with the story.

