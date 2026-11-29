use dioxus::dioxus_core::{
    AttributeValue, ElementId, Template, TemplateNode, VirtualDom, WriteMutations,
};
use dioxus::prelude::*;
use unscreen_app::{ActiveSessionView, PresetPickerView};
use unscreen_core::{DurationPreset, InstalledApp};

#[derive(Default)]
struct TextCollector {
    texts: Vec<String>,
}

impl TextCollector {
    fn collect_template_node(&mut self, node: &TemplateNode) {
        match node {
            TemplateNode::Element { children, .. } => {
                for child in *children {
                    self.collect_template_node(child);
                }
            }
            TemplateNode::Text { text } => {
                self.texts.push((*text).to_string());
            }
            TemplateNode::Dynamic { .. } => {}
        }
    }

    fn contains_exact(&self, expected: &str) -> bool {
        self.texts.iter().any(|t| t == expected)
    }

    fn contains_substring(&self, expected: &str) -> bool {
        self.texts.iter().any(|t| t.contains(expected))
    }
}

impl WriteMutations for TextCollector {
    fn append_children(&mut self, _id: ElementId, _m: usize) {}

    fn assign_node_id(&mut self, _path: &'static [u8], _id: ElementId) {}

    fn create_placeholder(&mut self, _id: ElementId) {}

    fn create_text_node(&mut self, value: &str, _id: ElementId) {
        self.texts.push(value.to_string());
    }

    fn load_template(&mut self, template: Template, index: usize, _id: ElementId) {
        if let Some(root) = template.roots.get(index) {
            self.collect_template_node(root);
        }
    }

    fn replace_node_with(&mut self, _id: ElementId, _m: usize) {}

    fn replace_placeholder_with_nodes(&mut self, _path: &'static [u8], _m: usize) {}

    fn insert_nodes_after(&mut self, _id: ElementId, _m: usize) {}

    fn insert_nodes_before(&mut self, _id: ElementId, _m: usize) {}

    fn set_attribute(
        &mut self,
        _name: &'static str,
        _ns: Option<&'static str>,
        _value: &AttributeValue,
        _id: ElementId,
    ) {
    }

    fn set_node_text(&mut self, value: &str, _id: ElementId) {
        self.texts.push(value.to_string());
    }

    fn create_event_listener(&mut self, _name: &'static str, _id: ElementId) {}

    fn remove_event_listener(&mut self, _name: &'static str, _id: ElementId) {}

    fn remove_node(&mut self, _id: ElementId) {}

    fn push_root(&mut self, _id: ElementId) {}
}

fn collect_rendered_text(app: fn() -> Element) -> TextCollector {
    let mut dom = VirtualDom::new(app);
    let mut collector = TextCollector::default();
    dom.rebuild(&mut collector);
    collector
}

fn sample_app(package_name: &str, activity_name: &str, label: &str) -> InstalledApp {
    InstalledApp {
        package_name: package_name.to_string(),
        activity_name: activity_name.to_string(),
        label: label.to_string(),
    }
}

#[test]
fn test_preset_picker_view_excludes_pinned_and_all_apps() {
    fn preset_view() -> Element {
        rsx! {
            PresetPickerView {
                on_select: move |_| {},
                on_open_manage_apps: move |_| {},
                on_open_history: move |_| {},
            }
        }
    }

    let rendered = collect_rendered_text(preset_view);
    assert!(rendered.contains_exact("Unscreen"));
    for preset in DurationPreset::ALL {
        assert!(
            rendered.contains_exact(preset.as_str()),
            "missing preset {}",
            preset.as_str()
        );
    }
    assert!(rendered.contains_exact("Manage Apps"));
    assert!(rendered.contains_exact("View History"));
    assert!(!rendered.contains_substring("Pinned"));
    assert!(!rendered.contains_substring("All Apps"));
}

#[test]
fn test_active_session_view_renders_pinned_apps_and_all_apps() {
    fn active_view_with_pinned() -> Element {
        let pinned_apps = vec![
            sample_app("com.example.camera", "CameraActivity", "Camera"),
            sample_app("com.example.messages", "MessagesActivity", "Messages"),
        ];
        rsx! {
            ActiveSessionView {
                remaining_secs: 600,
                preset: DurationPreset::TenMinutes,
                pinned_apps: pinned_apps,
                show_friction_dialog: false,
                on_launch_app: move |_| {},
                on_toggle_friction: move |_| {},
                on_open_all_apps: move |_| {},
                on_abandon: move |_| {},
            }
        }
    }

    let rendered = collect_rendered_text(active_view_with_pinned);
    assert!(rendered.contains_exact("Target: 10m"));
    assert!(rendered.contains_exact("10:00"));
    assert!(rendered.contains_exact("Pinned"));
    assert!(rendered.contains_exact("Camera"));
    assert!(rendered.contains_exact("Messages"));
    assert!(rendered.contains_exact("All Apps"));
    assert!(rendered.contains_exact("Quit"));
}

#[test]
fn test_active_session_view_omits_pinned_heading_when_empty() {
    fn active_view_without_pinned() -> Element {
        rsx! {
            ActiveSessionView {
                remaining_secs: 600,
                preset: DurationPreset::TenMinutes,
                pinned_apps: Vec::new(),
                show_friction_dialog: false,
                on_launch_app: move |_| {},
                on_toggle_friction: move |_| {},
                on_open_all_apps: move |_| {},
                on_abandon: move |_| {},
            }
        }
    }

    let rendered = collect_rendered_text(active_view_without_pinned);
    assert!(rendered.contains_exact("10:00"));
    assert!(!rendered.contains_substring("Pinned"));
    assert!(rendered.contains_exact("All Apps"));
    assert!(rendered.contains_exact("Quit"));
}
