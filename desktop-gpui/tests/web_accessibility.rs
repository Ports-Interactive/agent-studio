//! Exercise the occlusion flag against the GPUI build linked by both targets.
use gpui_kit::{Element, InteractiveElement, StatefulInteractiveElement, accesskit, div};

use gpui_kit::accesskit::{HasPopup, Live, Node, Role};

#[path = "../vendor/gpui_platform_web/src/accessibility_values.rs"]
mod values;

#[test]
fn polite_counts_must_not_turn_elapsed_time_into_live_announcements() {
    let mut node = Node::new(Role::Status);
    assert_eq!(values::live(&node), None);
    for (level, expected) in [
        (Live::Polite, "polite"),
        (Live::Assertive, "assertive"),
        (Live::Off, "off"),
    ] {
        node.set_live(level);
        assert_eq!(values::live(&node), Some(expected));
    }
    node.clear_live();
    assert_eq!(values::live(&node), None);
    node.set_live(Live::Polite);
    node.set_role(Role::Timer);
    assert_eq!(values::live(&node), Some("off"));
    node.set_hidden();
    assert_eq!(values::live(&node), None);
}

#[test]
fn popup_kind_tracks_visibility_updates_and_pooled_row_reuse() {
    let mut node = Node::new(Role::Button);
    assert_eq!(values::popup(&node), None);
    for (kind, expected) in [
        (HasPopup::Menu, "menu"),
        (HasPopup::Listbox, "listbox"),
        (HasPopup::Tree, "tree"),
        (HasPopup::Grid, "grid"),
        (HasPopup::Dialog, "dialog"),
    ] {
        node.set_has_popup(kind);
        assert_eq!(values::popup(&node), Some(expected));
    }
    node.clear_has_popup();
    assert_eq!(values::popup(&node), None);
    node.set_has_popup(HasPopup::Menu);
    node.set_hidden();
    assert_eq!(values::popup(&node), None);
}

#[test]
fn changing_a_visible_choice_preserves_the_name_and_removes_stale_values() {
    for role in [Role::Button, Role::ComboBox] {
        let mut node = Node::new(role);
        node.set_label("Model");
        assert!(values::description(&node).is_none());
        node.set_value("Opus 5");
        assert_eq!(values::description(&node).as_deref(), Some("Opus 5"));
        node.set_value("Sonnet 5");
        assert_eq!(values::description(&node).as_deref(), Some("Sonnet 5"));
        node.set_description("Unavailable");
        assert_eq!(
            values::description(&node).as_deref(),
            Some("Sonnet 5. Unavailable")
        );
        node.set_value("Unavailable");
        assert_eq!(values::description(&node).as_deref(), Some("Unavailable"));
        node.clear_value();
        assert_eq!(values::description(&node).as_deref(), Some("Unavailable"));
        node.clear_description();
        assert!(values::description(&node).is_none());
        node.set_value("Model");
        assert!(values::description(&node).is_none());
        node.set_value("Opus 5");
        node.set_hidden();
        assert!(values::description(&node).is_none());
        assert_eq!(node.label(), Some("Model"));
    }
}

#[test]
fn only_visible_select_controls_can_describe_their_string_value() {
    for role in [
        Role::TextInput,
        Role::MultilineTextInput,
        Role::SearchInput,
        Role::PasswordInput,
        Role::EditableComboBox,
        Role::TextRun,
        Role::Slider,
        Role::GenericContainer,
    ] {
        let mut node = Node::new(role);
        node.set_value("synthetic test input");
        assert!(values::description(&node).is_none(), "{role:?}");
        node.set_description("Visible hint");
        assert_eq!(values::description(&node).as_deref(), Some("Visible hint"));
    }
    let mut node = Node::new(Role::Button);
    node.set_value("51 percent");
    node.set_numeric_value(51.);
    assert!(values::description(&node).is_none());
}

fn semantics(element: impl Element) -> accesskit::Node {
    let mut node = accesskit::Node::new(element.a11y_role().unwrap());
    element.write_a11y_info(&mut node);
    node
}

#[test]
fn covered_container_has_a_role_and_leaves_siblings_alone() {
    let node = semantics(div().id("covered").aria_hidden());
    assert!(node.is_hidden());
    assert_eq!(node.role(), accesskit::Role::Group);
    let visible = semantics(div().id("foreground").role(accesskit::Role::Group));
    assert!(!visible.is_hidden());
    assert_eq!(div().id("decorative").a11y_role(), None);
}

#[test]
fn disabling_omits_actions_and_keeps_the_picker_name() {
    let picker = |disabled| {
        semantics(
            div()
                .id("picker")
                .role(accesskit::Role::ComboBox)
                .aria_label("Model")
                .tab_index(0)
                .on_click(|_, _, _| {})
                .aria_disabled(disabled),
        )
    };
    let disabled = picker(true);
    assert_eq!(disabled.label(), Some("Model"));
    assert!(disabled.is_disabled());
    assert!(!disabled.supports_action(accesskit::Action::Click));
    assert!(!disabled.supports_action(accesskit::Action::Focus));
    let enabled = picker(false);
    assert!(!enabled.is_disabled());
    assert!(enabled.supports_action(accesskit::Action::Click));
    assert!(enabled.supports_action(accesskit::Action::Focus));
}

#[test]
fn explicit_roles_and_names_survive_being_covered() {
    let node = semantics(
        div()
            .id("workflow-panel")
            .role(accesskit::Role::TabPanel)
            .aria_label("Workflow")
            .aria_hidden(),
    );
    assert!(node.is_hidden());
    assert_eq!(node.role(), accesskit::Role::TabPanel);
    assert_eq!(node.label(), Some("Workflow"));
}
