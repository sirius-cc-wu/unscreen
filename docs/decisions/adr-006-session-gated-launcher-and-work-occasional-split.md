---
type: "Architecture Decision"
title: "ADR-006: Session-Gated App Launching, Work/Occasional Split, and Retirement of Deliberate Pause"
description: "Gate all app launching behind an active focus session, replace AppPolicy::Pinned with Work and collapsible Occasional tiers with serde migration, and retire the idle DeliberatePause workflow."
id: "ADR-006"
status: "accepted"
date: "2026-12-01"
supersedes: ""
superseded_by: ""
tags: [architecture, decision, rust, dioxus, android, launcher, focus]
generated: { by: "agent/thinker", at: "2026-12-01T02:40:00+08:00" }
verified: { by: "human:sirius", at: "2026-12-01T02:40:00+08:00" }
---

# ADR-006: Session-Gated App Launching, Work/Occasional Split, and Retirement of Deliberate Pause

Status: accepted

Date: 2026-12-01

Amends: [ADR-004](adr-004-minimalist-launcher-architecture.md) (Sections 2–3 `foreground_epoch` and Sections 4–5).

Amended on 2026-12-22 by [ADR-008](adr-008-distracting-unlock-wait-and-auto-relock.md) (D2, D4, and I2).

## Context

Under [ADR-004](adr-004-minimalist-launcher-architecture.md), idle `Home` (`PresetPickerView`) displayed `Pinned` apps and `All Apps` alongside focus presets and grouped all quick-launch apps under a single `Pinned` tier. Daily-driver usage showed that idle launch entries enabled opening apps without committing to a focus session, while a flat `Pinned` list mixed primary work apps with occasional utilities. Once app launching is gated behind an active `FocusSession` and `Distracting` apps remain hard-hidden during focus, the idle 5-second `DeliberatePause` path becomes unreachable.

## Decision

D1. **Active-Session Gate for App Launching.** When no focus session is active, `PresetPickerView` must display only focus presets (`10m`–`120m`), `Manage Apps`, and `View History`, without app launch items or `All Apps`. All app launch visibility and execution (`visible_apps`, `AllApps` route navigation, and `request_app_launch`) must require an active `FocusSession` (`Err(CoordinatorError::NoActiveSession)` when idle).
Decided by Sirius Wu on 2026-12-01. Reason: Unlocking the phone must prompt an intentional focus commitment before opening any app.

D2. **Four-Tier `AppPolicy` with Backward-Compatible Migration.** `AppPolicy` defines `Work`, `Occasional`, `Normal` (default, omitted from `launcher_config.json` on write), and `Distracting`. `ManageAppsView` cycles policies deterministically `Normal -> Work -> Occasional -> Distracting -> Normal`. Deserializing legacy `"Pinned"` entries in `launcher_config.json` maps them to `AppPolicy::Work` via `#[serde(alias = "Pinned")]`.
Decided by Sirius Wu on 2026-12-01. Reason: Separating primary work tools from occasional utilities keeps the focus screen calm while migrating existing config files without data loss.

D3. **Expanded `Work` List & Collapsible Auto-Reset `Occasional` Drawer.** During an active focus session, `ActiveSessionView` renders `Work` apps always expanded below the countdown for 1-tap launch and `Occasional` apps inside a collapsible `Occasional (<N>)` drawer that starts collapsed, omitting the `Work` section when `work_apps` is empty and omitting the `Occasional (<N>)` drawer when `occasional_apps` is empty. `SessionCoordinator` sets `occasional_drawer_open = false` on app launch, `Home` press, `Back` press on `Home`, activity `onPause`, navigation away from `Home`, and session lifecycle transitions (`start_session`, `tick` completion, `abandon`, `dismiss_completion`, and `restore_on_launch` on `Resumed` or `CompletedJustNow`).
Decided by Sirius Wu on 2026-12-01. Reason: Infrequent utilities remain accessible without clutter, fresh installs stay uncluttered, and drawers never stay expanded across task switches.

D4. **Hard-Hidden `Distracting` Apps & Retirement of `DeliberatePause` and `foreground_epoch`.** Apps classified as `Distracting` must not appear in `Work`, `Occasional`, or `All Apps` and must not be launchable from `unscreen` in any state (`Err(CoordinatorError::NoActiveSession)` while idle; `Err(CoordinatorError::BlockedDuringFocus)` during active focus). The idle 5-second `DeliberatePause` workflow (`Rule L5`, `OC-L5`, `OC-L5b`) and `PlatformServices::foreground_epoch()` / `FOREGROUND_EPOCH` (whose sole consumer was `PendingDeliberatePause`) are retired.
Decided by Sirius Wu on 2026-12-01. Reason: Session-gated launching supersedes the idle 5-second countdown rather than leaving a bypass path or dead port surface.

### Invariants

- **I1 (No Idle Launch Path):** Idle state must expose zero app launch surfaces (`visible_apps()` returns `VisibleApps::default()`, `navigate_to(ViewRoute::AllApps)` and `request_app_launch` reject idle calls with `NoActiveSession`).
- **I2 (Distracting Unreachability):** `Distracting` apps never invoke `PlatformServices::launch_app` in any coordinator state.
- **I3 (Legacy Config Compatibility):** Existing `launcher_config.json` `"Pinned"` entries remain valid `AppPolicy::Work` entries without manual migration.

## Consequences

- Every phone unlock funnels through a focus preset choice; `ActiveSessionView` highlights essential `Work` tools while keeping `Occasional` tools behind a self-collapsing drawer; legacy `"Pinned"` configs migrate transparently on read.
- Intentionally opening a `Distracting` app requires reclassifying it in `Manage Apps` while idle or switching system launchers.
- Dormant `DeliberatePause` code removal and coordinator-level idle guards are tracked in [conformance-launcher.md](../verification/conformance-launcher.md).

## Trace

- Blueprint: [`docs/architecture/launcher.md`](../architecture/launcher.md) *(consolidates former standalone `docs/contracts/launcher.md`)*
- Requirements: [`docs/requirements/launcher.md`](../requirements/launcher.md)
- Amended ADR: [`ADR-004`](adr-004-minimalist-launcher-architecture.md)
- Conformance Record: [`docs/verification/conformance-launcher.md`](../verification/conformance-launcher.md)
