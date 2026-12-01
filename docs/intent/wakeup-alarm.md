# Confirmed Intent: Unscreen Wake-Up Alarm

**Date:** 2026-12-01
**Status:** Confirmed via `interview-me`

- **Outcome:** A tap-to-toggle wake-up button near the active countdown plus a `7h` sleep preset so reaching zero reliably wakes the user up like an alarm clock for naps or a 7-hour overnight sleep.
- **User:** Personal daily-driver Android user using Unscreen for naps, 7-hour overnight sleep, or focus sessions where missing or sleeping through zero is unacceptable.
- **Why now:** Today's single brief notification chime/vibration is easy to sleep through or miss when the phone is locked or on Silent/Vibrate, and the current `120m` maximum preset is too short for a 7-hour sleep.
- **Success:** Users can pick the `7h` sleep preset (or any existing preset) and toggle wake-up on during the session so hitting zero rings continuously on Android's Alarm audio channel + vibrates and wakes the screen over the lock screen with a single `Stop` button until dismissed; when off (always the default on each new session), completion keeps today's gentle one-shot chime/notification.
- **Constraint:** Preserves Unscreen's air-gapped (`INV-03`), pure text-only OLED minimalism and survives Android Doze, screen-off, and process death during that active session.
- **Out of scope:** Snooze, in-app ringtone/volume pickers, remembering wake-up on across future sessions, and adding a wake-up toggle to the idle preset picker.
