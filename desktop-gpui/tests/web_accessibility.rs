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
