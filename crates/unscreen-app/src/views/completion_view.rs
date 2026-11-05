//! Celebratory completion view presenting completed session metrics and return navigation.

use dioxus::prelude::*;
use unscreen_core::SessionLog;

#[component]
pub fn CompletionView(
    log: SessionLog,
    on_dismiss: EventHandler<()>,
) -> Element {
    let completed_minutes = log.elapsed_secs / 60;

    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; justify-content: space-between; align-items: center; padding: 48px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",

            header {
                style: "margin-top: 32px; text-align: center;",
                div {
                    style: "font-size: 2.5rem; margin-bottom: 12px;",
                    "✓"
                }
                h1 {
                    style: "font-size: 1.5rem; font-weight: 400; letter-spacing: 0.05em; margin: 0;",
                    "Focus Complete"
                }
            }

            div {
                style: "text-align: center; background-color: #0d0d0d; border: 1px solid #1f1f1f; border-radius: 16px; padding: 32px 48px; max-width: 280px; width: 100%; box-sizing: border-box;",
                div {
                    style: "font-size: 3rem; font-weight: 300; color: #ffffff;",
                    "{completed_minutes}"
                    span {
                        style: "font-size: 1.25rem; color: #666666; margin-left: 4px;",
                        "min"
                    }
                }
                p {
                    style: "font-size: 0.85rem; color: #666666; margin-top: 8px; margin-bottom: 0;",
                    "Preset: {log.preset.as_str()}"
                }
            }

            footer {
                style: "text-align: center; width: 100%; max-width: 280px;",
                button {
                    style: "background-color: #ffffff; color: #000000; border: none; border-radius: 12px; padding: 16px; font-size: 1rem; font-weight: 600; width: 100%; cursor: pointer;",
                    onclick: move |_| on_dismiss.call(()),
                    "Return"
                }
            }
        }
    }
}
