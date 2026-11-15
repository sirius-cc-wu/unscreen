//! Minimalist preset picker view offering discrete focus durations to eliminate decision fatigue.

use dioxus::prelude::*;
use unscreen_core::{DurationPreset, InstalledApp};

#[component]
pub fn PresetPickerView(
    pinned_apps: Vec<InstalledApp>,
    on_select: EventHandler<DurationPreset>,
    on_launch_app: EventHandler<InstalledApp>,
    on_open_all_apps: EventHandler<()>,
    on_open_manage_apps: EventHandler<()>,
    on_open_history: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; justify-content: space-between; padding: 40px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",

            // Header
            header {
                style: "text-align: center; margin-top: 16px;",
                h1 {
                    style: "font-size: 2rem; font-weight: 300; letter-spacing: 0.15em; margin: 0; text-transform: uppercase;",
                    "Unscreen"
                }
                p {
                    style: "font-size: 0.85rem; color: #666666; margin-top: 8px; letter-spacing: 0.05em;",
                    "Commit to deep focus. Turn off screen."
                }
            }

            // Duration Presets Grid + Pinned Utility Apps
            div {
                style: "width: 100%; max-width: 320px; margin: 24px auto; display: flex; flex-direction: column; gap: 24px;",

                div {
                    style: "display: grid; grid-template-columns: repeat(2, 1fr); gap: 14px; width: 100%;",
                    for preset in DurationPreset::ALL {
                        button {
                            key: "{preset.as_str()}",
                            style: "background-color: #111111; color: #ffffff; border: 1px solid #222222; border-radius: 12px; padding: 18px 0; font-size: 1.25rem; font-weight: 500; cursor: pointer; transition: all 0.15s ease;",
                            onclick: move |_| on_select.call(preset),
                            "{preset.as_str()}"
                        }
                    }
                }

                if !pinned_apps.is_empty() {
                    div {
                        style: "border-top: 1px solid #1a1a1a; padding-top: 16px; display: flex; flex-direction: column; gap: 4px;",
                        span {
                            style: "font-size: 0.75rem; color: #555555; letter-spacing: 0.08em; text-transform: uppercase; margin-bottom: 6px;",
                            "Pinned"
                        }
                        for app in pinned_apps.into_iter() {
                            {
                                let key_str = format!("{}/{}", app.package_name, app.activity_name);
                                let label = app.label.clone();
                                rsx! {
                                    button {
                                        key: "{key_str}",
                                        style: "background-color: transparent; color: #ffffff; border: none; border-bottom: 1px solid #111111; text-align: left; padding: 10px 2px; font-size: 1.05rem; font-weight: 400; cursor: pointer; width: 100%;",
                                        onclick: move |_| on_launch_app.call(app.clone()),
                                        "{label}"
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // Footer Navigation
            footer {
                style: "display: flex; justify-content: center; gap: 20px; flex-wrap: wrap;",
                button {
                    style: "background-color: transparent; color: #aaaaaa; border: none; font-size: 0.9rem; cursor: pointer; text-decoration: underline; padding: 8px 6px;",
                    onclick: move |_| on_open_all_apps.call(()),
                    "All Apps"
                }
                button {
                    style: "background-color: transparent; color: #777777; border: none; font-size: 0.9rem; cursor: pointer; text-decoration: underline; padding: 8px 6px;",
                    onclick: move |_| on_open_manage_apps.call(()),
                    "Manage Apps"
                }
                button {
                    style: "background-color: transparent; color: #777777; border: none; font-size: 0.9rem; cursor: pointer; text-decoration: underline; padding: 8px 6px;",
                    onclick: move |_| on_open_history.call(()),
                    "View History"
                }
            }
        }
    }
}
