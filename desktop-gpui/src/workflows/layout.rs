//! The document keeps graph coordinates independent of the device text size.
//! The view scales the whole graph. Layout and routing use the same units as
//! 1.x so an edit from either app keeps the other app's positions intact.
use std::collections::HashMap;
use studio_workflow::{Point, WorkflowGraph, node_ports};

pub(super) const WIDTH: f64 = 248.;
pub(super) const HEIGHT: f64 = 96.;
pub(super) const GAP_X: f64 = 40.;
pub(super) const GAP_Y: f64 = 64.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Pos {
    pub x: f64,
    pub y: f64,
}

pub(super) const fn pos(x: f64, y: f64) -> Pos {
    Pos { x, y }
}

impl From<&Point> for Pos {
    fn from(p: &Point) -> Self {
        pos(p.x, p.y)
    }
}
impl From<Pos> for Point {
    fn from(p: Pos) -> Self {
        Self { x: p.x, y: p.y }
    }
}
impl std::ops::Add for Pos {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        pos(self.x + other.x, self.y + other.y)
    }
}
impl std::ops::Sub for Pos {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        pos(self.x - other.x, self.y - other.y)
    }
}
impl std::ops::Mul<f64> for Pos {
    type Output = Self;
    fn mul(self, factor: f64) -> Self {
        pos(self.x * factor, self.y * factor)
    }
}
impl Pos {
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
    pub fn mix(self, other: Self, t: f64) -> Self {
        self + (other - self) * t
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Rect {
    pub at: Pos,
    pub size: Pos,
}

impl Rect {
    pub fn new(at: Pos, size: Pos) -> Self {
        Self { at, size }
    }
    pub fn right(self) -> f64 {
        self.at.x + self.size.x
    }
    pub fn bottom(self) -> f64 {
        self.at.y + self.size.y
    }
    pub fn center(self) -> Pos {
        self.at + self.size * 0.5
    }
    pub fn covers(self, p: Pos) -> bool {
        self.at.x <= p.x && p.x <= self.right() && self.at.y <= p.y && p.y <= self.bottom()
    }
    pub fn intersects(self, other: Self) -> bool {
        self.at.x <= other.right()
            && other.at.x <= self.right()
            && self.at.y <= other.bottom()
            && other.at.y <= self.bottom()
    }
    pub fn union(self, other: Self) -> Self {
        let at = pos(self.at.x.min(other.at.x), self.at.y.min(other.at.y));
        let end = pos(
            self.right().max(other.right()),
            self.bottom().max(other.bottom()),
        );
        Self::new(at, end - at)
    }
    pub fn pad(self, px: f64) -> Self {
        let gap = pos(px, px);
        Self::new(self.at - gap, self.size + gap * 2.)
    }
}

pub(super) struct Vertex<'a> {
    pub id: &'a str,
    pub size: Pos,
}

pub(super) struct Link<'a> {
    pub source: &'a str,
    pub target: &'a str,
    pub slot: f64,
}

pub(super) fn flow_ports(kind: &str) -> impl Iterator<Item = &'static str> + Clone {
    node_ports(kind).iter().copied().filter(|&id| id != "error")
}

pub(super) fn port_slot(kind: &str, port: &str) -> f64 {
    if port == "error" {
        return 1.;
    }
    let mut ports = flow_ports(kind);
    let count = ports.clone().count();
    let index = ports.position(|id| id == port).unwrap_or_default();
    (index + 1) as f64 / (count + 1) as f64
}

/// Longest-path rows ignoring DFS return edges. The traversal uses an explicit
/// stack so a long generated workflow cannot exhaust the native or Wasm stack.
pub(super) fn layered<'a>(
    nodes: &[Vertex<'_>],
    links: impl IntoIterator<Item = Link<'a>>,
    gap: Pos,
) -> Vec<Pos> {
    let len = nodes.len();
    let lookup: HashMap<_, _> = nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let mut outgoing = vec![vec![]; len];
    let mut has_incoming = vec![false; len];
    for link in links {
        if let Some(&target) = lookup.get(link.target) {
            has_incoming[target] = true;
            if let Some(&source) = lookup.get(link.source)
                && source != target
            {
                outgoing[source].push((target, link.slot));
            }
        }
    }
    let mut state = vec![0u8; len];
    let mut parent = vec![vec![]; len];
    let mut postorder = Vec::with_capacity(len);
    let mut stack = vec![];
    let roots = (0..len).filter(|&i| !has_incoming[i]);
    for root in roots.chain(0..len) {
        if state[root] != 0 {
            continue;
        }
        stack.push((root, 0));
        state[root] = 1;
        while let Some((i, edge)) = stack.pop() {
            let Some(&(to, slot)) = outgoing[i].get(edge) else {
                state[i] = 2;
                postorder.push(i);
                continue;
            };
            stack.push((i, edge + 1));
            if state[to] == 1 {
                continue;
            }
            parent[to].push((i, slot));
            if state[to] == 0 {
                state[to] = 1;
                stack.push((to, 0));
            }
        }
    }
    let mut depth = vec![0; len];
    for &i in postorder.iter().rev() {
        depth[i] = parent[i]
            .iter()
            .map(|&(p, _)| depth[p] + 1)
            .max()
            .unwrap_or(0);
    }
    let mut rows = vec![vec![]; depth.iter().max().map_or(0, |d| d + 1)];
    for (i, row) in depth.into_iter().enumerate() {
        rows[row].push(i);
    }
    let mut ranks = vec![0.; len];
    let mut centre = vec![0.; len];
    let mut widest = 0f64;
    let mut sizes = Vec::with_capacity(rows.len());
    for row in &mut rows {
        for &i in row.iter() {
            let sources = &parent[i];
            if !sources.is_empty() {
                centre[i] = sources
                    .iter()
                    .map(|&(p, slot)| ranks[p] + slot)
                    .sum::<f64>()
                    / sources.len() as f64;
            }
        }
        row.sort_by(|&a, &b| centre[a].total_cmp(&centre[b]));
        let mut size = Pos::default();
        for (rank, &i) in row.iter().enumerate() {
            ranks[i] = rank as f64;
            size.x += nodes[i].size.x + if rank > 0 { gap.x } else { 0. };
            size.y = size.y.max(nodes[i].size.y);
        }
        widest = widest.max(size.x);
        sizes.push(size);
    }
    let mut result = vec![Pos::default(); len];
    let mut y = 0.;
    for (row, size) in rows.into_iter().zip(sizes) {
        let mut x = (widest - size.x) / 2.;
        for i in row {
            result[i] = pos(x, y);
            x += nodes[i].size.x + gap.x;
        }
        y += size.y + gap.y;
    }
    result
}

pub(super) fn arranged(g: &WorkflowGraph) -> Vec<Pos> {
    let kind: HashMap<_, _> = g
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n.kind.as_str()))
        .collect();
    let nodes: Vec<_> = g
        .nodes
        .iter()
        .map(|n| Vertex {
            id: &n.id,
            size: pos(WIDTH, HEIGHT),
        })
        .collect();
    let links = g.edges.iter().map(|e| Link {
        source: &e.source,
        target: &e.target,
        slot: port_slot(
            kind.get(e.source.as_str()).copied().unwrap_or_default(),
            &e.source_port,
        ),
    });
    layered(&nodes, links, pos(GAP_X, GAP_Y))
}

pub(super) fn arrange(g: &mut WorkflowGraph) {
    let at = arranged(g);
    for (node, position) in g.nodes.iter_mut().zip(at) {
        node.position = position.into();
    }
}

/// Reflow pre-October graphs once in the editor without writing on open.
pub(super) fn sideways(g: &WorkflowGraph) -> bool {
    let nodes: HashMap<_, _> = g
        .nodes
        .iter()
        .map(|n| (&n.id, Pos::from(&n.position)))
        .collect();
    let (mut across, mut down) = (0, 0);
    for e in &g.edges {
        let (Some(&a), Some(&b)) = (nodes.get(&e.source), nodes.get(&e.target)) else {
            continue;
        };
        let delta = b - a;
        if delta.x > delta.y.abs() {
            across += 1;
        } else if delta.y > 0. {
            down += 1;
        }
    }
    across > down
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Viewport {
    pub offset: Pos,
    pub zoom: f64,
}
impl Default for Viewport {
    fn default() -> Self {
        Self {
            offset: Pos::default(),
            zoom: 1.,
        }
    }
}
impl Viewport {
    pub fn to_screen(self, p: Pos) -> Pos {
        self.offset + p * self.zoom
    }
    pub fn to_graph(self, p: Pos) -> Pos {
        (p - self.offset) * (1. / self.zoom)
    }
    pub fn screen_rect(self, r: Rect) -> Rect {
        Rect::new(self.to_screen(r.at), r.size * self.zoom)
    }
    pub fn visible(self, area: Pos) -> Rect {
        Rect::new(self.to_graph(Pos::default()), area * (1. / self.zoom))
    }
    pub fn zoom_at(&mut self, pointer: Pos, factor: f64, normal: f64) {
        let world = self.to_graph(pointer);
        self.zoom = (self.zoom * factor).clamp(0.15, normal * 1.75);
        self.offset = pointer - world * self.zoom;
    }
    pub fn mix(self, other: Self, fraction: f64) -> Self {
        Self {
            offset: self.offset.mix(other.offset, fraction),
            zoom: self.zoom + (other.zoom - self.zoom) * fraction,
        }
    }

    /// If the entire graph would be illegible, center the first row (the
    /// orchestrator or trigger) and reserve space for the floating toolbar.
    pub fn fit(cards: &[Rect], area: Pos, normal: f64, control: f64) -> Self {
        let Some(bounds) = cards.iter().copied().reduce(Rect::union) else {
            return Self::default();
        };
        let zoom = normal
            .min(area.x * 0.85 / bounds.size.x.max(1.))
            .min(area.y * 0.85 / bounds.size.y.max(1.));
        let readable = 0.65 * normal;
        if zoom >= readable {
            return Self {
                offset: area * 0.5 - bounds.center() * zoom,
                zoom,
            };
        }
        let zoom = readable;
        let pad = 24.;
        let top = pad + 32. * control;
        let row = cards
            .iter()
            .copied()
            .filter(|b| b.at.y < bounds.at.y + 1.)
            .reduce(Rect::union)
            .unwrap_or(bounds);
        let x = if bounds.size.x * zoom < area.x - 2. * pad {
            area.x / 2. - bounds.center().x * zoom
        } else {
            (area.x / 2. - row.center().x * zoom)
                .max(area.x - pad - bounds.right() * zoom)
                .min(pad - bounds.at.x * zoom)
        };
        let y = if bounds.size.y * zoom < area.y - top - pad {
            area.y / 2. - bounds.center().y * zoom
        } else {
            top - bounds.at.y * zoom
        };
        Self {
            offset: pos(x, y),
            zoom,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_workflow::{WorkflowEdge, WorkflowNode};

    fn node(id: &str, kind: &str, x: f64) -> WorkflowNode {
        WorkflowNode {
            id: id.into(),
            kind: kind.into(),
            position: Point { x, y: 0. },
            ..Default::default()
        }
    }
    fn link(source: &str, port: &str, target: &str) -> WorkflowEdge {
        WorkflowEdge {
            source: source.into(),
            source_port: port.into(),
            target: target.into(),
            ..Default::default()
        }
    }
    #[test]
    fn reflows_legacy_layout_in_port_order_and_leaves_return_edges_out() {
        let mut graph = WorkflowGraph {
            nodes: vec![
                node("start", "start", 0.),
                node("check", "condition", 328.),
                node("no", "end", 656.),
                node("yes", "agent", 656.),
            ],
            edges: vec![
                link("start", "out", "check"),
                link("check", "false", "no"),
                link("check", "true", "yes"),
                link("yes", "out", "check"),
            ],
        };
        assert!(sideways(&graph));
        arrange(&mut graph);
        assert!(!sideways(&graph));
        assert_eq!(
            arranged(&graph),
            [
                pos(144., 0.),
                pos(144., 160.),
                pos(288., 320.),
                pos(0., 320.)
            ]
        );
        assert_eq!(port_slot("agent", "error"), 1.);
        assert_eq!(port_slot("agent", "out"), 0.5);
        assert!(port_slot("condition", "true") < port_slot("condition", "false"));
    }
    #[test]
    fn uneven_rows_and_join_nodes_track_the_longest_path() {
        let nodes = [
            Vertex {
                id: "a",
                size: pos(200., 120.),
            },
            Vertex {
                id: "b",
                size: pos(150., 40.),
            },
            Vertex {
                id: "c",
                size: pos(120., 90.),
            },
            Vertex {
                id: "d",
                size: pos(60., 30.),
            },
        ];
        let edges = [
            ("a", "b"),
            ("a", "d"),
            ("b", "c"),
            ("c", "d"),
            ("d", "d"),
            ("lost", "c"),
        ]
        .map(|(source, target)| Link {
            source,
            target,
            slot: 0.5,
        });
        assert_eq!(
            layered(&nodes, edges, pos(40., 64.)),
            [pos(0., 0.), pos(25., 184.), pos(40., 288.), pos(70., 442.)]
        );
    }
    #[test]
    fn deep_generated_graph_does_not_recurse_on_the_call_stack() {
        let names: Vec<_> = (0..20_001).map(|i| i.to_string()).collect();
        let nodes: Vec<_> = names
            .iter()
            .map(|id| Vertex {
                id,
                size: pos(100., 50.),
            })
            .collect();
        let edges = names.windows(2).map(|pair| Link {
            source: &pair[0],
            target: &pair[1],
            slot: 0.5,
        });
        let steps = layered(&nodes, edges, pos(40., 64.));
        assert_eq!(steps.last().unwrap().y, 20_000. * 114.);
    }
    #[test]
    fn zooming_retains_pointer_and_wide_graph_starts_at_its_orchestrator() {
        let area = pos(540., 440.);
        let size = pos(WIDTH, HEIGHT);
        let cards = [
            Rect::new(pos(1600., 0.), size),
            Rect::new(pos(0., 800.), size),
            Rect::new(pos(3200., 800.), size),
        ];
        let mut view = Viewport::fit(&cards, area, 1., 1.);
        assert_eq!(view.zoom, 0.65);
        let head = view.screen_rect(cards[0]);
        assert!((head.center().x - 270.).abs() < 1e-8);
        assert_eq!(head.at.y, 56.);
        let mouse = pos(329., 111.);
        let before = view.to_graph(mouse);
        view.zoom_at(mouse, 1.25, 1.);
        assert!((view.to_graph(mouse) - before).len() < 1e-8);
        view.zoom_at(mouse, 1e5, 1.);
        assert_eq!(view.zoom, 1.75);
        view.zoom_at(mouse, 0., 1.);
        assert_eq!(view.zoom, 0.15);
    }
}
