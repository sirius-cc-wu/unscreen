---
type: "Decision"
title: "ADR-006: Session-Gated App Launching, Work/Occasional Split, and Retirement of Deliberate Pause"
description: "Gate all app launching behind an active focus session, replace AppPolicy::Pinned with Work and collapsible Occasional tiers with serde migration, and retire the idle DeliberatePause workflow"
status: "accepted"
generated:
  by: "thinker"
  at: "2026-12-01T01:45:00+08:00"
tags: [adr, architecture, rust, dioxus, android, launcher, focus]
---

# ADR-006: Session-Gated App Launching, Work/Occasional Split, and Retirement of Deliberate Pause

Governs evolution of [ADR-004](adr-004-minimalist-launcher-architecture.md) (extending [ADR-001](adr-001-cross-platform-architecture.md), [ADR-002](adr-002-canonical-dioxus-mobile-architecture.md), and [ADR-005](adr-005-vendored-dioxus-lifecycle-recovery.md)).

## Context & Problem Statement

Under [ADR-004](adr-004-minimalist-launcher-architecture.md), the idle `Home` screen (`PresetPickerView`) displayed `Pinned` apps and an `All Apps` entry alongside focus presets, and classified non-`Normal` apps into only `Pinned` or `Distracting`. Real-world daily-driver usage revealed three friction points:

1. **Uncommitted Phone Unlock:** Showing `Pinned` apps and `All Apps` on idle `PresetPickerView` still permitted launching apps without committing to a focus session first.
2. **Flat Pinned List:** Mixing daily high-frequency work tools with occasional utility apps in one `Pinned` list cluttered `ActiveSessionView` and pushed footer actions below the fold.
3. **Obsolete Idle Deliberate Pause:** Once app launching (`Work`, `Occasional`, and `All Apps`) is gated behind an active `FocusSession` and `Distracting` apps remain hard-hidden during active focus, no UI path remains to launch a `Distracting` app outside focus.

---

## Decision Outcome

D1. **Active-Session Gate for App Launching.** When no focus session is active, `PresetPickerView` must display only the discrete focus presets (`10m`–`120m`), `Manage Apps`, and `View History`; it must not display app launch items or `All Apps`, and `AllAppsView` must not be rendered while idle. All app launch visibility and execution (`visible_apps`, `AllApps` route navigation, and `request_app_launch`) must require an active `FocusSession` (`Err(CoordinatorError::NoActiveSession)` when idle).
Decided by Sirius Wu on 2026-12-01. Reason: Unlocking the phone must prompt an intentional focus commitment before opening any app.

D2. **Four-Tier `AppPolicy` with Backward-Compatible Migration.** `AppPolicy` must define four variants: `Work`, `Occasional`, `Normal` (default, omitted from `launcher_config.json` on write), and `Distracting`. `ManageAppsView` must cycle policies deterministically `Normal -> Work -> Occasional -> Distracting -> Normal`. Deserializing legacy `"Pinned"` entries in `launcher_config.json` must map them to `AppPolicy::Work` via `#[serde(alias = "Pinned")]`.
Decided by Sirius Wu on 2026-12-01. Reason: Separating primary work tools from occasional utilities keeps the focus screen calm while preserving existing user policy files without data loss.

D3. **Expanded `Work` List & Collapsible Auto-Reset `Occasional` Drawer.** During an active focus session, `ActiveSessionView` must render `Work` apps always expanded below the countdown for 1-tap launch and `Occasional` apps inside a collapsible `Occasional (<N>)` drawer that starts collapsed. `SessionCoordinator` must auto-collapse the `Occasional` drawer (`occasional_drawer_open = false`) on app launch, `Home` press, `Back` press on `Home`, activity `onPause`, navigation away from `Home`, and session lifecycle transitions (`start_session`, `tick` completion, `abandon`, `dismiss_completion`, and `restore_on_launch` on `Resumed` or `CompletedJustNow`).
Decided by Sirius Wu on 2026-12-01. Reason: Infrequently needed utilities remain accessible without visual clutter and never linger expanded across task switches.

D4. **Hard-Hidden `Distracting` Apps & Retirement of `DeliberatePause`.** Apps classified as `Distracting` must not appear in `Work`, `Occasional`, or `All Apps` during an active focus session, and must not be launchable from `unscreen` in any state (neither idle nor focusing). The idle 5-second `DeliberatePause` workflow (former `Rule L5`, `OC-L5`, `OC-L5b`) is retired from the specification; removal of dormant `DeliberatePause` symbols and enforcing the idle launch/route guard inside `SessionCoordinator` are tracked in [conformance-launcher.md](../verification/conformance-launcher.md).
Decided by Sirius Wu on 2026-12-01. Reason: Session-gated launching supersedes the idle 5-second countdown rather than preserving a split-brain bypass path.

---

## Consequences

- **Positive:** Every phone unlock funnels through a deliberate focus duration choice; `ActiveSessionView` highlights essential `Work` tools while tucking `Occasional` tools behind a self-collapsing drawer; legacy `launcher_config.json` `"Pinned"` entries migrate transparently on read.
- **Trade-off:** Launching a `Distracting` app intentionally now requires reclassifying it in `Manage Apps` while idle (or switching system launchers), rather than waiting 5 seconds on an idle pause screen.
- **Follow-Up:** Dormant `DeliberatePause` UI/coordinator code and coordinator-level idle guards remain tracked for cleanup in [conformance-launcher.md](../verification/conformance-launcher.md).
