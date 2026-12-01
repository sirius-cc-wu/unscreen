//! Gentle Friction modal speed bump to prevent impulsive exits during active focus sessions.

use dioxus::prelude::*;
use unscreen_core::format_remaining_duration;

#[component]
pub fn FrictionDialog(
    remaining_secs: u32,
    on_cancel: EventHandler<()>,
    on_confirm: EventHandler<()>,
) -> Element {
    let remaining_text = format_remaining_duration(remaining_secs);

    rsx! {
        div {
            style: "position: fixed; inset: 0; background-color: rgba(0, 0, 0, 0.85); display: flex; align-items: center; justify-content: center; z-index: 100; padding: 24px; box-sizing: border-box;",
            div {
                style: "background-color: #121212; border: 1px solid #333333; border-radius: 16px; padding: 24px; max-width: 320px; width: 100%; text-align: center; color: #ffffff; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",
                h2 {
                    style: "font-size: 1.25rem; font-weight: 600; margin-top: 0; margin-bottom: 12px; color: #ffffff;",
                    "Abandon Focus Session?"
                }
                p {
                    style: "font-size: 0.95rem; color: #aaaaaa; margin-bottom: 24px; line-height: 1.4;",
                    "Take a deep breath. You have {remaining_text} remaining. Are you sure you want to end this session early?"
                }
                div {
                    style: "display: flex; flex-direction: column; gap: 12px;",
                    button {
                        style: "background-color: #ffffff; color: #000000; border: none; border-radius: 8px; padding: 12px; font-size: 1rem; font-weight: 600; cursor: pointer;",
                        onclick: move |_| on_cancel.call(()),
                        "Keep Focusing"
                    }
                    button {
                        style: "background-color: transparent; color: #e57373; border: 1px solid #e57373; border-radius: 8px; padding: 10px; font-size: 0.9rem; cursor: pointer;",
                        onclick: move |_| on_confirm.call(()),
                        "Give Up"
                    }
                }
            }
        }
    }
}
