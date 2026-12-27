---
type: "Requirements"
title: "Unscreen Per-Session Wake-Up Alarm Requirements"
description: "Prescriptive behavioral rules (W1-W9) and acceptance scenarios for Unscreen's per-session wake-up alarm toggle, continuous alarm-channel alerting, lock-screen dismissal, and 7h sleep preset."
status: "accepted"
date: "2026-12-01"
tags: [requirements, bdd, wakeup-alarm, android, focus]
generated: { by: "agent/thinker", at: "2026-12-01T03:38:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-01T04:16:00+08:00" }
---

# Unscreen Per-Session Wake-Up Alarm — BDD Requirements

Confirmed Intent: [Wake-Up Alarm Intent](../intent/wakeup-alarm.md)  
Architecture Blueprint: [Wake-Up Alarm Architecture](../architecture/wakeup-alarm.md)  
Baseline Focus Requirements: [Unscreen Focus App Requirements](unscreen.md)

## Terms

- **Wake-Up Alarm**: An optional per-session alert mode (`wake_up_alarm = true`) that upgrades countdown completion from a finite vibration-only cue to continuous Alarm-channel ringing, repeating vibration, and lock-screen wake with a single `Stop` action until dismissed or auto-silenced.
- **Wake-Up Toggle**: The single tap-to-toggle text-only button near the countdown on `ActiveSessionView` displaying `Wake-Up: Off` or `Wake-Up: On`.
- **Gentle Completion**: Unscreen's baseline completion cue (`wake_up_alarm = false`): a distinct, finite, non-looping 3-pulse vibration delivered under Android's alarm vibration usage (bypassing Silent mode and standard Do Not Disturb, with zero audio chime), paired with a silent high-priority heads-up completion notification when backgrounded, without continuous ringing or waking the lock screen.
- **Alarm Dismissal Surface**: The pure OLED-black (`#000000`), text-only screen shown over the lock screen (when the device is locked or screen-off) or via the ongoing alarm notification / foreground UI, exposing only session completion status and a single `Stop` button (no snooze).
- **Active Session Snapshot**: The atomically persisted `active_session.json` state written via `JsonStore` so an active session's countdown target and `wake_up_alarm` flag survive process death and device resumption.

---

## User Journey (Feature Map)

```text
[Goal: Reliably wake up when an active focus countdown reaches zero]
  │
  ├── 1. Start Session (Default Off) ──► 2. Toggle Wake-Up During Focus ──► 3. Countdown Reaches Zero ──► 4. Stop / Auto-Silence Alarm ──► 5. Reconcile & Complete
        │                                    │                                  │                             │                                │
      (Always starts Off;                  (Tap near countdown:               (Off: Gentle Completion)      (Tap Stop on lock screen,      (Append 1 Completed log;
       no toggle on Idle                    On/Off persists to                 (On: Continuous Alarm         notification, or foreground;   clear active snapshot;
       PresetPickerView)                    snapshot + OS alarm;                channel + vibration +        or auto-silence at 300s;       show CompletionView;
                                            atomic rollback on error)           lock-screen wake)            Abandon cancels alarm)         no duplicate alerting)
```

- **Step 1 — Start Session (Default Off)**: User taps any preset (`10m`–`120m`, `7h`) on `PresetPickerView`. No wake-up toggle is shown on `PresetPickerView`, and the session begins with `wake_up_alarm = false`.
- **Step 2 — Toggle Wake-Up During Focus**: On `ActiveSessionView`, user taps `Wake-Up: Off` near the countdown to switch to `Wake-Up: On` (or taps again to switch back to `Wake-Up: Off`) at any time while remaining time is greater than zero. The OS exact alarm and `active_session.json` are updated atomically.
- **Step 3 — Countdown Reaches Zero**:
  - When `wake_up_alarm = false`: triggers `Gentle Completion` only.
  - When `wake_up_alarm = true`: loops Android's default Alarm ringtone on the Alarm audio channel (audible even in Silent/Vibrate) with repeating vibration, wakes the screen over the lock screen to show the `Alarm Dismissal Surface`, and posts an ongoing high-priority alarm notification with a `Stop` action.
- **Step 4 — Stop / Auto-Silence Alarm**: User taps `Stop` (on the lock-screen surface, notification action, or foreground UI) to immediately silence audio/vibration, clear the ongoing alarm notification, and release wake locks. If unacknowledged for 300 seconds (5 minutes), audio and vibration stop automatically while retaining a completion notification. Abandoning an active session cancels the scheduled OS alarm.
- **Step 5 — Reconcile & Complete**: On launch or foreground resume after `target_end_epoch_secs`, the app reconciles once from the active session snapshot (appending one `Completed` record, clearing the snapshot, and showing `CompletionView` without replaying completion vibration or alarms).

---

## Normative Rules

### W1. Per-Session Opt-In Default (Always Off on Start)

Every newly started focus session must initialize with `wake_up_alarm = false`, regardless of whether any prior session enabled the Wake-Up Alarm. While no session is active, `PresetPickerView` must not display a wake-up toggle.

- Example: Given a prior 20-minute session had `wake_up_alarm = true` and completed or was abandoned, when the user returns to `PresetPickerView`, no wake-up toggle is rendered; when the user starts a new 10-minute session, `active_session.wake_up_alarm` initializes to `false` and `ActiveSessionView` displays `Wake-Up: Off`.

### W2. Active-Session Wake-Up Toggle Near Countdown (Pure Text-Only OLED)

While a focus session is active, `ActiveSessionView` must display a single tap-to-toggle text-only button near the `MM:SS` countdown on pure OLED black (`#000000`) with zero icons, images, or notification badges, clearly indicating its current state (`Wake-Up: Off` or `Wake-Up: On`). Tapping the button must toggle `wake_up_alarm` between `false` and `true` at any point while `remaining_secs > 0`.

- Example: Given an active 20-minute session on `ActiveSessionView` displaying `20:00` and `Wake-Up: Off`, tapping `Wake-Up: Off` changes the button label to `Wake-Up: On` on `#000000` with zero `<img>` or icon elements; tapping `Wake-Up: On` again with `19:45` remaining restores the label to `Wake-Up: Off`.

### W3. Durable Per-Session Persistence & Atomic Alarm Rollback

Toggling `wake_up_alarm` on an active session must update the scheduled OS exact alarm and atomically persist the updated `FocusSession` snapshot to `active_session.json` so `wake_up_alarm` survives screen-off, `onPause`, launcher navigation (`Home`, `Back`, `All Apps`, launching a `Work` or `Occasional` app), process death, and session restoration during that session. If rescheduling the OS alarm or persisting `active_session.json` fails, the toggle must fail closed and roll back both the OS alarm and in-memory `wake_up_alarm` state to the previous value. Deserializing a legacy `active_session.json` snapshot that omits `wake_up_alarm` must default `wake_up_alarm` to `false`.

- Example 1 (Durability): Given an active 20-minute session where `wake_up_alarm` was toggled to `true`, when the user launches a `Work` app, turns off the screen, or the app process is killed and relaunched before `target_end_epoch_secs`, `restore_on_launch` restores `active_session.wake_up_alarm == true`, keeps `Wake-Up: On`, and preserves the wake-up exact alarm.
- Example 2 (Fail-closed rollback): Given `wake_up_alarm == false` and `JsonStore` snapshot persistence returns an I/O error during a toggle attempt, the coordinator rolls back the OS exact alarm to `wake_up_alarm == false`, returns an error, and keeps in-memory `active_session.wake_up_alarm == false`.
- Example 3 (Legacy migration): Given an `active_session.json` file serialized without a `wake_up_alarm` field, deserializing it yields `FocusSession.wake_up_alarm == false`.

### W4. Disabled State Delivers Vibration-Only Gentle Completion (No Chime)

Reaching countdown zero with `wake_up_alarm = false` must trigger a distinct, finite, non-looping 3-pulse vibration (`350ms` vibrate, `150ms` pause, `350ms` vibrate, `150ms` pause, `500ms` vibrate) under alarm vibration usage so completion is reliably felt while another app is foregrounded, while the device is locked, in Silent mode, or under standard Do Not Disturb. It must not play any notification chime or completion audio in either background or foreground. When backgrounded and notifications are enabled, it must post a silent high-priority heads-up completion notification alongside the explicit vibration; when notifications are disabled, it must still trigger the explicit finite vibration without posting a notification. It must not start continuous Alarm-channel ringing, repeating vibration, or lock-screen wake.

- Example 1 (Background over another app / Silent or DND): Given an active 10-minute session with `wake_up_alarm = false` while the user reads another app (e.g., a browser) with the device in Silent mode or standard Do Not Disturb, when the countdown reaches `00:00`, the device delivers the finite 3-pulse alarm-usage vibration and posts a silent high-priority heads-up completion notification, plays zero audio chime, and does not wake the lock screen or loop Alarm audio.
- Example 2 (Background with notifications disabled): Given an active 10-minute session with `wake_up_alarm = false` and notifications disabled, when the countdown reaches `00:00`, the device still delivers the finite 3-pulse alarm-usage vibration, plays zero audio chime, and posts no notification.
- Example 3 (Foreground completion & stale resume): Given Unscreen is foregrounded on `ActiveSessionView` with `wake_up_alarm = false`, when the countdown reaches `00:00` (within 2 seconds of target end), the device delivers the finite 3-pulse alarm-usage vibration with zero audio chime and transitions to `CompletionView`; if resumed more than 2 seconds past target end, vibration is suppressed.

### W5. Continuous Alarm-Channel Wake-Up Over Lock Screen When Enabled

Reaching countdown zero with `wake_up_alarm = true` must loop Android's default Alarm ringtone on Android's Alarm audio channel (playing audibly at Alarm volume even when the phone ringer is in Silent or Vibrate mode) together with continuous repeating vibration, and must wake the screen over the lock screen to display a pure OLED-black (`#000000`), text-only `Alarm Dismissal Surface` containing only completion status and a single `Stop` button (and must not offer snooze). An ongoing high-priority alarm notification with a `Stop` action must also be posted as a fallback when another app is foregrounded or OS policy restricts full-screen launch.

- Example: Given a 20-minute nap session with `wake_up_alarm = true` and the phone locked in Vibrate mode, when `target_end_epoch_secs` is reached, Android's exact alarm wakes the device, loops the default Alarm ringtone on `STREAM_ALARM` with continuous vibration, and shows an OLED-black text-only dismissal screen over the lock screen with a single `Stop` button and no `Snooze` button, alongside an ongoing high-priority alarm notification with a `Stop` action.

### W6. Immediate Dismissal, Auto-Silence Safety Cap & Abandon Cancellation

Activating `Stop` from the lock-screen `Alarm Dismissal Surface`, the alarm notification `Stop` action, or foreground UI must immediately stop looping Alarm audio and repeating vibration, cancel the ongoing alarm notification, and release wake locks. If unacknowledged, continuous Alarm audio and vibration must automatically silence after 300 seconds (5 minutes) while leaving a completion notification visible. Abandoning an active session with `wake_up_alarm = true` must cancel the scheduled OS exact alarm and must not trigger wake-up alerting.

- Example 1 (Dismissal): Given the wake-up alarm is actively ringing and vibrating over the lock screen, when the user taps `Stop`, Alarm audio and vibration cease immediately, the ongoing alarm notification is cleared, and wake locks are released.
- Example 2 (300s auto-silence): Given the wake-up alarm starts ringing at `T_end` and the user does not tap `Stop`, at `T_end + 300s` looping audio and vibration stop automatically while a completion notification remains visible.
- Example 3 (Abandonment): Given an active 20-minute session with `wake_up_alarm = true`, when the user taps `Quit` and confirms abandonment at `10:00` remaining, the scheduled OS alarm is cancelled and zero wake-up audio or vibration occurs at the original `T_end`.

### W7. Single-Source Storage Reconciliation & No Double Alerting

Background wake-up alarm components (receiver/service) must remain sensory-only and must not read or write `active_session.json` or `session_history.json`. Reconciling a completed wake-up session upon launching or resuming Unscreen must append a single `Completed` record to `session_history.json`, clear `active_session.json`, render `CompletionView`, and must not replay completion vibration or restart the wake-up alarm. Reaching zero while Unscreen is foregrounded with `wake_up_alarm = true` must start continuous wake-up alerting without duplicate triggering from the background alarm receiver.

- Example 1 (Background completion + resume): Given a 20-minute session with `wake_up_alarm = true` completes while the phone is locked, the wake-up alarm rings and the user taps `Stop`; when the user then opens Unscreen, reopening the app appends exactly one `Completed` record (`elapsed_secs = 1200`), clears `active_session.json`, shows `CompletionView`, and neither replays completion vibration nor restarts the wake-up alarm.
- Example 2 (Foreground completion): Given Unscreen is foregrounded on `ActiveSessionView` with `wake_up_alarm = true`, when the countdown reaches `00:00`, continuous wake-up alerting starts once with a `Stop` action and the background alarm receiver suppresses duplicate firing.

### W8. Air-Gapped Privacy & Scope Boundary Preservation

`AndroidManifest.xml` must remain strictly air-gapped with zero network permissions (`INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE`), and Unscreen must not introduce snooze controls, in-app ringtone/volume pickers, or cross-session wake-up persistence.

- Example: Inspecting `AndroidManifest.xml` after adding wake-up alarm permissions/components shows zero `INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE` permissions, and neither `ActiveSessionView`, `PresetPickerView`, nor the `Alarm Dismissal Surface` exposes snooze or ringtone/volume picker controls.

### W9. 7-Hour Sleep Preset & Multi-Hour Countdown Formatting

`DurationPreset` must include a `7h` preset (`25,200` seconds / `420` minutes) appended in ascending order after `120m`, providing eight standardized presets (`10m`, `20m`, `30m`, `45m`, `60m`, `90m`, `120m`, `7h`) rendered in a balanced 2×4 grid on `PresetPickerView`. On `ActiveSessionView`, countdowns with `remaining_secs >= 3600` must render in `H:MM:SS` format (e.g., `7:00:00`, `6:59:59`, `1:00:00`), and countdowns with `remaining_secs < 3600` must render in `MM:SS` format (`59:59` down to `00:00`). On `FrictionDialog`, remaining time with `remaining_secs >= 3600` must display hours alongside minutes and seconds (`{h}h {m:02}m {s:02}s`, e.g., `6h 45m 00s`), while `remaining_secs < 3600` must preserve `{m}m {s:02}s`.

- Example 1 (`7h` start): Given `PresetPickerView` renders all 8 presets in a 2×4 grid, when the user taps `7h` at `start_epoch_secs = 1_000_000`, `FocusSession` initializes with `target_end_epoch_secs = 1_025_200` (`25,200` seconds) and `ActiveSessionView` renders `Target: 7h` and `7:00:00`.
- Example 2 (Hour boundary transition): Given an active `7h` session counting down, at `remaining_secs = 3600` `ActiveSessionView` renders `1:00:00`; at `remaining_secs = 3599` it transitions to `59:59`.
- Example 3 (Multi-hour `FrictionDialog`): Given an active `7h` session with `24,300` seconds remaining (`6` hours, `45` minutes, `0` seconds), opening `FrictionDialog` displays `6h 45m 00s remaining`.

---

## Gherkin Acceptance Scenarios

```gherkin
Feature: Per-Session Wake-Up Alarm
  As a user using Unscreen for naps or time-boxed focus sessions
  I want a per-session wake-up toggle near the active countdown
  So that reaching zero reliably wakes me like an alarm clock when enabled, without changing gentle completion when off

  Rule: W1 — Every new session starts with Wake-Up Off and idle Home hides the toggle
    Scenario: New session defaults to Wake-Up Off even after a previous wake-up session
      Given a previous 20-minute session enabled Wake-Up and completed
      When I view the Idle PresetPickerView
      Then no Wake-Up toggle is displayed
      When I tap the "20m" preset
      Then ActiveSessionView opens with countdown "20:00"
      And the toggle near the countdown displays "Wake-Up: Off"

  Rule: W2 — ActiveSessionView shows a pure text-only OLED Wake-Up toggle near the countdown
    Scenario: Toggling Wake-Up On and back to Off during an active session
      Given an active 20-minute focus session on ActiveSessionView
      When I tap "Wake-Up: Off"
      Then the button updates to "Wake-Up: On" on a pure "#000000" background with zero icons
      When I tap "Wake-Up: On" while 19 minutes remain
      Then the button updates to "Wake-Up: Off"

  Rule: W3 — Wake-Up state persists durably across the active session with fail-closed rollback
    Scenario: Enabled Wake-Up survives app launch, screen-off, and process restart
      Given an active 20-minute focus session with "Wake-Up: On"
      When I open a Work app and turn off the screen, or the app process restarts before target end
      Then restoring the active session preserves "Wake-Up: On" and its scheduled wake-up exact alarm

    Scenario: Snapshot persistence failure rolls back Wake-Up toggle and OS alarm
      Given an active 20-minute focus session with "Wake-Up: Off"
      And active_session.json persistence fails
      When the user attempts to toggle Wake-Up On
      Then the toggle fails closed, the OS exact alarm rolls back to Off, and UI remains "Wake-Up: Off"

  Rule: W4 — Disabled Wake-Up delivers vibration-only gentle completion without chimes
    Scenario: Session with Wake-Up Off vibrates over another app in Silent or DND mode with silent banner
      Given an active 10-minute session with "Wake-Up: Off"
      And the user is viewing another app with the device in Silent mode or standard Do Not Disturb
      When the countdown reaches 00:00
      Then the device delivers the finite 3-pulse vibration (350ms, 150ms pause, 350ms, 150ms pause, 500ms) under alarm vibration usage
      And a silent high-priority heads-up completion notification is posted when notifications are enabled
      And zero notification chime, continuous Alarm-channel ringing, or lock-screen wake occurs

    Scenario: Session with Wake-Up Off still vibrates when notifications are disabled
      Given an active 10-minute session with "Wake-Up: Off"
      And notifications are disabled
      When the countdown reaches 00:00
      Then the device delivers the finite 3-pulse vibration under alarm vibration usage
      And zero notification chime is played and no notification is posted

    Scenario: Foreground session with Wake-Up Off vibrates without chime and suppresses stale replay
      Given Unscreen is foregrounded on ActiveSessionView with "Wake-Up: Off"
      When the countdown reaches 00:00 within 2 seconds of target end
      Then the device delivers the finite 3-pulse vibration under alarm vibration usage with zero chime
      And ActiveSessionView transitions to CompletionView
      And resuming more than 2 seconds past target end suppresses vibration

  Rule: W5 — Enabled Wake-Up rings continuously on Alarm channel and wakes the lock screen
    Scenario: Nap session with Wake-Up On rings audibly on Vibrate and shows lock-screen Stop UI
      Given an active 20-minute session with "Wake-Up: On"
      And the device is locked and set to Vibrate mode
      When the countdown reaches 00:00
      Then the default Alarm ringtone loops on Android's Alarm audio channel with continuous vibration
      And the screen wakes over the lock screen showing an OLED-black text-only dismissal screen with "Stop" and no "Snooze"
      And an ongoing high-priority alarm notification with a "Stop" action is posted

  Rule: W6 — Stop silences immediately, auto-silence caps at 300 seconds, and Abandon cancels alarm
    Scenario: Tapping Stop ends wake-up audio and vibration immediately
      Given the wake-up alarm is actively ringing and vibrating
      When the user taps "Stop"
      Then Alarm audio and vibration stop immediately
      And the ongoing alarm notification is cleared and wake locks are released

    Scenario: Unacknowledged wake-up alarm auto-silences after 300 seconds
      Given the wake-up alarm starts ringing at T_end
      When 300 seconds elapse without user interaction
      Then Alarm audio and vibration stop automatically
      And a completion notification remains visible

    Scenario: Abandoning a Wake-Up On session cancels the exact alarm
      Given an active 20-minute session with "Wake-Up: On"
      When the user confirms "Quit" with 10:00 remaining
      Then the scheduled exact alarm is cancelled
      And no wake-up alarm fires when the original target time arrives

  Rule: W7 — Single-source storage reconciliation prevents duplicate logs or alert replay
    Scenario: Opening Unscreen after stopping a background wake-up alarm reconciles cleanly
      Given a 20-minute Wake-Up On session ended while locked and the user tapped "Stop"
      When the user opens Unscreen
      Then exactly one Completed record with 1200 elapsed seconds is written to session_history.json
      And active_session.json is cleared
      And CompletionView is shown without replaying completion vibration or restarting the wake-up alarm

  Rule: W8 — Air-gapped privacy and scope boundaries remain intact
    Scenario: No network permissions or out-of-scope alarm controls are introduced
      Given the updated AndroidManifest.xml and UI views
      Then AndroidManifest.xml declares zero INTERNET, ACCESS_NETWORK_STATE, or ACCESS_WIFI_STATE permissions
      And no snooze, ringtone picker, volume picker, or cross-session wake-up preference exists

  Rule: W9 — 7-hour sleep preset and multi-hour countdown formatting
    Scenario: Starting a 7-hour sleep session displays H:MM:SS and transitions cleanly under 1 hour
      Given PresetPickerView displays the 8 presets ("10m", "20m", "30m", "45m", "60m", "90m", "120m", "7h") in a 2x4 grid
      When I tap "7h"
      Then a 25200-second session starts and ActiveSessionView displays "Target: 7h" and "7:00:00"
      When remaining time crosses from 3600 seconds to 3599 seconds
      Then ActiveSessionView transitions from "1:00:00" to "59:59"

    Scenario: Abandon confirmation dialog includes hours when >= 3600 seconds remain
      Given an active "7h" session with 24300 seconds remaining
      When I tap "Quit"
      Then FrictionDialog displays "6h 45m 00s remaining"
```
