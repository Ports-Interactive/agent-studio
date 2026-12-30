//! What a user writes for a sub-agent that only the agent of its chat can reach, and what that agent writes to its
//! sub-agents. Both CLIs tell of such a message by whom it went to: by those records one knows what was passed on,
//! and when, and not by what was asked for.
use crate::{
    kit::many,
    model::{About, ActivityStatus, Agent, Block, Chat, Message, SteeringPlace, Tool},
};
use gpui_kit::SharedString;
use std::collections::HashMap;

/// What the record of a message to an agent calls whom that went to: until it was answered, that may be another
/// session as well.
const TO: [&str; 2] = ["Sub-agent", "Recipient"];

/// Whether the agent of the chat wrote to another with the call `tool`.
fn is_message(tool: &Tool) -> bool {
    tool.operation.as_deref() == Some("sendMessage") && tool.parent_id.is_none()
}

/// Whom a message was to, as its agent named that one.
fn addressee(tool: &Tool) -> Option<&SharedString> {
    let mut facts = tool.facts.iter();
    let to = facts.find(|fact| TO.contains(&fact.label.as_ref()));
    to.map(|fact| &fact.value)
}

/// Whether the call `tool` wrote to a sub-agent of the chat, as far as its record tells alone.
pub fn tells_one(tool: &Tool) -> bool {
    is_message(tool) && addressee(tool).is_some()
}

/// What agents call a sub-agent by: what its CLI knows it by, or its name.
pub struct Names<'a> {
    pub id: &'a str,
    pub agent_id: Option<&'a str>,
    pub name: &'a str,
}

impl<'a> Names<'a> {
    pub fn of(agent: &'a Agent) -> Self {
        Self {
            id: &agent.id,
            agent_id: agent.agent_id.as_deref(),
            name: &agent.name,
        }
    }

    /// Whether the message `tool` went to it. Its CLI's id for whom it went to is on the record, where that was
    /// known: by the name it was sent to, which another may have too, one goes without that alone.
    fn has(&self, tool: &Tool) -> bool {
        let is_id = |to: &str| self.agent_id == Some(to) || self.id == to;
        match &tool.to_agent {
            Some(to) => is_id(to),
            None => addressee(tool).is_some_and(|to| is_id(to) || *to == self.name),
        }
    }
}

/// The sub-agent of `chat` the call `tool` wrote to, by its id and its name.
pub fn told_one(chat: &Chat, tool: &Tool) -> Option<(SharedString, SharedString)> {
    addressee(tool).filter(|_| is_message(tool))?;
    let replies = chat.messages.iter().rev().filter(|own| own.is_reply());
    let holders = replies.flat_map(|reply| reply.tools().filter(|tool| !tool.agents.is_empty()));
    let mut agents = holders.flat_map(|holder| &holder.agents);
    let agent = agents.find(|own| Names::of(own).has(tool))?;
    Some((agent.id.clone(), agent.name.clone()))
}

/// What the user wrote for it in its chat, by the message that has it.
#[derive(Clone, Debug)]
struct Written {
    id: SharedString,
    text: SharedString,
    images: usize,
    at: Option<SharedString>,
    /// How much the reply had recorded as it came: nothing of what that was asked.
    after: u64,
}

/// What the reply at `at` was asked for the sub-agent `id`, and told as it ran, in the order that came.
fn written(messages: &[Message], at: usize, id: &str) -> Vec<Written> {
    let about = |own: &Option<About>| own.as_ref().is_some_and(|about| about.id == id);
    let reply = &messages[at];
    let asked = at.checked_sub(1).map(|at| &messages[at]);
    let asked = asked.filter(|own| about(&own.about)).map(|own| Written {
        id: own.id.clone(),
        text: own.text().into(),
        images: own.images.len(),
        at: Some(own.created_at.clone()),
        after: 0,
    });
    let places = reply.steering_places.iter();
    let places = places.filter(|place| about(&place.about));
    let places: HashMap<&str, &SteeringPlace> =
        places.map(|place| (place.id.as_ref(), place)).collect();
    let told = reply.steering.iter().filter_map(|steer| {
        let place = places.get(steer.id.as_ref())?;
        Some(Written {
            id: steer.id.clone(),
            text: steer.text.clone(),
            images: place.images.as_ref().map_or(0, Vec::len),
            at: place.at.clone(),
            after: place.after,
        })
    });
    let all = asked.into_iter().chain(told);
    let says = |own: &Written| own.images > 0 || !own.text.trim().is_empty();
    all.filter(says).collect()
}

/// The calls of `reply`, each by how much that had recorded before, as a steer's place counts it.
fn recorded(reply: &Message) -> impl Iterator<Item = (u64, &Tool)> {
    let recorded = |block: &&Block| !matches!(block, Block::Markdown { .. });
    let recorded = reply.blocks.iter().filter(recorded);
    recorded.enumerate().filter_map(|(at, block)| match block {
        Block::Activity(own) => Some((at as u64, own.tool.as_deref()?)),
        _ => None,
    })
}

/// When the agent of the chat wrote to the one called `names` in `reply`: how much that had recorded before, and how
/// long after it began. What did not arrive is no message.
fn letters(reply: &Message, names: &Names) -> Vec<(u64, Option<u64>)> {
    let arrived = |tool: &Tool| tool.status == ActivityStatus::Complete;
    recorded(reply)
        .filter(|(_, tool)| is_message(tool) && arrived(tool) && names.has(tool))
        .map(|(at, tool)| (at, tool.start_ms))
        .collect()
}

/// By which of `letters` it was passed on: the first after it came, for no record has what that said.
fn passed_by(own: &Written, letters: &[(u64, Option<u64>)]) -> Option<usize> {
    let by = letters.partition_point(|(at, _)| *at < own.after);
    (by < letters.len()).then_some(by)
}

/// What the reply of `chat` that runs was asked or told for the one called `names`, by the message, until the agent
/// there passes it on.
pub fn passing(chat: &Chat, names: &Names) -> Vec<(SharedString, SharedString)> {
    let running = |own: &Message| own.is_reply() && own.is_running();
    let Some(at) = chat.messages.iter().rposition(running) else {
        return Vec::new();
    };
    let written = written(&chat.messages, at, names.id);
    if written.is_empty() {
        return Vec::new();
    }
    let letters = letters(&chat.messages[at], names);
    let waits = written
        .into_iter()
        .filter(|own| passed_by(own, &letters).is_none());
    let waits = waits.map(|own| match own.text.trim().is_empty() {
        true => (own.id, many(own.images, "image", "images").into()),
        false => (own.id, own.text),
    });
    waits.collect()
}

/// Words of the user that reached a sub-agent as it worked.
#[derive(Clone, Debug, Hash)]
pub struct Passed {
    pub id: SharedString,
    pub text: SharedString,
    /// When they were written.
    pub at: Option<SharedString>,
    /// How long after its chat's reply began the agent there passed them on.
    pub since: Option<u64>,
}

/// What a reply passed on to a sub-agent.
#[derive(Clone, Debug, Default, Hash)]
pub struct Passes {
    /// What it was woken with.
    pub opens: Option<SharedString>,
    /// What came to it as it worked, in that order.
    pub later: Vec<Passed>,
}

/// What the reply at `at` passed on to `agent`, which it woke again or `woken` says that it did not.
pub fn passes(messages: &[Message], at: usize, agent: &Agent, woken: bool) -> Passes {
    let mut written = written(messages, at, &agent.id);
    // A picture stays with the agent of the chat, which has but words for its sub-agents.
    written.retain(|own| !own.text.trim().is_empty());
    if written.is_empty() {
        return Passes::default();
    }
    let letters = letters(&messages[at], &Names::of(agent));
    // One that did something there before was woken by another sub-agent.
    let mut calls = recorded(&messages[at]);
    let worked = calls.find(|(_, tool)| tool.parent_id.as_ref() == Some(&agent.id));
    let before = |(at, _): &(u64, _)| worked.is_none_or(|(worked, _)| *at < worked);
    let woken = woken && letters.first().is_some_and(before);
    let (mut opens, mut later) = (Vec::new(), Vec::new());
    for own in written {
        match passed_by(&own, &letters) {
            Some(0) if woken => opens.push(own.text),
            Some(by) => later.push(Passed {
                id: own.id,
                text: own.text,
                at: own.at,
                since: letters[by].1,
            }),
            None => {}
        }
    }
    let opens = (!opens.is_empty()).then(|| opens.join("\n\n").into());
    Passes { opens, later }
}
