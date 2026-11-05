fn main() {
    #[cfg(feature = "desktop")]
    {
        let cfg = dioxus::desktop::Config::new()
            .with_window(
                dioxus::desktop::WindowBuilder::new()
                    .with_title("Unscreen")
                    .with_inner_size(dioxus::desktop::LogicalSize::new(390.0, 844.0))
                    .with_resizable(false),
            );
        dioxus::LaunchBuilder::desktop()
            .with_cfg(cfg)
            .launch(unscreen_app::App);
    }
}
