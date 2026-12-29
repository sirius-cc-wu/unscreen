//! Foreground-only staged 30s/60s unlock wait modal for `Distracting` apps.

use dioxus::prelude::*;
use unscreen_core::UnlockResolution;

/// Modal dialog requiring 30s foreground wait for 1-session unlock and 60s for `Normal`.
#[component]
pub fn UnlockWaitDialog(
    app_label: String,
    remaining_secs: u32,
    error_message: Option<String>,
    on_cancel: EventHandler<()>,
    on_unlock_one_session: EventHandler<()>,
    on_mark_normal: EventHandler<()>,
) -> Element {
    let one_session_locked =
        !UnlockResolution::TemporaryOneSession.is_ready_at_remaining(remaining_secs);
    let permanent_locked = !UnlockResolution::PermanentNormal.is_ready_at_remaining(remaining_secs);
    let countdown_text = format!("{remaining_secs}s");
    let primary_style = if one_session_locked {
        "background-color: #333333; color: #666666; border: none; border-radius: 8px; padding: 12px; font-size: 1rem; font-weight: 600; cursor: not-allowed;"
    } else {
        "background-color: #ffffff; color: #000000; border: none; border-radius: 8px; padding: 12px; font-size: 1rem; font-weight: 600; cursor: pointer;"
    };
    let secondary_style = if permanent_locked {
        "background-color: transparent; color: #666666; border: 1px solid #333333; border-radius: 8px; padding: 10px; font-size: 0.9rem; cursor: not-allowed;"
    } else {
        "background-color: transparent; color: #e57373; border: 1px solid #e57373; border-radius: 8px; padding: 10px; font-size: 0.9rem; cursor: pointer;"
    };

    rsx! {
        div {
            style: "position: fixed; inset: 0; background-color: rgba(0, 0, 0, 0.85); display: flex; align-items: center; justify-content: center; z-index: 100; padding: 24px; box-sizing: border-box;",
            div {
                style: "background-color: #121212; border: 1px solid #333333; border-radius: 16px; padding: 24px; max-width: 320px; width: 100%; text-align: center; color: #ffffff; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",
                h2 {
                    style: "font-size: 1.25rem; font-weight: 600; margin-top: 0; margin-bottom: 8px; color: #ffffff;",
                    "{app_label}"
                }
                p {
                    style: "font-size: 0.9rem; color: #aaaaaa; margin-top: 0; margin-bottom: 16px; line-height: 1.4;",
                    "Wait in the foreground: 30s for 1 session, 60s for Normal."
                }
                div {
                    style: "font-size: 2.5rem; font-weight: 600; color: #ffffff; margin-bottom: 16px; font-variant-numeric: tabular-nums;",
                    "{countdown_text}"
                }
                if let Some(msg) = error_message {
                    p {
                        style: "font-size: 0.85rem; color: #e57373; margin-top: 0; margin-bottom: 16px; line-height: 1.35;",
                        "{msg}"
                    }
                }
                div {
                    style: "display: flex; flex-direction: column; gap: 12px;",
                    button {
                        style: "{primary_style}",
                        disabled: one_session_locked,
                        onclick: move |_| on_unlock_one_session.call(()),
                        "Unlock for 1 Session"
                    }
                    button {
                        style: "{secondary_style}",
                        disabled: permanent_locked,
                        onclick: move |_| on_mark_normal.call(()),
                        "Mark as Normal"
                    }
                    button {
                        style: "background-color: transparent; color: #aaaaaa; border: 1px solid #333333; border-radius: 8px; padding: 10px; font-size: 0.9rem; cursor: pointer;",
                        onclick: move |_| on_cancel.call(()),
                        "Cancel"
                    }
                }
            }
        }
    }
}
