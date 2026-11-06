//! Session history aggregation and daily summary calculations.

use crate::models::{DailySummary, SessionLog, SessionState};
use std::collections::BTreeMap;

/// Converts Unix epoch seconds and local timezone offset in seconds to a signed Euclidean epoch day.
pub fn epoch_secs_to_epoch_day(epoch_secs: u64, local_timezone_offset_secs: i32) -> i64 {
    let local_epoch_secs = epoch_secs as i64 + local_timezone_offset_secs as i64;
    local_epoch_secs.div_euclid(86400)
}

/// Converts a signed Euclidean epoch day into a Gregorian calendar date triple `(year, month, day)`.
/// Month and day are 1-based. Uses Howard Hinnant's Euclidean civil algorithm.
pub fn epoch_day_to_civil_date(epoch_day: i64) -> (i32, u32, u32) {
    let z = epoch_day + 719468;
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (if m <= 2 { y + 1 } else { y }) as i32;
    (year, m, d)
}

/// Formats a signed Euclidean epoch day relative to a given `current_epoch_day`.
/// Returns "Today", "Yesterday", or "YYYY-MM-DD".
pub fn format_relative_epoch_day(date_epoch_day: i64, current_epoch_day: i64) -> String {
    if date_epoch_day == current_epoch_day {
        "Today".to_string()
    } else if date_epoch_day == current_epoch_day - 1 {
        "Yesterday".to_string()
    } else {
        let (year, month, day) = epoch_day_to_civil_date(date_epoch_day);
        format!("{year:04}-{month:02}-{day:02}")
    }
}

/// Operation Contract 6: Aggregates historical session logs into daily summaries.
///
/// Uses Euclidean division (`div_euclid(86400)`) with `local_timezone_offset_secs` to map
/// sessions to local calendar days accurately, even across midnight boundaries or negative offsets.
///
/// Returns summaries sorted chronologically descending by `date_epoch_day`.
pub fn aggregate_daily_totals(
    logs: &[SessionLog],
    local_timezone_offset_secs: i32,
) -> Vec<DailySummary> {
    let mut day_map: BTreeMap<i64, (u32, u32)> = BTreeMap::new();

    for log in logs {
        let date_epoch_day =
            epoch_secs_to_epoch_day(log.started_at_epoch_secs, local_timezone_offset_secs);

        let entry = day_map.entry(date_epoch_day).or_insert((0, 0));

        // Count all finished attempts (Completed and Abandoned)
        if log.state == SessionState::Completed || log.state == SessionState::Abandoned {
            entry.1 += 1;
        }

        // Sum focused minutes for completed sessions
        if log.state == SessionState::Completed {
            entry.0 += log.elapsed_secs / 60;
        }
    }

    // Return sorted chronologically descending by date_epoch_day
    day_map
        .into_iter()
        .rev()
        .map(
            |(date_epoch_day, (total_completed_minutes, total_attempts))| DailySummary {
                date_epoch_day,
                total_completed_minutes,
                total_attempts,
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DurationPreset;

    #[test]
    fn test_aggregate_daily_totals_standard() {
        // Today is day 0 (starts at epoch 0 in UTC)
        let logs = vec![
            SessionLog {
                id: 1,
                preset: DurationPreset::TwentyMinutes,
                started_at_epoch_secs: 1000,
                ended_at_epoch_secs: 2200,
                planned_secs: 1200,
                elapsed_secs: 1200,
                state: SessionState::Completed,
            },
            SessionLog {
                id: 2,
                preset: DurationPreset::FortyFiveMinutes,
                started_at_epoch_secs: 3000,
                ended_at_epoch_secs: 5700,
                planned_secs: 2700,
                elapsed_secs: 2700,
                state: SessionState::Completed,
            },
            SessionLog {
                id: 3,
                preset: DurationPreset::SixtyMinutes,
                started_at_epoch_secs: 7000,
                ended_at_epoch_secs: 10600,
                planned_secs: 3600,
                elapsed_secs: 3600,
                state: SessionState::Completed,
            },
            SessionLog {
                id: 4,
                preset: DurationPreset::ThirtyMinutes,
                started_at_epoch_secs: 12000,
                ended_at_epoch_secs: 12600,
                planned_secs: 1800,
                elapsed_secs: 600, // 10 minutes elapsed
                state: SessionState::Abandoned,
            },
        ];

        let summaries = aggregate_daily_totals(&logs, 0);
        assert_eq!(summaries.len(), 1);
        let summary = &summaries[0];
        assert_eq!(summary.date_epoch_day, 0);
        assert_eq!(summary.total_completed_minutes, 125); // 20 + 45 + 60
        assert_eq!(summary.total_attempts, 4);
    }

    #[test]
    fn test_aggregate_multi_day_sorting() {
        let logs = vec![
            SessionLog {
                id: 1,
                preset: DurationPreset::TenMinutes,
                started_at_epoch_secs: 100, // Day 0
                ended_at_epoch_secs: 700,
                planned_secs: 600,
                elapsed_secs: 600,
                state: SessionState::Completed,
            },
            SessionLog {
                id: 2,
                preset: DurationPreset::TenMinutes,
                started_at_epoch_secs: 86400 + 100, // Day 1
                ended_at_epoch_secs: 86400 + 700,
                planned_secs: 600,
                elapsed_secs: 600,
                state: SessionState::Completed,
            },
        ];

        let summaries = aggregate_daily_totals(&logs, 0);
        assert_eq!(summaries.len(), 2);
        // Sorted descending: Day 1 first, then Day 0
        assert_eq!(summaries[0].date_epoch_day, 1);
        assert_eq!(summaries[0].total_completed_minutes, 10);
        assert_eq!(summaries[1].date_epoch_day, 0);
        assert_eq!(summaries[1].total_completed_minutes, 10);
    }
}
