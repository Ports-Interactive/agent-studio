//! Accessibility support, provided by [AccessKit][accesskit].
//!
//! For a guide to making your app accessible, see the
//! [Accessibility chapter](https://gpui.rs/docs/app/accessibility/) of the GPUI
//! documentation.
//!
//! ## Architecture
//!
//! ```text
//!                              ┌────────────────────────────────┐   ┌─────────────────────┐
//!                           ┌─▶│ AccessKit Adapter (MacOS)      │◀─▶│ MacOS System APIs   │
//!                           │  └────────────────────────────────┘   └─────────────────────┘
//!                           │
//! ┌──────┐   ┌───────────┐  │  ┌────────────────────────────────┐   ┌─────────────────────┐
//! │ GPUI │◀─▶│ AccessKit │◀─┼─▶│ AccessKit Adapter (Windows)    │◀─▶│ Windows System APIs │
//! └──────┘   └───────────┘  │  └────────────────────────────────┘   └─────────────────────┘
//!                           │
//!                           │  ┌────────────────────────────────┐   ┌─────────────────────┐
//!                           └─▶│ AccessKit Adapter (Linux)      │◀─▶│ dbus                │
//!                              └────────────────────────────────┘   └─────────────────────┘
//! ```
//!
//! In order for GPUI apps to be usable for people using assistive technology,
//! we must do a few things:
//! - Inform the system when the UI changes meaningfully. This includes:
//!   - Reporting new/removed/changed UI elements
//!   - *Not* reporting irrelevant UI changes, e.g. an invisible `div()` being
//!     added.
//!   - Reporting the appearance and capabilities of each UI element. For example:
//!     - What does this piece of text say?
//!     - How far along is this progress bar?
//!     - Can this node be focused?
//!     - Can this node have a value directly assigned? (e.g. a slider)
//! - Allowing the system to interact with the UI by dispatching actions to
//!   nodes. Note that AccessKit has its own [`Action`] type, which is not the
//!   [`crate::Action`] trait.
//! - Activate and deactivate accessibility features when requested by the
//!   system.
//!
//! Activating and deactivating at the right time is trivial, so I won't go into
//! detail here. The other two are almost orthogonal in implementation.
//!
//! The state for both lives in the [`A11y`] struct in this module.
//!
//! ### Reporting UI changes
//!
//! Every frame, we build a [`TreeUpdate`] and send it to the platform-specific
//! adapter. A [`TreeUpdate`] is a representation of a subset of the UI tree.
//! When the adapter receives the update, it diffs it against the previous
//! update, and calls platform-specific APIs to inform screen readers about the
//! changes. Nodes may have been created, destroyed, or updated.
//!
//! Each node has an ID, and this ID *should* be stable across frames. If a
//! node's ID changes, then, from AccessKit's point of view, it is a different
//! node.
//!
//! We derive the node ID from the [`GlobalElementId`] in
//! [`GlobalElementId::accesskit_node_id`]. Nodes without [`GlobalElementId`]s
//! cannot produce an AccessKit [`NodeId`], and so are not included in the
//! accessibility tree. We try to warn when using accessibility APIs on
//! [`div()`] without setting an ID.
//!
//! This all happens in [`Drawable::prepaint`]. The [`A11y`] struct maintains a
//! stack of nodes during prepainting, which we can use to calculate the
//! [`NodeId`]s, and record parent-child relationships. Once all [`Element`]s in
//! a frame have been prepainted, we send the resulting [`TreeUpdate`] object to
//! the adapter and the screen reader can announce the changes.
//!
//! #### Synthetic children
//!
//! Additionally, some nodes can register "synthetic children" using
//! [`Element::a11y_synthetic_children`]. Normally, one accesskit node is pushed
//! for every [`Element`] with a role and id. However, sometimes a single
//! element may want to produce many accesskit nodes. These extra nodes are
//! referred to as "synthetic children" of the element providing a non-default
//! [`Element::a11y_synthetic_children`] implementation.
//!
//! The user is provided a builder-style API using [`A11ySubtreeBuilder`], which
//! allows them to create push nodes that are children of the current node, as
//! well as modify the current node itself.
//!
//! GPUI calls this callback *after* prepainting (and just before popping the
//! corresponding element), since this step may need prepaint information to be
//! available. In the future, we may want to add prepaint information more
//! generally to [`Element::write_a11y_info`], but for now that's not necessary.
//!
//! ### Responding to actions
//!
//! On adapter creation, we provide a callback to the adapter, which can be used
//! to dispatch actions. This callback forwards to [`A11y::action_listeners`], a
//! mapping from [`NodeId`]s to action handlers (basically just `Box<dyn
//! Fn()>`).
//!
//! This is populated in:
//! - [`Window::on_a11y_action`], which is called by:
//! - [`Interactivity::paint`], which is called by:
//! - [`StatefulInteractiveElement::on_a11y_action`], which is a public-facing API
//!
//! These are cleared at the start of a frame, and re-populated during painting.
//!
//! [`NodeId`]: accesskit::NodeId

use crate::*;

pub(crate) mod debug;

use crate::{App, Bounds, FocusId, Pixels, Point, SharedString, Window};
use accesskit::{Action, NodeId, Role, TreeUpdate};
use gpui_util::collections::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use std::hash::{Hash, Hasher};
use std::mem;
use std::ops::Range;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

/// The fixed AccessKit node ID used for the root of every window's a11y tree.
pub(crate) const ROOT_NODE_ID: NodeId = NodeId(0);

/// A listener for an accessibility action on a specific node.
pub(crate) type A11yActionListener =
    Box<dyn FnMut(Option<&accesskit::ActionData>, &mut Window, &mut App) + 'static>;

/// What a view told in the frame it was drawn in, by which a later frame that reuses what it drew
/// tells it again: a tree holds every node of the window, so one left out would be gone.
pub(crate) struct ViewNodes {
    /// The frame it was told in, counting those with accessibility active.
    frame: u64,
    /// Its nodes among that frame's.
    nodes: Range<usize>,
    /// Those of them that are children of the node the view lies in.
    children: SmallVec<[NodeId; 4]>,
    /// How far it moved since, in frames nobody was told of.
    moved: Point<Pixels>,
    /// None of the views in it has yet to tell its own.
    whole: bool,
}

/// Where the nodes of a view begin, while it is drawn, and how many in the frame lacked theirs until then.
pub(crate) struct ViewNodesStart {
    nodes: usize,
    children: usize,
    lacking: usize,
}

/// What the last frame told, kept for the views the next one reuses.
#[derive(Default)]
struct LastFrame {
    nodes: Vec<(NodeId, accesskit::Node)>,
    focus: Option<NodeId>,
    active_descendant: Option<NodeId>,
    focus_ids: FxHashMap<NodeId, FocusId>,
    node_bounds: FxHashMap<NodeId, Bounds<Pixels>>,
    action_listeners: FxHashMap<NodeId, Vec<(Action, A11yActionListener)>>,
    #[cfg(debug_assertions)]
    node_info: FxHashMap<NodeId, debug::NodeDebugInfo>,
}

/// Per-window accessibility state.
///
/// Manages the AccessKit tree that is built each frame and the mappings
/// needed to dispatch incoming action requests back to the right elements.
pub(crate) struct A11y {
    /// Whether accessibility has been [forcibly disabled] for this window.
    ///
    /// [forcibly disabled]: crate::Application::new_inaccessible
    force_disabled: bool,
    /// Whether a11y features have been requested by the system.
    ///
    /// Updated by AccessKit using callbacks provided to the adapter. Can change
    /// halfway through a frame.
    active_flag: Arc<AtomicBool>,
    /// Whether a11y features are active for *this specific frame*.
    ///
    /// At the start of each frame, we load [`Self::active_flag`] (using
    /// [`Self::sync_active_flag`]) and use this to determine whether we
    /// should construct a [`TreeUpdate`] for this frame. It's important that
    /// this value is stable within a frame, because the builder API exposed by
    /// this type maintains a stack of nodes and each must be pushed and popped
    /// exactly once.
    ///
    /// At the end of the frame, we re-call [`Self::sync_active_flag`] to
    /// determine whether we should actually send the finished [`TreeUpdate`].
    active_this_frame: bool,
    /// Whether something listens as this frame begins, though it may be told of a later one.
    wanted_this_frame: bool,
    /// Nobody is told of this frame, but of one after it: something moves in the window.
    pub(crate) later: bool,
    /// How many views in this frame have yet to tell what they are: they stay as they were drawn while nobody was told,
    /// or only stand there until what takes their place can be seen.
    pub(crate) lacking: usize,
    /// What is told now lies within something disabled (`Window::with_a11y_disabled`).
    pub(crate) within_disabled: bool,
    pub(crate) nodes: A11yNodeBuilder,
    pub(crate) focus_ids: FxHashMap<NodeId, FocusId>,
    pub(crate) node_bounds: FxHashMap<NodeId, Bounds<Pixels>>,
    pub(crate) action_listeners: FxHashMap<NodeId, Vec<(Action, A11yActionListener)>>,
    /// How many frames began with accessibility active.
    frame: u64,
    last: LastFrame,
    /// The window's title, used to label the root node so assistive
    /// technology can tell windows apart.
    window_title: Option<SharedString>,
    /// The focus id we most recently reported as having no accessibility node,
    /// used to log at most once per focus change rather than every frame.
    last_focus_without_node: Option<FocusId>,
    /// Retains the last tree update (and, in debug builds, per-node provenance)
    /// so it can be dumped via [`crate::Window::debug_a11y_tree_json`].
    debug: debug::A11yDebug,
    /// Maps a view's [`EntityId`] to its `Render` type name
    #[cfg(debug_assertions)]
    pub(crate) view_type_names: FxHashMap<EntityId, &'static str>,
}

/// What was told before a prepaint that may be discarded.
pub(crate) struct ToldBefore {
    start: ViewNodesStart,
    focus: Option<NodeId>,
    active_descendant: Option<NodeId>,
}

/// The role of a node and what it is called.
fn called(node: &accesskit::Node) -> (Role, String) {
    (node.role(), node.label().unwrap_or_default().to_owned())
}

impl ViewNodes {
    /// These, which were told again with those of the view around them: `from` what frame and place, which are `to`
    /// now. None where not all of those were.
    pub(crate) fn told_with(&self, from: &(u64, Range<usize>), to: &Self) -> Option<Self> {
        let (frame, from) = from;
        let is_whole = self.frame == *frame && from.len() == to.nodes.len();
        let is_within = from.start <= self.nodes.start && self.nodes.end <= from.end;
        let moved = |at: usize| at - from.start + to.nodes.start;
        (is_whole && is_within).then(|| Self {
            frame: to.frame,
            nodes: moved(self.nodes.start)..moved(self.nodes.end),
            children: self.children.clone(),
            moved: to.moved,
            whole: self.whole,
        })
    }

    /// The frame they were told in, and where among its nodes they are.
    pub(crate) fn told_in(&self) -> (u64, Range<usize>) {
        (self.frame, self.nodes.clone())
    }

    /// It moves with the view around it, which has nothing to tell yet itself.
    pub(crate) fn moves(&mut self, by: Point<Pixels>) {
        self.moved += by;
    }
}

impl A11y {
    pub(crate) fn new(
        active_flag: Arc<AtomicBool>,
        force_disabled: bool,
        window_title: Option<SharedString>,
    ) -> Self {
        Self {
            force_disabled,
            active_flag,
            active_this_frame: false,
            wanted_this_frame: false,
            later: false,
            lacking: 0,
            within_disabled: false,
            nodes: A11yNodeBuilder::new(),
            focus_ids: FxHashMap::default(),
            node_bounds: FxHashMap::default(),
            action_listeners: FxHashMap::default(),
            frame: 0,
            last: LastFrame::default(),
            window_title,
            last_focus_without_node: None,
            debug: debug::A11yDebug::default(),
            #[cfg(debug_assertions)]
            view_type_names: FxHashMap::default(),
        }
    }

    /// Logs (once per focus change) that the focused element is not exposed to
    /// assistive technology because it has no accessibility node. When this
    /// happens, screen readers fall back to announcing the whole window instead
    /// of the focused element. The fix is to give the element both an
    /// `.id(...)` and a `.role(...)`.
    pub(crate) fn note_focus_without_node(&mut self, focus_id: FocusId, reason: &str) {
        if self.last_focus_without_node != Some(focus_id) {
            self.last_focus_without_node = Some(focus_id);
            log::info!(
                "a11y: focused element ({focus_id:?}) has no accessibility node \
                 ({reason}); assistive technology will announce the whole window \
                 instead. Give it both an `.id(...)` and a `.role(...)` to expose it."
            );
        }
    }

    pub(crate) fn set_window_title(&mut self, title: impl Into<SharedString>) {
        self.window_title = Some(title.into());
    }

    /// Ensures that [`Self::is_active`] returns up to date information.
    ///
    /// See the docs for [`Self::active_flag`] and [`Self::active_this_frame`]
    /// for more commentary.
    pub(crate) fn sync_active_flag(&mut self) {
        self.wanted_this_frame = self.is_enabled() && self.active_flag.load(Ordering::SeqCst);
        self.active_this_frame = self.wanted_this_frame && !self.later;
    }

    /// Whether something listens, be it told of this frame or of a later one.
    pub(crate) fn is_wanted(&self) -> bool {
        self.wanted_this_frame
    }

    pub(crate) fn is_enabled(&self) -> bool {
        !self.force_disabled
    }

    pub(crate) fn is_active(&self) -> bool {
        self.active_this_frame
    }

    pub(crate) fn set_focusable(&mut self, node_id: NodeId, focus_id: FocusId) {
        self.focus_ids.insert(node_id, focus_id);
    }

    /// Report `node_id` as the currently-focused node, if it is present in the
    /// tree.
    ///
    /// Must only be called once per frame.
    pub(crate) fn set_focus(&mut self, node_id: NodeId) {
        // A focused node must have been registered as focusable this frame.
        if !self.focus_ids.contains_key(&node_id) {
            if cfg!(debug_assertions) {
                panic!("set_focus called for a node that was not registered with set_focusable");
            } else {
                log::warn!(
                    "a11y: set_focus called for a node that was not registered with \
                     set_focusable ({node_id:?})"
                );
            }
        }
        if self.nodes.has_node(node_id) {
            // The focused element is properly exposed; reset the dedup so a
            // later focus on a node-less element logs again.
            self.last_focus_without_node = None;
            self.nodes.set_focus(node_id);
        } else {
            // The element registered a focus handle and an id, but never got a
            // node because it has no role.
            if let Some(focus_id) = self.focus_ids.get(&node_id).copied() {
                self.note_focus_without_node(focus_id, "it has an id but no role");
            }
        }
    }

    pub(crate) fn set_active_descendant(&mut self, node_id: NodeId) {
        // The active descendant must be a descendant of the focused container,
        // not the focused node itself.
        if self.nodes.node_is_focused(node_id) {
            if cfg!(debug_assertions) {
                panic!("set_active_descendant called on the focused node");
            } else {
                log::warn!("a11y: set_active_descendant called on the focused node ({node_id:?})");
            }
            return;
        }
        if self.nodes.has_node(node_id) && self.nodes.focus_is_ancestor_of_current() {
            self.nodes.set_active_descendant(node_id);
        }
    }

    /// Clear per-frame state and push the root node to start a new frame.
    pub(crate) fn begin_frame(&mut self) {
        self.frame += 1;
        self.lacking = 0;
        self.last = LastFrame {
            nodes: std::mem::take(&mut self.nodes.told),
            focus: self.nodes.focus,
            active_descendant: self.nodes.active_descendant,
            focus_ids: std::mem::take(&mut self.focus_ids),
            node_bounds: std::mem::take(&mut self.node_bounds),
            action_listeners: std::mem::take(&mut self.action_listeners),
            #[cfg(debug_assertions)]
            node_info: std::mem::take(&mut self.nodes.node_info),
        };
        self.nodes.begin_frame(self.window_title.as_ref());
    }

    /// Notes where the nodes of a view about to be drawn begin.
    pub(crate) fn begin_view(&self) -> Option<ViewNodesStart> {
        self.is_active().then(|| ViewNodesStart {
            nodes: self.nodes.all_nodes.len(),
            children: self
                .nodes
                .nodes_stack
                .last()
                .map_or(0, |node| node.children().len()),
            lacking: self.lacking,
        })
    }

    /// The nodes of the view that was drawn since `start`.
    pub(crate) fn end_view(&self, start: Option<ViewNodesStart>) -> Option<ViewNodes> {
        let start = start?;
        let parent = self.nodes.nodes_stack.last();
        let children = parent.map_or(&[][..], |node| &node.children()[start.children..]);
        Some(ViewNodes {
            frame: self.frame,
            nodes: start.nodes..self.nodes.all_nodes.len(),
            children: children.iter().copied().collect(),
            moved: Point::default(),
            whole: self.lacking == start.lacking,
        })
    }

    /// How many children the node has that whatever is told now lies in.
    pub(crate) fn told_beside(&self) -> usize {
        let parent = self.nodes.nodes_stack.last();
        parent.map_or(0, |node| node.children().len())
    }

    /// Has the children told as `parts` say, one after another, be read in the order of the places that
    /// come first with each.
    pub(crate) fn read_in_order(&mut self, parts: &mut [(u16, Range<usize>)]) {
        let is_so = parts.is_sorted_by_key(|(at, _)| *at);
        let (Some(from), Some(to)) = (
            parts.first().map(|(_, held)| held.start),
            parts.last().map(|(_, held)| held.end),
        ) else {
            return;
        };
        let Some(parent) = self.nodes.nodes_stack.last_mut().filter(|_| !is_so) else {
            return;
        };
        parts.sort_by_key(|(at, _)| *at);
        let mut children = parent.children().to_vec();
        let told: SmallVec<[NodeId; 8]> = children[from..to].iter().copied().collect();
        let read = parts.iter().flat_map(|(_, held)| held.clone());
        for (at, own) in (from..to).zip(read) {
            children[at] = told[own - from];
        }
        parent.set_children(children);
    }

    /// Notes what was told so far, before a prepaint that may be discarded.
    pub(crate) fn told_before(&self) -> Option<ToldBefore> {
        self.begin_view().map(|start| ToldBefore {
            start,
            focus: self.nodes.focus,
            active_descendant: self.nodes.active_descendant,
        })
    }

    /// Takes back what was told since `before`, as the prepaint that told it is discarded: what is
    /// laid out in its place tells it anew.
    pub(crate) fn take_back(&mut self, before: Option<ToldBefore>) {
        let Some(before) = before else { return };
        for (id, _) in self.nodes.all_nodes.drain(before.start.nodes..) {
            self.nodes.seen_ids.remove(&id);
            self.focus_ids.remove(&id);
            self.node_bounds.remove(&id);
            #[cfg(debug_assertions)]
            self.nodes.node_info.remove(&id);
        }
        if let Some(parent) = self.nodes.nodes_stack.last_mut() {
            let children = parent.children()[..before.start.children].to_vec();
            parent.set_children(children);
        }
        self.nodes.focus = before.focus;
        self.nodes.active_descendant = before.active_descendant;
        self.lacking = before.start.lacking;
    }

    /// Whether a view that told `nodes` can be reused: all of them are still here to be told again,
    /// or nobody listens.
    pub(crate) fn can_retell(&self, nodes: Option<&ViewNodes>) -> bool {
        !self.is_active() || nodes.is_some_and(|nodes| nodes.whole && self.holds(nodes))
    }

    /// Whether the last frame told these.
    fn holds(&self, nodes: &ViewNodes) -> bool {
        nodes.frame + 1 == self.frame
    }

    /// Something in this frame has yet to tell what it is, for which nobody is told of the window.
    pub(crate) fn lacks(&mut self) {
        self.lacking += usize::from(self.is_active());
    }

    /// Tells again what a view that is reused told in the last frame, which lies `by` so much elsewhere now, in a
    /// window of that `scale`. One that told nothing then has yet to. Focus moving draws every view anew, so what of it
    /// had the focus still has it.
    pub(crate) fn retell(
        &mut self,
        view: Option<ViewNodes>,
        by: Point<Pixels>,
        scale: f32,
    ) -> Option<ViewNodes> {
        let Some(mut view) = view.filter(|view| !self.is_active() || self.holds(view)) else {
            self.lacks();
            return None;
        };
        view.moved += by;
        if !self.is_active() {
            return Some(view);
        }
        let by = view.moved;
        let moved = by.map(|by| f64::from(by.0 * scale));
        let start = self.begin_view();
        if !view.whole {
            // Those in it that told theirs are told again, or each frame would lose what the one before came to.
            self.lacks();
        }
        for at in view.nodes {
            let (id, mut node) = self.last.nodes[at].clone();
            if !self.nodes.can_push(id) {
                continue;
            }
            if by != Point::default()
                && let Some(bounds) = node.bounds()
            {
                node.set_bounds(accesskit::Rect {
                    x0: bounds.x0 + moved.x,
                    y0: bounds.y0 + moved.y,
                    x1: bounds.x1 + moved.x,
                    y1: bounds.y1 + moved.y,
                });
            }
            self.nodes.all_nodes.push((id, node));
            if let Some(focus_id) = self.last.focus_ids.remove(&id) {
                self.focus_ids.insert(id, focus_id);
            }
            if let Some(mut bounds) = self.last.node_bounds.remove(&id) {
                bounds.origin += by;
                self.node_bounds.insert(id, bounds);
            }
            if let Some(listeners) = self.last.action_listeners.remove(&id) {
                self.action_listeners.insert(id, listeners);
            }
            #[cfg(debug_assertions)]
            if let Some(info) = self.last.node_info.remove(&id) {
                self.nodes.node_info.insert(id, info);
            }
            if self.last.focus == Some(id) {
                self.nodes.focus = Some(id);
            }
            if self.last.active_descendant == Some(id) {
                self.nodes.active_descendant = Some(id);
            }
        }
        if let Some(parent) = self.nodes.nodes_stack.last_mut() {
            for child in view.children {
                parent.push_child(child);
            }
        }
        self.end_view(start)
    }

    /// The last tree is that which assistive technology was handed.
    pub(crate) fn is_handed_over(&mut self) {
        self.debug.is_handed_over();
    }

    /// What assistive technology knows the node `id` as: its role and what it is called, by the tree it was handed
    /// last.
    pub(crate) fn known_as(&self, id: NodeId) -> Option<(Role, String)> {
        self.debug.known(id).map(called)
    }

    /// Whether the last frame has the same there, be it told of that or not.
    pub(crate) fn is_still(&self, id: NodeId, known: &Option<(Role, String)>) -> bool {
        let is = self.nodes.told.iter().find(|(own, _)| *own == id);
        id == ROOT_NODE_ID || is.map(|(_, node)| called(node)) == *known
    }

    /// Finalize the tree and produce a [`TreeUpdate`] for the platform adapter: none while something in it has yet to
    /// tell what it is, for which more frames follow.
    pub(crate) fn end_frame(&mut self, frame: debug::FrameDebugInfo) -> Option<TreeUpdate> {
        if self.lacking > 0 {
            self.nodes.keep();
            return None;
        }
        let update = self.nodes.finalize();
        self.debug.capture(
            &update,
            self.nodes.focus,
            self.nodes.active_descendant,
            self.window_title.as_ref(),
            frame,
        );
        #[cfg(debug_assertions)]
        self.debug.capture_node_info(&self.nodes.node_info);
        Some(update)
    }

    pub(crate) fn debug_tree_json(&self) -> Option<String> {
        self.debug.to_json()
    }
}

/// Builder API for synthetic children. See the docs for
/// [`Element::a11y_synthetic_children`].
pub struct A11ySubtreeBuilder<'a> {
    parent_id: NodeId,
    nodes: &'a mut A11yNodeBuilder,
    /// Provenance of the real element whose `a11y_synthetic_children` is
    /// running.
    #[cfg(debug_assertions)]
    creator: debug::NodeCreator,
}

impl<'a> A11ySubtreeBuilder<'a> {
    pub(crate) fn new(parent_id: NodeId, nodes: &'a mut A11yNodeBuilder) -> Self {
        Self {
            parent_id,
            nodes,
            #[cfg(debug_assertions)]
            creator: debug::NodeCreator::default(),
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn with_creator(mut self, creator: debug::NodeCreator) -> Self {
        self.creator = creator;
        self
    }

    /// Derive a [`NodeId`] for a synthetic child.
    ///
    /// The generated ID is based on the hash of `key`, as well as the parent's
    /// ID. This means that `key`s must be unique within the same
    /// [`Element::a11y_synthetic_children`] call, but may be duplicated across
    /// different calls.
    pub fn synthetic_node_id(&self, key: impl Hash) -> NodeId {
        let mut hasher = std::hash::DefaultHasher::default();
        self.parent_id.0.hash(&mut hasher);
        key.hash(&mut hasher);
        NodeId(hasher.finish())
    }

    /// Append a synthetic leaf node as a child of this element's node.
    ///
    /// Returns `false` if a node with this id is already present in the tree,
    /// in which case the node is discarded.
    pub fn push_child(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        let pushed = self.nodes.push_leaf(id, node);
        #[cfg(debug_assertions)]
        if pushed {
            self.nodes.record_node_info(
                id,
                debug::NodeDebugInfo {
                    synthetic: true,
                    view: self.creator.view,
                    element_id: self.creator.element_id.clone(),
                    source_location: self.creator.source_location,
                },
            );
        }
        pushed
    }

    /// A mutable reference to the parent node.
    pub fn parent_node(&mut self) -> &mut accesskit::Node {
        self.nodes
            .current_node_mut()
            .expect("A11ySubtreeBuilder exists only while its element's node is on the stack")
    }
}

pub(crate) struct A11yNodeBuilder {
    ids_stack: SmallVec<[NodeId; 16]>,
    nodes_stack: SmallVec<[accesskit::Node; 16]>,
    /// This is the exact type required by accesskit, so we can't just make it a
    /// `FxHashMap<NodeId, Node>` to remove the need for `seen_ids`
    all_nodes: Vec<(NodeId, accesskit::Node)>,
    /// The nodes of the frame that ended last, but the root's.
    told: Vec<(NodeId, accesskit::Node)>,
    seen_ids: FxHashSet<NodeId>,
    /// The node that GPUI considers focused. Note that this may be different to
    /// what is reported to accesskit - see [`Self::active_descendant`]
    focus: Option<NodeId>,
    /// If a node calls `.aria_active_descendant()`, AND an ancestor is focused,
    /// override it as the focused node. This supports the "active descendant"
    /// pattern, which allows a focused container to act as if a descendant is
    /// focused.
    active_descendant: Option<NodeId>,
    #[cfg(debug_assertions)]
    node_info: FxHashMap<NodeId, debug::NodeDebugInfo>,
}

impl A11yNodeBuilder {
    fn new() -> Self {
        Self {
            ids_stack: SmallVec::new(),
            nodes_stack: SmallVec::new(),
            all_nodes: Vec::new(),
            told: Vec::new(),
            seen_ids: FxHashSet::default(),
            focus: None,
            active_descendant: None,
            #[cfg(debug_assertions)]
            node_info: FxHashMap::default(),
        }
    }

    /// Records provenance for a node already pushed this frame. Debug builds only.
    #[cfg(debug_assertions)]
    pub(crate) fn record_node_info(&mut self, id: NodeId, info: debug::NodeDebugInfo) {
        self.node_info.insert(id, info);
    }

    #[must_use]
    fn can_push(&mut self, id: NodeId) -> bool {
        debug_assert!(!self.ids_stack.is_empty(), "node pushed before push_root");

        if !self.seen_ids.insert(id) {
            debug_assert!(
                false,
                "Duplicate a11y node id: {id:?}. In a release build, this node would be silently discarded from the a11y tree."
            );
            return false;
        }

        true
    }

    /// Push a new node onto the stack. It becomes a child of the current
    /// top-of-stack node.
    ///
    /// Returns `true` if the node was successfully pushed.
    pub(crate) fn push(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        if !self.can_push(id) {
            return false;
        }

        if let Some(parent) = self.nodes_stack.last_mut() {
            parent.push_child(id);
        }
        self.ids_stack.push(id);
        self.nodes_stack.push(node);
        true
    }

    /// Add a leaf node as a child of the current top-of-stack node, without
    /// pushing it onto the stack. Semantically equivalent to a [`Self::push`]
    /// followed by a [`Self::pop`].
    ///
    /// Returns `true` if the node was successfully pushed.
    pub(crate) fn push_leaf(&mut self, id: NodeId, node: accesskit::Node) -> bool {
        if !self.can_push(id) {
            return false;
        }

        if let Some(parent) = self.nodes_stack.last_mut() {
            parent.push_child(id);
        }
        self.all_nodes.push((id, node));
        true
    }

    pub(crate) fn current_node_mut(&mut self) -> Option<&mut accesskit::Node> {
        self.nodes_stack.last_mut()
    }

    /// Pop the current node off the stack and finalize it into the all_nodes
    /// list.
    pub(crate) fn pop(&mut self) {
        debug_assert!(self.ids_stack.len() > 1, "pop would remove the root node");

        if let (Some(id), Some(node)) = (self.ids_stack.pop(), self.nodes_stack.pop()) {
            self.all_nodes.push((id, node));
        }
    }

    /// Push the root node to start a new frame.
    fn begin_frame(&mut self, window_title: Option<&SharedString>) {
        self.all_nodes.clear();
        self.ids_stack.clear();
        self.nodes_stack.clear();
        self.seen_ids.clear();
        #[cfg(debug_assertions)]
        self.node_info.clear();
        let mut root_node = accesskit::Node::new(accesskit::Role::Window);
        if let Some(title) = window_title {
            root_node.set_label(title.to_string());
        }

        self.ids_stack.push(ROOT_NODE_ID);
        self.nodes_stack.push(root_node);
        self.focus = None;
        self.active_descendant = None;
    }

    /// Returns whether a node with the given ID has been pushed in this frame.
    pub(crate) fn has_node(&self, id: NodeId) -> bool {
        id == ROOT_NODE_ID || self.seen_ids.contains(&id)
    }

    /// Returns whether `id` is the node currently reported as focused.
    pub(crate) fn node_is_focused(&self, id: NodeId) -> bool {
        self.focus == Some(id)
    }

    pub(crate) fn focus_is_ancestor_of_current(&self) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };

        // The current node is on top of the stack; everything below it is an
        // ancestor.
        let ancestor_count = self.ids_stack.len().saturating_sub(1);
        self.ids_stack[..ancestor_count].contains(&focus)
    }

    pub(crate) fn set_active_descendant(&mut self, id: NodeId) {
        if self
            .active_descendant
            .is_some_and(|existing| existing != id)
        {
            if cfg!(debug_assertions) {
                panic!("active descendant claimed by multiple nodes in one frame");
            } else {
                log::warn!(
                    "a11y: multiple nodes claimed the active descendant this frame; \
                     using last-wins ({id:?})"
                );
            }
        }
        self.active_descendant = Some(id);
    }

    pub(crate) fn set_focus(&mut self, id: NodeId) {
        if self.focus.is_some() {
            if cfg!(debug_assertions) {
                panic!("set_focus called more than once in a single frame");
            } else {
                log::warn!(
                    "a11y: set_focus called more than once in a single frame; \
                     using last-wins ({id:?})"
                );
            }
        }
        self.focus = Some(id);
    }

    /// Keeps the nodes of a frame that is told of with the next, for the views that reuses.
    fn keep(&mut self) {
        self.told = mem::take(&mut self.all_nodes);
    }

    fn finalize(&mut self) -> TreeUpdate {
        // Stack should contain only the root node
        debug_assert_eq!(self.ids_stack.len(), 1);
        debug_assert_eq!(self.ids_stack[0], ROOT_NODE_ID);

        if self.ids_stack.len() != 1 {
            log::error!(
                "a11y: Stack imbalance at end of frame: expected 1 (root), got {}. \
                 Some elements may have pushed without popping.",
                self.ids_stack.len()
            );
        }

        self.told.clone_from(&self.all_nodes);

        // Pop remaining nodes (should just be the root).
        while !self.ids_stack.is_empty() {
            if let (Some(id), Some(node)) = (self.ids_stack.pop(), self.nodes_stack.pop()) {
                self.all_nodes.push((id, node));
            }
        }

        let focus = match self.active_descendant {
            Some(id) if self.has_node(id) => id,
            Some(id) => {
                if cfg!(debug_assertions) {
                    panic!("active_descendant set to {id:?}, which is not in the tree");
                } else {
                    log::warn!("active_descendant set to {id:?}, which is not in the tree");
                    self.focus.unwrap_or(ROOT_NODE_ID)
                }
            }

            _ => self.focus.unwrap_or(ROOT_NODE_ID),
        };

        let nodes = std::mem::take(&mut self.all_nodes);
        let update = TreeUpdate {
            nodes,
            tree: Some(accesskit::Tree::new(ROOT_NODE_ID)),
            tree_id: accesskit::TreeId::ROOT,
            focus,
        };

        Self::repair_tree_update(update)
    }

    /// Accesskit panics on invalid [`TreeUpdate`]s. This function defensively
    /// checks invariants that accesskit panics on, and tries to fix them.
    fn repair_tree_update(mut update: TreeUpdate) -> TreeUpdate {
        let node_ids: FxHashSet<NodeId> = update.nodes.iter().map(|(id, _)| *id).collect();

        // Focus must point to a node in the tree.
        if !node_ids.contains(&update.focus) {
            log::error!(
                "a11y: Focused node {:?} is not in the tree ({} nodes). \
                 Falling back to root. This is a bug in the a11y tree builder.",
                update.focus,
                update.nodes.len()
            );
            update.focus = ROOT_NODE_ID;
        }

        // Every child reference must point to a node in the update.
        for (id, node) in &mut update.nodes {
            let has_invalid_child = node
                .children()
                .iter()
                .any(|child_id| !node_ids.contains(child_id));
            if has_invalid_child {
                let children = node.children();
                let invalid_count = children
                    .iter()
                    .filter(|child_id| !node_ids.contains(child_id))
                    .count();
                log::error!(
                    "a11y: Node {:?} references {} children not present in the tree. \
                     Stripping invalid child references.",
                    id,
                    invalid_count
                );
                let valid: Vec<NodeId> = children
                    .iter()
                    .copied()
                    .filter(|child_id| node_ids.contains(child_id))
                    .collect();
                node.set_children(valid);
            }
        }

        update
    }
}

#[cfg(test)]
mod tests {
    // Import specific items rather than glob-importing `super`, which would pull
    // in gpui's own `test` attribute macro and shadow the standard one.
    use super::{A11y, A11yNodeBuilder, ROOT_NODE_ID};
    use crate::{Bounds, FocusId, Pixels, Point};
    use accesskit::{NodeId, Role};
    use std::sync::{Arc, atomic::AtomicBool};

    fn test_node() -> accesskit::Node {
        accesskit::Node::new(Role::GenericContainer)
    }

    /// The ids of a tree's nodes, each with its children's.
    fn shape(update: &accesskit::TreeUpdate) -> Vec<(u64, Vec<u64>)> {
        let mut shape: Vec<_> = update
            .nodes
            .iter()
            .map(|(id, node)| (id.0, node.children().iter().map(|id| id.0).collect()))
            .collect();
        shape.sort();
        shape
    }

    #[test]
    fn test_a_reused_view_tells_again_what_it_told() {
        let mut a11y = A11y::new(Arc::new(AtomicBool::new(true)), false, None);
        a11y.sync_active_flag();
        let (before, own, inner, after) = (NodeId(1), NodeId(2), NodeId(3), NodeId(4));
        a11y.begin_frame();
        a11y.nodes.push_leaf(before, test_node());
        let start = a11y.begin_view();
        a11y.nodes.push(own, test_node());
        a11y.set_focusable(own, FocusId::default());
        a11y.set_focus(own);
        a11y.nodes.push_leaf(inner, test_node());
        a11y.nodes.pop();
        let mut view = a11y.end_view(start);
        a11y.nodes.push_leaf(after, test_node());
        let drawn = a11y.end_frame(Default::default()).unwrap();
        assert_eq!(drawn.focus, own);

        // However often it is reused, whatever is drawn before it.
        for extra in 5..8 {
            a11y.begin_frame();
            assert!(a11y.can_retell(view.as_ref()));
            a11y.nodes.push_leaf(NodeId(extra), test_node());
            a11y.nodes.push_leaf(before, test_node());
            view = a11y.retell(view, Point::default(), 1.);
            a11y.nodes.push_leaf(after, test_node());
            assert!(a11y.focus_ids.contains_key(&own));
            let reused = a11y.end_frame(Default::default()).unwrap();
            assert_eq!(reused.focus, own);
            let mut expected = shape(&drawn);
            expected.push((extra, vec![]));
            expected[0].1 = vec![extra, 1, 2, 4];
            assert_eq!(shape(&reused), expected);
        }

        // One that missed a frame is drawn again.
        a11y.begin_frame();
        a11y.end_frame(Default::default());
        a11y.begin_frame();
        assert!(!a11y.can_retell(view.as_ref()));
        assert!(!a11y.can_retell(None));
    }

    /// What moved while nobody was told is told where it came to, and what was drawn meanwhile, or what missed a frame,
    /// has yet to: nothing is told of the window until it did, nor are those around it to be reused as if they were
    /// told, though what else is in them stays so however often they are.
    #[test]
    fn test_what_nobody_was_told_of_is_told_before_the_tree_goes_out() {
        let mut a11y = A11y::new(Arc::new(AtomicBool::new(true)), false, None);
        let (around, own, beside) = (NodeId(1), NodeId(2), NodeId(3));
        let at = |x: f64| accesskit::Rect::new(x, 0., x + 10., 10.);
        let draws = |a11y: &mut A11y| {
            let start = a11y.begin_view();
            let mut node = test_node();
            node.set_bounds(at(0.));
            if a11y.is_active() {
                a11y.nodes.push_leaf(own, node);
                a11y.node_bounds.insert(own, Bounds::default());
            }
            a11y.end_view(start)
        };
        a11y.sync_active_flag();
        a11y.begin_frame();
        let mut view = draws(&mut a11y);
        assert!(a11y.end_frame(Default::default()).is_some());
        // Two frames nobody is told of, in which it moved.
        a11y.later = true;
        a11y.sync_active_flag();
        assert!(a11y.is_wanted() && !a11y.is_active());
        let by = Point {
            x: Pixels(3.),
            y: Pixels(0.),
        };
        for _ in 0..2 {
            assert!(a11y.can_retell(view.as_ref()));
            view = a11y.retell(view, by, 2.);
        }
        a11y.later = false;
        a11y.sync_active_flag();
        a11y.begin_frame();
        view = a11y.retell(view, by, 2.);
        assert_eq!(a11y.node_bounds[&own].origin.x, Pixels(9.));
        let update = a11y.end_frame(Default::default()).unwrap();
        let told = update.nodes.iter().find(|(id, _)| *id == own).unwrap();
        assert_eq!(told.1.bounds(), Some(at(18.)));
        // One that was drawn while nobody was told, and one that stayed out of a frame.
        a11y.begin_frame();
        a11y.end_frame(Default::default());
        for missed in [None, view] {
            a11y.begin_frame();
            let start = a11y.begin_view();
            a11y.nodes.push(around, test_node());
            a11y.nodes.push_leaf(beside, test_node());
            assert!(a11y.retell(missed, by, 2.).is_none());
            a11y.nodes.pop();
            let mut half = a11y.end_view(start);
            assert!(a11y.end_frame(Default::default()).is_none());
            for _ in 0..2 {
                a11y.begin_frame();
                assert!(!a11y.can_retell(half.as_ref()));
                half = a11y.retell(half, Point::default(), 2.);
                assert!(a11y.nodes.has_node(beside));
                assert!(a11y.end_frame(Default::default()).is_none());
            }
        }
        // What was laid out for nothing, and is discarded, keeps nobody waiting.
        a11y.begin_frame();
        let start = a11y.begin_view();
        a11y.nodes.push(around, test_node());
        let before = a11y.told_before();
        assert!(a11y.retell(None, by, 2.).is_none());
        a11y.take_back(before);
        assert!(draws(&mut a11y).is_some());
        a11y.nodes.pop();
        let whole = a11y.end_view(start);
        assert!(a11y.end_frame(Default::default()).is_some());
        a11y.begin_frame();
        assert!(a11y.can_retell(whole.as_ref()));
    }

    #[test]
    fn test_what_is_drawn_over_the_rest_is_read_where_it_stands() {
        let mut a11y = A11y::new(Arc::new(AtomicBool::new(true)), false, None);
        a11y.sync_active_flag();
        a11y.begin_frame();
        a11y.nodes.push(NodeId(1), test_node());
        a11y.nodes.push_leaf(NodeId(2), test_node());
        let mut parts = Vec::new();
        // The third part says nothing.
        for (at, told) in [(1, 5..7), (3, 0..0), (2, 7..8), (0, 3..5)] {
            let from = a11y.told_beside();
            for id in told {
                a11y.nodes.push_leaf(NodeId(id), test_node());
            }
            parts.push((at, from..a11y.told_beside()));
        }
        a11y.read_in_order(&mut parts);
        a11y.nodes.push_leaf(NodeId(8), test_node());
        a11y.nodes.pop();
        let update = a11y.end_frame(Default::default()).unwrap();
        assert_eq!(shape(&update)[1], (1, vec![2, 3, 4, 5, 6, 7, 8]));
    }

    #[test]
    fn test_what_a_discarded_prepaint_told_is_taken_back() {
        let mut a11y = A11y::new(Arc::new(AtomicBool::new(true)), false, None);
        a11y.sync_active_flag();
        a11y.begin_frame();
        let (parent, kept, tried, within) = (NodeId(1), NodeId(2), NodeId(3), NodeId(4));
        a11y.nodes.push(parent, test_node());
        a11y.nodes.push_leaf(kept, test_node());
        // Laid out twice, the first time to see how large it is.
        for discarded in [true, false] {
            let before = a11y.told_before();
            a11y.nodes.push(tried, test_node());
            a11y.set_focusable(tried, FocusId::default());
            a11y.set_focus(tried);
            a11y.nodes.push_leaf(within, test_node());
            a11y.nodes.pop();
            if discarded {
                a11y.take_back(before);
                assert!(a11y.focus_ids.is_empty() && !a11y.nodes.has_node(within));
            }
        }
        a11y.nodes.pop();
        let update = a11y.end_frame(Default::default()).unwrap();
        assert_eq!(update.focus, tried);
        let expected = [
            (0, vec![1]),
            (1, vec![2, 3]),
            (2, vec![]),
            (3, vec![4]),
            (4, vec![]),
        ];
        assert_eq!(shape(&update), expected);
    }

    fn new_builder() -> A11yNodeBuilder {
        let mut builder = A11yNodeBuilder::new();
        builder.begin_frame(None);
        builder
    }

    fn new_a11y() -> A11y {
        let mut a11y = A11y::new(Arc::new(AtomicBool::new(true)), false, None);
        a11y.begin_frame();
        a11y
    }

    #[test]
    fn accessibility_enabled_is_independent_of_activation() {
        for force_disabled in [false, true] {
            for active in [false, true] {
                let mut a11y = A11y::new(Arc::new(AtomicBool::new(active)), force_disabled, None);
                a11y.sync_active_flag();

                assert_eq!(a11y.is_enabled(), !force_disabled);
                assert_eq!(a11y.is_active(), !force_disabled && active);
            }
        }
    }

    #[test]
    fn active_descendant_honored_when_container_focused() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);
        assert!(builder.push(item, test_node()));

        // The item is on top of the stack; the focused container is its
        // ancestor, so the claim is honored.
        assert!(builder.focus_is_ancestor_of_current());
        builder.set_active_descendant(item);

        builder.pop(); // item
        builder.pop(); // container
        let update = builder.finalize();
        assert_eq!(update.focus, item);
    }

    #[test]
    fn active_descendant_honored_for_deep_descendant() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let group = NodeId(2);
        let item = NodeId(3);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);
        assert!(builder.push(group, test_node()));
        assert!(builder.push(item, test_node()));

        // The item is a grandchild of the focused container; depth doesn't
        // matter, the focused ancestor is still on the stack.
        assert!(builder.focus_is_ancestor_of_current());
        builder.set_active_descendant(item);

        builder.pop(); // item
        builder.pop(); // group
        builder.pop(); // container
        let update = builder.finalize();
        assert_eq!(update.focus, item);
    }

    #[test]
    fn active_descendant_ignored_when_focus_in_other_subtree() {
        let mut builder = new_builder();
        let focused_container = NodeId(1);
        let focused_leaf = NodeId(2);
        let other_container = NodeId(3);
        let other_item = NodeId(4);

        // First subtree holds real focus.
        assert!(builder.push(focused_container, test_node()));
        assert!(builder.push(focused_leaf, test_node()));
        builder.set_focus(focused_leaf);
        builder.pop(); // focused_leaf
        builder.pop(); // focused_container

        // Second subtree: its item would claim the active descendant, but the
        // focus is not on any of its ancestors, so the gate rejects it.
        assert!(builder.push(other_container, test_node()));
        assert!(builder.push(other_item, test_node()));
        assert!(!builder.focus_is_ancestor_of_current());
        builder.pop(); // other_item
        builder.pop(); // other_container

        let update = builder.finalize();
        assert_eq!(update.focus, focused_leaf);
    }

    #[test]
    fn active_descendant_ignored_when_nothing_focused() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        assert!(builder.push(item, test_node()));

        // Nothing is focused (focus defaults to the root window node), so the
        // gate rejects the claim.
        assert!(!builder.focus_is_ancestor_of_current());
        builder.pop();
        builder.pop();

        let update = builder.finalize();
        assert_eq!(update.focus, ROOT_NODE_ID);
    }

    #[test]
    fn regular_focus_used_when_no_active_descendant() {
        let mut builder = new_builder();
        let focused = NodeId(1);

        assert!(builder.push(focused, test_node()));
        builder.set_focus(focused);
        builder.pop();

        let update = builder.finalize();
        assert_eq!(update.focus, focused);
    }

    #[test]
    fn focus_is_ancestor_excludes_self_and_non_ancestors() {
        let mut builder = new_builder();
        let container = NodeId(1);
        let item = NodeId(2);

        assert!(builder.push(container, test_node()));
        builder.set_focus(container);

        // With the focused container itself on top, it is not its own (strict)
        // ancestor, so the gate is false.
        assert!(!builder.focus_is_ancestor_of_current());

        assert!(builder.push(item, test_node()));
        // Now the focused container is a strict ancestor of the item on top.
        assert!(builder.focus_is_ancestor_of_current());

        builder.pop();
        builder.pop();
    }

    // The double-claim guard panics only in debug builds; in release it falls
    // back to last-wins with a warning.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "active descendant claimed by multiple nodes")
    )]
    fn multiple_active_descendant_claims_panic_in_debug() {
        let mut builder = new_builder();
        builder.set_active_descendant(NodeId(1));
        builder.set_active_descendant(NodeId(2));
    }

    // Setting focus twice in one frame means two elements both claimed window
    // focus; that panics in debug and falls back to last-wins in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "set_focus called more than once")
    )]
    fn setting_focus_twice_panics_in_debug() {
        let mut builder = new_builder();
        builder.set_focus(NodeId(1));
        builder.set_focus(NodeId(2));
    }

    // Focusing a node that was never registered as focusable is a bug: panic in
    // debug, warn in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "was not registered with set_focusable")
    )]
    fn set_focus_without_set_focusable() {
        let mut a11y = new_a11y();
        let node = NodeId(1);
        assert!(a11y.nodes.push(node, test_node()));
        // set_focusable was never called for `node`.
        a11y.set_focus(node);
    }

    // The focused node cannot also be its own active descendant: panic in
    // debug, warn in release.
    #[test]
    #[cfg_attr(debug_assertions, should_panic(expected = "on the focused node"))]
    fn set_active_descendant_on_focused_node() {
        let mut a11y = new_a11y();
        let node = NodeId(1);
        assert!(a11y.nodes.push(node, test_node()));
        a11y.set_focusable(node, FocusId::default());
        a11y.set_focus(node);
        a11y.set_active_descendant(node);
    }

    // Two sibling children of a focused container both claim the active
    // descendant (both pass the focus gate). The second claim is a bug: panic
    // in debug, last-wins + warn in release.
    #[test]
    #[cfg_attr(
        debug_assertions,
        should_panic(expected = "active descendant claimed by multiple nodes")
    )]
    fn two_siblings_claiming_active_descendant() {
        let mut a11y = new_a11y();
        let container = NodeId(1);
        let first = NodeId(2);
        let second = NodeId(3);

        assert!(a11y.nodes.push(container, test_node()));
        a11y.set_focusable(container, FocusId::default());
        a11y.set_focus(container);

        assert!(a11y.nodes.push(first, test_node()));
        a11y.set_active_descendant(first);
        a11y.nodes.pop(); // first

        assert!(a11y.nodes.push(second, test_node()));
        a11y.set_active_descendant(second);
        a11y.nodes.pop(); // second

        a11y.nodes.pop(); // container
    }

    // Node A is focused; node C (a child of the unfocused node B) claims the
    // active descendant. The final tree must still report A as focused.
    #[test]
    fn active_descendant_in_unfocused_subtree_keeps_real_focus() {
        let mut a11y = new_a11y();
        let a = NodeId(1);
        let b = NodeId(2);
        let c = NodeId(3);

        assert!(a11y.nodes.push(a, test_node()));
        a11y.set_focusable(a, FocusId::default());
        a11y.set_focus(a);
        a11y.nodes.pop(); // a

        assert!(a11y.nodes.push(b, test_node()));
        assert!(a11y.nodes.push(c, test_node()));
        a11y.set_active_descendant(c);
        a11y.nodes.pop(); // c
        a11y.nodes.pop(); // b

        let update = a11y.end_frame(Default::default()).unwrap();
        assert_eq!(update.focus, a);
    }
}
