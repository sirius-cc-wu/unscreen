//! Active session view presenting an OLED black countdown screen and gentle friction quit interception.

use crate::components::FrictionDialog;
use dioxus::prelude::*;
use unscreen_core::{format_countdown, DurationPreset, InstalledApp};

fn render_app_launch_buttons(
    apps: Vec<InstalledApp>,
    color: &'static str,
    font_size: &'static str,
    on_launch_app: EventHandler<InstalledApp>,
) -> Element {
    let style = format!(
        "background-color: transparent; color: {color}; border: none; border-bottom: 1px solid #111111; text-align: left; padding: 10px 2px; font-size: {font_size}; font-weight: 400; cursor: pointer; width: 100%;"
    );
    rsx! {
        for app in apps.into_iter() {
            {
                let key_str = format!("{}/{}", app.package_name, app.activity_name);
                let label = app.label.clone();
                rsx! {
                    button {
                        key: "{key_str}",
                        style: "{style}",
                        onclick: move |_| on_launch_app.call(app.clone()),
                        "{label}"
                    }
                }
            }
        }
    }
}

#[component]
pub fn ActiveSessionView(
    remaining_secs: u32,
    preset: DurationPreset,
    wake_up_alarm: bool,
    work_apps: Vec<InstalledApp>,
    occasional_apps: Vec<InstalledApp>,
    show_occasional: bool,
    show_friction_dialog: bool,
    on_toggle_wake_up: EventHandler<bool>,
    on_launch_app: EventHandler<InstalledApp>,
    on_toggle_occasional: EventHandler<bool>,
    on_toggle_friction: EventHandler<bool>,
    on_open_all_apps: EventHandler<()>,
    on_abandon: EventHandler<()>,
) -> Element {
    let formatted_time = format_countdown(remaining_secs);
    let countdown_font_size = if remaining_secs >= 3600 {
        "3.25rem"
    } else {
        "4rem"
    };
    let wake_up_label = if wake_up_alarm {
        "Wake-Up: On"
    } else {
        "Wake-Up: Off"
    };
    let wake_up_color = if wake_up_alarm { "#ffffff" } else { "#666666" };
    let occasional_count = occasional_apps.len();
    let occasional_arrow = if show_occasional { "▾" } else { "▸" };

    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; justify-content: space-between; align-items: center; padding: 40px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; position: relative;",

            // Header Indicator
            header {
                style: "text-align: center; margin-top: 16px;",
                span {
                    style: "font-size: 0.8rem; letter-spacing: 0.1em; color: #555555; text-transform: uppercase;",
                    "Target: {preset.as_str()}"
                }
            }

            // Massive OLED Black Countdown + Work / Occasional Utility Apps
            div {
                style: "width: 100%; max-width: 320px; margin: 24px auto; display: flex; flex-direction: column; gap: 24px; align-items: center;",

                div {
                    style: "text-align: center;",
                    div {
                        style: "font-size: {countdown_font_size}; font-weight: 200; font-variant-numeric: tabular-nums; letter-spacing: -0.02em;",
                        "{formatted_time}"
                    }
                    p {
                        style: "font-size: 0.85rem; color: #444444; margin-top: 12px;",
                        "Turn screen off to focus"
                    }
                    button {
                        style: "background-color: #000000; color: {wake_up_color}; border: 1px solid #222222; border-radius: 16px; padding: 6px 14px; margin-top: 12px; font-size: 0.85rem; font-weight: 400; cursor: pointer;",
                        onclick: move |_| on_toggle_wake_up.call(!wake_up_alarm),
                        "{wake_up_label}"
                    }
                }

                if !work_apps.is_empty() {
                    div {
                        style: "width: 100%; border-top: 1px solid #1a1a1a; padding-top: 16px; display: flex; flex-direction: column; gap: 4px;",
                        span {
                            style: "font-size: 0.75rem; color: #555555; letter-spacing: 0.08em; text-transform: uppercase; margin-bottom: 6px;",
                            "Work"
                        }
                        {render_app_launch_buttons(work_apps, "#ffffff", "1.05rem", on_launch_app)}
                    }
                }

                if !occasional_apps.is_empty() {
                    div {
                        style: "width: 100%; border-top: 1px solid #1a1a1a; padding-top: 16px; display: flex; flex-direction: column; gap: 4px;",
                        button {
                            style: "background-color: transparent; border: none; padding: 4px 2px 6px 2px; display: flex; justify-content: space-between; align-items: center; width: 100%; cursor: pointer;",
                            onclick: move |_| on_toggle_occasional.call(!show_occasional),
                            span {
                                style: "font-size: 0.75rem; color: #777777; letter-spacing: 0.08em; text-transform: uppercase;",
                                "Occasional ({occasional_count})"
                            }
                            span {
                                style: "font-size: 0.8rem; color: #555555;",
                                "{occasional_arrow}"
                            }
                        }
                        if show_occasional {
                            {render_app_launch_buttons(occasional_apps, "#cccccc", "1.0rem", on_launch_app)}
                        }
                    }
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
