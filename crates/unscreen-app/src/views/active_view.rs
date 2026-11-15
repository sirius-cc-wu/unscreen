//! Active session view presenting an OLED black countdown screen and gentle friction quit interception.

use crate::components::FrictionDialog;
use dioxus::prelude::*;
use unscreen_core::DurationPreset;

#[component]
pub fn ActiveSessionView(
    remaining_secs: u32,
    preset: DurationPreset,
    show_friction_dialog: bool,
    on_toggle_friction: EventHandler<bool>,
    on_open_all_apps: EventHandler<()>,
    on_abandon: EventHandler<()>,
) -> Element {
    let minutes = remaining_secs / 60;
    let seconds = remaining_secs % 60;
    let formatted_time = format!("{:02}:{:02}", minutes, seconds);

    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; justify-content: space-between; align-items: center; padding: 48px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; position: relative;",

            // Header Indicator
            header {
                style: "text-align: center; margin-top: 16px;",
                span {
                    style: "font-size: 0.8rem; letter-spacing: 0.1em; color: #555555; text-transform: uppercase;",
                    "Target: {preset.as_str()}"
                }
            }

            // Massive OLED Black Countdown
            div {
                style: "text-align: center;",
                div {
                    style: "font-size: 4rem; font-weight: 200; font-variant-numeric: tabular-nums; letter-spacing: -0.02em;",
                    "{formatted_time}"
                }
                p {
                    style: "font-size: 0.85rem; color: #444444; margin-top: 12px;",
                    "Turn screen off to focus"
                }
            }

            // Subtle Utility Apps & Quit Triggers
            footer {
                style: "display: flex; flex-direction: column; align-items: center; gap: 16px;",
                button {
                    style: "background-color: transparent; color: #555555; border: none; font-size: 0.85rem; cursor: pointer; text-decoration: underline; padding: 6px 12px;",
                    onclick: move |_| on_open_all_apps.call(()),
                    "All Apps"
                }
                button {
                    style: "background-color: transparent; color: #444444; border: 1px solid #222222; border-radius: 20px; font-size: 0.85rem; padding: 8px 24px; cursor: pointer; transition: color 0.15s ease;",
                    onclick: move |_| on_toggle_friction.call(true),
                    "Quit"
                }
            }

            // Gentle Friction Interception Modal
            if show_friction_dialog {
                FrictionDialog {
                    remaining_secs: remaining_secs,
                    on_cancel: move |_| on_toggle_friction.call(false),
                    on_confirm: move |_| {
                        on_toggle_friction.call(false);
                        on_abandon.call(());
                    },
                }
            }
        }
    }
}
