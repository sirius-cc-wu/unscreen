---
type: "Requirements"
title: "Unscreen Minimalist Launcher Requirements"
status: "draft"
generated:
  by: "thinker"
  at: "2026-11-16T01:10:00+08:00"
---

# Unscreen Minimalist Launcher — BDD Requirements

Governing Intent: [docs/intent/launcher.md](../intent/launcher.md)  
Governing Decisions: [ADR-001](../decisions/adr-001-cross-platform-architecture.md), [ADR-002](../decisions/adr-002-canonical-dioxus-mobile-architecture.md), [ADR-004](../decisions/adr-004-minimalist-launcher-architecture.md)

## Example Mapping Rules

- **Rule L1 (Home Screen Dual Utility):** When no focus session is active, the **Home** screen displays the focus duration presets (`10m`–`120m`), the user's **Pinned** utility apps (1-tap launch), and navigation actions for **All Apps**, **Manage Apps**, and **View History**.
- **Rule L2 (Pure Text-Only OLED Aesthetics):** All launcher views (`Home`, `All Apps`, `Manage Apps`, `Deliberate Pause`) render in pure OLED black (`#000000`) with text-only app labels—zero app icons, zero wallpapers, zero widgets, zero notification badges.
- **Rule L3 (Alphabetical Scrollable App List):** All launchable installed apps (excluding `com.unscreen` itself) are listed in deterministic case-insensitive alphabetical order by display label (`(label.to_lowercase(), label, package_name, activity_name)`) so the user can find apps by scrolling even when they forget an app's exact name.
- **Rule L4 (App Policy Classification):** Each installed app has a local policy: `Pinned` (shown on Home + All Apps, 1-tap launch), `Normal` (All Apps only, 1-tap launch), or `Distracting` (All Apps only, subject to friction). Newly discovered apps default to `Normal`.
- **Rule L5 (Deliberate 5-Second Pause Outside Focus):** When no focus session is active and the user taps a `Distracting` app in `All Apps`, the launcher opens `Deliberate Pause` with a 5-second monotonic countdown (`INV-01` in [ADR-001](../decisions/adr-001-cross-platform-architecture.md)). The explicit **Open `<App>`** button remains disabled until 5 seconds have elapsed; tapping **Cancel** aborts immediately and returns to `All Apps`. If the app loses foreground (`onPause`), any active `Deliberate Pause` is aborted.
- **Rule L6 (Hard-Hidden During Active Focus):** While a `FocusSession` is active, `ActiveSessionView` remains the primary screen with a subtle **All Apps** action for reaching utility apps (`Pinned` and `Normal`). All `Distracting` apps are **hard-hidden** (excluded from `All Apps` and rejected by launch), and **Manage Apps** is disabled (`BlockedDuringFocus`) so policies cannot be downgraded mid-session.
- **Rule L7 (Home & Back Navigation Invariants):** Pressing the Android Home button (`onNewIntent`) cancels any active `Deliberate Pause` and returns to `Home` (or `ActiveSessionView` if focusing; `CompletionView` is preserved if a session just completed). Pressing Android Back on root `Home` or `ActiveSessionView` is a no-op (never backgrounds the launcher); pressing Back in `All Apps`, `Manage Apps`, or `History` returns to `Home` (or `ActiveSessionView` if focusing), and pressing Back in `Deliberate Pause` aborts the pause and returns to `All Apps`.
- **Rule L8 (Air-Gapped Privacy & Atomic Local Persistence):** App policies (`Pinned`, `Distracting`) are persisted locally in `launcher_config.json` via `JsonStore` atomic writes (`INV-02` in [ADR-001](../decisions/adr-001-cross-platform-architecture.md)). `AndroidManifest.xml` MUST remain free of any network permissions (`INV-03`).

---

## Gherkin Acceptance Scenarios

### Feature: Minimalist Text-Only Launcher

```gherkin
Feature: Minimalist Text-Only Launcher
  As a user trying to avoid reflexive phone scrolling
  I want unscreen to act as a pure text-only Android Home launcher
  So that I see my focus timer and essential tools on unlock, while distracting apps require deliberate intent

  Scenario: Home screen shows focus presets, pinned apps, and navigation when idle
    Given no focus session is active
    And "Camera" and "Messages" are configured as Pinned
    When I view the Home screen
    Then I see the focus duration presets ("10m", "20m", "30m", "45m", "60m", "90m", "120m")
    And I see "Camera" and "Messages" as text-only launch items
    And I see "All Apps", "Manage Apps", and "View History" navigation actions
    And no app icons are rendered

  Scenario: Tapping a Pinned or Normal app launches it immediately
    Given no focus session is active
    And "Camera" has policy "Pinned"
    When I tap "Camera"
    Then the platform launches "Camera" immediately without a countdown

  Scenario: Tapping a Distracting app outside focus triggers a 5-second deliberate pause
    Given no focus session is active
    And "YouTube" has policy "Distracting"
    When I tap "YouTube" in All Apps
    Then "YouTube" is not launched immediately
    And I see the Deliberate Pause screen for "YouTube" counting down from 5 seconds
    And the "Open YouTube" button is disabled until 5 seconds have elapsed

  Scenario: Completing the 5-second pause allows launching the Distracting app
    Given I am on the Deliberate Pause screen for "YouTube"
    When 5 seconds have elapsed
    And I tap "Open YouTube"
    Then the platform launches "YouTube"
    And the UI resets back to the Home screen

  Scenario: Canceling or pressing Back during the 5-second pause returns to All Apps
    Given I am on the Deliberate Pause screen for "YouTube"
    When I tap "Cancel"
    Then "YouTube" is not launched
    And I return to All Apps

  Scenario: Distracting apps are hard-hidden during an active focus session
    Given a 30-minute focus session is active
    And "YouTube" has policy "Distracting"
    And "Camera" has policy "Pinned"
    When I tap "All Apps" on ActiveSessionView
    Then "Camera" is visible and launchable
    And "YouTube" is not present in the list

  Scenario: Pressing Home during an active focus session returns to the countdown
    Given a 30-minute focus session is active
    And I am viewing "All Apps"
    When the Android Home button is pressed
    Then unscreen displays ActiveSessionView with the live countdown

  Scenario: Changing an app policy in Manage Apps persists across restarts
    Given no focus session is active
    And "YouTube" has policy "Normal"
    When I open "Manage Apps"
    And I set "YouTube" to "Distracting"
    Then "launcher_config.json" is updated atomically
    And on next launch "YouTube" retains policy "Distracting"

  Scenario: Alphabetical ordering excludes unscreen itself
    Given installed apps include "YouTube", "Camera", "com.unscreen", and "alpha"
    When I open "All Apps"
    Then the list is ordered case-insensitively: "alpha", "Camera", "YouTube"
    And "com.unscreen" is not listed
```
