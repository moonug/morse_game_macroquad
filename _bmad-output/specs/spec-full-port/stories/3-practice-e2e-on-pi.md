---
title: 'Practice E2E on Pi with the telegraph key'
type: 'bugfix'
created: '2026-12-06'
status: 'done'
baseline_revision: 'c76e1fe'
review_loop_iteration: 0
followup_review_recommended: true
context: []
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** CAP-4 (Radio School: Koch, free, ear) is verified golden-only — a static screenshot of one mode. Worse, planning inspection found a real porting gap: practice prosign commands (HH clear, SK back, AS ether, BT next-mode, AR replay) are decoded by `controller.consume_key_command` into `Effect::KeyCommand`, but no code consumes that effect — in the Godot reference `Main.gd:_on_key_command` dispatches all five. On the Pi, practice is currently a trap: no key-only way to switch mode, replay, clear, or leave.

**Approach:** Port the missing dispatch (reference: `Main.gd` lines 3050-3068), then prove all three modes live on the Pi 1B with the real UDP key path: a committed driver script injects prosigns/letters and asserts state transitions, scoring, and ear-mode reveal from the MORSE_TRACE log.

## Boundaries & Constraints

**Always:**
- Dispatch semantics copy the reference exactly: back → leave_practice + MainMenu (practice) / abort path (elsewhere, already works); clear → clear_practice_input; ether → the existing ether toggle; next → toggle_practice_mode; replay → replay_practice_sound.
- The E2E driver runs the real path: game on the Pi under Xorg, datagrams to UDP 127.0.0.1:5005 (`DOWN` / `UP <seconds>`), assertions from `MORSE_TRACE=1` stderr — no test-only code paths in the game.
- The driver is committed (`tools/`) and re-runnable; Pi access via ssh $MORSE_PI_USER@$MORSE_PI_HOST (wifi) or .141 (ethernet).
- src changes require the ARMv6 rebuild + redeploy per docs/armv6-build.md before the Pi run.

**Never:**
- Never modify the Godot reference or `hardware/key_bridge.py`.
- Never add test-only hooks to the game binary; the driver observes only what a player produces (trace log, screenshots, save file).
- Never fix unrelated practice quirks found during the run beyond what blocks the three-mode scenario — record them instead.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Enter practice | key R on main menu | State::Practice, koch mode, deterministic first letter (controller seed 7) | trace shows the transition |
| Koch answer | key the shown letter via UDP | practice_completed increments, letter color green | wrong answer increments practice_errors |
| Mode cycle | key BT (-...-) | koch → free → ear → koch, trace shows mode changes | dead prosign = the bug this story fixes |
| Ear reveal | in ear mode, key the sounded letter | reveal per reference (practice_revealed), result counted | unrevealed state must not leak the letter in trace assertions |
| Leave | key SK (...-.) | State::MainMenu | ESC path unchanged (keyboard) |
| Replay/clear | key AR (.-.-.) / HH (....) | replay effect (ear) / input cleared | — |

</intent-contract>

## Code Map

- `src/controller.rs:757-778` -- `consume_key_command`: decodes HH/SK/AS/BT/AR prosigns into `Effect::KeyCommand`; practice branch gated on `practice: bool`
- `src/controller.rs:10-13` -- `enum Effect::KeyCommand(String)` — currently consumed only by audio (no-op arm, audio.rs:511)
- `src/main.rs` -- the missing dispatcher: effects flow via `effect_queue`/`apply_effects` (line 1224); ether toggle and menu command handling at `on_key_command` (line 1061); practice keyboard handlers (ESC 913, Tab 928, Enter 893, C 942) show the exact controller calls to reuse
- `../morse_game_godot_github/scripts/Main.gd:3050-3068` -- reference dispatch (`_on_key_command` back/clear/ether/next/replay), READ-ONLY
- `src/main.rs:226-237` -- `--screen practice` deterministic setup (koch, letter K, level 2); `GameController::new(7)` makes practice letters deterministic
- `docs/armv6-build.md` -- ARMv6 build command, MORSE_TRACE, UDP injection contract, Pi traps
- Pi state: game binary `/tmp/morse-pi1` (stale after this fix — redeploy), bridge `python3 key_bridge.py` running (setsid), inject helpers in Pi `/tmp/inject_start_pi.py`
- `tools/` -- where the driver lands; existing scripts are bash/gd, a python driver matches the Pi-side inject helpers

## Tasks & Acceptance

**Execution:**
- `src/main.rs` -- dispatch practice `Effect::KeyCommand` commands where practice effects are produced (back/clear/ether/next/replay per the reference mapping, reusing the existing controller calls from the keyboard handlers) -- closes the dead-prosign gap
- `target/arm-unknown-linux-gnueabihf/release/morse-pi1` -- rebuild with the documented ARMv6 command and redeploy to the Pi -- the E2E must run the fixed binary
- `tools/e2e_practice_pi.py` -- new driver: ssh checks (bridge, Xorg), start game with MORSE_TRACE=1, inject morse via UDP 5005 (reuse the timing approach of /tmp/inject_start_pi.py), run the three-mode scenario from the I/O matrix, parse trace for assertions, exit non-zero on failure, save trace+screenshot artifacts -- the repeatable E2E
- run the driver against the Pi, fix blocking bugs it exposes (bounded: dispatch/timing issues in the practice path; anything larger is recorded, not fixed) -- the actual E2E verification
- `docs/armv6-build.md` -- one line documenting the driver next to the debugging notes -- discoverability

**Acceptance Criteria:**
- Given the fixed binary, when BT is keyed in practice, then the trace shows the mode cycling koch → free → ear, and SK returns to the main menu.
- Given koch mode on the Pi, when the shown letter is keyed correctly via UDP, then the trace/state shows practice_completed incrementing; a deliberately wrong letter increments practice_errors.
- Given ear mode, when a letter is keyed, then the reveal behavior matches the reference (letter revealed after the answer, result counted).
- Given `tools/e2e_practice_pi.py`, when run against the Pi, then it exits 0 with all assertions passing and leaves trace+screenshot artifacts; when the game is not running, it fails with a clear error, not a hang.
- Given the fix, when `cargo test` runs, then all existing tests still pass (no behavior change outside practice dispatch).

## Spec Change Log

## Review Triage Log

### 2026-12-06 — Review pass
- verdicts: 19 findings — high 0, medium 3, low 14, false 0, maybe-false 0 (grouped by root cause; duplicates kept as rows; intent-alignment contributed descriptive rows counted under its divergences)
- findings:
  - `medium` `patch` Playing-state HH clear dropped though clear_current_input exists; comment conflated it with back's abort flag (blind-hunter, edge-case-hunter, intent-alignment) — fixed: clear routes to clear_current_input outside practice; comment now scopes the gap to back/abort_by_morse
  - `medium` `patch` ether desync: ear_mute hardcoded ether_before_ear=true; AS→ear→leave restored hiss while ether_on=false (blind-hunter, edge-case-hunter) — fixed: controller.sync_ether tracks the live toggle; regression unit test + E2E desync sequence (trace shows ether set false restored on SK)
  - `medium` `patch` dispatch unreachable from cargo test in binary main.rs (verification-gap) — fixed: dispatch_practice_command extracted to controller.rs with 6 unit tests (9/9 controller tests green)
  - `low` `patch` trace_practice dedup survived state changes, suppressing first line on re-entry (blind-hunter, edge-case-hunter) — fixed: reset off Practice
  - `low` `patch` trace comment falsely claimed cache-key mirror (blind-hunter) — fixed: documented as the E2E assertion surface
  - `low` `patch` ether effect untraced/unasserted (blind-hunter) — fixed: trace lines in toggle_ether and SetEther apply; driver asserts off + desync restore
  - `low` `patch` driver robustness: scp without timeout, raw tracebacks, orphaned remote tail -F, no log artifact on failure, select/readline footgun (blind-hunter x2, edge-case-hunter x4) — fixed: run() wrapper, timeouts, pkill in stop(), failure-time log fetch, unbuffered pipe
  - `low` `patch` screenshot artifact was a fresh boot, not the tested session (blind-hunter) — fixed: renamed practice-boot.png, docstring states what it is
  - `low` `patch` AGENTS.md bullet inside the managed bmad:context block (blind-hunter) — fixed: moved below the end marker
  - `low` `defer` Playing-state ether arm has no automated check (verification-gap) — the E2E never enters Playing; the arm is one line sharing toggle_ether with the tested menu path
  - `low` `defer` back prosign in Playing still dropped (edge-case-hunter, intent-alignment) — blocked on the missing abort_by_morse flag; recorded in the code comment; a Playing-abort story owns it
  - `low` `defer` free mode only transition-asserted; koch level progression unplayed (intent-alignment) — widening the scenario is Pi-time-expensive; recorded for the acceptance story 8

## Design Notes

The bug class is "effect produced, never consumed" — the port has a single consumer (audio) for an effect enum that the reference dispatches on the game side. The minimal fix keeps the controller unchanged (its prosign decoding is correct and unit-adjacent) and adds the game-side dispatch in main.rs next to the other practice input handlers, mirroring `_on_key_command` case-for-case.

E2E assertion surface: MORSE_TRACE already logs state changes and decoded key commands; if a needed field (practice_completed/mode) is not traced, extend the existing trace line for Practice (main.rs:1255 formats the cache key with exactly those fields — the trace extension mirrors it) rather than inventing a new channel.

## Verification

**Commands:**
- `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` -- expected: pass after the dispatch fix
- `python3 tools/e2e_practice_pi.py` -- expected: exit 0, all scenario assertions pass on the Pi
- `tools/compare_golden.sh golden/reference/practice-1024x768.png golden/actual/practice-1024x768.png golden/diff/practice-1024x768.png` (after re-capturing actual) -- expected: exit 0, the dispatch fix must not alter the static practice screen

## Auto Run Result

Status: done

**Summary:** CAP-4 verified live on the Pi 1B. The planning-time discovery — practice prosign commands decoded but never dispatched — is fixed as a faithful port of Main.gd _on_keyed_game_command (back/clear/ether/next/replay), with the mapping extracted into the controller and unit-tested. A committed driver (tools/e2e_practice_pi.py) plays all three Radio School modes over the real UDP key path and asserts progression, scoring, ear reveal, and ether save/restore from the trace.

**Files changed:**
- `src/main.rs` — on_game_command dispatch, toggle_ether extraction, practice/ether trace lines, Playing clear routing
- `src/controller.rs` — dispatch_practice_command, sync_ether (ear_mute hardcode removed), 6 new unit tests
- `tools/e2e_practice_pi.py` — new committed Pi E2E driver (preflight, injection, assertions, artifacts, clean failure modes)
- `docs/armv6-build.md`, `AGENTS.md` — driver documentation (AGENTS.md entry outside the managed block)

**Review:** 19 findings — 9 patched (3 medium: clear routing, ether desync, test reachability), 3 deferred (Playing ether check, back/abort_by_morse, wider mode coverage), 0 false. Deploy hiccup: Pi wifi reset large transfers and the Pi rebooted once mid-story; rsync resume loop + service restarts recovered.

**Follow-up review:** recommended — the Playing-state clear route added in the patch round is exercised by no automated check (the E2E never enters Playing; the extracted unit tests cover practice arms only). Risk named: a typo'd arm there regresses silently until someone keys HH mid-game.

**Verification:** cargo fmt/clippy/test green (34 tests, +6 new); practice golden re-captured, compare exit 0 (dispatch changed no pixels); E2E on the Pi exit 0 twice, final run asserts the full desync sequence (trace: ether off → set false in ear → set false restored on SK); driver failure modes checked (unreachable host → clean FAIL, exit 1).

**Residual risks:** E2E waits are wall-clock generous (60-120s) but a heavily loaded Pi can still flake them; the driver injects downstream of the key bridge, so GPIO/physical key stay outside the tested surface (by design — the bridge protocol is the contract).

**Commit:** pending user approval.

