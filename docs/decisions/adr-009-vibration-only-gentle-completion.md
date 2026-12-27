---
type: "Architecture Decision"
title: "ADR-009: Vibration-Only Baseline Gentle Completion with USAGE_ALARM"
description: "Deliver baseline Wake-Up Off completion solely via a finite 3-pulse USAGE_ALARM vibration waveform and a silent IMPORTANCE_HIGH heads-up channel (v3) without .setSilent(true), with zero audio chimes."
id: "ADR-009"
status: "accepted"
date: "2026-12-27"
supersedes: ""
superseded_by: ""
tags: [architecture, decision, rust, android, wakeup-alarm, focus]
generated: { by: "agent/thinker", at: "2026-12-27T23:44:00+08:00" }
verified: { by: "process:gate-1", at: "2026-12-27T15:51:53Z" }
---

# ADR-009: Vibration-Only Baseline Gentle Completion with `USAGE_ALARM`

## Context

Baseline focus completion (`Wake-Up: Off` / `Gentle`) relied on Android's default notification chime and buzz when notifications were enabled, and omitted `VibrationAttributes` in background broadcast paths. Users reading another foreground app (such as a browser or social feed) or keeping the device in Silent or standard Do Not Disturb mode routinely ignored or missed completion without wanting continuous loud Alarm-channel ringing. This decision replaces the earlier baseline completion audio-chime clause in `ADR-001` (`INV-04`) and the `unscreen_completion_channel_v2` / `playNotificationSound` fallback clause in `ADR-002` (Section 5), while leaving the broader 2-crate hexagonal and Dioxus Mobile runtime decisions of those ADRs intact.

## Decision

D1. **Finite 3-Pulse `USAGE_ALARM` Vibration Across Background and Foreground.**
Baseline `Gentle` completion dispatches an identical non-looping 3-pulse waveform (`[0, 350, 150, 350, 150, 500]` ms, repeat `-1`) via `VibratorManager` (API 31+) or `VIBRATOR_SERVICE` (API 30 fallback) with `VibrationAttributes.USAGE_ALARM` (API 33+) or `AudioAttributes.USAGE_ALARM` and `CONTENT_TYPE_SONIFICATION` (API 30–32) in both background completion broadcast handling and foreground framework-only JNI haptics. In the background receiver, vibration executes unconditionally before checking notification permission state.
Reason: `VibrationAttributes.USAGE_ALARM` prevents Android 13+ background broadcast vibration drops and bypasses Silent mode and standard Do Not Disturb without playing audio or waking the lock screen, and a distinct 3-pulse pattern stands out from ordinary chat pings.

D2. **Silent `IMPORTANCE_HIGH` Channel `v3` Without `.setSilent(true)` on Heads-Up Banner.**
Baseline completion notifications use `unscreen_completion_channel_v3` (`IMPORTANCE_HIGH`, `setSound(null, null)`, `enableVibration(false)`), created via a shared channel helper that deletes `"unscreen_completion_channel"` and `"unscreen_completion_channel_v2"` on API 26+. Background `Gentle` notifications use `NotificationCompat.Builder` without `.setSilent(true)` so SystemUI heads-up peeking remains active while channel silence suppresses chimes and double-vibration. The 300-second Wake-Up auto-silence fallback delegates channel creation to the same helper and retains `.setSilent(true)` for shade-only display.
Reason: Android notification channel sound and vibration settings are immutable after creation, requiring a `v3` channel ID for upgraded installs. Omitting `.setSilent(true)` avoids SystemUI `GROUP_ALERT_SUMMARY` / `GROUP_KEY_SILENT` suppression that hides `IMPORTANCE_HIGH` heads-up banners over other apps.

D3. **Vibration-Only Completion Port Contract.**
Baseline completion emits zero audio chimes in background or foreground. The platform port exposes haptic completion dispatch without a separate completion-sound contract, keeping continuous Alarm-channel audio strictly isolated to opted-in `Wake-Up: On` sessions.
Reason: Removing unused sound-playback contracts keeps the port surface aligned with actual runtime behavior and prevents accidental reintroduction of ignored notification chimes.

### Invariants

- **I1 (Unconditional Finite Tactile Alert):** Background `Gentle` completion triggers the finite 3-pulse `USAGE_ALARM` waveform regardless of notification permission, Silent mode, or standard Do Not Disturb, and never loops or wakes the lock screen.
- **I2 (Channel-Silenced Heads-Up Separation):** Every caller creates `unscreen_completion_channel_v3` through the shared helper (`setSound(null, null)`, `enableVibration(false)`); `Gentle` heads-up notifications omit `.setSilent(true)` while 300-second auto-silence fallback notifications retain `.setSilent(true)`.
- **I3 (Zero Gentle Audio & Air-Gapped Parity):** Zero completion chime playback occurs under `Gentle` completion; foreground haptics use framework-only JNI and zero network permissions are introduced.

## Consequences

- Users reliably feel and see completion over foreground apps in Silent or standard Do Not Disturb mode without loud Alarm-channel ringing.
- Upgraded installs migrate cleanly onto silent `unscreen_completion_channel_v3` once the completion channel helper executes.
- Accepted after Gate 2 (`VERIFIED`, 85/85 host tests, zero warnings, PR #19 `561da21`) and live Gate 3 verification on Android (`SH-M27` in-place release upgrade, `prove-lifecycle`, and confirmed natural `10m` completion feel).

## Trace

- Affected subsystems: Android completion alarm receiver, wake-up alarm service, Rust Android platform adapter, session coordinator, and platform services port.
- Requirements: [`wakeup-alarm.md`](../requirements/wakeup-alarm.md), [`unscreen.md`](../requirements/unscreen.md).
- Verification: [`qualification-gentle-vibration-completion.md`](../verification/qualification-gentle-vibration-completion.md).
