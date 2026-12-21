---
type: "Requirements"
title: "Unscreen Minimalist Launcher Requirements"
description: "Prescriptive behavioral rules (L1-L4, L6-L13) and acceptance scenarios for Unscreen's session-gated minimalist text-only Android Home launcher, including the 60-second foreground unlock wait and 1-session auto-relock for Distracting apps."
status: "accepted"
date: "2026-12-22"
tags: [requirements, bdd, launcher, android, focus]
generated: { by: "agent/thinker", at: "2026-12-22T03:20:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-22T03:55:00+08:00" }
---

# Unscreen Minimalist Launcher — BDD Requirements

Architecture Blueprint: [Launcher Subsystem Architecture](../architecture/launcher.md)  
Conformance Record: [Launcher Conformance Record](../verification/conformance-launcher.md)

## Terms

- **Home**: The root route (`PresetPickerView` when no focus session is active, or `ActiveSessionView` while a focus session is active).
- **Work**: An app policy designating primary utility apps shown always expanded on `ActiveSessionView` for 1-tap launch during focus.
- **Occasional**: An app policy designating secondary utility apps grouped inside the collapsible **Occasional Drawer** (`Occasional (<N>)`) on `ActiveSessionView`.
- **Normal**: The default policy for newly discovered apps, reachable in `All Apps` during an active focus session.
- **Distracting**: An app policy excluding an app from all launcher launch surfaces and preventing launch from `unscreen` unless it holds an active **Temporary Unlock**.
- **Temporary Unlock**: A persisted single-session exemption granted to a `Distracting` app after completing an **Unlock Wait**, making that app visible in `All Apps` and launchable during the next focus session and automatically revoking when that focus session ends (whether completed or abandoned).
- **Unlock Wait**: A mandatory 60-second foreground-only countdown dialog in `Manage Apps` that must complete before any `Distracting` app (locked or holding a `Temporary Unlock`) can be granted a `Temporary Unlock` or changed to `Normal`, `Work`, or `Occasional`.
- **Occasional Drawer**: The collapsible section on `ActiveSessionView` that hides `Occasional` apps behind a toggle header until expanded.

---

## Normative Rules

### L1. Idle Home Screen & `AllApps` Route Gate

When no focus session is active, the `Home` screen (`PresetPickerView`) must display only the discrete focus duration presets (`10m`–`120m`, `7h`), `Manage Apps`, and `View History`. While idle, `PresetPickerView` must not display app launch items or `All Apps`, navigating to `ViewRoute::AllApps` must be rejected with `Err(CoordinatorError::NoActiveSession)`, and `AllAppsView` must not be rendered.

- Example: Given no focus session is active and `"Camera"` has policy `Work`, viewing `Home` renders only `"10m"`–`"120m"`, `"7h"`, `"Manage Apps"`, and `"View History"` (without `"Camera"` or `"All Apps"`), and calling `navigate_to(ViewRoute::AllApps)` returns `Err(CoordinatorError::NoActiveSession)` while keeping `current_route() == ViewRoute::Home`.

### L2. Pure Text-Only OLED Aesthetics

All launcher views (`PresetPickerView`, `ActiveSessionView`, `AllAppsView`, `ManageAppsView`) must render on a pure OLED black (`#000000`) background with text-only labels. Launcher views must not render app icons, wallpapers, widgets, or notification badges.

- Example: Given `"Camera"` and `"Messages"` are installed, when `ActiveSessionView` or `AllAppsView` renders, each entry emits a text-only button label on `#000000` with zero `<img>` or icon elements.

### L3. Alphabetical Scrollable App List

All launchable installed apps excluding `com.unscreen` must be sorted deterministically in case-insensitive alphabetical order by display label (`(label.to_lowercase(), label, package_name, activity_name)`). `com.unscreen` must not appear in `Work`, `Occasional`, `All Apps`, or `Manage Apps`.

- Example: Given installed apps `"YouTube"`, `"Camera"`, `"com.unscreen"`, and `"alpha"`, when installed apps are sorted for `All Apps` or `Manage Apps`, the resulting order is `["alpha", "Camera", "YouTube"]` and `"com.unscreen"` is excluded.

### L4. Four-Tier App Policy Classification, Asymmetric Cycling & Legacy Migration

Each installed app must be assigned one local policy from `{Work, Occasional, Normal, Distracting}`, defaulting to `Normal` for newly discovered apps. While idle, `Manage Apps` must support 1-tap cycling in the order `Normal -> Work -> Occasional -> Distracting`. Tapping a `Distracting` app that does not hold an active `Temporary Unlock` must not immediately mutate its policy and must instead open the 60-second `Unlock Wait` dialog (`L12`). Tapping a `Distracting` app that currently holds an active `Temporary Unlock` in `Manage Apps` must immediately revoke its `Temporary Unlock` in 1 tap (restoring the locked `Distracting` state and persisting the change) without opening the `Unlock Wait` dialog. Outside a completed `Unlock Wait` confirmation (`L12`), any request while idle to change a `Distracting` app (whether locked or holding an active `Temporary Unlock`) directly to `Normal`, `Work`, or `Occasional`, or to grant a `Temporary Unlock`, must be rejected without mutating `launcher_config.json`. Deserializing a legacy `"Pinned"` policy entry from `launcher_config.json` must map it to `Work`.

- Example 1: Given `"Camera"` starts as `Normal`, tapping `"Camera"` once in `Manage Apps` sets and persists `Work`, tapping again sets `Occasional`, and tapping a third time sets `Distracting`; loading `{"policies":{"com.example.camera":"Pinned"}}` yields policy `Work` for `"com.example.camera"`.
- Example 2: Given `"YouTube"` has policy `Distracting` without an active `Temporary Unlock`, tapping `"YouTube"` in `Manage Apps` opens the 60-second `Unlock Wait` dialog and leaves `"YouTube"` as locked `Distracting`.
- Example 3: Given `"YouTube"` has policy `Distracting` with an active `Temporary Unlock`, tapping `"YouTube"` in `Manage Apps` immediately revokes the `Temporary Unlock`, persists locked `Distracting`, and does not open the `Unlock Wait` dialog.
- Example 4 (Direct bypass rejected): Given `"YouTube"` has policy `Distracting` (whether locked or holding an active `Temporary Unlock`), attempting while idle to reassign `"YouTube"` directly to `Normal`, `Work`, or `Occasional`, or to grant a `Temporary Unlock`, without completing an `Unlock Wait` is rejected and leaves `launcher_config.json` unchanged.

### L6. Distracting Apps Hard-Hidden & Unlaunchable Unless Temporarily Unlocked

Locked `Distracting` apps (those without an active `Temporary Unlock`) must not appear in `Work`, `Occasional`, or `All Apps` in any state, and must not be launchable from `unscreen` in any state (returning `Err(CoordinatorError::NoActiveSession)` while idle and `Err(CoordinatorError::BlockedDuringFocus)` while a focus session is active). A `Distracting` app holding an active `Temporary Unlock` must remain omitted from visible apps and rejected with `NoActiveSession` if launch is requested while idle (`L11`); during the next active focus session, it must appear in `All Apps` (and must not appear in `Work` or `Occasional`) and must be launchable from `unscreen`.

- Example 1: Given locked `"YouTube"` has policy `Distracting` and `"Camera"` has policy `Work`: while idle, `visible_apps()` omits `"YouTube"` and `request_app_launch("YouTube")` returns `Err(CoordinatorError::NoActiveSession)` without calling the platform launcher; during an active 30-minute focus session, `All Apps` lists `"Camera"` and omits `"YouTube"`, and `request_app_launch("YouTube")` returns `Err(CoordinatorError::BlockedDuringFocus)` without calling the platform launcher.
- Example 2: Given `"YouTube"` has policy `Distracting` and holds an active `Temporary Unlock`: while idle, `"YouTube"` is omitted from visible apps and requesting launch fails with `NoActiveSession`; when a 30-minute focus session starts, `"YouTube"` appears only in `All Apps` (not in `Work` or `Occasional`) and launching `"YouTube"` succeeds via the platform launcher.

### L7. Home & Back Navigation Invariants

Pressing Android `Home` (`onNewIntent`) must cancel and dismiss any active `Unlock Wait` dialog (discarding its countdown progress), close `FrictionDialog`, collapse the `Occasional Drawer`, and return to `Home` (`ActiveSessionView` if focusing, `PresetPickerView` if idle; `CompletionView` must remain visible if a session just completed). Pressing Android `Back` must evaluate in strict precedence order:

1. Cancel and dismiss an open `Unlock Wait` dialog, remaining on `Manage Apps` with policy and `Temporary Unlock` state unchanged,
2. Else dismiss `FrictionDialog` if open,
3. Else dismiss `CompletionView` if visible,
4. Else return `All Apps`, `Manage Apps`, or `History` to `Home`,
5. Else on `Home`, collapse the `Occasional Drawer` if expanded and otherwise perform a no-op without backgrounding `unscreen`.

- Example 1: Given a 30-minute focus session is active with the `Occasional Drawer` expanded on `ActiveSessionView`, when Android `Back` is pressed once, the `Occasional Drawer` collapses and `ActiveSessionView` remains displayed; pressing `Back` a second time leaves `ActiveSessionView` unchanged without backgrounding the app.
- Example 2: Given `unscreen` is idle on `Manage Apps` with an active `Unlock Wait` dialog for `"YouTube"` at 40 seconds remaining, pressing Android `Back` once cancels and dismisses the `Unlock Wait` dialog while staying on `Manage Apps` with `"YouTube"` unchanged as locked `Distracting`; pressing `Back` a second time returns to idle `Home`. If Android `Home` is pressed instead while the `Unlock Wait` dialog is open, the dialog is cancelled with progress discarded and `unscreen` returns directly to idle `Home`.

### L8. Air-Gapped Privacy & Atomic Local Persistence

Non-`Normal` app policies (`Work`, `Occasional`, `Distracting`) and active `Temporary Unlock` entries must be persisted locally in `launcher_config.json` via `JsonStore` atomic temp-file/sync/rename writes, and `Normal` policy entries must be omitted from the persisted map. Existing `launcher_config.json` files lacking temporary-unlock fields must load cleanly with zero active temporary unlocks. Any loaded temporary-unlock entry whose stored policy is not `Distracting` must be ignored and pruned so invalid policy-unlock combinations cannot take effect. `AndroidManifest.xml` must not declare any network permissions (`INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE`).

- Example 1: Given `"YouTube"` is set to `Distracting` and later changed back to `Normal`, after persistence `"YouTube"` is absent from `launcher_config.json` on disk, and inspecting `AndroidManifest.xml` shows zero `INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE` permissions.
- Example 2: Given a legacy `launcher_config.json` containing only `{"policies":{"com.example.youtube":"Distracting"}}` with no temporary-unlock field, loading succeeds with `"YouTube"` as locked `Distracting` and zero active temporary unlocks.
- Example 3: Given a `launcher_config.json` containing a temporary-unlock entry for `"com.example.notes"` whose stored policy is `Normal` (or absent), loading ignores and prunes that orphaned temporary-unlock entry so `"com.example.notes"` has no active `Temporary Unlock`.

### L9. Active Session `Work` List & Collapsible `Occasional` Drawer

While a focus session is active, `ActiveSessionView` must display `Work` apps always expanded below the countdown for 1-tap launch, display `Occasional` apps behind a collapsible `Occasional (<N>)` drawer that starts collapsed, and display `All Apps` for non-`Distracting` apps plus `Distracting` apps holding an active `Temporary Unlock` (`L6`). When `work_apps` is empty, `ActiveSessionView` must omit the `Work` section; when `occasional_apps` is empty, `ActiveSessionView` must omit the `Occasional (<N>)` drawer. The `Occasional Drawer` must auto-collapse upon launching any app, pressing `Home`, pressing `Back` on `Home`, activity `onPause`, navigating away from `Home`, or any session lifecycle transition.

- Example 1: Given a 30-minute focus session is active with `"Camera"` as `Work` and `"Maps"` as `Occasional`, `ActiveSessionView` shows `"WORK"` with `"Camera"` visible and `"OCCASIONAL (1)"` collapsed with `"Maps"` hidden; tapping `"OCCASIONAL (1)"` expands `"Maps"`, and tapping `"Maps"` launches `"Maps"` and collapses the drawer back to collapsed state.
- Example 2: Given a fresh install where all apps default to `Normal` (`work_apps` and `occasional_apps` are both empty), `ActiveSessionView` renders the countdown, `"All Apps"`, and `"Quit"`, and neither `"Work"` nor `"Occasional (0)"` is rendered.

### L10. Policy & Temporary-Unlock Lock During Active Focus

While a focus session is active, navigating to `Manage Apps`, initiating or confirming an `Unlock Wait`, modifying any app policy, or manually granting or revoking a `Temporary Unlock` must be rejected with `BlockedDuringFocus` without mutating `launcher_config.json`.

- Example: Given a 30-minute focus session is active, attempting to navigate to `Manage Apps`, initiate or confirm an `Unlock Wait` for `"YouTube"`, set `"YouTube"` to `Normal`, or manually revoke an active `Temporary Unlock` on `"YouTube"` each returns `BlockedDuringFocus` and leaves `launcher_config.json` unchanged.

### L11. Session-Gated App Launch Enforcement

Requesting an app launch (`Work`, `Occasional`, or `Normal`) while no focus session is active must be rejected with `Err(CoordinatorError::NoActiveSession)` without invoking the platform launcher, and `visible_apps()` must return empty lists (`VisibleApps::default()`) while idle.

- Example: Given no focus session is active and `"Camera"` has policy `Work`, calling `visible_apps()` returns empty `work_apps`, `occasional_apps`, and `all_apps`, and calling `request_app_launch("Camera")` returns `Err(CoordinatorError::NoActiveSession)` without calling `platform.launch_app`.

### L12. 60-Second Foreground-Only Unlock Wait Modal

Initiating an unlock for a locked `Distracting` app in `Manage Apps` while idle must open an `Unlock Wait` modal for that single app displaying:

- the target app's display label,
- a live countdown starting at `60` seconds,
- a `Cancel` action,
- two confirmation actions — primary `"Unlock for 1 Session"` and secondary `"Mark as Normal"` — which must remain disabled and reject any confirmation attempt while remaining time is greater than `0` seconds.

At most one `Unlock Wait` modal may be active at a time; attempting to initiate an `Unlock Wait` while one is already open, for an app whose policy is not `Distracting`, or for a `Distracting` app that already holds an active `Temporary Unlock`, must be rejected without opening a new modal or altering the current state.

The 60-second countdown must advance monotonically strictly while `unscreen` remains continuously in the foreground, using the device's normal screen timeout (it must not force the screen to stay awake). Backward wall-clock skew must not increase remaining time above `60` seconds or move remaining time upward, and remaining time must clamp at `0`.

Any interruption — tapping `Cancel`, pressing Android `Back`, pressing Android `Home`, activity backgrounding or screen lock (`onPause`), navigating away from `Manage Apps`, or starting a focus session — must immediately cancel and dismiss the `Unlock Wait` modal and discard elapsed progress so reopening it starts fresh at `60` seconds.

Once the foreground countdown reaches `0` seconds, both confirmation actions must enable:

- Confirming `"Unlock for 1 Session"` must atomically persist a `Temporary Unlock` for that app while keeping its policy as `Distracting`, then dismiss the modal.
- Confirming `"Mark as Normal"` must atomically change the app's policy to `Normal` (removing any `Temporary Unlock` for it), then dismiss the modal.

Confirming when no `Unlock Wait` is active or before `0` seconds remaining, or attempting to change any `Distracting` app (locked or holding an active `Temporary Unlock`) to `Normal`, `Work`, or `Occasional` without a completed `Unlock Wait` (`L4`), must be rejected without modifying policy or `Temporary Unlock` state. If persistence fails during confirmation, the confirmation must fail with a storage error and leave in-memory policy and `Temporary Unlock` state unchanged (fail-closed).

- Example 1 (Early confirmation rejected): Given an `Unlock Wait` modal for `"YouTube"` is open with `25` seconds remaining, both `"Unlock for 1 Session"` and `"Mark as Normal"` are disabled, and attempting to confirm either action is rejected while `"YouTube"` remains locked `Distracting`.
- Example 2 (Interruption resets progress): Given an `Unlock Wait` modal for `"YouTube"` is open with `15` seconds remaining, when Android pauses the activity (`onPause` or screen lock), the modal is immediately cancelled and dismissed; even if `60` seconds elapse before returning to `unscreen`, reopening the `Unlock Wait` modal for `"YouTube"` starts fresh at `60` seconds.
- Example 3 (Invalid initiation rejected): Given `"Camera"` has policy `Normal` and `"Reddit"` is `Distracting` with an active `Temporary Unlock`, attempting to initiate an `Unlock Wait` for `"Camera"` or `"Reddit"` is rejected without opening the modal; if an `Unlock Wait` is already open for `"YouTube"`, attempting to initiate a second `Unlock Wait` for another app is rejected without replacing the active modal.
- Example 4 (Confirm with no active wait rejected): Given no `Unlock Wait` modal is open, attempting to confirm `"Unlock for 1 Session"` or `"Mark as Normal"` is rejected without changing any app policy or `Temporary Unlock` state.
- Example 5 (Storage failure is fail-closed): Given the `Unlock Wait` countdown for `"YouTube"` reaches `0` seconds and local persistence fails when confirming `"Unlock for 1 Session"` (or `"Mark as Normal"`), confirmation returns a storage error and leaves `"YouTube"` in-memory as locked `Distracting` with no `Temporary Unlock`.
- Example 6 (Successful completion): Given the `Unlock Wait` countdown for `"YouTube"` reaches `0` seconds after `60` continuous foreground seconds, confirming `"Unlock for 1 Session"` persists an active `Temporary Unlock` while keeping `"YouTube"` as `Distracting` and dismisses the modal; confirming `"Mark as Normal"` instead persists `"YouTube"` as `Normal` (omitted from the persisted policy map), removes any `Temporary Unlock`, and dismisses the modal.
- Example 7 (Backward clock skew): Given an `Unlock Wait` modal for `"YouTube"` has counted down to `42` seconds remaining and the device clock jumps backward by 10 seconds, remaining time stays at `42` seconds (never increasing above `42` or `60`) and continues monotonically to `0`.

### L13. 1-Session Auto-Relock Lifecycle & Visual Status

A `Temporary Unlock` granted while idle must persist across app restarts and device reboots until manually revoked in 1 tap (`L4`) or revoked upon termination of the next focus session.

In `Manage Apps` while idle, a `Distracting` app holding an active `Temporary Unlock` must display a distinct temporary-unlock status indicator (such as `"Unlocked (1 session)"`) clearly differentiating it from locked `"Distracting"` and `"Normal"`.

Multiple `Distracting` apps may each hold an active `Temporary Unlock` simultaneously (each earned via its own separate 60-second `Unlock Wait`); all apply to the next focus session and must all be revoked together when that focus session ends.

Whenever an active focus session terminates — via foreground countdown completion, background completion reconciled on launch or resume (including after process death or device reboot), or user abandonment — all active `Temporary Unlock` entries must be cleared and persisted atomically to `launcher_config.json` **before** recording session history, cancelling completion alarms, clearing the active session snapshot, or clearing in-memory active-session state, so all previously unlocked `Distracting` apps are immediately locked again before the next focus session can start and no stale `Temporary Unlock` can survive a crash or restart after session termination.

If persisting the cleared `Temporary Unlock` entries fails during session termination (whether completion or abandonment), the operation must fail with a storage error and leave in-memory active-session state, in-memory and on-disk `Temporary Unlock` state, the persisted active session snapshot, session history, and completion alarm state all unchanged (fail-closed) so subsequent completion reconciliation retries cleanly and an interrupted abandonment keeps the session active without corrupting history or cancelling the alarm.

- Example 1 (Persist while idle, relock on completion): Given `"YouTube"` completes a 60-second `Unlock Wait` and receives a `Temporary Unlock` while idle, restarting `unscreen` still displays `"Unlocked (1 session)"` for `"YouTube"` in `Manage Apps`; when the user starts a 30-minute focus session, `"YouTube"` appears in `All Apps` and launches; when the 30-minute session completes in the foreground (or expires in the background and is reconciled on next launch), all active `Temporary Unlock` entries are cleared and persisted before session history is recorded, the completion alarm is cancelled, or the active session snapshot is cleared, and `"YouTube"` returns to locked `Distracting`.
- Example 2 (Multiple unlocks relocked together on abandonment): Given both `"YouTube"` and `"Reddit"` earned separate 60-second `Temporary Unlock` exemptions while idle and the user starts a 30-minute focus session, both appear in `All Apps`; when the user abandons the session early, both `"YouTube"` and `"Reddit"` lose their `Temporary Unlock` together and return to locked `Distracting` before the next focus session can start.
- Example 3 (Completion storage failure is fail-closed): Given `"YouTube"` holds an active `Temporary Unlock` during a 30-minute focus session that finishes, if persisting the cleared `Temporary Unlock` entries to `launcher_config.json` fails with a storage error, session completion returns a storage error and leaves in-memory active-session state, the active session snapshot on disk, session history (no `Completed` log appended), completion alarm state, and `Temporary Unlock` state unchanged so subsequent reconciliation retries cleanly.
- Example 4 (Abandonment storage failure is fail-closed): Given `"YouTube"` holds an active `Temporary Unlock` during an active 30-minute focus session, if persisting the cleared `Temporary Unlock` entries to `launcher_config.json` fails with a storage error when the user abandons the session, abandonment returns a storage error and keeps the session active both in memory and on disk with its completion alarm intact, no `Abandoned` log appended to history, and `"YouTube"`'s `Temporary Unlock` unchanged.

---

## System Sequence Diagram (Unlock Wait & Auto-Relock)

```mermaid
sequenceDiagram
    actor User
    participant Unscreen
    participant Platform

    User->>Unscreen: Open Manage Apps while idle
    User->>Unscreen: Tap locked Distracting app
    Unscreen-->>User: Show Unlock Wait modal at 60s with confirm buttons disabled

    alt Interruption before confirming (Cancel, Back, Home, onPause, or screen lock)
        Platform-->>Unscreen: Lifecycle interruption or user cancel event
        Unscreen-->>User: Dismiss Unlock Wait modal and discard countdown progress
    else 60s continuous foreground wait completes
        Unscreen-->>User: Countdown reaches 0s and enable Unlock for 1 Session and Mark as Normal
        User->>Unscreen: Confirm Unlock for 1 Session
        Unscreen->>Platform: Persist Temporary Unlock atomically to local config
        Platform-->>Unscreen: Persistence succeeded
        Unscreen-->>User: Show Unlocked (1 session) status in Manage Apps
        User->>Unscreen: Start focus session
        Unscreen-->>User: Render ActiveSessionView with All Apps available
        User->>Unscreen: Open All Apps and tap temporarily unlocked app
        Unscreen->>Platform: Launch app
        alt Session completes or expires in background
            Platform-->>Unscreen: Session deadline reached or launch reconciliation
            Unscreen->>Platform: Clear all Temporary Unlock entries atomically before history, alarm cancel, or snapshot clear
            Unscreen-->>User: Show CompletionView with app relocked as Distracting
        else User abandons session
            User->>Unscreen: Confirm Abandon Session
            Unscreen->>Platform: Clear all Temporary Unlock entries atomically before history, alarm cancel, or snapshot clear
            Unscreen-->>User: Return to idle Home with app relocked as Distracting
        end
    end
```

---

## Gherkin Acceptance Scenarios

```gherkin
Feature: Session-Gated Minimalist Text-Only Launcher
  As a user trying to avoid reflexive phone scrolling
  I want unscreen to require an active focus session before launching apps
  So that unlocking my phone prompts intentional focus while keeping Work and Occasional tools calm and accessible

  Scenario: Idle Home screen shows only focus presets and secondary management actions
    Given no focus session is active
    And "Camera" has policy "Work"
    And "Maps" has policy "Occasional"
    When I view the Home screen
    Then I see the focus duration presets ("10m", "20m", "30m", "45m", "60m", "90m", "120m", "7h")
    And I see "Manage Apps" and "View History"
    And I do not see "Camera", "Maps", or "All Apps"
    And no app icons are rendered

  Scenario: AllApps navigation and app launches are rejected while idle
    Given no focus session is active
    And "Camera" has policy "Work"
    And "YouTube" has policy "Distracting"
    When a request is made to navigate to "All Apps" or launch "Camera" or "YouTube"
    Then each request fails with NoActiveSession
    And the platform launcher is never invoked

  Scenario: Active focus session on a fresh install omits empty Work and Occasional sections
    Given a 30-minute focus session is active
    And all installed apps have policy "Normal"
    When I view ActiveSessionView
    Then I see the live countdown, "All Apps", and "Quit"
    And I do not see "Work" or "Occasional"

  Scenario: Active focus session shows Work apps expanded and Occasional apps collapsed
    Given a 30-minute focus session is active
    And "Camera" has policy "Work"
    And "Maps" and "Notes" have policy "Occasional"
    When I view ActiveSessionView
    Then I see the "Work" section with "Camera" visible for 1-tap launch
    And I see the collapsed "Occasional (2)" drawer header
    And "Maps" and "Notes" are not visible until the drawer is toggled

  Scenario: Expanding and auto-collapsing the Occasional drawer
    Given a 30-minute focus session is active
    And "Maps" has policy "Occasional"
    When I tap "Occasional (1)" on ActiveSessionView
    Then "Maps" becomes visible
    When I tap "Maps"
    Then the platform launches "Maps" immediately
    And the Occasional drawer returns to collapsed state

  Scenario: Back press on Home collapses an open Occasional drawer before acting as a no-op
    Given a 30-minute focus session is active
    And the Occasional drawer is expanded on ActiveSessionView
    When the Android Back button is pressed
    Then the Occasional drawer collapses
    And ActiveSessionView remains in the foreground

  Scenario: Distracting apps are hard-hidden in All Apps during focus and never launchable
    Given a 30-minute focus session is active
    And "YouTube" has policy "Distracting"
    And "Camera" has policy "Work"
    And "Messages" has policy "Normal"
    When I tap "All Apps" on ActiveSessionView
    Then "Camera" and "Messages" are visible and launchable
    And "YouTube" is not present in the list
    When a launch is requested for "YouTube"
    Then the request fails with BlockedDuringFocus
    And the platform launcher is not invoked

  Scenario: Pressing Home during focus sub-view returns to ActiveSessionView and collapses Occasional drawer
    Given a 30-minute focus session is active
    And I am viewing "All Apps"
    When the Android Home button is pressed
    Then unscreen displays ActiveSessionView with the live countdown
    And the Occasional drawer is collapsed

  Scenario: Cycling policies in Manage Apps persists across restarts, requires Unlock Wait to leave Distracting, and migrates legacy Pinned entries
    Given no focus session is active
    And "YouTube" has policy "Normal"
    And "launcher_config.json" previously stored "Camera" as "Pinned"
    When the launcher initializes
    Then "Camera" has policy "Work"
    When I open "Manage Apps"
    And I tap "YouTube" three times
    Then "YouTube" cycles through "Work" -> "Occasional" -> "Distracting"
    And "launcher_config.json" is updated atomically with "Distracting"
    And on next launch "YouTube" retains policy "Distracting"
    When I open "Manage Apps" and tap locked "YouTube" once
    Then the 60-second Unlock Wait modal opens
    And "YouTube" remains locked "Distracting" until confirmed after 0 seconds

  Scenario: Completing the 60-second foreground wait unlocks for 1 session or marks Normal
    Given no focus session is active
    And "YouTube" is locked "Distracting"
    When I open "Manage Apps" and tap "YouTube"
    Then the Unlock Wait modal opens at 60 seconds with "Unlock for 1 Session" and "Mark as Normal" disabled
    When 60 continuous foreground seconds elapse
    Then both "Unlock for 1 Session" and "Mark as Normal" are enabled
    When I tap "Unlock for 1 Session"
    Then the modal closes
    And "YouTube" remains policy "Distracting" with an active Temporary Unlock
    And "Manage Apps" displays "Unlocked (1 session)" for "YouTube"
    And if I instead wait 60 continuous foreground seconds and tap "Mark as Normal"
    Then "YouTube" becomes "Normal" permanently and is omitted from persisted policies

  Scenario: Interrupting the 60-second wait cancels and resets progress
    Given no focus session is active
    And "YouTube" is locked "Distracting"
    And the Unlock Wait modal is open for "YouTube" with 15 seconds remaining
    When Android triggers onPause or screen lock
    Then the Unlock Wait modal is cancelled and dismissed
    When I return to "Manage Apps" after 60 seconds and tap "YouTube"
    Then the Unlock Wait modal starts fresh at 60 seconds

  Scenario: Back and Home cancel an open Unlock Wait modal before navigating
    Given no focus session is active
    And I am on "Manage Apps" with the Unlock Wait modal open for "YouTube"
    When I press Android Back once
    Then the Unlock Wait modal closes and I remain on "Manage Apps"
    And "YouTube" remains locked "Distracting"
    When I press Android Back again
    Then I return to idle Home
    When I reopen "Manage Apps", open the Unlock Wait modal, and press Android Home
    Then the Unlock Wait modal is cancelled with progress discarded and I return directly to idle Home

  Scenario: Manually re-locking a temporarily unlocked app takes 1 tap
    Given no focus session is active
    And "YouTube" is "Distracting" with an active Temporary Unlock
    When I open "Manage Apps" and tap "YouTube" once
    Then its Temporary Unlock is immediately revoked without opening Unlock Wait
    And "YouTube" returns to locked "Distracting"

  Scenario: Temporary Unlock persists while idle and auto-relocks on session completion or abandonment
    Given no focus session is active
    And "YouTube" and "Reddit" each hold an active Temporary Unlock
    When the launcher restarts while still idle
    Then "YouTube" and "Reddit" still display "Unlocked (1 session)" in "Manage Apps"
    When I start a 30-minute focus session and open "All Apps"
    Then "YouTube" and "Reddit" are visible in "All Apps" and launchable
    And "YouTube" and "Reddit" do not appear in "Work" or "Occasional"
    When the focus session completes, expires in background and reconciles on launch, or is abandoned
    Then both "YouTube" and "Reddit" lose their Temporary Unlock atomically before session history is recorded, completion alarms are cancelled, or the active session snapshot is cleared
    And both return to locked "Distracting" before the next focus session can start

  Scenario: Policy and Temporary Unlock changes are rejected during an active focus session
    Given a 30-minute focus session is active
    When a request is made to open "Manage Apps", start or confirm an Unlock Wait, change an app policy, or revoke a Temporary Unlock
    Then the operation fails with BlockedDuringFocus
    And "launcher_config.json" is unmodified

  Scenario: Alphabetical ordering excludes unscreen itself
    Given a 30-minute focus session is active
    And installed apps include "YouTube" (Normal), "Camera" (Work), "com.unscreen", and "alpha" (Normal)
    When I open "All Apps"
    Then the list is ordered case-insensitively: "alpha", "Camera", "YouTube"
    And "com.unscreen" is not listed
```
