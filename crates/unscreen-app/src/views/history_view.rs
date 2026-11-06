//! Focus history view displaying aggregated daily metrics and past sessions.

use crate::coordinator::SessionCoordinator;
use dioxus::prelude::*;
use unscreen_core::SessionState;

#[component]
pub fn HistoryView(on_back: EventHandler<()>) -> Element {
    let coordinator = use_context::<Signal<SessionCoordinator>>();
    let snapshot = use_signal(|| {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let offset = coordinator.read().local_timezone_offset_secs(now_secs);
        let current_day = unscreen_core::epoch_secs_to_epoch_day(now_secs, offset);
        let sums = coordinator
            .read()
            .load_daily_summaries(offset)
            .unwrap_or_default();
        (current_day, sums)
    });
    let history = use_signal(|| coordinator.peek().load_history().unwrap_or_default());

    let snapshot_read = snapshot.read();
    let (current_epoch_day, summaries_read) = (*snapshot_read).clone();
    let history_read = history.read();

    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; padding: 32px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",

            // Header with Back Navigation
            header {
                style: "display: flex; align-items: center; justify-content: space-between; margin-bottom: 24px;",
                button {
                    style: "background-color: transparent; color: #aaaaaa; border: none; font-size: 1rem; cursor: pointer; padding: 8px 0;",
                    onclick: move |_| on_back.call(()),
                    "← Back"
                }
                h1 {
                    style: "font-size: 1.1rem; font-weight: 500; margin: 0; letter-spacing: 0.05em; text-transform: uppercase;",
                    "History"
                }
                div { style: "width: 48px;" } // spacer
            }

            // Daily Summaries
            div {
                style: "flex: 1; overflow-y: auto;",
                if summaries_read.is_empty() {
                    div {
                        style: "text-align: center; color: #555555; margin-top: 64px; font-size: 0.95rem;",
                        "No focus sessions yet."
                    }
                } else {
                    div {
                        style: "display: flex; flex-direction: column; gap: 16px;",
                        for summary in summaries_read.iter() {
                            div {
                                key: "{summary.date_epoch_day}",
                                style: "background-color: #111111; border: 1px solid #222222; border-radius: 12px; padding: 16px;",
                                div {
                                    style: "display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 8px;",
                                    span {
                                        style: "font-size: 0.85rem; color: #888888;",
                                        "{unscreen_core::format_relative_epoch_day(summary.date_epoch_day, current_epoch_day)}"
                                    }
                                    span {
                                        style: "font-size: 1.25rem; font-weight: 600; color: #ffffff;",
                                        "{summary.total_completed_minutes} min"
                                    }
                                }
                                div {
                                    style: "font-size: 0.8rem; color: #666666;",
                                    "{summary.total_attempts} attempts"
                                }
                            }
                        }
                    }

                    // Historical Log Entries
                    div {
                        style: "margin-top: 32px; border-top: 1px solid #1a1a1a; padding-top: 16px;",
                        h2 {
                            style: "font-size: 0.85rem; color: #666666; text-transform: uppercase; letter-spacing: 0.05em; margin-bottom: 12px;",
                            "Recent Activity"
                        }
                        div {
                            style: "display: flex; flex-direction: column; gap: 8px;",
                            for log in history_read.iter() {
                                div {
                                    key: "{log.id}",
                                    style: "display: flex; justify-content: space-between; align-items: center; padding: 10px 0; border-bottom: 1px solid #141414; font-size: 0.85rem;",
                                    div {
                                        span { style: "font-weight: 500; margin-right: 8px;", "{log.preset.as_str()}" }
                                        match log.state {
                                            SessionState::Completed => rsx! {
                                                span { style: "color: #81c784;", "Completed" }
                                            },
                                            SessionState::Abandoned => rsx! {
                                                span { style: "color: #e57373;", "Abandoned" }
                                            },
                                            SessionState::Active => rsx! {
                                                span { style: "color: #64b5f6;", "Active" }
                                            },
                                        }
                                    }
                                    div {
                                        style: "color: #888888;",
                                        "{log.elapsed_secs / 60}m / {log.planned_secs / 60}m"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
