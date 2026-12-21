//! Text-only policy management view for classifying apps and managing `Distracting` unlock waits.

use crate::components::UnlockWaitDialog;
use dioxus::prelude::*;
use unscreen_core::{AppPolicy, InstalledApp, UnlockWait};

/// Cycles non-`Distracting` app policies: `Normal -> Work -> Occasional -> Distracting`.
/// `Distracting` stays locked until completed through the foreground unlock wait modal.
pub fn next_app_policy(policy: AppPolicy) -> AppPolicy {
    match policy {
        AppPolicy::Normal => AppPolicy::Work,
        AppPolicy::Work => AppPolicy::Occasional,
        AppPolicy::Occasional => AppPolicy::Distracting,
        AppPolicy::Distracting => AppPolicy::Distracting,
    }
}

fn policy_label(policy: AppPolicy, is_temporarily_unlocked: bool) -> (&'static str, &'static str) {
    match policy {
        AppPolicy::Work => ("Work", "#ffffff"),
        AppPolicy::Occasional => ("Occasional", "#aaaaaa"),
        AppPolicy::Normal => ("Normal", "#666666"),
        AppPolicy::Distracting if is_temporarily_unlocked => ("Unlocked (1 session)", "#aaaaaa"),
        AppPolicy::Distracting => ("Distracting", "#e57373"),
    }
}

#[component]
pub fn ManageAppsView(
    apps: Vec<(InstalledApp, AppPolicy, bool)>,
    active_unlock_wait: Option<UnlockWait>,
    unlock_wait_error: Option<String>,
    on_tap_app: EventHandler<InstalledApp>,
    on_cancel_unlock_wait: EventHandler<()>,
    on_confirm_unlock_one_session: EventHandler<()>,
    on_confirm_mark_normal: EventHandler<()>,
    on_back: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; padding: 32px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",

            header {
                style: "display: flex; align-items: center; justify-content: space-between; margin-bottom: 12px;",
                button {
                    style: "background-color: transparent; color: #aaaaaa; border: none; font-size: 1rem; cursor: pointer; padding: 8px 0;",
                    onclick: move |_| on_back.call(()),
                    "← Back"
                }
                h1 {
                    style: "font-size: 1.1rem; font-weight: 500; margin: 0; letter-spacing: 0.05em; text-transform: uppercase;",
                    "Manage Apps"
                }
                div { style: "width: 48px;" }
            }

            p {
                style: "font-size: 0.8rem; color: #666666; margin: 0 0 16px 0;",
                "Tap to cycle: Normal -> Work -> Occasional -> Distracting (tap Distracting to unlock)"
            }

            div {
                style: "flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 4px;",
                if apps.is_empty() {
                    div {
                        style: "text-align: center; color: #555555; margin-top: 64px; font-size: 0.95rem;",
                        "No apps available."
                    }
                } else {
                    for (app, policy, is_temporarily_unlocked) in apps.into_iter() {
                        {
                            let key_str = format!("{}/{}", app.package_name, app.activity_name);
                            let label = app.label.clone();
                            let (policy_text, policy_color) =
                                policy_label(policy, is_temporarily_unlocked);
                            rsx! {
                                button {
                                    key: "{key_str}",
                                    style: "background-color: transparent; color: #ffffff; border: none; border-bottom: 1px solid #141414; display: flex; justify-content: space-between; align-items: center; padding: 14px 4px; font-size: 1rem; cursor: pointer; width: 100%;",
                                    onclick: move |_| on_tap_app.call(app.clone()),
                                    span {
                                        style: "text-align: left;",
                                        "{label}"
                                    }
                                    span {
                                        style: "font-size: 0.85rem; color: {policy_color};",
                                        "{policy_text}"
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if let Some(wait) = active_unlock_wait {
                {
                    let remaining_secs = wait.remaining_secs();
                    let app_label = wait.app.label;
                    rsx! {
                        UnlockWaitDialog {
                            app_label: app_label,
                            remaining_secs: remaining_secs,
                            error_message: unlock_wait_error,
                            on_cancel: move |_| on_cancel_unlock_wait.call(()),
                            on_unlock_one_session: move |_| on_confirm_unlock_one_session.call(()),
                            on_mark_normal: move |_| on_confirm_mark_normal.call(()),
                        }
                    }
                }
            }
        }
    }
}
