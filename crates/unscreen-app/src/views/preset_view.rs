//! Minimalist preset picker view offering discrete focus durations to eliminate decision fatigue.

use dioxus::prelude::*;
use unscreen_core::DurationPreset;

#[component]
pub fn PresetPickerView(
    on_select: EventHandler<DurationPreset>,
    on_open_history: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; justify-content: space-between; padding: 48px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",

            // Header
            header {
                style: "text-align: center; margin-top: 24px;",
                h1 {
                    style: "font-size: 2rem; font-weight: 300; letter-spacing: 0.15em; margin: 0; text-transform: uppercase;",
                    "Unscreen"
                }
                p {
                    style: "font-size: 0.85rem; color: #666666; margin-top: 8px; letter-spacing: 0.05em;",
                    "Commit to deep focus. Turn off screen."
                }
            }

            // Duration Presets Grid
            div {
                style: "display: grid; grid-template-columns: repeat(2, 1fr); gap: 16px; width: 100%; max-width: 320px; margin: 0 auto;",
                for preset in DurationPreset::ALL {
                    button {
                        key: "{preset.as_str()}",
                        style: "background-color: #111111; color: #ffffff; border: 1px solid #222222; border-radius: 12px; padding: 20px 0; font-size: 1.25rem; font-weight: 500; cursor: pointer; transition: all 0.15s ease;",
                        onclick: move |_| on_select.call(preset),
                        "{preset.as_str()}"
                    }
                }
            }

            // Footer Navigation
            footer {
                style: "text-align: center;",
                button {
                    style: "background-color: transparent; color: #777777; border: none; font-size: 0.9rem; cursor: pointer; text-decoration: underline; padding: 8px 16px;",
                    onclick: move |_| on_open_history.call(()),
                    "View History"
                }
            }
        }
    }
}
