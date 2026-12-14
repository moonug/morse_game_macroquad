---
title: 'Kiosk autostart on the Pi'
type: 'feature'
created: '2026-12-07'
status: 'done'
baseline_revision: 'b2ea2db'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** CAP-7's intent is a kiosk that runs from power-on with no SSH. Today: after a reboot the game does not start at all (Xorg was inactive until story 6b started it manually, the binary lives in /tmp — wiped on reboot — and the key bridge needed a manual setsid restart).

**Approach:** Two systemd user-level units on the Pi — one for the key bridge, one for the game — enabled to start at boot in the right order (bridge, Xorg, game), with the binary moved to a persistent location and automatic restart on crash; the manual /tmp flow stays for development.

## Boundaries & Constraints

**Always:**
- The game binary lives persistently at `/home/moonug/morse-pi1/morse-pi1` (tmpfs-safe); the unit runs with `DISPLAY=:0`, after `morse-xorg.service` and the bridge.
- Both units `Restart=on-failure` (the bridge `RestartSec` small; the game gets a few seconds to avoid a crash loop).
- The deliverables are committed in the repo (unit files + an install/deploy helper), so the Pi config is reconstructable from git.
- Verified by a real Pi reboot: all services active, game visible on screen (xwd grab of the menu through the tube), key bridge answering.

**Never:**
- Never disable or replace `morse-xorg.service` — the game units depend on it.
- Never change the game's behavior (no kiosk flags needed; the game is already kiosk-shaped).
- Never make the units depend on network/SSH — power-on must suffice.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Power-on | Pi boots | bridge + xorg + game come up without SSH | units Restart=on-failure; game waits for X (systemd After/Requires) |
| Game crash | game segfaults | systemd restarts the game within seconds; bridge unaffected | crash loop bounded by RestartSec |
| Reboot with stale /tmp binary | /tmp wiped | unit runs the persistent binary path — unaffected | — |
| Deploy update | new ARMv6 build | helper script copies to the persistent path and restarts only the game unit | keeps bridge+Xorg untouched |
| Manual dev run | developer runs /tmp/morse-pi1 manually | still works; systemd unit may also run a second instance — documented, not prevented | — |

</intent-contract>

## Code Map

- Pi state: `morse-xorg.service` (systemd, enabled; was inactive after the 2026-12-07 reboot), bridge `~/morse-pi1/key_bridge.py` (runs as user moonug, UDP 5005/5006), game binary `/tmp/morse-pi1` (tmpfs — wiped on reboot), X at 1920x1080 DISPLAY=:0
- `docs/armv6-build.md` -- deploy/build section to extend with the persistent path + service flow
- `tools/e2e_practice_pi.py` / `tools/e2e_crt_pi.py` -- verification vehicles (preflight patterns, xwd grab)
- New: `pi/morse-bridge.service`, `pi/morse-game.service` (systemd unit files), `tools/deploy_pi.sh` (build-side deploy helper) — committed
- Read-only: `hardware/key_bridge.py`, Godot checkouts

## Tasks & Acceptance

**Execution:**
- `pi/morse-bridge.service` + `pi/morse-game.service` -- systemd user units (bridge: python3 key_bridge.py from ~/morse-pi1; game: the persistent binary, DISPLAY=:0, After/Requires the bridge and morse-xorg.service, Restart=on-failure) -- the kiosk
- `tools/deploy_pi.sh` -- copies the built ARMv6 binary to $MORSE_PI_USER@$MORSE_PI_HOST:/home/moonug/morse-pi1/morse-pi1 and restarts only morse-game.service (ssh + rsync --partial for flaky wifi) -- the update flow
- Pi: install both units (systemctl --user or system, matching how morse-xorg runs — determined on the Pi), enable them, copy the current binary to the persistent path -- installation
- Pi reboot test: reboot, no SSH intervention, then verify from the Mac: bridge pid + UDP 5005, game pid, xwd grab shows the menu through the tube -- the proof
- `docs/armv6-build.md` -- deploy section: persistent path, deploy script, service management, /tmp flow marked dev-only -- docs stay true

**Acceptance Criteria:**
- Given a Pi reboot with no SSH session, when the boot completes, then bridge, Xorg, and game are all active and an xwd grab shows the main menu through the CRT tube.
- Given a killed game process, when systemd notices, then the game restarts within ~10s (bridge and Xorg unaffected).
- Given `tools/deploy_pi.sh`, when run after an ARMv6 build, then the new binary lands at the persistent path, only morse-game.service restarts, and the e2e practice driver passes against it.
- Given the committed unit files and docs, when a fresh Pi is provisioned, then the commands in docs reproduce the kiosk without improvisation.
- Given `cargo test` + clippy + fmt, when run, then they pass unchanged.

## Spec Change Log

## Review Triage Log

### 2026-12-07 — Review pass
- verdicts: 20 findings — high 0, medium 4, low 15, false 0, maybe-false 0, note 1
- findings:
  - \`medium\` \`patch\` morse-xorg.service existed only on the Pi — the repo could not reconstruct the kiosk it claims (game unit Requires it) (intent-alignment, blind-hunter) — fixed: live unit fetched via systemctl cat, committed as pi/morse-xorg.service, install snippet covers it
  - \`medium\` \`patch\` deploy_pi.sh false-failed on successful deploys (is-active one-shot during the legitimate multi-minute activating phase, set -eu) and could not detect a no-op restart (blind-hunter, edge-case-hunter) — fixed: 120s active-poll + MainPID before/after verification (live: 1104 -> 1393)
  - \`medium\` \`patch\` e2e_crt_pi.py left on the wiped /tmp path with no kiosk stop — dead on the deployed Pi or racing the kiosk for UDP 5005 (verification-gap) — fixed: persistent path + stop/assert/restore pattern
  - \`medium\` \`patch\` kiosk-race guards in e2e_practice_pi.py: stop not asserted, cleanup unconditionally started the unit, pkill/start race on UDP 5005 (blind-hunter x2, edge-case-hunter x2) — fixed: fail-if-still-active, restore-prior-state-only, pgrep wait before start
  - \`low\` \`patch\` nothing deployed key_bridge.py or created ~/morse-pi1 (blind-hunter) — fixed: deploy_pi.sh ships both, mkdir -p + temp/mv
  - \`low\` \`patch\` unit timeout margins: bridge implicit 90s, game 300s on the documented ~4min boot; StartLimitBurst 5/10s default would leave a crash-streaked unit failed forever (blind-hunter, verification-gap, edge-case-hunter x2) — fixed: bridge 300s, game 600s, StartLimitIntervalSec=0
  - \`low\` \`patch\` docs/AGENTS drift: /tmp path stale, .114 vs .141 unresolved (verification-gap, blind-hunter x2) — fixed by implementer (docs) and orchestrator (AGENTS.md)
  - \`low\` \`note\` pyc regeneration committed alongside sources per the repo's existing (questionable) tracked-pycache convention — left as-is; untracking pycache is a separate hygiene decision

## Design Notes

systemd user vs system: morse-xorg.service is already enabled system-wide; the game needs DISPLAY=:0 which the xorg unit provides. Whether the new units are `system` units (root, simplest ordering with morse-xorg) or `--user` lingering units is decided on the Pi by matching morse-xorg's model; the spec does not prescribe it. The units must not wait for network-online.

The game unit intentionally has no kiosk flags — Ctrl+Alt+Q quit stays available at the console, and the Restart policy handles accidental exits; a kiosk that refuses to die is worse than one that restarts.

## Verification

**Commands:**
- Pi reboot test -- expected: services active, xwd grab = menu through tube
- `tools/deploy_pi.sh` + `python3 tools/e2e_practice_pi.py` -- expected: exit 0 against the deployed persistent binary
- `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` -- expected: pass (guard)
## Auto Run Result

Status: done

**Summary:** Kiosk autostart delivered and hardened. Root causes fixed as root causes: Xorg boot races (two drop-ins + ExecStartPre readiness probes), /tmp binary wipe (persistent path + temp/mv deploy), bridge manual restart (dedicated unit with gpiochip0 access poll). Verified over 7 reboots — final cold boot: all three services active, 0 restarts, menu through the CRT tube on xwd grab, kill -9 restart in 8s, deploy + practice E2E PASS. Review added reconstructability (morse-xorg.service committed), deploy robustness (active-poll + MainPID check), and kiosk-race guards in both e2e drivers.

**Files changed:** pi/morse-bridge.service, pi/morse-game.service, pi/morse-xorg.service (committed copy), pi/morse-xorg-wait-for-drm.conf, pi/xorg-kiosk.conf, tools/deploy_pi.sh, tools/e2e_practice_pi.py, tools/e2e_crt_pi.py, docs/armv6-build.md, AGENTS.md.

**Review:** 20 findings — 4 medium + 15 low patched in eed2a5d, 0 rejected. Checks: bash -n, py_compile x2, systemd-analyze verify x3 on the Pi, deploy_pi.sh live run (MainPID changed), practice E2E PASS with kiosk restored.

**Residual risks:** ~4 min to menu on a cold Pi 1B (sound card registration + X GLX init — inherent, documented); GLX-log probe depends on /var/log/Xorg.0.log staying world-readable (bounded 600s timeout failure otherwise); e2e_crt full-scenario run is load-flaky (pre-existing).

**Verification (orchestrator):** services active, NRestarts=0 (independent Mac-side check post-commit); git tree clean except this story file + AGENTS.md kiosk section (committed with the story).

**Commit:** d0ff1ee (implementation) + eed2a5d (review fixups) by implementer; AGENTS.md + story file committed by orchestrator.
