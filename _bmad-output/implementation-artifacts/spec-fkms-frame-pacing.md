---
title: 'Avoid rejected FKMS flips and redundant frame waits'
type: 'bugfix'
created: '2026-12-12'
status: 'done'
route: 'oneshot'
review_loop_iteration: 0
context: []
---

<frozen-after-approval reason="human-owned intent — do not modify unless human renegotiates">

## Intent

**Problem:** Pi 1B reports 445 rejected async flips per 30 seconds. Presentation and extra waiting delay key handling.

**Approach:** Compare swap intervals and whole-frame pacing in the guarded HDMI runs. Keep the smallest measured fix in `src/main.rs` without changing the CRT or installing a new kiosk binary.

</frozen-after-approval>

## Implementation Notes

- Baseline commit: `33cdd289b0c00b3da81136d1c1f8f01b350e752d`. The installed build logged 445 FKMS rejects in 30 seconds.
- `target/hdmi-dec12/fkms/report.log`: on interactive seeded Practice, interval 0 produced 357 errors at 1080p and 641 at 720p. Interval 1 produced zero errors across four runs. Frame p95 improved from 71.14 to 66.85 ms at 1080p and from 39.99 to 33.85 ms at 720p.
- Moving the sleep after presentation yielded 66.95 and 33.83 ms in short runs. The five-minute runs below determined the final pacing order.
- Host tests passed (39 library, 5 binary). ARM1176 release built. No host test substitutes for counting actual DRM rejections during the guarded run.
- Five-minute HDMI 720p CRT School runs (`target/hdmi-dec12/fkms-live` and `fkms-cycle`): with sync, moving the wait after presentation reduced frame p95 from 49.83 to 34.54 ms and UP dispatch p95 from 39.93 to 33.57 ms. UDP duration skew p95 rose from 3.34 to 4.60 ms. Both frame and skew targets remain unmet. Final diagnostic run: 16/16 letters, 41 presses, one frame over 100 ms (166.75 ms), no gaps over two seconds, six modes passed, 350/350 releases, zero XRUNs and FKMS rejects.
- Final ARMv6 release `fb8d6201` ran for 65 seconds at 1080p with zero FKMS rejects. Menu p50/p95 52.5/74.6 ms, maximum 6171.1 ms including initialization. Original kiosk restored at 1080p (`target/hdmi-dec12/fkms-final/report.log`).

## Review Triage Log

- Fixed: account for the entire frame including swap before sleeping, based on the long runs.
- Fixed: limit synchronized swaps to fullscreen interactive 32-bit ARM Linux; windowed development and capture retain interval zero.
- Verified: kernel rejection counts and gameplay timing measured on Pi, not inferred from requested interval.
