//! The same tree projection used for native AccessKit updates. These
//! fixtures include a deliberately nested confirmation and a deferred menu.
use gpui_kit::accesskit::{self, Node, NodeId, Role, Tree, TreeId, TreeUpdate};
use std::collections::{HashMap as FxHashMap, HashSet as FxHashSet};
#[path = "../vendor/gpui/src/window/a11y/modal.rs"]
mod modal;

fn node(id: u64, role: Role, kids: &[u64]) -> (NodeId, Node) {
    let mut n = Node::new(role);
    n.set_children(kids.iter().copied().map(NodeId).collect::<Vec<_>>());
    (NodeId(id), n)
}
fn frame(focus: u64, nodes: Vec<(NodeId, Node)>) -> TreeUpdate {
    TreeUpdate {
        nodes,
        tree: Some(Tree::new(NodeId(0))),
        tree_id: TreeId::ROOT,
        focus: NodeId(focus),
    }
}
fn item(update: &TreeUpdate, id: u64) -> &Node {
    &update
        .nodes
        .iter()
        .find(|entry| entry.0 == NodeId(id))
        .unwrap()
        .1
}
fn ids(update: &TreeUpdate) -> Vec<u64> {
    let mut found = Vec::new();
    let mut todo = vec![NodeId(0)];
    while let Some(id) = todo.pop() {
        assert!(!found.contains(&id.0));
        found.push(id.0);
        todo.extend(item(update, id.0).children().iter().rev().copied());
    }
    assert_eq!(found.len(), update.nodes.len(), "no unreachable nodes");
    found
}
fn nested() -> TreeUpdate {
    frame(
        4,
        vec![
            node(1, Role::Button, &[]),
            node(4, Role::TextInput, &[]),
            node(6, Role::Button, &[]),
            node(5, Role::AlertDialog, &[6]),
            node(7, Role::Button, &[]),
            node(3, Role::Dialog, &[4, 5, 7]),
            node(2, Role::Group, &[3]),
            node(9, Role::ListBoxOption, &[]),
            node(8, Role::ListBox, &[9]),
            node(0, Role::Window, &[1, 2, 8]),
        ],
    )
}
#[test]
fn last_modal_hides_old_focus_and_actions_but_preserves_its_deferred_list() {
    let mut doc = nested();
    let allowed = modal::project(&mut doc).unwrap();
    assert_eq!(ids(&doc), [0, 5, 6, 8, 9]);
    for id in 0..=9 {
        assert_eq!(
            allowed.contains(&NodeId(id)),
            matches!(id, 0 | 5 | 6 | 8 | 9)
        );
    }
    assert!(item(&doc, 5).is_modal());
    assert_eq!(doc.focus, NodeId(5));
    let mut doc = nested();
    doc.focus = NodeId(9);
    modal::project(&mut doc);
    assert_eq!(doc.focus, NodeId(9));
}
#[test]
fn closing_inner_dialog_exposes_outer_dialog_focus_then_closing_it_exposes_launcher() {
    let mut after_confirm = frame(
        4,
        vec![
            node(1, Role::Button, &[]),
            node(4, Role::TextInput, &[]),
            node(7, Role::Button, &[]),
            node(3, Role::Dialog, &[4, 7]),
            node(2, Role::Group, &[3]),
            node(0, Role::Window, &[1, 2]),
        ],
    );
    modal::project(&mut after_confirm);
    assert_eq!(ids(&after_confirm), [0, 3, 4, 7]);
    assert_eq!(after_confirm.focus, NodeId(4));
    let mut after_cancel = frame(
        1,
        vec![node(1, Role::Button, &[]), node(0, Role::Window, &[1])],
    );
    assert!(modal::project(&mut after_cancel).is_none());
    assert_eq!(ids(&after_cancel), [0, 1]);
    assert_eq!(after_cancel.focus, NodeId(1));
}
#[test]
fn a_docked_panel_keeps_the_composer_reachable_and_does_not_rebuild_the_tree() {
    let mut doc = frame(
        2,
        vec![
            node(1, Role::TextInput, &[]),
            node(2, Role::Button, &[]),
            node(3, Role::Group, &[2]),
            node(0, Role::Window, &[1, 3]),
        ],
    );
    assert!(modal::project(&mut doc).is_none());
    assert_eq!(ids(&doc), [0, 1, 3, 2]);
    assert_eq!(doc.focus, NodeId(2));
}
#[test]
fn hidden_ancestor_and_fully_clipped_buttons_are_absent_including_action_ids() {
    let mut doc = frame(
        4,
        vec![
            node(1, Role::Button, &[]),
            node(4, Role::Button, &[]),
            node(5, Role::Dialog, &[4]),
            node(6, Role::Group, &[5]),
            node(7, Role::Button, &[]),
            node(3, Role::TextRun, &[]),
            node(2, Role::Group, &[1, 6, 7, 3]),
            node(0, Role::Window, &[2]),
        ],
    );
    for (id, n) in &mut doc.nodes {
        match id.0 {
            3 => n.set_bounds(accesskit::Rect::new(4., 2., 4., 10.)),
            6 => n.set_hidden(),
            7 => n.set_bounds(accesskit::Rect::new(0., 1., 30., 1.)),
            1 => n.set_bounds(accesskit::Rect::new(0., 1., 20., 23.)),
            _ => (),
        }
    }
    let allowed = modal::project(&mut doc).unwrap();
    assert_eq!(ids(&doc), [0, 2, 1, 3]);
    assert_eq!(doc.focus, NodeId(0));
    for id in [4, 5, 6, 7] {
        assert!(!allowed.contains(&NodeId(id)));
    }
}
