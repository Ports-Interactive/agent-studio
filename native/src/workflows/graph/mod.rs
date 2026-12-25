//! A workflow's graph as it shows: a card for each step that says what it does, or what came of it in a
//! run, the lines between them, and how it all lies (flows.js of the design's page). The graph arranges
//! itself; what one has dragged stands as far from there as one has put it.
mod canvas;
mod cards;
mod lay;
mod map;
mod mission;
mod node;
mod routes;
mod says;
pub mod values;
mod view;
mod wires;

pub use canvas::{Canvas, On, Shows, Told};
pub use cards::{
    activation_status, child_status, definition_cards, flows_sideways, gated, item_of, run_cards,
    took, ways,
};
pub use mission::{LEAD, agent_status, draft_cards, mission_cards, who_of};
pub use says::{Part, TESTS, choice_of, is_alone, mark, started_by, starts, who};
pub use view::View;

use super::steps::{kind, step_icon};
use agent_studio_core::workflows::model::{Position, RunStatus};
use gpui_kit::SharedString;

/// Which of the families of steps one belongs to, which gives it its color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Family {
    Agents,
    You,
    #[default]
    Order,
    Computer,
    Start,
}

impl Family {
    /// The families as the menu of steps lists them.
    pub const ALL: [Self; 5] = [
        Self::Agents,
        Self::You,
        Self::Order,
        Self::Computer,
        Self::Start,
    ];

    /// Its class in the sheets.
    pub fn class(self) -> &'static str {
        match self {
            Self::Agents => "f-agents",
            Self::You => "f-you",
            Self::Order => "f-order",
            Self::Computer => "f-computer",
            Self::Start => "f-start",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Agents => "Agents",
            Self::You => "You",
            Self::Order => "Order",
            Self::Computer => "Computer",
            Self::Start => "Another start",
        }
    }
}

pub fn family(of: &str) -> Family {
    kind(of).map_or(Family::Order, |kind| kind.family)
}

/// How something of a run stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Status {
    #[default]
    Idle,
    Planned,
    Queued,
    Running,
    Waiting,
    /// It waits for the user.
    Attention,
    Done,
    /// It settled without running.
    Skipped,
    Failed,
    Stopped,
    /// Its run is paused.
    Held,
    /// It is at work through others, and does nothing by itself.
    Ready,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Self::Idle | Self::Ready => "",
            Self::Planned => "Planned",
            Self::Queued => "Queued",
            Self::Running => "Running",
            Self::Waiting => "Waiting",
            Self::Attention => "Waits for you",
            Self::Done => "Done",
            Self::Skipped => "Skipped",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
            Self::Held => "Paused",
        }
    }

    /// It goes on now.
    pub fn goes_on(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Running | Self::Waiting | Self::Attention
        )
    }

    /// Its class on a card of a run.
    pub fn class(self) -> &'static str {
        match self {
            Self::Queued | Self::Running | Self::Waiting => "now",
            Self::Attention => "asks",
            Self::Failed => "bad",
            Self::Stopped | Self::Held => "held",
            Self::Done | Self::Skipped => "done",
            Self::Idle | Self::Planned => "ahead",
            Self::Ready => "",
        }
    }
}

/// What a card or an entry of a list leads to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Opens {
    Chat(SharedString),
    Run(SharedString),
}

/// Another way out of a step, and whether the run went it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Way {
    pub port: SharedString,
    pub name: SharedString,
    /// Whether the run went this way, once it left the step.
    pub took: Option<bool>,
}

/// What a step asks of the user, answered on its card.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Asks {
    pub question: SharedString,
    pub yes: SharedString,
    pub no: SharedString,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub id: SharedString,
    pub icon: &'static str,
    pub family: Family,
    pub title: SharedString,
    pub says: Vec<Part>,
    pub ways: Vec<Way>,
    pub status: Status,
    /// How often its step ran, or how far its loop is.
    pub count: SharedString,
    /// When what it does now began, or how long what it did took, in milliseconds.
    pub began: Option<i64>,
    pub took: Option<i64>,
    /// Why it failed, or what keeps its workflow from running.
    pub why: SharedString,
    pub issue: SharedString,
    pub asks: Option<Asks>,
    /// How far from its place one has put it.
    pub away: (f64, f64),
    /// Whether a line may lead to it.
    pub input: bool,
    /// A start, of which a workflow keeps one.
    pub start: bool,
    pub opens: Option<Opens>,
}

impl Card {
    /// What a card is drawn from but for its place, as a number.
    fn made(&self) -> u64 {
        crate::ui::made_of((
            (&self.icon, self.family, &self.title, &self.says, &self.ways),
            (self.status, &self.count, self.began, self.took),
            (&self.why, &self.issue, &self.asks, self.start),
        ))
    }
}

/// How far a run came along a line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Went {
    #[default]
    Plain,
    Done,
    Ahead,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub id: SharedString,
    pub source: SharedString,
    pub port: SharedString,
    pub target: SharedString,
    pub went: Went,
}

/// How a graph is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lies {
    /// Each step below the ones that lead to it.
    #[default]
    Steps,
    /// The goal, who leads, and the tasks in rows of a few.
    Goal,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cards {
    pub cards: Vec<Card>,
    pub links: Vec<Link>,
    pub lies: Lies,
}

impl Cards {
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|card| card.id == id)
    }
}

/// What a run's cards read of its chats now.
pub trait Chats {
    /// What the chat's running reply does, in a few words, or none while none runs.
    fn doing(&self, chat: &str) -> Option<SharedString>;
    /// Whether its reply waits for an answer.
    fn asks(&self, chat: &str) -> bool;
    /// What a reply of it said, where that is known.
    fn said(&self, chat: &str, message: &str) -> Option<String>;
    /// What it said last.
    fn last(&self, chat: &str) -> Option<String>;
}

pub fn status_of(run: RunStatus) -> Status {
    match run {
        RunStatus::Running => Status::Running,
        RunStatus::Paused => Status::Held,
        RunStatus::Completed => Status::Done,
        RunStatus::Failed => Status::Failed,
        RunStatus::Stopped => Status::Stopped,
    }
}

/// Lays the steps of a graph out as 1.x and the Viewer show them, so that one looks after itself there
/// too: each where that has it, moved by as much as one has put it aside here.
pub fn places(
    graph: &agent_studio_core::workflows::model::Graph,
    away: impl Fn(&str) -> (f64, f64),
) -> Vec<(String, Position)> {
    let arranged = agent_studio_core::workflows::layout::arrange(graph);
    let nodes = graph.nodes.iter().filter_map(|node| {
        let at = arranged.get(&node.id)?;
        let (x, y) = away(&node.id);
        Some((
            node.id.clone(),
            Position {
                x: at.x + x,
                y: at.y + y,
            },
        ))
    });
    nodes.collect()
}

/// How far each step stands from where it would by itself: from where most of them stand, since a graph may
/// have been moved as a whole. One that lies otherwise altogether, as an agent may have laid it out, has
/// nothing aside and arranges itself.
pub fn aside(
    graph: &agent_studio_core::workflows::model::Graph,
) -> std::collections::HashMap<String, (f64, f64)> {
    let arranged = agent_studio_core::workflows::layout::arrange(graph);
    let away = graph.nodes.iter().filter_map(|node| {
        let at = arranged.get(&node.id)?;
        Some((&node.id, (node.position.x - at.x, node.position.y - at.y)))
    });
    let away: Vec<(&String, (f64, f64))> = away.collect();
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1. && (a.1 - b.1).abs() < 1.;
    let like = |own: (f64, f64)| away.iter().filter(|(_, by)| near(*by, own)).count();
    // The first of those that most stand with.
    let whole = away.iter().rev().map(|(_, by)| (like(*by), *by));
    let Some((most, whole)) = whole.max_by_key(|(count, _)| *count) else {
        return Default::default();
    };
    if most * 2 < away.len() {
        return Default::default();
    }
    let aside = away.iter().filter(|(_, by)| !near(*by, whole));
    aside
        .map(|(id, by)| ((*id).clone(), (by.0 - whole.0, by.1 - whole.1)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::fixtures::{definition, edge, node};
    use serde_json::json;

    #[test]
    fn what_was_put_aside_is_told_from_what_arranged_itself() {
        let made = definition(json!({ "graph": {
            "nodes": [node("start", "start", 0., 0.), node("draft", "agent", 0., 0.),
                node("end", "end", 0., 0.)],
            "edges": [edge("start", "out", "draft"), edge("draft", "out", "end")],
        } }));
        let mut graph = made.graph;
        let put = |graph: &mut agent_studio_core::workflows::model::Graph, by: (f64, f64)| {
            for (id, at) in places(
                &graph.clone(),
                |id| if id == "draft" { by } else { (0., 0.) },
            ) {
                let mut nodes = graph.nodes.iter_mut();
                nodes.find(|node| node.id == id).unwrap().position = at;
            }
        };
        put(&mut graph, (0., 0.));
        assert!(aside(&graph).is_empty());
        put(&mut graph, (60., -24.));
        assert_eq!(aside(&graph)["draft"], (60., -24.));
        assert_eq!(aside(&graph).len(), 1);
        // One that lies elsewhere as a whole has nothing aside.
        put(&mut graph, (0., 0.));
        for node in &mut graph.nodes {
            node.position.x += 300.;
            node.position.y += 40.;
        }
        assert!(aside(&graph).is_empty());
        // The first step put aside is that one, not all the others.
        graph.nodes[0].position.y -= 12.;
        assert_eq!(aside(&graph)["start"], (0., -12.));
        assert_eq!(aside(&graph).len(), 1);
        // One that somebody else laid out arranges itself.
        for (at, node) in graph.nodes.iter_mut().enumerate() {
            node.position.x = 144. * (at * at) as f64;
        }
        assert!(aside(&graph).is_empty());
    }
}
