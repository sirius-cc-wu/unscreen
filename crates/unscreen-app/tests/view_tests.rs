use dioxus::dioxus_core::{
    AttributeValue, ElementId, Template, TemplateAttribute, TemplateNode, VirtualDom,
    WriteMutations,
};
use dioxus::prelude::*;
use unscreen_app::{
    ActiveSessionView, FrictionDialog, ManageAppsView, PolicyPickerDialog, PresetPickerView,
    UnlockWaitDialog,
};
use unscreen_core::{AppPolicy, DurationPreset, InstalledApp, UnlockWait};

#[derive(Default)]
struct TextCollector {
    texts: Vec<String>,
    tags: Vec<&'static str>,
    styles: Vec<String>,
}

impl TextCollector {
    fn collect_template_node(&mut self, node: &TemplateNode) {
        match node {
            TemplateNode::Element {
                tag,
                attrs,
                children,
                ..
            } => {
                self.tags.push(*tag);
                for attr in *attrs {
                    if let TemplateAttribute::Static {
                        name: "style",
                        value,
                        ..
                    } = attr
                    {
                        self.styles.push((*value).to_string());
                    }
                }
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

    fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(&tag)
    }

    fn has_style_substring(&self, snippet: &str) -> bool {
        self.styles.iter().any(|s| s.contains(snippet))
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
        name: &'static str,
        _ns: Option<&'static str>,
        value: &AttributeValue,
        _id: ElementId,
    ) {
        if name == "style" {
            if let AttributeValue::Text(s) = value {
                self.styles.push(s.clone());
            }
        }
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
fn test_preset_picker_view_excludes_apps_and_all_apps() {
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
    assert!(!rendered.contains_substring("Work"));
    assert!(!rendered.contains_substring("Occasional"));
    assert!(!rendered.contains_substring("Pinned"));
    assert!(!rendered.contains_substring("All Apps"));
    assert!(!rendered.contains_substring("Wake-Up"));
    assert!(rendered.contains_exact("7h"));
}

#[test]
fn test_active_session_view_work_expanded_occasional_collapsed_by_default() {
    fn active_view_collapsed() -> Element {
        let work_apps = vec![
            sample_app("com.example.mail", "MailActivity", "Mail"),
            sample_app("com.example.notes", "NotesActivity", "Notes"),
        ];
        let occasional_apps = vec![
            sample_app("com.example.camera", "CameraActivity", "Camera"),
            sample_app("com.example.maps", "MapsActivity", "Maps"),
        ];
        rsx! {
            ActiveSessionView {
                remaining_secs: 600,
                preset: DurationPreset::TenMinutes,
                wake_up_alarm: false,
                work_apps: work_apps,
                occasional_apps: occasional_apps,
                show_occasional: false,
                show_friction_dialog: false,
                on_toggle_wake_up: move |_| {},
                on_launch_app: move |_| {},
                on_toggle_occasional: move |_| {},
                on_toggle_friction: move |_| {},
                on_open_all_apps: move |_| {},
                on_abandon: move |_| {},
            }
        }
    }

    let rendered = collect_rendered_text(active_view_collapsed);
    assert!(rendered.contains_exact("Target: 10m"));
    assert!(rendered.contains_exact("10:00"));
    assert!(rendered.contains_exact("Wake-Up: Off"));
    assert!(!rendered.has_tag("img"));
    assert!(!rendered.has_tag("svg"));
    assert!(rendered.contains_exact("Work"));
    assert!(rendered.contains_exact("Mail"));
    assert!(rendered.contains_exact("Notes"));
    assert!(rendered.contains_exact("Occasional (2)"));
    assert!(rendered.contains_exact("▸"));
    assert!(!rendered.contains_exact("Camera"));
    assert!(!rendered.contains_exact("Maps"));
    assert!(rendered.contains_exact("All Apps"));
    assert!(rendered.contains_exact("Quit"));
}

#[test]
fn test_active_session_view_renders_occasional_apps_when_expanded() {
    fn active_view_expanded() -> Element {
        let work_apps = vec![sample_app("com.example.mail", "MailActivity", "Mail")];
        let occasional_apps = vec![
            sample_app("com.example.camera", "CameraActivity", "Camera"),
            sample_app("com.example.maps", "MapsActivity", "Maps"),
        ];
        rsx! {
            ActiveSessionView {
                remaining_secs: 600,
                preset: DurationPreset::TenMinutes,
                wake_up_alarm: false,
                work_apps: work_apps,
                occasional_apps: occasional_apps,
                show_occasional: true,
                show_friction_dialog: false,
                on_toggle_wake_up: move |_| {},
                on_launch_app: move |_| {},
                on_toggle_occasional: move |_| {},
                on_toggle_friction: move |_| {},
                on_open_all_apps: move |_| {},
                on_abandon: move |_| {},
            }
        }
    }

    let rendered = collect_rendered_text(active_view_expanded);
    assert!(rendered.contains_exact("Work"));
    assert!(rendered.contains_exact("Mail"));
    assert!(rendered.contains_exact("Occasional (2)"));
    assert!(rendered.contains_exact("▾"));
    assert!(rendered.contains_exact("Camera"));
    assert!(rendered.contains_exact("Maps"));
}

#[test]
fn test_active_session_view_omits_empty_work_and_occasional_sections() {
    fn active_view_empty() -> Element {
        rsx! {
            ActiveSessionView {
                remaining_secs: 600,
                preset: DurationPreset::TenMinutes,
                wake_up_alarm: false,
                work_apps: Vec::new(),
                occasional_apps: Vec::new(),
                show_occasional: false,
                show_friction_dialog: false,
                on_toggle_wake_up: move |_| {},
                on_launch_app: move |_| {},
                on_toggle_occasional: move |_| {},
                on_toggle_friction: move |_| {},
                on_open_all_apps: move |_| {},
                on_abandon: move |_| {},
            }
        }
    }

    let rendered = collect_rendered_text(active_view_empty);
    assert!(rendered.contains_exact("10:00"));
    assert!(!rendered.contains_substring("Work"));
    assert!(!rendered.contains_substring("Occasional"));
    assert!(rendered.contains_exact("All Apps"));
    assert!(rendered.contains_exact("Quit"));
}

#[test]
fn test_active_session_view_7h_wakeup_on_and_hour_boundary_formatting() {
    fn view_7h_on() -> Element {
        rsx! {
            ActiveSessionView {
                remaining_secs: 25_200,
                preset: DurationPreset::SevenHours,
                wake_up_alarm: true,
                work_apps: Vec::new(),
                occasional_apps: Vec::new(),
                show_occasional: false,
                show_friction_dialog: false,
                on_toggle_wake_up: move |_| {},
                on_launch_app: move |_| {},
                on_toggle_occasional: move |_| {},
                on_toggle_friction: move |_| {},
                on_open_all_apps: move |_| {},
                on_abandon: move |_| {},
            }
        }
    }

    fn view_one_hour() -> Element {
        rsx! {
            ActiveSessionView {
                remaining_secs: 3600,
                preset: DurationPreset::SevenHours,
                wake_up_alarm: true,
                work_apps: Vec::new(),
                occasional_apps: Vec::new(),
                show_occasional: false,
                show_friction_dialog: false,
                on_toggle_wake_up: move |_| {},
                on_launch_app: move |_| {},
                on_toggle_occasional: move |_| {},
                on_toggle_friction: move |_| {},
                on_open_all_apps: move |_| {},
                on_abandon: move |_| {},
            }
        }
    }

    fn view_below_one_hour() -> Element {
        rsx! {
            ActiveSessionView {
                remaining_secs: 3599,
                preset: DurationPreset::SevenHours,
                wake_up_alarm: false,
                work_apps: Vec::new(),
                occasional_apps: Vec::new(),
                show_occasional: false,
                show_friction_dialog: false,
                on_toggle_wake_up: move |_| {},
                on_launch_app: move |_| {},
                on_toggle_occasional: move |_| {},
                on_toggle_friction: move |_| {},
                on_open_all_apps: move |_| {},
                on_abandon: move |_| {},
            }
        }
    }

    let rendered_7h = collect_rendered_text(view_7h_on);
    assert!(rendered_7h.contains_exact("Target: 7h"));
    assert!(rendered_7h.contains_exact("7:00:00"));
    assert!(rendered_7h.contains_exact("Wake-Up: On"));
    assert!(rendered_7h.has_style_substring("font-size: 3.25rem;"));
    assert!(rendered_7h.has_style_substring("background-color: #000000;"));
    assert!(!rendered_7h.contains_substring("Snooze"));
    assert!(!rendered_7h.has_tag("img"));
    assert!(!rendered_7h.has_tag("svg"));

    let rendered_1h = collect_rendered_text(view_one_hour);
    assert!(rendered_1h.contains_exact("1:00:00"));
    assert!(rendered_1h.has_style_substring("font-size: 3.25rem;"));

    let rendered_sub_1h = collect_rendered_text(view_below_one_hour);
    assert!(rendered_sub_1h.contains_exact("59:59"));
    assert!(rendered_sub_1h.contains_exact("Wake-Up: Off"));
    assert!(rendered_sub_1h.has_style_substring("font-size: 4rem;"));
}

#[test]
fn test_friction_dialog_multi_hour_and_sub_hour_formatting() {
    fn dialog_multi_hour() -> Element {
        rsx! {
            FrictionDialog {
                remaining_secs: 24_300,
                on_cancel: move |_| {},
                on_confirm: move |_| {},
            }
        }
    }

    fn dialog_sub_hour() -> Element {
        rsx! {
            FrictionDialog {
                remaining_secs: 900,
                on_cancel: move |_| {},
                on_confirm: move |_| {},
            }
        }
    }

    let multi = collect_rendered_text(dialog_multi_hour);
    assert!(multi.contains_substring("6h 45m 00s remaining"));

    let sub = collect_rendered_text(dialog_sub_hour);
    assert!(sub.contains_substring("15m 00s remaining"));
}

#[test]
fn test_manage_apps_view_status_labels_and_modals() {
    fn manage_view_with_statuses() -> Element {
        let apps = vec![
            (
                sample_app("com.example.camera", "Main", "Camera"),
                AppPolicy::Work,
                false,
            ),
            (
                sample_app("com.example.reddit", "Main", "Reddit"),
                AppPolicy::Distracting,
                true,
            ),
            (
                sample_app("com.example.youtube", "Main", "YouTube"),
                AppPolicy::Distracting,
                false,
            ),
        ];
        rsx! {
            ManageAppsView {
                apps: apps,
                active_unlock_wait: None,
                active_policy_picker: None,
                modal_error: None,
                on_tap_app: move |_| {},
                on_select_policy: move |_| {},
                on_cancel_policy_picker: move |_| {},
                on_cancel_unlock_wait: move |_| {},
                on_confirm_unlock_one_session: move |_| {},
                on_confirm_mark_normal: move |_| {},
                on_back: move |_| {},
            }
        }
    }

    let rendered = collect_rendered_text(manage_view_with_statuses);
    assert!(rendered.contains_exact("Manage Apps"));
    assert!(rendered.contains_exact("Tap an app to choose its policy (tap Distracting to unlock)"));
    assert!(rendered.contains_exact("Camera"));
    assert!(rendered.contains_exact("Work"));
    assert!(rendered.contains_exact("Reddit"));
    assert!(rendered.contains_exact("Unlocked (1 session)"));
    assert!(rendered.contains_exact("YouTube"));
    assert!(rendered.contains_exact("Distracting"));
    assert!(!rendered.contains_exact("Unlock for 1 Session"));
    assert!(!rendered.has_tag("img"));
    assert!(!rendered.has_tag("svg"));

    fn manage_view_with_unlock_wait_modal() -> Element {
        let youtube = sample_app("com.example.youtube", "Main", "YouTube");
        let wait = UnlockWait::start(youtube.clone(), 1000);
        rsx! {
            ManageAppsView {
                apps: vec![(youtube, AppPolicy::Distracting, false)],
                active_unlock_wait: Some(wait),
                active_policy_picker: None,
                modal_error: Some("Storage write failed".to_string()),
                on_tap_app: move |_| {},
                on_select_policy: move |_| {},
                on_cancel_policy_picker: move |_| {},
                on_cancel_unlock_wait: move |_| {},
                on_confirm_unlock_one_session: move |_| {},
                on_confirm_mark_normal: move |_| {},
                on_back: move |_| {},
            }
        }
    }

    let modal = collect_rendered_text(manage_view_with_unlock_wait_modal);
    assert!(modal.contains_exact("YouTube"));
    assert!(modal.contains_exact("60s"));
    assert!(modal.contains_exact("Storage write failed"));
    assert!(modal.contains_exact("Unlock for 1 Session"));
    assert!(modal.contains_exact("Mark as Normal"));
    assert!(modal.contains_exact("Cancel"));

    fn manage_view_with_policy_picker() -> Element {
        let maps = sample_app("com.example.maps", "Main", "Maps");
        rsx! {
            ManageAppsView {
                apps: vec![(maps.clone(), AppPolicy::Occasional, false)],
                active_unlock_wait: None,
                active_policy_picker: Some((maps, AppPolicy::Occasional)),
                modal_error: Some("Picker save failed".to_string()),
                on_tap_app: move |_| {},
                on_select_policy: move |_| {},
                on_cancel_policy_picker: move |_| {},
                on_cancel_unlock_wait: move |_| {},
                on_confirm_unlock_one_session: move |_| {},
                on_confirm_mark_normal: move |_| {},
                on_back: move |_| {},
            }
        }
    }

    let picker = collect_rendered_text(manage_view_with_policy_picker);
    assert!(picker.contains_exact("Maps"));
    assert!(picker.contains_exact("Picker save failed"));
    assert!(picker.contains_exact("Work"));
    assert!(picker.contains_exact("Occasional"));
    assert!(picker.contains_exact("Normal"));
    assert!(picker.contains_exact("Distracting"));
    assert!(picker.contains_exact("Cancel"));
    assert!(!picker.contains_exact("Unlock for 1 Session"));
    assert!(!picker.has_tag("img"));
    assert!(!picker.has_tag("svg"));
}

#[derive(Default)]
struct ButtonCollector {
    buttons: Vec<(String, bool)>,
    styles: Vec<String>,
    texts: Vec<String>,
}

impl ButtonCollector {
    fn visit_node(&mut self, node: &TemplateNode) {
        match node {
            TemplateNode::Element {
                tag,
                attrs,
                children,
                ..
            } => {
                let mut disabled = false;
                let mut style = String::new();
                for attr in *attrs {
                    if let TemplateAttribute::Static { name, value, .. } = attr {
                        if *name == "disabled" && *value != "false" {
                            disabled = true;
                        }
                        if *name == "style" {
                            style = (*value).to_string();
                        }
                    }
                }
                if !style.is_empty() {
                    self.styles.push(style);
                }
                if *tag == "button" {
                    let mut label = String::new();
                    for child in *children {
                        if let TemplateNode::Text { text } = child {
                            label.push_str(text);
                        }
                    }
                    self.buttons.push((label, disabled));
                }
                for child in *children {
                    self.visit_node(child);
                }
            }
            TemplateNode::Text { text } => self.texts.push((*text).to_string()),
            TemplateNode::Dynamic { .. } => {}
        }
    }

    fn is_disabled(&self, label: &str) -> Option<bool> {
        self.buttons
            .iter()
            .find(|(text, _)| text == label)
            .map(|(_, disabled)| *disabled)
    }
}

impl WriteMutations for ButtonCollector {
    fn append_children(&mut self, _id: ElementId, _m: usize) {}
    fn assign_node_id(&mut self, _path: &'static [u8], _id: ElementId) {}
    fn create_placeholder(&mut self, _id: ElementId) {}
    fn create_text_node(&mut self, value: &str, _id: ElementId) {
        self.texts.push(value.to_string());
    }
    fn load_template(&mut self, template: Template, index: usize, _id: ElementId) {
        if let Some(root) = template.roots.get(index) {
            self.visit_node(root);
        }
    }
    fn replace_node_with(&mut self, _id: ElementId, _m: usize) {}
    fn replace_placeholder_with_nodes(&mut self, _path: &'static [u8], _m: usize) {}
    fn insert_nodes_after(&mut self, _id: ElementId, _m: usize) {}
    fn insert_nodes_before(&mut self, _id: ElementId, _m: usize) {}
    fn set_attribute(
        &mut self,
        name: &'static str,
        _ns: Option<&'static str>,
        value: &AttributeValue,
        id: ElementId,
    ) {
        if name == "disabled" {
            let is_disabled = match value {
                AttributeValue::Bool(b) => *b,
                AttributeValue::Text(s) => s != "false",
                _ => false,
            };
            self.buttons.push((format!("id:{:?}", id), is_disabled));
        }
        if name == "style" {
            if let AttributeValue::Text(s) = value {
                self.styles.push(s.clone());
            }
        }
    }
    fn set_node_text(&mut self, value: &str, _id: ElementId) {
        self.texts.push(value.to_string());
    }
    fn create_event_listener(&mut self, _name: &'static str, _id: ElementId) {}
    fn remove_event_listener(&mut self, _name: &'static str, _id: ElementId) {}
    fn remove_node(&mut self, _id: ElementId) {}
    fn push_root(&mut self, _id: ElementId) {}
}

#[test]
fn test_unlock_wait_dialog_countdown_disabled_state_and_styling() {
    fn dialog_waiting() -> Element {
        rsx! {
            UnlockWaitDialog {
                app_label: "YouTube".to_string(),
                remaining_secs: 45,
                error_message: None,
                on_cancel: move |_| {},
                on_unlock_one_session: move |_| {},
                on_mark_normal: move |_| {},
            }
        }
    }

    fn dialog_one_session_ready() -> Element {
        rsx! {
            UnlockWaitDialog {
                app_label: "YouTube".to_string(),
                remaining_secs: 30,
                error_message: None,
                on_cancel: move |_| {},
                on_unlock_one_session: move |_| {},
                on_mark_normal: move |_| {},
            }
        }
    }

    fn dialog_ready() -> Element {
        rsx! {
            UnlockWaitDialog {
                app_label: "YouTube".to_string(),
                remaining_secs: 0,
                error_message: Some("Disk full".to_string()),
                on_cancel: move |_| {},
                on_unlock_one_session: move |_| {},
                on_mark_normal: move |_| {},
            }
        }
    }

    let mut waiting_dom = VirtualDom::new(dialog_waiting);
    let mut waiting = ButtonCollector::default();
    waiting_dom.rebuild(&mut waiting);
    assert!(waiting.texts.iter().any(|t| t == "YouTube"));
    assert!(waiting.texts.iter().any(|t| t == "45s"));
    assert!(waiting
        .texts
        .iter()
        .any(|t| t == "Wait in the foreground: 30s for 1 session, 60s for Normal."));
    assert!(waiting.styles.iter().any(|s| s.contains("#121212")));
    assert_eq!(waiting.is_disabled("Cancel"), Some(false));
    let waiting_disabled_count = waiting.buttons.iter().filter(|(_, d)| *d).count();
    assert_eq!(waiting_disabled_count, 2);

    let mut staged_dom = VirtualDom::new(dialog_one_session_ready);
    let mut staged = ButtonCollector::default();
    staged_dom.rebuild(&mut staged);
    assert!(staged.texts.iter().any(|t| t == "30s"));
    assert!(staged
        .texts
        .iter()
        .any(|t| t == "Wait in the foreground: 30s for 1 session, 60s for Normal."));
    assert_eq!(staged.is_disabled("Cancel"), Some(false));
    let staged_disabled_flags: Vec<bool> = staged
        .buttons
        .iter()
        .filter(|(label, _)| label.starts_with("id:"))
        .map(|(_, disabled)| *disabled)
        .collect();
    assert_eq!(staged_disabled_flags, vec![false, true]);
    assert_eq!(staged.buttons.iter().filter(|(_, d)| *d).count(), 1);
    assert!(staged
        .styles
        .iter()
        .any(|s| s.contains("background-color: #ffffff; color: #000000;")));
    assert!(staged
        .styles
        .iter()
        .any(|s| s.contains("cursor: not-allowed;")));

    let mut ready_dom = VirtualDom::new(dialog_ready);
    let mut ready = ButtonCollector::default();
    ready_dom.rebuild(&mut ready);
    assert!(ready.texts.iter().any(|t| t == "0s"));
    assert!(ready.texts.iter().any(|t| t == "Disk full"));
    assert!(ready.styles.iter().any(|s| s.contains("#e57373")));
    let ready_disabled_count = ready.buttons.iter().filter(|(_, d)| *d).count();
    assert_eq!(ready_disabled_count, 0);
}

#[test]
fn test_policy_picker_dialog_rendering_and_zero_media() {
    fn dialog() -> Element {
        rsx! {
            PolicyPickerDialog {
                app_label: "Maps".to_string(),
                current_policy: AppPolicy::Occasional,
                error_message: Some("Disk full".to_string()),
                on_select_policy: move |_| {},
                on_cancel: move |_| {},
            }
        }
    }

    let rendered = collect_rendered_text(dialog);
    assert!(rendered.contains_exact("Maps"));
    assert!(rendered.contains_exact("Disk full"));
    assert!(rendered.contains_exact("Work"));
    assert!(rendered.contains_exact("Occasional"));
    assert!(rendered.contains_exact("Normal"));
    assert!(rendered.contains_exact("Distracting"));
    assert!(rendered.contains_exact("Cancel"));
    assert!(rendered.has_style_substring("#121212"));
    assert!(rendered.has_style_substring("#e57373"));
    assert!(!rendered.has_tag("img"));
    assert!(!rendered.has_tag("svg"));
}
