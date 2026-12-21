---
type: "Execution Plan"
title: "Distracting Unlock Wait & 1-Session Auto-Relock"
description: "Ephemeral just-in-time execution brief for implementing the 60-second foreground-only UnlockWait modal and fail-closed 1-session auto-relock."
status: "ready"
date: "2026-12-22"
tags: [execution, launcher, unlock-wait, auto-relock]
generated: { by: "agent/thinker", at: "2026-12-22T04:12:00+08:00" }
---

# Execution Brief: 60s Foreground Unlock Wait & 1-Session Auto-Relock

*(Ephemeral Stage 4 brief — delete after Gate 2 qualification.)*

## Governing Specifications

- Requirements (locked, PR #11 `e9bfe04`): [`docs/requirements/launcher.md`](../requirements/launcher.md) — `L4`, `L6`, `L7`, `L8`, `L9`, `L10`, `L12`, `L13`
- Living Architecture (locked, PR #12 `7cfccc9`): [`docs/architecture/launcher.md`](../architecture/launcher.md) — `A1`–`A6`, `OC-L2..L4`, `OC-L6..L12`, and approved `## Pending ADR Supersessions` for `ADR-006` (`D2`, `D4`, `I2`)

## Explicit File Scope

**Production code (`crates/`):**
- `crates/unscreen-core/src/models.rs`
- `crates/unscreen-core/src/storage.rs`
- `crates/unscreen-core/src/lib.rs`
- `crates/unscreen-app/src/coordinator.rs`
- `crates/unscreen-app/src/components/unlock_wait_dialog.rs` *(new)*
- `crates/unscreen-app/src/components/mod.rs`
- `crates/unscreen-app/src/views/manage_apps_view.rs`
- `crates/unscreen-app/src/lib.rs`

**Tests (`crates/`):**
- `crates/unscreen-core/tests/domain_tests.rs`
- `crates/unscreen-core/tests/storage_tests.rs`
- `crates/unscreen-app/tests/unlock_wait_tests.rs` *(new — split out so `coordinator_tests.rs` does not grow further)*
- `crates/unscreen-app/tests/view_tests.rs` *(targeted update)*
- `crates/unscreen-app/tests/coordinator_tests.rs` *(targeted update)*

**Forbidden paths (do NOT touch):** `android/` (`MainActivity.kt` must NOT set `FLAG_KEEP_SCREEN_ON`), `docs/requirements/`, `docs/architecture/`, `docs/decisions/`, `docs/verification/`, `docs/execution/`, `vendor/`.

## Stage 4 Implementation Watchpoints

1. **`FocusSession::evaluate_tick` mutates in-place:** Do not call `evaluate_tick` directly on `self.active_session.as_mut()` or `.take()` before `save_launcher_config` succeeds; evaluate on a clone (or check `current_epoch_secs >= session.target_end_epoch_secs`) so failed storage during `tick`, `restore_on_launch`, or `abandon` leaves `self.active_session` byte-for-byte unchanged (`SessionState::Active` with original `last_known_remaining_secs`).
2. **Zero-write guard on session termination:** Skip writing `launcher_config.json` in `tick`, `restore_on_launch`, and `abandon` when `!self.launcher_config.has_temporary_unlocks()`.
3. **`OC-L3` (`set_app_policy`):** Short-circuit `current == policy` -> `Ok(())` without writing disk or disturbing `temporary_unlocks`; enforce strict `1. InvalidPackageName > 2. BlockedDuringFocus > 3. UnlockWaitRequired` precedence.
4. **`OC-L10` / `OC-L11`:** Enforce `1. InvalidPackageName > 2. BlockedDuringFocus > ...` on `begin_unlock_wait` and `revoke_temporary_unlock`; in `confirm_unlock_wait`, check `self.active_session.is_some()` before inspecting `self.active_unlock_wait`, and borrow `self.active_unlock_wait` (never `.take()`) before `save_launcher_config(&updated)?` so a storage failure leaves the modal open at `0`s.
5. **`OC-L4` (`request_app_launch`):** Check `self.active_session.is_none()` first (`NoActiveSession`), then block `AppPolicy::Distracting` only when `!self.launcher_config.is_temporarily_unlocked(&app.package_name)`.
6. **`SessionCoordinator::tick` while idle & `!is_foreground()`:** Keep `if !self.platform.is_foreground() { return Ok(None); }` ahead of the `active_unlock_wait` branch, returning `Ok(None)` when advancing an idle `UnlockWait`.
7. **Overflow-safe `UnlockWait` cancellation (`OC-L9`):** In `should_apply_nav_event` and `handle_nav_event`, handle `Pause` (`on_pause_lifecycle`) and `Resume` (`cancel_unlock_wait` when `active_unlock_wait.is_some()`) before `tick(now_secs)` runs in `reconcile_nav_wakeup`.
8. **Defensive `LauncherConfig::is_temporarily_unlocked` & `restore_on_launch` `Idle` cleanup:** Check `self.policy_for(pkg) == AppPolicy::Distracting && self.temporary_unlocks.contains(pkg)` inside `is_temporarily_unlocked`; clear `self.active_unlock_wait = None` before returning `Ok(SessionRestoreResult::Idle)` in `restore_on_launch`.
9. **Stale `UnlockWaitDialog` `error_message`:** In `App()` (`lib.rs`), reset any local `unlock_wait_error` signal on `begin_unlock_wait` AND whenever `active_unlock_wait.is_none()` so Android `Back`/`Home`/`onPause` cancellations never leak a stale storage error into a reopened modal.
10. **Existing tests:** Update `crates/unscreen-app/tests/view_tests.rs` (old `next_app_policy(AppPolicy::Distracting) == AppPolicy::Normal` assertion and `ManageAppsView` props) and `crates/unscreen-app/tests/coordinator_tests.rs` (`set_app_policy` during focus / `UnlockWaitRequired`).

## Builder Contracts & Verification

- **Mode A TDD:** Write/update failing tests first for core domain, storage, coordinator, and view rules; implement minimal pure code; refactor cleanly.
- **Pure Production API:** Zero `#[cfg(test)]` hooks in `src/`, zero `#[allow(dead_code)]`, zero inline comments inside function/method bodies (use docstrings `///` on types/methods only).
- **Test Hygiene & Naming:** Extract a shared test fixture/driver in `unlock_wait_tests.rs` (`>=3` tests sharing setup), use deterministic timestamps (no sleeps/real clocks), and use enduring domain names (no `Slice`, `Task`, `Phase`, or `Finding` identifiers).
- **Verification commands (both must exit `0` with zero warnings):**
  ```bash
  RUSTFLAGS="-D warnings" cargo test --workspace
  RUSTFLAGS="-D warnings" cargo clippy --workspace --all-targets -- -D warnings
  ```
- **Git hygiene:** Stage ONLY explicit `crates/` paths (`git add crates/...`), never `git add .` or `git add -A`. Commit with `feat(launcher): add 60s foreground unlock wait and 1-session auto-relock`.
