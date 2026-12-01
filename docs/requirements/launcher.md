---
type: "Requirements"
title: "Unscreen Minimalist Launcher Requirements"
description: "Prescriptive behavioral rules (L1-L4, L6-L11) and acceptance scenarios for Unscreen's session-gated minimalist text-only Android Home launcher."
status: "accepted"
date: "2026-12-01"
tags: [requirements, bdd, launcher, android, focus]
generated: { by: "agent/thinker", at: "2026-12-01T02:40:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-01T02:40:00+08:00" }
---

# Unscreen Minimalist Launcher — BDD Requirements

Architecture Blueprint: [Launcher Subsystem Architecture](../architecture/launcher.md)  
Conformance Record: [Launcher Conformance Record](../verification/conformance-launcher.md)

## Terms

- **Home**: The root route (`PresetPickerView` when no focus session is active, or `ActiveSessionView` while a focus session is active).
- **Work**: An app policy designating primary utility apps shown always expanded on `ActiveSessionView` for 1-tap launch during focus.
- **Occasional**: An app policy designating secondary utility apps grouped inside the collapsible **Occasional Drawer** (`Occasional (<N>)`) on `ActiveSessionView`.
- **Normal**: The default policy for newly discovered apps, reachable in `All Apps` during an active focus session.
- **Distracting**: An app policy excluding an app from all launcher launch surfaces and preventing launch from `unscreen`.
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

### L4. Four-Tier App Policy Classification & Legacy Migration

Each installed app must be assigned one local policy from `{Work, Occasional, Normal, Distracting}`, defaulting to `Normal` for newly discovered apps. `Manage Apps` must cycle an app's policy deterministically in the order `Normal -> Work -> Occasional -> Distracting -> Normal`. Deserializing a legacy `"Pinned"` policy entry from `launcher_config.json` must map it to `Work`.

- Example: Given `"Camera"` starts as `Normal`, tapping `"Camera"` once in `Manage Apps` sets and persists `Work`, tapping again sets `Occasional`, tapping a third time sets `Distracting`, and tapping a fourth time sets `Normal`; loading `{"policies":{"com.example.camera":"Pinned"}}` yields policy `Work` for `"com.example.camera"`.

### L6. Distracting Apps Hard-Hidden & Unlaunchable

Apps classified as `Distracting` must not appear in `Work`, `Occasional`, or `All Apps` in any state, and must not be launchable from `unscreen` in any state (returning `Err(CoordinatorError::NoActiveSession)` while idle and `Err(CoordinatorError::BlockedDuringFocus)` while a focus session is active).

- Example: Given `"YouTube"` has policy `Distracting` and `"Camera"` has policy `Work`: while idle, `visible_apps()` omits `"YouTube"` and `request_app_launch("YouTube")` returns `Err(CoordinatorError::NoActiveSession)` without calling the platform launcher; during an active 30-minute focus session, `All Apps` lists `"Camera"` and omits `"YouTube"`, and `request_app_launch("YouTube")` returns `Err(CoordinatorError::BlockedDuringFocus)` without calling the platform launcher.

### L7. Home & Back Navigation Invariants

Pressing Android `Home` (`onNewIntent`) must close `FrictionDialog`, collapse the `Occasional Drawer`, and return to `Home` (`ActiveSessionView` if focusing, `PresetPickerView` if idle; `CompletionView` must remain visible if a session just completed). Pressing Android `Back` must dismiss `FrictionDialog` first if open, else dismiss `CompletionView` if visible, else return `All Apps`, `Manage Apps`, or `History` to `Home`, else on `Home` collapse the `Occasional Drawer` if expanded and otherwise perform a no-op without backgrounding `unscreen`.

- Example: Given a 30-minute focus session is active with the `Occasional Drawer` expanded on `ActiveSessionView`, when Android `Back` is pressed once, the `Occasional Drawer` collapses and `ActiveSessionView` remains displayed; pressing `Back` a second time leaves `ActiveSessionView` unchanged without backgrounding the app.

### L8. Air-Gapped Privacy & Atomic Local Persistence

Non-`Normal` app policies (`Work`, `Occasional`, `Distracting`) must be persisted locally in `launcher_config.json` via `JsonStore` atomic temp-file/sync/rename writes, and `Normal` entries must be omitted from the persisted map. `AndroidManifest.xml` must not declare any network permissions (`INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE`).

- Example: Given `"YouTube"` is set to `Distracting` and then cycled back to `Normal`, after persistence `"YouTube"` is absent from `launcher_config.json` on disk, and inspecting `AndroidManifest.xml` shows zero `INTERNET`, `ACCESS_NETWORK_STATE`, or `ACCESS_WIFI_STATE` permissions.

### L9. Active Session `Work` List & Collapsible `Occasional` Drawer

While a focus session is active, `ActiveSessionView` must display `Work` apps always expanded below the countdown for 1-tap launch, display `Occasional` apps behind a collapsible `Occasional (<N>)` drawer that starts collapsed, and display `All Apps` for non-`Distracting` apps. When `work_apps` is empty, `ActiveSessionView` must omit the `Work` section; when `occasional_apps` is empty, `ActiveSessionView` must omit the `Occasional (<N>)` drawer. The `Occasional Drawer` must auto-collapse upon launching any app, pressing `Home`, pressing `Back` on `Home`, activity `onPause`, navigating away from `Home`, or any session lifecycle transition.

- Example 1: Given a 30-minute focus session is active with `"Camera"` as `Work` and `"Maps"` as `Occasional`, `ActiveSessionView` shows `"WORK"` with `"Camera"` visible and `"OCCASIONAL (1)"` collapsed with `"Maps"` hidden; tapping `"OCCASIONAL (1)"` expands `"Maps"`, and tapping `"Maps"` launches `"Maps"` and collapses the drawer back to collapsed state.
- Example 2: Given a fresh install where all apps default to `Normal` (`work_apps` and `occasional_apps` are both empty), `ActiveSessionView` renders the countdown, `"All Apps"`, and `"Quit"`, and neither `"Work"` nor `"Occasional (0)"` is rendered.

### L10. Policy Lock During Active Focus

While a focus session is active, navigating to `Manage Apps` and modifying any app policy must be rejected with `BlockedDuringFocus` without mutating `launcher_config.json`.

- Example: Given a 30-minute focus session is active, attempting to navigate to `Manage Apps` or set `"YouTube"` to `Normal` returns `Err(CoordinatorError::BlockedDuringFocus)` and leaves `launcher_config.json` unchanged.

### L11. Session-Gated App Launch Enforcement

Requesting an app launch (`Work`, `Occasional`, or `Normal`) while no focus session is active must be rejected with `Err(CoordinatorError::NoActiveSession)` without invoking the platform launcher, and `visible_apps()` must return empty lists (`VisibleApps::default()`) while idle.

- Example: Given no focus session is active and `"Camera"` has policy `Work`, calling `visible_apps()` returns empty `work_apps`, `occasional_apps`, and `all_apps`, and calling `request_app_launch("Camera")` returns `Err(CoordinatorError::NoActiveSession)` without calling `platform.launch_app`.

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

  Scenario: Cycling policies in Manage Apps persists across restarts and migrates legacy Pinned entries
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

  Scenario: Policy changes are rejected during an active focus session
    Given a 30-minute focus session is active
    When a request is made to open "Manage Apps" or change an app policy
    Then the operation fails with BlockedDuringFocus
    And "launcher_config.json" is unmodified

  Scenario: Alphabetical ordering excludes unscreen itself
    Given a 30-minute focus session is active
    And installed apps include "YouTube" (Normal), "Camera" (Work), "com.unscreen", and "alpha" (Normal)
    When I open "All Apps"
    Then the list is ordered case-insensitively: "alpha", "Camera", "YouTube"
    And "com.unscreen" is not listed
```
