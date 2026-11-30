---
type: "Verification"
title: "Launcher Conformance Record (ba49b3f)"
description: "Conformance matrix for launcher requirements (L1-L4, L6-L11), native architecture rules (A1-A5), and coordinator contracts at commit ba49b3f closing GAP-1, GAP-2, and GAP-4."
status: "accepted"
date: "2026-12-01"
tags: [verification, conformance, launcher]
generated: { by: "agent/thinker", at: "2026-12-01T03:48:00+08:00" }
verified: { by: "process:gate2-goldfish", at: "2026-12-01T03:48:00+08:00" }
---

# Launcher Conformance Record (`ba49b3f`)

**Baseline:** `ba49b3f` (`chore/launcher-conformance-cleanup`, closing `GAP-1`, `GAP-2`, and `GAP-4` atop `v0.4.1` / `4577ede`)  
**Specifications:** [ADR-004](../decisions/adr-004-minimalist-launcher-architecture.md), [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md), [Launcher Requirements](../requirements/launcher.md), [Launcher Architecture](../architecture/launcher.md)  
**Qualification Receipt:** [Gate 2 Qualification Report](qualification-launcher-conformance-cleanup.md)

---

## Rule, Architecture & Contract Conformance

| ID | Status | Evidence | Gap | Follow-up owner |
| :--- | :--- | :--- | :--- | :--- |
| `L1` | Conforms | `crates/unscreen-app/src/views/preset_view.rs:7-61`; `crates/unscreen-app/src/lib.rs:50-91, 203-211`; `crates/unscreen-app/src/coordinator.rs:362-374` | — | — |
| `L2` | Conforms | `crates/unscreen-app/src/views/preset_view.rs:14`; `active_view.rs:56`; `all_apps_view.rs:14`; `manage_apps_view.rs:33` | — | — |
| `L3` | Conforms | `crates/unscreen-core/src/models.rs:242-253` | — | — |
| `L4` | Conforms | `crates/unscreen-core/src/models.rs:210-217` (`#[serde(alias = "Pinned")]`); `crates/unscreen-app/src/views/manage_apps_view.rs:7-23, 49-52` | — | — |
| `L6` | Conforms | `crates/unscreen-app/src/coordinator.rs:389-410, 433-446`; `crates/unscreen-app/src/lib.rs:70-91` | — | — |
| `L7` | Conforms | `android/app/src/main/kotlin/com/unscreen/MainActivity.kt:64-73`; `crates/unscreen-app/src/coordinator.rs:87-91, 449-471` | — | — |
| `L8` | Conforms | `crates/unscreen-core/src/models.rs:232-238`; `crates/unscreen-core/src/storage.rs:26, 42-64, 137-158`; `android/app/src/main/AndroidManifest.xml:1-20` | — | — |
| `L9` | Conforms | `crates/unscreen-app/src/views/active_view.rs:35-123`; `crates/unscreen-app/src/coordinator.rs:87-91, 309-316, 369-371, 444, 468, 474-476` | — | — |
| `L10` | Conforms | `crates/unscreen-app/src/coordinator.rs:363-365, 421-423` | — | — |
| `L11` | Conforms | `crates/unscreen-app/src/lib.rs:50-91, 203-211`; `crates/unscreen-app/src/coordinator.rs:389-392, 434-436` | — | — |
| `A1` | Conforms | `crates/unscreen-core/Cargo.toml:7-10`; `crates/unscreen-core/src/ports.rs:9-24, 55-102` | — | — |
| `A2` | Conforms | `crates/unscreen-app/src/platform/android.rs:513-641`; `crates/unscreen-app/src/platform/desktop.rs:53-91`; `crates/unscreen-app/src/coordinator.rs:377-380` | — | — |
| `A3` | Conforms | `android/app/src/main/kotlin/com/unscreen/MainActivity.kt:50-73`; `crates/unscreen-core/src/ports.rs:9-24`; `crates/unscreen-app/src/platform/android.rs:48-56, 71-114, 488-491, 719-725` | — | — |
| `A4` | Conforms | `android/app/src/main/AndroidManifest.xml:1-20, 36-41` | — | — |
| `A5` | Conforms | `crates/unscreen-app/src/coordinator.rs:548-563` | — | — |
| `Core Types` | Conforms | `crates/unscreen-core/src/models.rs:202-253`; `crates/unscreen-core/src/ports.rs:9-34`; `crates/unscreen-app/src/coordinator.rs:11-54` | — | — |
| `Lifecycle & Render` | Conforms | `crates/unscreen-app/src/coordinator.rs:72-254`; `crates/unscreen-app/src/lib.rs:110-249` | — | — |
| `should_apply_nav_event` | Conforms | `crates/unscreen-app/src/coordinator.rs:326-342` | — | — |
| `navigate_to` | Conforms | `crates/unscreen-app/src/coordinator.rs:362-374` | — | — |
| `OC-L1` | Conforms | `crates/unscreen-app/src/coordinator.rs:377-385, 495-511` | — | — |
| `OC-L2` | Conforms | `crates/unscreen-app/src/coordinator.rs:32-37, 389-410` | — | — |
| `OC-L3` | Conforms | `crates/unscreen-app/src/coordinator.rs:413-430` | — | — |
| `OC-L4` | Conforms | `crates/unscreen-app/src/coordinator.rs:433-446` | — | — |
| `OC-L6` | Conforms | `crates/unscreen-app/src/coordinator.rs:87-91, 449-451` | — | — |
| `OC-L7` | Conforms | `crates/unscreen-app/src/coordinator.rs:454-471` | — | — |
| `OC-L8` | Conforms | `crates/unscreen-app/src/coordinator.rs:474-476` | — | — |
| `OC-L9` | Conforms | `crates/unscreen-app/src/coordinator.rs:531-563` | — | — |

---

## Tracked Follow-Up Gaps

- **`GAP-1` (Closed at `ba49b3f`):** Retired `DeliberatePause` and `foreground_epoch` / `FOREGROUND_EPOCH` symbols removed across `unscreen-core` and `unscreen-app` ([Gate 2 Qualification Report](qualification-launcher-conformance-cleanup.md)).
- **`GAP-2` (Closed at `ba49b3f`):** Coordinator-level `CoordinatorError::NoActiveSession` guard on `navigate_to(ViewRoute::AllApps)` and `request_app_launch`, idle `VisibleApps::default()`, and updated host tests verified at `ba49b3f` ([Gate 2 Qualification Report](qualification-launcher-conformance-cleanup.md)).
- **`GAP-3` (Runtime Verification Harness Advisory):** In `scripts/verify-device.sh:211-219`, `prove-lifecycle` taps `"All Apps"` without scrolling first, which can fail if enough `WORK` apps are configured to push the footer below the fold (as noted in [active-focus-session.md](../ui/surface-map/active-focus-session.md)); `Occasional (<N>)` drawer expand/collapse and `Manage Apps` 4-tier policy cycling are not yet covered by automated `verify-device.sh` commands.
- **`GAP-4` (Closed at `ba49b3f`):** Bounded 64-entry `enqueue_nav_event` and `requeue_nav_event` (drop-stale-incoming-when-full) implemented in `unscreen_core::ports`, wired into `AndroidPlatformServices` and `MockPlatformServices`, and verified by host tests ([Gate 2 Qualification Report](qualification-launcher-conformance-cleanup.md)).

---

## Retired Rules & Contracts Traceability

Historical execution and qualification artifacts ([qualification-s4.md](qualification-s4.md)–[qualification-s6.md](qualification-s6.md)) reference launcher rules and a standalone `docs/contracts/launcher.md` file from [ADR-004](../decisions/adr-004-minimalist-launcher-architecture.md) prior to [ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) and the 4-layer document taxonomy consolidation:

| Retired Identifier / Artifact | Disposition | Governing Reference |
| :--- | :--- | :--- |
| `Rule L5` (Idle 5-second `DeliberatePause`) | Retired; `Distracting` apps are unlaunchable from `unscreen` in all states | [ADR-006 D4](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) |
| `OC-L5` (`confirm_deliberate_pause`) | Retired and removed at `ba49b3f` (`GAP-1`) | [ADR-006 D4](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) |
| `OC-L5b` (`cancel_deliberate_pause`) | Retired and removed at `ba49b3f` (`GAP-1`) | [ADR-006 D4](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) |
| `PlatformServices::foreground_epoch` / `FOREGROUND_EPOCH` | Retired and removed at `ba49b3f` (`GAP-1`) | [ADR-006 D4](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md) |
| `docs/contracts/launcher.md` | Consolidated into Layer 2b living architecture | [Launcher Architecture](../architecture/launcher.md) |
