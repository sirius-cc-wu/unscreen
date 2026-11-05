//! Session history aggregation and daily summary calculations.

use crate::models::{DailySummary, SessionLog, SessionState};
use std::collections::BTreeMap;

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
        let local_epoch_secs = log.started_at_epoch_secs as i64 + local_timezone_offset_secs as i64;
        let date_epoch_day = local_epoch_secs.div_euclid(86400);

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
