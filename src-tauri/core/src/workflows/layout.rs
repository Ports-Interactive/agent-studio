//! Places a workflow's steps, or the tasks of a dynamic one, in rows from top to bottom, each below
//! what it follows (src/lib/workflow-layout.ts). Connections back to an earlier step, such as a
//! review loop, leave the rows as they are, and the branches of a step keep its ports' order.
use super::model::{ports, Graph, Position};
use std::collections::{HashMap, HashSet};

/// A step card's size, before it is measured, and the room between cards.
const WIDTH: f64 = 248.0;
const HEIGHT: f64 = 96.0;
const GAP_X: f64 = 40.0;
const GAP_Y: f64 = 64.0;

/// Where a step's port sits along the bottom of its card, from 0 at the left to 1 (`portSlot`).
pub fn port_slot(kind: &str, port: &str) -> f64 {
    if port == "error" {
        return 1.0;
    }
    let along: Vec<&str> = ports(kind)
        .unwrap_or(&["out"])
        .iter()
        .copied()
        .filter(|port| *port != "error")
        .collect();
    let index = along.iter().position(|name| *name == port).unwrap_or(0);
    (index + 1) as f64 / (along.len() + 1) as f64
}

struct Link {
    source: usize,
    target: usize,
    slot: f64,
}

/// A card to place, by its size.
pub struct Card<'a> {
    pub id: &'a str,
    pub width: f64,
    pub height: f64,
}
/// A connection between two cards.
pub struct Connection<'a> {
    pub source: &'a str,
    pub target: &'a str,
    /// Where its port sits along the bottom of its card, from 0 at the left to 1.
    pub slot: f64,
}

/// The place of each of a graph's steps, by id (`arrangeSteps`).
pub fn arrange(graph: &Graph) -> HashMap<String, Position> {
    let kinds: HashMap<&str, &str> = graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node.kind.as_str()))
        .collect();
    let cards: Vec<Card> = graph
        .nodes
        .iter()
        .map(|node| Card {
            id: &node.id,
            width: WIDTH,
            height: HEIGHT,
        })
        .collect();
    let links: Vec<Connection> = graph
        .edges
        .iter()
        .map(|edge| Connection {
            source: &edge.source,
            target: &edge.target,
            slot: kinds
                .get(edge.source.as_str())
                .map_or(0.5, |kind| port_slot(kind, &edge.source_port)),
        })
        .collect();
    layered(&cards, &links, (GAP_X, GAP_Y))
}

/// The place of each card, by id, with `gap` between the cards of a row and between the rows
/// (`layeredLayout`).
pub fn layered(
    cards: &[Card],
    connections: &[Connection],
    (gap_x, gap_y): (f64, f64),
) -> HashMap<String, Position> {
    // A card listed twice is placed as the last of them.
    let index: HashMap<&str, usize> = cards
        .iter()
        .enumerate()
        .map(|(at, card)| (card.id, at))
        .collect();
    let count = cards.len();
    let mut outgoing: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut links: Vec<Link> = Vec::new();
    let mut entered: HashSet<usize> = HashSet::new();
    for connection in connections {
        let target = index.get(connection.target).copied();
        entered.extend(target);
        let (Some(source), Some(target)) = (index.get(connection.source).copied(), target) else {
            continue;
        };
        if source != target {
            outgoing[source].push(links.len());
            links.push(Link {
                source,
                target,
                slot: connection.slot,
            });
        }
    }
    // Leave out the connections that close a cycle, found by a depth-first walk in the steps' order.
    let mut walk = Walk {
        state: vec![State::New; count],
        forward: Vec::new(),
    };
    for node in 0..count {
        if !entered.contains(&node) {
            walk.visit(node, &outgoing, &links);
        }
    }
    for node in 0..count {
        walk.visit(node, &outgoing, &links);
    }
    let mut before: Vec<Vec<&Link>> = vec![Vec::new(); count];
    for link in &walk.forward {
        let link = &links[*link];
        before[link.target].push(link);
    }
    // Each step's row is the longest path to it. The walk leaves a step after all that follow it.
    let mut row = vec![0_usize; count];
    for node in walk.order(&links) {
        row[node] = before[node]
            .iter()
            .map(|link| row[link.source] + 1)
            .max()
            .unwrap_or(0);
    }
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); row.iter().max().map_or(0, |last| last + 1)];
    for node in 0..count {
        rows[row[node]].push(node);
    }
    // Order each row by where the ports it follows sit, then by the steps' own order.
    let mut rank: HashMap<usize, usize> = HashMap::new();
    for (index, list) in rows.iter_mut().enumerate() {
        if index > 0 {
            let centre = |node: usize| {
                let from: Vec<(f64, f64)> = before[node]
                    .iter()
                    .filter_map(|link| Some((*rank.get(&link.source)? as f64, link.slot)))
                    .collect();
                // Added up as the editor adds them, so steps level there are level here.
                let sum = from.iter().fold(0.0, |sum, (rank, slot)| sum + rank + slot);
                if from.is_empty() {
                    f64::INFINITY
                } else {
                    sum / from.len() as f64
                }
            };
            list.sort_by(|a, b| {
                let difference = centre(*a) - centre(*b);
                if difference.is_finite() && difference != 0.0 {
                    difference.total_cmp(&0.0)
                } else {
                    a.cmp(b)
                }
            });
        }
        rank.extend(list.iter().enumerate().map(|(at, node)| (*node, at)));
    }
    let width = |list: &[usize]| {
        let cards = list.iter().map(|card| cards[*card].width).sum::<f64>();
        cards + list.len().saturating_sub(1) as f64 * gap_x
    };
    let widest = rows.iter().map(|list| width(list)).fold(0.0, f64::max);
    let mut positions = HashMap::new();
    let mut y = 0.0;
    for list in &rows {
        let mut x = (widest - width(list)) / 2.0;
        let mut height = 0.0_f64;
        for card in list.iter().map(|card| &cards[*card]) {
            positions.insert(card.id.to_owned(), Position { x, y });
            x += card.width + gap_x;
            height = height.max(card.height);
        }
        y += height + gap_y;
    }
    positions
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    New,
    Open,
    Done,
}
struct Walk {
    state: Vec<State>,
    /// The connections that close no cycle, by their place in the list.
    forward: Vec<usize>,
}
impl Walk {
    fn visit(&mut self, from: usize, outgoing: &[Vec<usize>], links: &[Link]) {
        if self.state[from] != State::New {
            return;
        }
        self.state[from] = State::Open;
        // The steps being walked, each with the connection it goes on with.
        let mut open = vec![(from, 0)];
        while let Some((node, next)) = open.last_mut() {
            let Some(link) = outgoing[*node].get(*next).copied() else {
                self.state[*node] = State::Done;
                open.pop();
                continue;
            };
            *next += 1;
            let target = links[link].target;
            if self.state[target] == State::Open {
                continue;
            }
            self.forward.push(link);
            if self.state[target] == State::New {
                self.state[target] = State::Open;
                open.push((target, 0));
            }
        }
    }
    /// The steps, each after all that lead to it.
    fn order(&self, links: &[Link]) -> Vec<usize> {
        let mut waits = vec![0_usize; self.state.len()];
        let mut after: Vec<Vec<usize>> = vec![Vec::new(); self.state.len()];
        for link in &self.forward {
            let link = &links[*link];
            waits[link.target] += 1;
            after[link.source].push(link.target);
        }
        let mut order: Vec<usize> = (0..waits.len()).filter(|node| waits[*node] == 0).collect();
        let mut at = 0;
        while at < order.len() {
            for target in &after[order[at]] {
                waits[*target] -= 1;
                if waits[*target] == 0 {
                    order.push(*target);
                }
            }
            at += 1;
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn placed(nodes: &[(&str, &str)], edges: &[(&str, &str, &str)]) -> HashMap<String, (f64, f64)> {
        let graph: Graph = crate::workflows::model::document(
            "definition",
            &json!({
                "name": "x", "createdAt": "t", "updatedAt": "t",
                "createdBy": {"kind": "user"}, "updatedBy": {"kind": "user"},
                "graph": {
                    "nodes": nodes.iter().map(|(id, kind)| json!({"id": id, "key": id, "type": kind})).collect::<Vec<_>>(),
                    "edges": edges.iter().enumerate().map(|(at, (source, port, target))| json!({
                        "id": at.to_string(), "source": source, "sourcePort": port, "target": target,
                    })).collect::<Vec<_>>(),
                },
            }),
        )
        .map(|definition: crate::workflows::model::Definition| definition.graph)
        .unwrap();
        let places = arrange(&graph).into_iter();
        places.map(|(id, at)| (id, (at.x, at.y))).collect()
    }

    #[test]
    fn steps_lie_below_what_they_follow_with_branches_in_their_ports_order() {
        let at = placed(
            &[
                ("a", "start"),
                ("b", "condition"),
                ("no", "end"),
                ("yes", "agent"),
                ("back", "agent"),
            ],
            &[
                ("a", "out", "b"),
                ("b", "false", "no"),
                ("b", "true", "yes"),
                ("yes", "out", "back"),
                ("back", "out", "b"),
            ],
        );
        assert_eq!(at["a"], (144.0, 0.0));
        assert_eq!(at["b"], (144.0, 160.0));
        assert_eq!((at["yes"], at["no"]), ((0.0, 320.0), (288.0, 320.0)));
        assert_eq!(at["back"].1, 480.0);
        assert!(placed(&[], &[]).is_empty());
    }

    #[test]
    fn a_row_is_as_tall_as_its_tallest_card() {
        let card = |id, height| Card {
            id,
            width: 248.0,
            height,
        };
        let below = |target| Connection {
            source: "o",
            target,
            slot: 0.5,
        };
        let cards = [
            card("o", 92.0),
            card("a", 122.0),
            card("b", 74.0),
            card("c", 74.0),
        ];
        let after = Connection {
            source: "a",
            target: "c",
            slot: 0.5,
        };
        let at = layered(&cards, &[below("a"), below("b"), after], (32.0, 56.0));
        let place = |id: &str| (at[id].x, at[id].y);
        assert_eq!(place("o"), (140.0, 0.0));
        assert_eq!((place("a"), place("b")), ((0.0, 148.0), (280.0, 148.0)));
        assert_eq!(place("c"), (140.0, 326.0));
    }
}
