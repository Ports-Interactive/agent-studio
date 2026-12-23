//! What an assistive program is told of a canvas. Its cards and connections are painted rather than
//! laid out, so no element stands for them: these nodes do, all of them, in sight or not.
use super::{Canvas, keys::Stop, scene::Placed};
use gpui_kit::{
    A11ySubtreeBuilder, Pixels, Point, Role, Window,
    accesskit::{Node, Rect as Room},
    point,
};

/// The nodes of a canvas, and which of them the keyboard is on.
pub struct Told {
    nodes: Vec<(Stop, Node)>,
    at: Option<Stop>,
}

/// Everything a card says, as one line.
fn words(placed: &Placed) -> String {
    let card = &placed.card;
    let mut words = vec![&card.title, &card.subtitle, &card.count, &card.status_text];
    words.push(&card.issue);
    for row in &card.rows {
        words.extend([&row.label, &row.detail]);
    }
    words.retain(|word| !word.is_empty());
    let words: Vec<&str> = words.iter().map(|word| word.as_ref()).collect();
    words.join(", ")
}

impl Canvas {
    /// What to tell of its cards, while an assistive program listens.
    pub(super) fn tells(&self, window: &Window) -> Option<Told> {
        if !window.is_a11y_active() {
            return None;
        }
        let pen = self.pen?;
        let (zoom, scale) = (pen.zoom(), window.scale_factor());
        let room = |corner: Point<Pixels>, wide: f32, high: f32| {
            let (x, y) = (f32::from(corner.x) * scale, f32::from(corner.y) * scale);
            let (right, bottom) = (x + wide * zoom * scale, y + high * zoom * scale);
            Room::new(x.into(), y.into(), right.into(), bottom.into())
        };
        let mut nodes = Vec::new();
        for placed in &self.scene.cards {
            let id = &placed.card.id;
            let (corner, rect) = (pen.place(placed.at), placed.rect());
            let mut node = Node::new(Role::Group);
            node.set_label(words(placed));
            node.set_role_description("node");
            node.set_selected(self.is_chosen(id));
            node.set_bounds(room(corner, rect.width as f32, rect.height as f32));
            nodes.push((Stop::Card(id.clone()), node));
            for (index, opener) in placed.shape.openers.iter().enumerate() {
                let mut node = Node::new(Role::Button);
                node.set_label(opener.label.to_string());
                let (at, wide) = (opener.at.origin, opener.at.size);
                let at = corner + point(at.x * zoom, at.y * zoom);
                node.set_bounds(room(at, wide.width.into(), wide.height.into()));
                nodes.push((Stop::Opener(id.clone(), index), node));
            }
        }
        for wire in &self.scene.wires {
            let link = &wire.link;
            let title = |id: &str| self.scene.card(id).map(|placed| placed.card.title.clone());
            let (from, to) = (title(&link.source), title(&link.target));
            let mut node = Node::new(Role::Group);
            node.set_label(format!(
                "Edge from {} to {}",
                from.unwrap_or_default(),
                to.unwrap_or_default()
            ));
            node.set_role_description("edge");
            node.set_selected(self.chosen_links.contains(&link.id));
            nodes.push((Stop::Link(link.id.clone()), node));
        }
        let at = self.stop.clone();
        Some(Told { nodes, at })
    }
}

impl Told {
    pub fn tell(self, builder: &mut A11ySubtreeBuilder) {
        for (stop, node) in self.nodes {
            let id = builder.synthetic_node_id(&stop);
            if self.at.as_ref() == Some(&stop) {
                builder.parent_node().set_active_descendant(id);
            }
            builder.push_child(id, node);
        }
    }
}
