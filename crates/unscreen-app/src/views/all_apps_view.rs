//! Alphabetical text-only list of launchable installed apps.

use dioxus::prelude::*;
use unscreen_core::InstalledApp;

#[component]
pub fn AllAppsView(
    apps: Vec<InstalledApp>,
    on_launch_app: EventHandler<InstalledApp>,
    on_back: EventHandler<()>,
) -> Element {
    rsx! {
        div {
            style: "min-height: 100vh; background-color: #000000; color: #ffffff; display: flex; flex-direction: column; padding: 32px 24px; box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;",

            header {
                style: "display: flex; align-items: center; justify-content: space-between; margin-bottom: 24px;",
                button {
                    style: "background-color: transparent; color: #aaaaaa; border: none; font-size: 1rem; cursor: pointer; padding: 8px 0;",
                    onclick: move |_| on_back.call(()),
                    "← Back"
                }
                h1 {
                    style: "font-size: 1.1rem; font-weight: 500; margin: 0; letter-spacing: 0.05em; text-transform: uppercase;",
                    "All Apps"
                }
                div { style: "width: 48px;" }
            }

            div {
                style: "flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 4px;",
                if apps.is_empty() {
                    div {
                        style: "text-align: center; color: #555555; margin-top: 64px; font-size: 0.95rem;",
                        "No apps available."
                    }
                } else {
                    for app in apps.into_iter() {
                        {
                            let key_str = format!("{}/{}", app.package_name, app.activity_name);
                            let label = app.label.clone();
                            rsx! {
                                button {
                                    key: "{key_str}",
                                    style: "background-color: transparent; color: #ffffff; border: none; border-bottom: 1px solid #141414; text-align: left; padding: 14px 4px; font-size: 1.05rem; font-weight: 400; cursor: pointer; width: 100%;",
                                    onclick: move |_| on_launch_app.call(app.clone()),
                                    "{label}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
