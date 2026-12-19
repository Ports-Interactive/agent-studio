//! Project an opt-in GPUI window's complete AccessKit frame onto the
//! reachable surface. The default GPUI tree is unchanged. Only invoked
//! while a platform accessibility consumer is active.
use super::{FxHashMap, FxHashSet, NodeId, TreeUpdate, accesskit};

fn dialog(node: &accesskit::Node) -> bool {
    matches!(
        node.role(),
        accesskit::Role::Dialog | accesskit::Role::AlertDialog
    )
}

fn covered(node: &accesskit::Node) -> bool {
    // An empty insertion point can have a zero-width synthetic run.
    // Its parent still owns TextSelection references to that run.
    node.is_hidden()
        || node.role() != accesskit::Role::TextRun
            && node.bounds().is_some_and(|b| !(b.x1 > b.x0 && b.y1 > b.y0))
}

/// GPUI emits complete trees in postorder. Traverse by the declared child
/// order so a later dialog supersedes an earlier one (including its parent)
/// and a deferred menu after a dialog stays reachable. A node with no own
/// bounds, such as a synthetic text run, inherits its parent's visibility.
/// Returns the allowed action targets only when something needs filtering.
pub(super) fn project(update: &mut TreeUpdate) -> Option<FxHashSet<NodeId>> {
    let root = update.tree.as_ref()?.root;
    if !update
        .nodes
        .iter()
        .any(|(_, node)| dialog(node) || covered(node))
    {
        return None;
    }
    let offsets: FxHashMap<_, _> = update
        .nodes
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (*id, i))
        .collect();
    let mut todo: Vec<_> = update.nodes[*offsets.get(&root)?]
        .1
        .children()
        .iter()
        .rev()
        .map(|&id| (root, id))
        .collect();
    let mut visible = FxHashSet::<NodeId>::default();
    let mut children = Vec::new();
    let mut modal = root;
    while let Some((parent, id)) = todo.pop() {
        let Some(&index) = offsets.get(&id) else {
            continue;
        };
        let node = &mut update.nodes[index].1;
        if covered(node) {
            continue;
        }
        if dialog(node) {
            node.set_modal();
            children.clear();
            visible.clear();
            modal = id;
        }
        if id == modal || parent == root {
            children.push(id);
        } else if !visible.contains(&parent) {
            // A sibling inside the underlying dialog is still covered.
            // Deferred popovers are attached to the root by GPUI.
            continue;
        }
        visible.insert(id);
        todo.extend(node.children().iter().rev().map(|&child| (id, child)));
    }
    if !visible.contains(&update.focus) {
        update.focus = modal;
    }
    visible.insert(root);
    update.nodes[offsets[&root]].1.set_children(children);
    update.nodes.retain_mut(|(id, node)| {
        if !visible.contains(id) {
            return false;
        }
        if node.children().iter().any(|child| !visible.contains(child)) {
            node.set_children(
                node.children()
                    .iter()
                    .copied()
                    .filter(|id| visible.contains(id))
                    .collect::<Vec<_>>(),
            );
        }
        true
    });
    Some(visible)
}
