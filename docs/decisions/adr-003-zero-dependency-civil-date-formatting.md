---
type: "Decision"
title: "ADR-003: Zero-Dependency Civil Date Formatting for Historical Summaries"
description: "Implements Howard Hinnant's civil calendar algorithm in unscreen-core to format epoch days into relative (Today/Yesterday) and ISO (YYYY-MM-DD) labels without platform or external dependencies."
status: "proposed"
generated:
  by: "eg-think"
  at: "2026-11-07T02:09:00+08:00"
verified:
  by: "unverified"
  at: "2026-11-07T02:09:00+08:00"
tags: [adr, architecture, decision, history, ui]
---

# ADR-003: Zero-Dependency Civil Date Formatting for Historical Summaries

## Context & Problem Statement
In the Unscreen focus history view, daily summary cards previously rendered raw epoch day indices (e.g., `Day 20764` for November 7, 2026). While computationally accurate for grouping, raw epoch numbers are confusing for end users.

The core domain crate (`unscreen-core`) is strictly decoupled from platform frameworks and external heavy dependencies (`chrono` was previously restricted via `cfg(not(target_os = "android"))` in `unscreen-app`). Formatting must work identically on Desktop and Android targets, maintain deterministic testability without mocking the system clock, and avoid inflating mobile binary size or adding JNI overhead.

## Options Considered

1. **Option 1: Pure Zero-Dependency Civil Calendar in `unscreen-core` (Selected)**
   - *Mechanism*: Implement Howard Hinnant's public-domain Euclidean civil calendar algorithm (~15 lines of integer math) in `unscreen-core`. Convert `epoch_day: i64` to `(year: i32, month: u32, day: u32)`, formatting as `"Today"` if `date_epoch_day == current_epoch_day`, `"Yesterday"` if `date_epoch_day == current_epoch_day - 1`, and `"YYYY-MM-DD"` otherwise.
   - *Pros*: Zero external crate dependencies, deterministic unit tests, compile-time platform portability (Desktop, Android, WASM, iOS), zero JNI bridge overhead.
   - *Cons & Failure Conditions*: Requires manual formatting string generation if complex locale variations are requested in the future.

2. **Option 2: Generalize `chrono` to Android in `unscreen-app`**
   - *Mechanism*: Remove `target_os` cfg gate on `chrono` in `crates/unscreen-app/Cargo.toml` and use `chrono::NaiveDate` for formatting in `history_view.rs`.
   - *Pros*: Provides full strftime formatting tokens.
   - *Cons & Failure Conditions*: Adds `chrono` compile time and binary footprint to Android shared library (`.so`), mixes presentation formatting logic into view components without reusable core domain contracts.

3. **Option 3: Platform JNI / Android Java Formatter Bridge**
   - *Mechanism*: Add a JNI method to `PlatformServices` invoking `java.time.LocalDate` on Android and `chrono` on desktop.
   - *Pros*: Uses Android OS localization strings.
   - *Cons & Failure Conditions*: Introduces high JNI invocation latency during history list rendering, requires mock implementations across all test harnesses, breaks core crate independence.

## Decision Outcome
* **Chosen Option**: **Option 1: Pure Zero-Dependency Civil Calendar in `unscreen-core`**
* **Justification**: Conforms to the core design principle of `unscreen-core` (pure Rust, platform-agnostic, zero unnecessary dependencies). Solves the formatting requirement with minimal mathematical code that is provably correct across all Gregorian calendar boundaries and leap years.

## Binding Invariants
These rules are binding across all implementations and cannot be violated by downstream Builders:
1. `INV-01`: Date arithmetic, epoch day derivation (`epoch_secs_to_epoch_day`), civil date calculation (`epoch_day_to_civil_date`), and relative formatting (`format_relative_epoch_day`) MUST be implemented in `unscreen-core` with zero external crate dependencies.
2. `INV-02`: Daily bucket formatting MUST evaluate against caller-provided `current_epoch_day`:
   - `date_epoch_day == current_epoch_day` $\implies$ `"Today"`
   - `date_epoch_day == current_epoch_day - 1` $\implies$ `"Yesterday"`
   - `date_epoch_day < current_epoch_day - 1` or `> current_epoch_day` $\implies$ `"YYYY-MM-DD"` (ISO 8601 calendar date with zero-padded 2-digit month and day).
3. `INV-03`: The UI presentation layer MUST NOT perform raw Euclidean day math; it MUST invoke `epoch_secs_to_epoch_day(now_secs, offset)` using a single synchronized point-in-time wall-clock snapshot to prevent midnight desynchronization drift.

## Consequences & Mitigations
* **Positive Consequences**:
  - Instantaneous, zero-allocation civil date computation (`epoch_day_to_civil_date`) and minimal string allocation for presentation formatting (`format_relative_epoch_day`).
  - Seamless support for Android without touching NDK or JNI bridges.
* **Negative Consequences / Trade-offs**:
  - Month names are fixed to ISO numeric format (`YYYY-MM-DD`) rather than localized textual months (e.g. "Nov").
* **Mitigation Strategy**:
  - ISO-8601 numeric date format is globally understood, unambiguous across locales, and fits the minimalist aesthetic of Unscreen.
