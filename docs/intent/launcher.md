# Confirmed Intent: Unscreen Minimalist Launcher

**Date:** 2026-12-01
**Status:** Confirmed via `interview-me` & operator decision ([ADR-006](../decisions/adr-006-session-gated-launcher-and-work-occasional-split.md))

- **Outcome:** Turn `unscreen` into a pure OLED-black, text-only Android Home launcher where unlocking the phone when idle presents only focus duration presets (`10m`–`120m`), `Manage Apps`, and `View History`—requiring an active focus session before launching any app. During an active focus session, primary `Work` utility apps stay one tap away below the countdown, `Occasional` utility apps sit inside a collapsible auto-reset drawer, `Normal` apps remain reachable in an alphabetical `All Apps` list, and designated `Distracting` apps are excluded and unlaunchable from `unscreen`.
- **User:** Primarily personal daily-driver Android phone use (and optionally open-source / sideloaded users).
- **Why now:** After unlocking the phone, muscle memory goes straight into distracting apps before noticing `unscreen` or committing to a focus session.
- **Success:** Able to use `unscreen` as the default daily launcher without feeling forced to switch back, stopping reflexive opening of apps right after unlocking while keeping essential `Work` and `Occasional` tools calm and accessible during focus.
- **Constraint:** Preserve `unscreen`'s zero-network air-gapped privacy (`INV-03`), keep it pure text-only/OLED-black, and ensure `MainActivity` stays resident reliably as a launcher (no process-kill-on-recreate).
- **Out of scope:** App icons, wallpapers, widgets, notification badges, Google Play Store `QUERY_ALL_PACKAGES` policy compliance, and OS-level Accessibility/DeviceAdmin blocking of apps opened from outside the launcher.
