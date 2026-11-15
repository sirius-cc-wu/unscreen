//! Deliberate 5-second pause view gating distracting app launches outside focus sessions.

use dioxus::prelude::*;
use unscreen_core::InstalledApp;

#[component]
pub fn DeliberatePauseView(
    app: InstalledApp,
    remaining_secs: u32,
    on_confirm: EventHandler<()>,
    on_cancel: EventHandler<()>,
) -> Element {
    let can_open = remaining_secs == 0;
    let open_style = if can_open {
        "background-color: #ffffff; color: #000000; border: none; border-radius: 12px; padding: 16px; font-size: 1rem; font-weight: 600; width: 100%; cursor: pointer;"
    } else {
        "background-color: #111111; color: #555555; border: 1px solid #222222; border-radius: 12px; padding: 16px; font-size: 1rem; font-weight: 500; width: 100%; cursor: not-allowed;"
    };
    let status_text = if can_open {
        format!("Ready to open {}.", app.label)
    } else {
        format!("Take a breath before opening {}.", app.label)
    };

    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; justify-content: space-between; align-items: center; padding: 48px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",

            header {
                style: "text-align: center; margin-top: 24px;",
                span {
                    style: "font-size: 0.8rem; letter-spacing: 0.1em; color: #666666; text-transform: uppercase;",
                    "Deliberate Pause"
                }
                h1 {
                    style: "font-size: 1.5rem; font-weight: 400; margin: 12px 0 0 0;",
                    "{app.label}"
                }
            }

            div {
                style: "text-align: center;",
                div {
                    style: "font-size: 4rem; font-weight: 200; font-variant-numeric: tabular-nums;",
                    "{remaining_secs}s"
                }
                p {
                    style: "font-size: 0.9rem; color: #777777; margin-top: 12px;",
                    "{status_text}"
                }
            }

            footer {
                style: "display: flex; flex-direction: column; gap: 12px; width: 100%; max-width: 280px;",
                button {
                    disabled: !can_open,
                    style: "{open_style}",
                    onclick: move |_| {
                        if can_open {
                            on_confirm.call(());
                        }
                    },
                    "Open {app.label}"
                }
                button {
                    style: "background-color: transparent; color: #888888; border: 1px solid #222222; border-radius: 12px; padding: 14px; font-size: 0.95rem; width: 100%; cursor: pointer;",
                    onclick: move |_| on_cancel.call(()),
                    "Cancel"
                }
            }
        }
    }
}
