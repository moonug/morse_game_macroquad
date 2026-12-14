---
title: 'Final Pi acceptance session'
type: 'feature'
created: '2026-12-07'
status: 'in-progress'
baseline_revision: '5413f43'
review_loop_iteration: 0
followup_review_recommended: false
context: []
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** CAP-7's success signal is unproven: nobody has played the port on the real telegraph key through the kiosk autostart. All verification so far is scripted UDP injection and agent eyeball.

**Approach:** Prepare the kiosk at HEAD (deploy, cold-state sanity), instrument the session for frame-time percentiles and RSS, then the USER plays a five-minute session on the real key; afterwards the metrics are extracted into session notes and judged against responsiveness expectations.

## Boundaries & Constraints

**Always:**
- The kiosk path is the subject: game reached via power-on autostart, not a manual dev run.
- Metrics method follows \`docs/armv6-build.md\` (MORSE_TRACE timing lines; RSS read during play).
- Session notes record: date, HEAD commit, mode coverage the user actually exercised, frame p50/p95/max, RSS before/after, and any observable glitches (visual, audio, input).
- The Pi is left healthy afterwards: kiosk running, bridge + Xorg up.

**Never:**
- Never fake the key input — the session is the user's hands on the real key; scripted injection stays in the e2e tools, not here.
- Never optimize or patch the game during the acceptance session; findings go into the notes as defects to triage after.
- Never widen scope to the deferred ledger (egg goldens, abort_by_morse, koch coverage) — those are separate decisions after acceptance.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Prep | HEAD build deployed via deploy_pi.sh, kiosk active | menu through the tube, bridge answering | deploy/verify failure → fix before inviting the user |
| Session | user keys for ~5 min across modes | game stays responsive throughout; trace lines accumulate | observable defect → note it, keep playing, triage after |
| Metrics extraction | trace + RSS samples | p50/p95/max per frame kind, RSS delta, in session notes | gaps in trace → record coverage honestly |
| Post-session | kiosk state | all services active, game at menu | anything down → restore before closing |

</intent-contract>

## Code Map

- \`docs/armv6-build.md\` -- metrics method: MORSE_TRACE timing lines (\`playing dynamic took\`, \`egg frame took\`), frame-cost table; RSS source: /proc/<pid>/status VmHWM/VmRSS on the Pi
- \`tools/deploy_pi.sh\` -- deploy at HEAD; \`tools/profile_egg_pi.py\` / \`tools/playing_sanity_pi.py\` -- reference parsers for the trace percentiles
- \`pi/morse-game.service\` -- game runs with MORSE_TRACE=1 into the journal; journalctl is the trace source for the kiosk session
- New: \`docs/acceptance-session-2026-12.md\` (or target/e2e-acceptance/ artifact + notes) -- session notes
- Read-only: Godot checkouts, \`hardware/key_bridge.py\`

## Tasks & Acceptance

**Execution:**
- deploy HEAD via \`tools/deploy_pi.sh\`; sanity: services active, menu through the tube, bridge answering a UDP probe -- prep
- instrumentation check: confirm the journal shows MORSE_TRACE frame lines on the kiosk instance and \`vmhwm\` is readable; define the extraction commands (journalctl -u morse-game + parser one-liner) -- prep
- user session: ~5 minutes on the real key, mode variety encouraged (menu, practice/koch, playing, stamp/signature, egg if found); agent watches journal live for stalls; RSS sampled mid-session -- the session
- extract p50/p95/max per frame kind from the session window, RSS before/after, write \`docs/acceptance-session-2026-12.md\` -- the notes
- Pi left healthy: kiosk active at menu -- cleanup

**Acceptance Criteria:**
- Given the deployed kiosk and a played session, when the notes are written, then they contain: HEAD commit, modes exercised, frame p50/p95/max per frame kind from the real session, RSS before/after, and a defects list (possibly empty).
- Given the session, when judged, then the game stayed responsive throughout — no multi-second stalls attributable to the game (the done checkpoint judges the numbers against expectations).
- Given post-session state, when checked, then all kiosk services are active and the game sits at the menu.

## Spec Change Log

## Review Triage Log

## Design Notes

The user is part of the test rig here: no scripted input. The agent's job is prep, live monitoring, honest extraction, and notes. Frame-line kinds expected in a mixed session: cache redraws (static screens), playing dynamic, practice key handling; the egg only if the user finds the trigger — its numbers already exist from story 6b.

Responsive threshold guidance (for the done checkpoint, not a hard gate): pre-6b the concern was ~100ms egg frames; post-6b dynamic frames are single-digit ms CPU. The session p95 tells whether reality agrees.

## Verification

**Commands:**
- prep: \`tools/deploy_pi.sh\` + service/UDP/xwd sanity -- expected: exit 0, services active
- extraction: journalctl window + parser -- expected: percentile table in the notes
- post: \`systemctl is-active morse-xorg morse-bridge morse-game\` -- expected: active active active
