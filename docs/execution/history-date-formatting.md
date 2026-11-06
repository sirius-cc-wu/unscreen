---
type: "Execution"
title: "Execution Plan: History Relative Date Formatting"
description: "Vertical testable slices to implement Howard Hinnant's civil calendar algorithm in unscreen-core and render human-readable bucket labels (Today, Yesterday, YYYY-MM-DD) in HistoryView."
status: "draft"
generated:
  by: "eg-think"
  at: "2026-11-07T02:16:30+08:00"
verified:
  by: "unverified"
  at: "2026-11-07T02:16:30+08:00"
tags: [execution, slices, history, calendar, ui]
---

# Execution Plan: History Relative Date Formatting

## Dependency Graph & Ordering Policy
Slices MUST be implemented and merged in strict bottom-up dependency order ($S_1 \to S_2$).

```mermaid
graph TD
    S1["Slice 1: Pure Civil Calendar Math & Formatter (unscreen-core)"] --> S2["Slice 2: HistoryView UI Integration & Verification (unscreen-app)"]
```

---

## Slice S1: Pure Civil Calendar Math & Relative Formatter in `unscreen-core`

* **Scope**: Implement `epoch_secs_to_epoch_day`, `epoch_day_to_civil_date`, and `format_relative_epoch_day` in `crates/unscreen-core/src/history.rs`. Refactor `aggregate_daily_totals` to use `epoch_secs_to_epoch_day`. Re-export all three functions in `crates/unscreen-core/src/lib.rs`.
* **Formal Function Signatures**:
  ```rust
  pub fn epoch_secs_to_epoch_day(epoch_secs: u64, local_timezone_offset_secs: i32) -> i64;
  pub fn epoch_day_to_civil_date(epoch_day: i64) -> (i32, u32, u32);
  pub fn format_relative_epoch_day(date_epoch_day: i64, current_epoch_day: i64) -> String;
  ```
* **Target Files**:
  - `crates/unscreen-core/src/history.rs` (modify)
  - `crates/unscreen-core/src/lib.rs` (modify - re-export functions)
  - `crates/unscreen-core/tests/domain_tests.rs` (modify - add calendar conversion tests)
* **Contract Anchors**:
  - `Operation Contract 11` in `docs/contracts/unscreen.md`
  - Invariants `INV-01`, `INV-02` in `docs/decisions/adr-003-zero-dependency-civil-date-formatting.md`
* **Acceptance Criteria (Automated)**:
  - [ ] **AC-1.1**: Given `epoch_day = 0`, When `epoch_day_to_civil_date` is called, Then it returns `(1970, 1, 1)`.
  - [ ] **AC-1.2**: Given `epoch_day = 20764`, When `epoch_day_to_civil_date` is called, Then it returns `(2026, 11, 7)`.
  - [ ] **AC-1.3**: Given `epoch_day = -1`, When `epoch_day_to_civil_date` is called, Then it returns `(1969, 12, 31)`.
  - [ ] **AC-1.4**: Given boundary leap years and century non-leap years:
    - `epoch_day_to_civil_date(11015)` returns `(2000, 2, 28)`.
    - `epoch_day_to_civil_date(11016)` returns `(2000, 2, 29)` (leap day).
    - `epoch_day_to_civil_date(11017)` returns `(2000, 3, 1)`.
    - `epoch_day_to_civil_date(47540)` returns `(2100, 2, 28)`.
    - `epoch_day_to_civil_date(47541)` returns `(2100, 3, 1)` (century non-leap year).
  - [ ] **AC-1.5**: Given `date_epoch_day == current_epoch_day` (`20764, 20764`), When `format_relative_epoch_day` is called, Then it returns `"Today"`.
  - [ ] **AC-1.6**: Given `date_epoch_day == current_epoch_day - 1` (`20763, 20764`), When `format_relative_epoch_day` is called, Then it returns `"Yesterday"`.
  - [ ] **AC-1.7**: Given past date `date_epoch_day == current_epoch_day - 2` (`20762, 20764`), When `format_relative_epoch_day` is called, Then it returns `"2026-11-05"`.
  - [ ] **AC-1.8**: Given future date `date_epoch_day == current_epoch_day + 1` (`20765, 20764`), When `format_relative_epoch_day` is called, Then it returns `"2026-11-08"`.
  - [ ] **AC-1.9**: Given `epoch_secs = 1000` and `offset = 28800` (UTC+8), When `epoch_secs_to_epoch_day` is called, Then it returns `0`; Given `epoch_secs = 80000` and `offset = 28800`, it returns `1`.
  - [ ] **AC-1.10**: Verified via `cargo test -p unscreen-core`.
* **Builder Staging Invariant**: Stage only `crates/unscreen-core/src/` and `crates/unscreen-core/tests/`. Never stage `docs/decisions/` or `docs/verification/`. Sweeping commands (`git add .`, `git add -A`) are strictly prohibited.

---

## Slice S2: HistoryView UI Integration & Verification in `unscreen-app`

* **Scope**: Update `HistoryView` in `crates/unscreen-app/src/views/history_view.rs` to compute both `current_epoch_day` and `summaries` in a single atomic initialization snapshot via `epoch_secs_to_epoch_day`, replacing `"Day {summary.date_epoch_day}"` with `format_relative_epoch_day(summary.date_epoch_day, current_epoch_day)`. Add an integration test in `crates/unscreen-app/tests/coordinator_tests.rs`.
* **Target Files**:
  - `crates/unscreen-app/src/views/history_view.rs` (modify)
  - `crates/unscreen-app/tests/coordinator_tests.rs` (modify - add relative date test)
* **Contract Anchors**:
  - `Operation Contract 11` in `docs/contracts/unscreen.md`
  - Invariants `INV-01`, `INV-02`, `INV-03` in `docs/decisions/adr-003-zero-dependency-civil-date-formatting.md`
* **Acceptance Criteria (Automated)**:
  - [ ] **AC-2.1**: `HistoryView` samples wall-clock time once upon mount and derives `current_epoch_day = epoch_secs_to_epoch_day(now_secs, offset)`, passing the single offset to both `epoch_secs_to_epoch_day` and `load_daily_summaries(offset)`.
  - [ ] **AC-2.2**: Summary header in `HistoryView` renders `format_relative_epoch_day(summary.date_epoch_day, current_epoch_day)`.
  - [ ] **AC-2.3**: `coordinator_tests.rs` contains `test_daily_summaries_relative_date_formatting`:
    - Given historical completed sessions across distinct days (Day 0, Day -1, Day -2) under mock timezone offset,
    - When `load_daily_summaries` is called and formatted with `format_relative_epoch_day(summary.date_epoch_day, current_epoch_day)`,
    - Then the headers evaluate to `"Today"`, `"Yesterday"`, and the expected ISO date string.
  - [ ] **AC-2.4**: Verified via `cargo test -p unscreen-app` and `cargo check --target x86_64-unknown-linux-gnu`.
* **Builder Staging Invariant**: Stage only `crates/unscreen-app/src/views/history_view.rs` and `crates/unscreen-app/tests/coordinator_tests.rs`. Never stage `docs/decisions/` or `docs/verification/`. Sweeping commands are strictly prohibited.
