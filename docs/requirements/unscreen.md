---
type: "Requirements"
title: "Requirements: Unscreen Focus App"
description: "Minimalist, zero-ad, anti-distraction Android focus timer with preset durations, gentle friction, and local session logging built in Rust and Dioxus"
status: "approved"
generated:
  by: "eg-think"
  at: "2026-11-05T23:02:00+08:00"
verified:
  by: "eg-resolve"
  at: "2026-11-05T23:38:00+08:00"
tags: [requirements, bdd, example-mapping, android, rust, dioxus]
---

# Requirements: Unscreen Focus App

## 1. Problem Statement & Motivation
- **The Problem**: Existing focus apps (such as Forest) have become cluttered with advertisements, gamification mechanics (coins, virtual trees, shops), and rigid Pomodoro constraints. These elements generate the very digital distraction and anxiety users seek to eliminate.
- **Why Now**: The operator requires an uncompromising, single-purpose focus tool that lets them commit to a focus duration in a single tap, turn off the screen, and concentrate on physical or digital work without interruptions or psychological traps.
- **Non-Goals**:
  - **No Gamification**: No rewards, streaks, points, leveling, penalties, or collectible items.
  - **No Pomodoro Prescriptions**: No forced short/long break schedules, work-rest cycles, or interval chimes unless explicitly initiated by the user as a new session.
  - **No Network / Cloud Sync**: Zero remote servers, zero account sign-up, zero analytics, and zero advertising SDKs. The app must function completely air-gapped without the `android.permission.INTERNET` manifest permission.
  - **No Invasive Hard-Lockout / Accessibility Hijacking**: No Device Admin or Accessibility Service app-blocking overlays. The app relies on deliberate friction rather than device imprisonment.

---

## 2. User Journeys & Concrete Personas

- **Actor / Persona**: Deep worker / student who uses their phone as a distraction-free timer on their desk while working.
- **Core Journeys**:
  - **Journey 1: Start Session**: The user opens Unscreen, taps a single preset chip (`5m`, `20m`, `30m`, `45m`, `60m`, `90m`, `120m`, `7h`), locks the phone, and sets it face down.
  - **Journey 2: Impulse Interruption (Gentle Friction)**: The user compulsively unlocks their phone midway through a session. Unscreen presents an uncluttered countdown screen. If the user presses the Back gesture/button or taps Quit, a calm prompt intervenes: *"Abandon focus session? (X min remaining)"*.
  - **Journey 3: Session Completion During Sleep**: The timer completes while the phone is sleeping or another app is foregrounded. An exact OS alarm wakes the device and triggers a distinct finite haptic vibration (bypassing Silent mode and standard Do Not Disturb, with zero audio chime) and a silent completion notification (or continuous wake-up alarm when opted in). When the user picks up and unlocks the phone, Unscreen opens to the peaceful `CompletionView` celebrating the completed session.
  - **Journey 4: Review History**: The user opens the history view to inspect completed and abandoned focus sessions grouped by day.

---

## 3. BDD Discovery: Example Mapping

### Rule 1: Preset Duration Selection & Initiation
* **Rule Description**: Focus sessions must be configurable only via standardized duration presets (`5m`, `20m`, `30m`, `45m`, `60m`, `90m`, `120m`, `7h`) to eliminate decision fatigue. Starting a session transitions the system into the `Active` state immediately. Historical `10m` session records persisted from earlier versions must continue displaying as `"10m"` in History.
* **Example 1.1 (Standard start)**:
  - **Given** Unscreen is in the `Idle` state on the launch screen
  - **When** the user taps the `45m` preset chip
  - **Then** a session record is initialized with target duration of 2700 seconds
  - **And** the UI transitions to the `ActiveSessionView` showing `45:00` remaining
  - **And** an exact OS alarm and a persistent active snapshot are registered.
* **Example 1.2 (Concurrency prevention)**:
  - **Given** a session is already in the `Active` state
  - **When** any preset chip or start trigger is invoked
  - **Then** the request is ignored and the existing session continues uninterrupted.

---

### Rule 2: Time Tracking, Monotonic Clamping & Launch Reconciliation
* **Rule Description**: Countdown progression is calculated via software monotonic clamping on wall-clock time. Active sessions are snapshotted to local storage to survive process death and device reboots via single-source launch reconciliation.
* **Example 2.1 (Screen off / sleep continuity)**:
  - **Given** an active session with target end timestamp $T_{end} = T_0 + 1800\text{s}$
  - **When** the screen is turned off for 600 seconds and awakened at $T_0 + 600\text{s}$
  - **Then** the remaining time displayed is exactly 1200 seconds ($\pm 1\text{s}$)
  - **And** monotonic clamping guarantees remaining time never increases even if system calendar time changes.
* **Example 2.2 (Process termination / reboot recovery on launch)**:
  - **Given** an active session persisted to durable snapshot storage
  - **When** the app process is terminated or the phone reboots, and the user reopens the app before $T_{end}$
  - **Then** the app restores state from the active snapshot, resumes countdown toward $T_{end}$, and reschedules the exact alarm.
* **Example 2.3 (Reopen after completion during sleep)**:
  - **Given** an active session where $T_{\text{end}}$ was crossed while sleeping and the background completion alert fired
  - **When** the user unlocks the phone and launches/resumes Unscreen
  - **Then** the app reconciles state: appends a `Completed` record to local history with `ended_at = target_end`, clears the active snapshot, and renders the `CompletionView` without repeating completion vibration or wake-up alarm cues.

---

### Rule 3: Gentle Friction on Abandonment
* **Rule Description**: Navigating away from an active session or pressing Back/Quit must intercept the action with a confirmation dialog. Abandonment is recorded with accurate monotonic elapsed seconds.
* **Example 3.1 (Impulse dismissed)**:
  - **Given** an active session with 15 minutes remaining
  - **When** the user taps "Quit" or triggers the system Back gesture
  - **Then** an abandonment confirmation modal is displayed: *"Abandon focus session? 15 min remaining"*
  - **When** the user taps *"Keep Focusing"*
  - **Then** the dialog dismisses and the countdown continues uninterrupted.
* **Example 3.2 (Deliberate abandonment)**:
  - **Given** an active session with 15 minutes remaining and the abandonment modal visible
  - **When** the user taps *"Abandon Session"*
  - **Then** the session terminates immediately
  - **And** elapsed time is calculated monotonically as `preset.as_seconds() - remaining_secs`
  - **And** a session record is appended to local storage with status `Abandoned`
  - **And** the active snapshot is cleared, any pending OS alarm is cancelled, and the UI returns to the `PresetPickerView`.

---

### Rule 4: Session Completion Signaling & Dismissal
* **Rule Description**: Reaching zero remaining seconds under the baseline completion mode triggers a distinct, finite, non-looping haptic vibration under alarm vibration usage (so it is felt even when another app is foregrounded, in Silent mode, or under standard Do Not Disturb) and a silent high-priority heads-up completion notification when backgrounded, with zero audio chime. Continuous Alarm-channel ringing is only via the optional per-session Wake-Up Alarm specified in [wakeup-alarm.md](wakeup-alarm.md).
* **Example 4.1 (Natural completion)**:
  - **Given** an active session reaching remaining time $00:00$ in baseline completion mode
  - **When** the completion threshold is crossed
  - **Then** the device delivers a distinct finite non-looping 3-pulse haptic vibration under alarm vibration usage with zero audio chime
  - **And** posts a silent high-priority heads-up completion notification when backgrounded and notifications are enabled
  - **And** displays the `CompletionView` with a single action: *"Return"*.
* **Example 4.2 (Dismissal back to idle)**:
  - **Given** the app is displaying the `CompletionView`
  - **When** the user taps *"Return"*
  - **Then** the app resets state to `Idle` and displays the `PresetPickerView`.

---

### Rule 5: Local Session History & Aggregation
* **Rule Description**: Session outcomes must be stored exclusively in a local JSON storage file on the device. Users can inspect daily totals and individual records grouped by local calendar date.
* **Example 5.1 (History listing)**:
  - **Given** 3 completed sessions (`20m`, `45m`, `60m`) and 1 abandoned session (10m elapsed of 30m) recorded today
  - **When** the user opens the History view
  - **Then** today's total focused time displays `125m` (completed) with 4 total attempts
  - **And** individual timestamps and statuses are displayed chronologically.
* **Example 5.2 (Privacy isolation)**:
  - **Given** the local history database
  - **When** the device is completely offline or in Airplane mode
  - **Then** full read and write functionality remains operational without degradation.
* **Example 5.3 (Human-Friendly Daily Bucket Formatting)**:
  - **Given** daily summaries aggregated by local epoch day
  - **When** the History view renders the daily bucket headers
  - **Then** a bucket matching the local calendar date of the current day displays as `"Today"`
  - **And** a bucket matching the preceding local calendar date displays as `"Yesterday"`
  - **And** any bucket prior to yesterday displays as an ISO date string in `"YYYY-MM-DD"` format (e.g., `"2026-11-05"`).

---

## 4. Technical Constraints & Platform Invariants

1. **Android Exact Alarms & Wakeup**:
   - The app must use `AlarmManager.setExactAndAllowWhileIdle()` to guarantee wakeup while in Android Doze mode.
   - Requires `android.permission.USE_EXACT_ALARM`, `android.permission.SCHEDULE_EXACT_ALARM` (`maxSdkVersion="32"`), `android.permission.VIBRATE`, `android.permission.WAKE_LOCK`, and `android.permission.POST_NOTIFICATIONS`.
2. **Sensory-Only Background Receiver**:
   - The background completion alert handler delivers sensory cues (finite vibration, silent completion notification, or wake-up alarm dispatch) without performing storage I/O.
   - Storage state reconciliation is single-sourced in `unscreen-core` upon app launch or foreground resume.
3. **Predictive Back Interception**:
   - The UI layer intercepts the system back gesture while in an active session to display the Gentle Friction dialog.
4. **Decoupled 2-Crate Architecture**:
   - Core domain logic and storage in `crates/unscreen-core` is pure Rust, completely decoupled from Android NDK and Dioxus. Storage directory path is injected at startup.
   - Reactive UI, coordination, and Android JNI platform bindings live together in `crates/unscreen-app`.
