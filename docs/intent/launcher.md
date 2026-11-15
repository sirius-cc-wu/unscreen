# Confirmed Intent: Unscreen Minimalist Launcher

**Date:** 2026-11-16
**Status:** Confirmed via `interview-me`

- **Outcome:** Turn `unscreen` into a pure OLED-black, text-only Android Home launcher where the focus timer and essential utility apps (e.g., Camera, Maps, Messages) are one tap away, all apps remain scrollable in an alphabetical text list, and designated distracting apps (e.g., YouTube, Threads, X) require a deliberate pause (~5s) outside focus time and are hard-hidden during an active focus session.
- **User:** Primarily personal daily-driver Android phone use (and optionally open-source / sideloaded users).
- **Why now:** After unlocking the phone, muscle memory goes straight into distracting apps before noticing `unscreen`.
- **Success:** Able to use `unscreen` as the default daily launcher without feeling forced to switch back, stopping reflexive opening of distracting apps right after unlocking.
- **Constraint:** Preserve `unscreen`'s zero-network air-gapped privacy (`INV-03`), keep it pure text-only/OLED-black, and ensure `MainActivity` stays resident reliably as a launcher (no process-kill-on-recreate).
- **Out of scope:** App icons, wallpapers, widgets, notification badges, Google Play Store `QUERY_ALL_PACKAGES` policy compliance, and OS-level Accessibility/DeviceAdmin blocking of apps opened from outside the launcher.
