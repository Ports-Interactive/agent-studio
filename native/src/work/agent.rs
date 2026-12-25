//! What a sub-agent said and did, as a part of a reply, to be read as one is (`chat::agent_work`).
use super::{
    kept::Work,
    lane::Lane,
    subagents::{self, Found},
    timeline::{Entry, Group, Part, tool_at},
    worked_out,
};
use crate::{
    chat::Of,
    model::{Message, Status},
    ui::made_of,
};
use gpui_kit::{App, SharedString};
use std::rc::Rc;

/// The work of the sub-agent `id` of the reply `of`, or none where the reply has none of it.
pub fn agent_part(of: &Of, id: &SharedString, cx: &mut App) -> Option<(Rc<Lane>, Part)> {
    let work = worked_out(of, cx)?;
    let name: SharedString = format!("agent/{id}").into();
    let lane = |live: bool| Lane::of_agent(of, &work, name.clone(), live, id.clone());
    let probe = lane(false);
    let message = probe.message(cx)?;
    let found = subagents::find(message, id)?;
    let live = probe.standing(message, cx) == Status::Running;
    let groups = groups(&work.borrow(), message, found, live);
    let part = Part {
        key: name.clone(),
        groups,
        ..Part::default()
    };
    Some((lane(live), part))
}

/// Its conversation in groups, each with a number that moves with what is in it.
fn groups(work: &Work, message: &Message, found: Found, live: bool) -> Vec<Group> {
    let calls = work.timeline.calls_of.get(&found.agent.id);
    let calls = calls.map(Vec::as_slice).unwrap_or_default();
    let named = |at: usize| {
        let tool = tool_at(message, at);
        tool.map(|tool| tool.id.clone()).unwrap_or_default()
    };
    // Its result repeats what it said last, once it is there.
    let result = match live {
        true => None,
        false => subagents::result(found.agent),
    };
    let mut groups = subagents::conversation(found, calls, named, result.as_deref());
    for group in &mut groups {
        if let Entry::Calls(calls) = &group.entry {
            let moved = calls.all.iter().map(|at| match tool_at(message, *at) {
                Some(tool) => tool.revision,
                None => found.holder.revision,
            });
            group.stamp = made_of((calls.all.len(), moved.collect::<Vec<_>>()));
        }
    }
    groups
}
