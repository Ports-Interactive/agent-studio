//! Exercise the occlusion flag against the GPUI build linked by both targets.
use gpui_kit::{Element, InteractiveElement, StatefulInteractiveElement, accesskit, div};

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
