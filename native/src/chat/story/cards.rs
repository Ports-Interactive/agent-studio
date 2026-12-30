//! The cards of a reply beside its words: what it asked, the pages and screens it made and the chats it
//! started. While it runs each stands at the call it came of, and what waits for the user at its end.
//! Once it ended what was asked stays in its work, what it made follows its answer, and the chats it
//! started have none.
use super::{
    entry::{card, placed},
    people, started,
    tree::Node,
};
use crate::{
    chat::Of,
    model::{ActivityStatus, Tool, asks_the_user},
    panel::pulls::makes_one,
    panels::{self, Made},
    questions, reservations, stops,
    work::{visual::publishes_artifact, within},
};
use gpui_kit::{App, SharedString};
use std::collections::VecDeque;

/// What a call makes that has a card of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Question,
    Plan,
    Chat,
    /// A run of a workflow.
    Flow,
    /// What its agent wrote to another chat, or to a sub-agent of its own.
    Mail,
    /// A page on claude.ai.
    Page,
    Screen,
    /// A pull request.
    Pull,
}

impl Kind {
    fn of(tool: &Tool) -> Option<Self> {
        if tool
            .parent_id
            .as_ref()
            .is_some_and(|parent| !parent.is_empty())
        {
            return None;
        }
        let name = tool
            .name
            .strip_prefix("mcp__agent_studio__")
            .unwrap_or(&tool.name);
        Some(match name {
            "studio_ask_user" => Self::Question,
            name if asks_the_user(name) => Self::Question,
            "EnterPlanMode" | "ExitPlanMode" => Self::Plan,
            "chat_start" => Self::Chat,
            "workflow_run" | "dynamic_start" => Self::Flow,
            "chat_message" => Self::Mail,
            "save_screen" => Self::Screen,
            _ if within::tells_one(tool) => Self::Mail,
            _ if publishes_artifact(tool) => Self::Page,
            _ if makes_one(tool) => Self::Pull,
            _ => return None,
        })
    }

    fn asks(self) -> bool {
        matches!(self, Self::Question | Self::Plan)
    }
}

#[derive(Default)]
pub struct Cards {
    /// Those no call was met of yet, in their order. One with nothing in it stands at the end, as it
    /// still waits.
    by: Vec<(Kind, VecDeque<Vec<Node>>)>,
    /// What its agent wrote, each by the call that sent it: one nothing is known of keeps its line.
    mails: Vec<(SharedString, Node)>,
    end: Vec<Node>,
    /// Its agent still writes a question.
    writes: bool,
    /// What was asked and written folds with its work.
    folds: bool,
}

impl Cards {
    /// The cards of the reply `of`, which `runs` or stands as it did then, or whose work `shows` them
    /// where it is over.
    pub fn of(of: &Of, runs: bool, shows: bool, cx: &mut App) -> Self {
        // What a sub-agent's chat asks, waits for and starts is that chat's to show.
        if of.within(cx).is_some() {
            return Self::default();
        }
        let mut cards = Self {
            folds: !runs && shows,
            ..Self::default()
        };
        let apart = !runs && !shows;
        let mut waits = Vec::new();
        for asked in questions::asked(of, cx) {
            let kind = if asked.plan {
                Kind::Plan
            } else {
                Kind::Question
            };
            let mut own = vec![card(asked.card, apart).into()];
            if asked.waits {
                waits.append(&mut own);
            }
            cards.add(kind, own);
        }
        if runs || shows {
            let sent: Vec<Tool> = of.read(cx).map_or_else(Vec::new, |message| {
                let sent = message
                    .tools()
                    .filter(|tool| Kind::of(tool) == Some(Kind::Mail));
                let sent = sent.filter(|tool| tool.status == ActivityStatus::Complete);
                sent.cloned().collect()
            });
            cards.mails = sent
                .iter()
                .filter_map(|tool| {
                    let own = people::sent(of, tool, cx).or_else(|| people::told(of, tool, cx))?;
                    Some((tool.id.clone(), placed(own, false).into()))
                })
                .collect();
        }
        let others = questions::others(of, cx);
        cards.writes = others.iter().any(|piece| piece.key.contains("/draft/"));
        let others = others.into_iter().map(|piece| card(piece, !runs).into());
        let made = panels::cards(of, cx).into_iter().map(|(made, piece)| {
            let kind = match made {
                Made::Page => Kind::Page,
                Made::Screen => Kind::Screen,
                Made::Pull => Kind::Pull,
            };
            (kind, card(piece, !runs).into())
        });
        // Afterwards its work says that it started them, and the side panel lists them for good.
        let started = match runs {
            true => started::cards(of, cx),
            false => Vec::new(),
        };
        let started = started
            .into_iter()
            .map(|own| (Kind::Chat, placed(own, false).into()));
        let calls_one = |tool: &Tool| Kind::of(tool) == Some(Kind::Flow);
        let flows = of
            .read(cx)
            .is_some_and(|message| message.tools().any(calls_one));
        let flows = if flows {
            started::runs(of, cx)
        } else {
            Vec::new()
        };
        let flows = flows
            .into_iter()
            .map(|own| (Kind::Flow, placed(own, !runs).into()));
        let made: Vec<(Kind, Node)> = made.chain(started).chain(flows).collect();
        if !runs {
            cards.end.extend(others);
            cards.end.extend(made.into_iter().map(|(_, own)| own));
            // What it had asked as a stop cut it off can still be answered.
            cards.end.extend(waits);
            return cards;
        }
        for (kind, own) in made {
            cards.add(kind, vec![own]);
        }
        let mut holds = reservations::pieces(of, cx);
        holds.extend(stops::pieces(of, cx));
        cards
            .end
            .extend(holds.into_iter().map(|piece| card(piece, false).into()));
        cards.end.extend(others);
        // What waits comes last, where a reader who follows the chat sees it.
        cards.end.extend(waits);
        cards
    }

    fn add(&mut self, kind: Kind, own: Vec<Node>) {
        match self.by.iter_mut().find(|(known, _)| *known == kind) {
            Some((_, known)) => known.push_back(own),
            None => self.by.push((kind, VecDeque::from([own]))),
        }
    }

    /// The card of the call `tool`, in place of its line: none where it has none.
    pub fn take(&mut self, tool: &Tool) -> Option<Vec<Node>> {
        let kind = Kind::of(tool)?;
        let runs = tool.status == ActivityStatus::Running;
        // What was asked and never answered is told by its card; a call that made nothing keeps its line.
        if !runs && tool.status != ActivityStatus::Complete && !kind.asks() {
            return None;
        }
        if kind == Kind::Mail {
            let at = self.mails.iter().position(|(id, _)| *id == tool.id)?;
            return Some(vec![self.mails.remove(at).1]);
        }
        let own = self.by.iter_mut().find(|(known, _)| *known == kind);
        let own = own.and_then(|(_, own)| own.pop_front());
        // A question still being written stands at the end.
        own.or((kind == Kind::Question && self.writes && runs).then(Vec::new))
    }

    /// Those no call was met of, then what waits.
    pub fn rest(self) -> Vec<Node> {
        let folds = self.folds;
        let left = self
            .by
            .into_iter()
            .filter(|(kind, _)| !(folds && kind.asks()));
        let left = left.flat_map(|(_, own)| own).flatten();
        let mails = self.mails.into_iter().filter(|_| !folds);
        let mails = mails.map(|(_, own)| own);
        left.chain(mails).chain(self.end).collect()
    }
}
