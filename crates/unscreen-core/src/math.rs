//! Monotonic countdown and clamping math for Unscreen.
//!
//! Monotonic clamping guarantees that remaining seconds never increase during an active
//! session, even if the system wall-clock steps backward or DST changes occur (INV-01).
//!
//! Formula:
//!   R_raw = target_end_epoch_secs.saturating_sub(current_epoch_secs).min(preset_secs as u64) as u32
//!   R_clamped = min(last_known_remaining_secs, R_raw)

/// Computes the monotonic remaining seconds given the target end epoch, current epoch,
/// preset duration in seconds, and the last known remaining seconds.
#[inline]
pub fn calculate_remaining_secs(
    target_end_epoch_secs: u64,
    current_epoch_secs: u64,
    preset_secs: u32,
    last_known_remaining_secs: u32,
) -> u32 {
    let raw = target_end_epoch_secs
        .saturating_sub(current_epoch_secs)
        .min(preset_secs as u64) as u32;
    std::cmp::min(last_known_remaining_secs, raw)
}

/// Computes the monotonic remaining and elapsed seconds at abandonment.
///
/// Returns `(clamped_remaining_secs, elapsed_secs)` where
/// `elapsed_secs = preset_secs.saturating_sub(clamped_remaining_secs)`.
#[inline]
pub fn calculate_abandoned_elapsed_secs(
    target_end_epoch_secs: u64,
    current_epoch_secs: u64,
    preset_secs: u32,
    last_known_remaining_secs: u32,
) -> (u32, u32) {
    let remaining = calculate_remaining_secs(
        target_end_epoch_secs,
        current_epoch_secs,
        preset_secs,
        last_known_remaining_secs,
    );
    let elapsed = preset_secs.saturating_sub(remaining);
    (remaining, elapsed)
}

/// Formats remaining countdown seconds as `H:MM:SS` for `>= 3600` seconds, or `MM:SS` below 1 hour.
pub fn format_countdown(remaining_secs: u32) -> String {
    if remaining_secs >= 3600 {
        let hours = remaining_secs / 3600;
        let minutes = (remaining_secs % 3600) / 60;
        let seconds = remaining_secs % 60;
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        let minutes = remaining_secs / 60;
        let seconds = remaining_secs % 60;
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Formats remaining duration in prose as `{h}h {m:02}m {s:02}s` for `>= 3600` seconds, or `{m}m {s:02}s` below 1 hour.
pub fn format_remaining_duration(remaining_secs: u32) -> String {
    if remaining_secs >= 3600 {
        let hours = remaining_secs / 3600;
        let minutes = (remaining_secs % 3600) / 60;
        let seconds = remaining_secs % 60;
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else {
        let minutes = remaining_secs / 60;
        let seconds = remaining_secs % 60;
        format!("{minutes}m {seconds:02}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normal_countdown_progression() {
        let preset_secs = 1800; // 30m
        let target_end = 2800;

        let r1 = calculate_remaining_secs(target_end, 1000, preset_secs, 1800);
        assert_eq!(r1, 1800);

        let r2 = calculate_remaining_secs(target_end, 1100, preset_secs, r1);
        assert_eq!(r2, 1700);

        let r3 = calculate_remaining_secs(target_end, 2800, preset_secs, r2);
        assert_eq!(r3, 0);

        let r4 = calculate_remaining_secs(target_end, 3000, preset_secs, r3);
        assert_eq!(r4, 0);
    }

    #[test]
    fn test_backward_time_jump_clamping() {
        let preset_secs = 1800;
        let target_end = 2800;

        let r1 = calculate_remaining_secs(target_end, 1100, preset_secs, 1800);
        assert_eq!(r1, 1700);

        // System clock jumps back to 900
        let r2 = calculate_remaining_secs(target_end, 900, preset_secs, r1);
        assert_eq!(r2, 1700, "Remaining seconds must not rewind");

        // System clock moves forward to 1200
        let r3 = calculate_remaining_secs(target_end, 1200, preset_secs, r2);
        assert_eq!(r3, 1600);
    }

    #[test]
    fn test_abandonment_elapsed_calculation() {
        let preset_secs = 1800;
        let target_end = 2800;

        let (remaining, elapsed) =
            calculate_abandoned_elapsed_secs(target_end, 1600, preset_secs, 1800);
        assert_eq!(remaining, 1200);
        assert_eq!(elapsed, 600);
    }
}
