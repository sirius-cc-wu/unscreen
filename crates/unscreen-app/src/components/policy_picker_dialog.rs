//! Direct OLED policy picker modal for non-`Distracting` apps in `ManageAppsView`.

use dioxus::prelude::*;
use unscreen_core::AppPolicy;

const POLICY_OPTIONS: [(AppPolicy, &str); 4] = [
    (AppPolicy::Work, "Work"),
    (AppPolicy::Occasional, "Occasional"),
    (AppPolicy::Normal, "Normal"),
    (AppPolicy::Distracting, "Distracting"),
];

fn policy_button_style(policy: AppPolicy, is_current: bool) -> &'static str {
    if is_current {
        match policy {
            AppPolicy::Distracting => {
                "background-color: #241414; color: #e57373; border: 1px solid #e57373; border-radius: 8px; padding: 12px; font-size: 1rem; font-weight: 600; cursor: pointer;"
            }
            _ => {
                "background-color: #ffffff; color: #000000; border: 1px solid #ffffff; border-radius: 8px; padding: 12px; font-size: 1rem; font-weight: 600; cursor: pointer;"
            }
        }
    } else {
        match policy {
            AppPolicy::Distracting => {
                "background-color: transparent; color: #e57373; border: 1px solid #333333; border-radius: 8px; padding: 12px; font-size: 1rem; font-weight: 500; cursor: pointer;"
            }
            _ => {
                "background-color: transparent; color: #ffffff; border: 1px solid #333333; border-radius: 8px; padding: 12px; font-size: 1rem; font-weight: 500; cursor: pointer;"
            }
        }
    }
}

/// Pure presentational OLED modal allowing direct policy selection without cycling through `Distracting`.
#[component]
pub fn PolicyPickerDialog(
    app_label: String,
    current_policy: AppPolicy,
    error_message: Option<String>,
    on_select_policy: EventHandler<AppPolicy>,
    on_cancel: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            style: "position: fixed; inset: 0; background-color: rgba(0, 0, 0, 0.85); display: flex; align-items: center; justify-content: center; z-index: 100; padding: 24px; box-sizing: border-box;",
            div {
                style: "background-color: #121212; border: 1px solid #333333; border-radius: 16px; padding: 24px; max-width: 320px; width: 100%; text-align: center; color: #ffffff; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",
                h2 {
                    style: "font-size: 1.25rem; font-weight: 600; margin-top: 0; margin-bottom: 16px; color: #ffffff;",
                    "{app_label}"
                }
                if let Some(msg) = error_message {
                    p {
                        style: "font-size: 0.85rem; color: #e57373; margin-top: 0; margin-bottom: 16px; line-height: 1.35;",
                        "{msg}"
                    }
                }
                div {
                    style: "display: flex; flex-direction: column; gap: 10px;",
                    for (policy, label) in POLICY_OPTIONS {
                        button {
                            key: "{label}",
                            style: policy_button_style(policy, policy == current_policy),
                            onclick: move |_| on_select_policy.call(policy),
                            "{label}"
                        }
                    }
                    button {
                        style: "background-color: transparent; color: #aaaaaa; border: 1px solid #333333; border-radius: 8px; padding: 10px; font-size: 0.9rem; cursor: pointer; margin-top: 4px;",
                        onclick: move |_| on_cancel.call(()),
                        "Cancel"
                    }
                }
            }
        }
    }
}
