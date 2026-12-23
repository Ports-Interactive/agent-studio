//! The sub-agents of a reply (src/lib/subagents.ts): what each runs on, does now and came to, those
//! a running reply waits for that replies it took over started, and what a sub-agent said and did
//! as a conversation of its own.
use super::{
    outcome::is_background,
    timeline::{Calls, Entry, Group, NESTED, Timeline, tool_at},
};
use crate::model::{ActivityStatus, Agent, Message, Status, Tool};
use agent_studio_core::sends::places;
use gpui_kit::SharedString;
use std::{borrow::Cow, collections::HashSet};

/// A sub-agent, and the call that holds its record.
#[derive(Clone, Copy, Debug)]
pub struct Found<'a> {
    pub holder: &'a Tool,
    pub agent: &'a Agent,
}

/// The sub-agent `id` of a reply.
pub fn find<'a>(message: &'a Message, id: &str) -> Option<Found<'a>> {
    message.tools().find_map(|holder| {
        let mut agents = holder.agents.iter();
        let agent = agents.find(|agent| agent.id == id)?;
        Some(Found { holder, agent })
    })
}

/// The sub-agent that started `agent`, where another one did.
pub fn delegating<'a>(holder: &'a Tool, agent: &Agent) -> Option<&'a Agent> {
    let parent = agent.parent_id.as_ref()?;
    holder.agents.iter().find(|agent| agent.id == *parent)
}

/// What a sub-agent runs on, as its CLI reported it. Replies saved before that was recorded say
/// neither.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Runs {
    /// Its model, named as a reply's is: Sonnet 5.5.
    pub model: Option<SharedString>,
    /// Its level, by the name the Reasoning picker gives it.
    pub reasoning: Option<SharedString>,
}

pub fn runs(agent: &Agent) -> Runs {
    let told = |text: &Option<SharedString>| {
        let text = text.as_ref()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    Runs {
        model: told(&agent.model).map(|model| places::model_name(&model).into()),
        reasoning: told(&agent.reasoning).map(|level| match level.as_str() {
            "xhigh" => "Extra high".into(),
            // A level nobody knows here reads as its CLI wrote it.
            level => {
                let first = level
                    .chars()
                    .next()
                    .into_iter()
                    .flat_map(char::to_uppercase);
                let rest = level.chars().skip(1);
                first.chain(rest).collect::<String>().into()
            }
        }),
    }
}

/// How the reply a sub-agent's own conversation reads as stands (`subagentReplyStatus`): as the
/// sub-agent does once it has an outcome, else as its reply, so that its calls left running after
/// that ended read as unconfirmed.
pub fn standing(agent: &Agent, reply: Status) -> Status {
    match agent.status {
        ActivityStatus::Running => reply,
        ActivityStatus::Error | ActivityStatus::Blocked => Status::Error,
        ActivityStatus::Cancelled => Status::Cancelled,
        ActivityStatus::Complete | ActivityStatus::Unknown => Status::Complete,
    }
}

/// A sub-agent that is done left a message before it was finished (`interruptedMessage`).
pub fn is_interrupted(agent: &Agent) -> bool {
    let mut messages = agent.messages.iter().flatten();
    agent.status != ActivityStatus::Running && messages.any(|message| !message.complete)
}

/// A sub-agent's result as its panel shows it (`subagentResult`). Until 2026-12-16 one that another
/// sub-agent started kept what its parent's model read instead of its report: the report inside
/// Claude Code's frame, or the placeholder of a report too large for that model, whose report is
/// the sub-agent's own last message.
pub fn result(agent: &Agent) -> Option<String> {
    let result = agent.result.as_ref()?.trim();
    if result.is_empty() {
        return None;
    }
    if result.starts_with("<persisted-output>") || result.starts_with("<truncated-output>") {
        let messages = agent.messages.iter().flatten().rev();
        let mut texts = messages.map(|message| message.text.trim());
        return texts.find(|text| !text.is_empty()).map(str::to_owned);
    }
    Some(framed(result).unwrap_or_else(|| result.to_owned()))
}

/// The report inside Claude Code's frame: notes for the model, a header line, each line of the
/// report indented by two spaces, then the agent's id and its usage at column zero. A report that
/// only quotes a frame has its own lines indented and names no agent after them.
fn framed(text: &str) -> Option<String> {
    let mut lines = text.split('\n');
    lines.find(|line| line.starts_with("[Subagent hand-back]"))?;
    let mut report = Vec::new();
    for line in lines {
        match line.strip_prefix("  ") {
            Some(line) => report.push(line),
            None if line.trim().is_empty() => report.push(""),
            None => {
                let whole = || report.join("\n").trim().to_owned();
                return line.starts_with("agentId: ").then(whole);
            }
        }
    }
    None
}

/// The sub-agents a sub-agent started, as a call of its own conversation, like the one that holds
/// a reply's. Its status sums theirs up (`nestedSubagents`).
pub fn nested(holder: &Tool, agent: &Agent) -> Option<Tool> {
    use ActivityStatus::*;
    let started = |other: &&Agent| other.parent_id.as_ref() == Some(&agent.id);
    let agents: Vec<Agent> = holder.agents.iter().filter(started).cloned().collect();
    if agents.is_empty() {
        return None;
    }
    let any = |status| agents.iter().any(|agent| agent.status == status);
    let status = match () {
        _ if any(Running) => Running,
        _ if any(Error) || any(Blocked) => Error,
        _ if any(Unknown) => Unknown,
        _ if any(Cancelled) => Cancelled,
        _ => Complete,
    };
    Some(Tool {
        id: format!("{}:{}", holder.id, agent.id).into(),
        status,
        parent_id: None,
        detail: None,
        elapsed_ms: None,
        progress: None,
        background: None,
        agents,
        ..holder.clone()
    })
}

/// What a sub-agent said and did, in groups as a reply's work is (`subagentTimeline`): its messages
/// among its own calls in the order they came, then the sub-agents it started. Messages saved
/// before their place was recorded follow the calls. Once it finished, the closing messages that
/// its result repeats are left to the result. `calls` are its own, by their blocks, and `named`
/// says what each is called.
pub fn conversation(
    found: Found,
    calls: &[usize],
    named: impl Fn(usize) -> SharedString,
    result: Option<&str>,
) -> Vec<Group> {
    let Found { holder, agent } = found;
    let place = |after: Option<u64>| {
        let after = after.map_or(calls.len(), |after| after as usize);
        after.min(calls.len())
    };
    let messages = agent.messages.as_deref().unwrap_or_default();
    let mut said: Vec<(usize, usize)> = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| !message.text.trim().is_empty())
        .map(|(at, message)| (place(message.after), at))
        .collect();
    said.sort_unstable();
    let result = result.map(str::trim).filter(|result| !result.is_empty());
    let repeated = |(after, at): &(usize, usize)| {
        let text = messages[*at].text.trim();
        *after >= calls.len() && result.is_some_and(|result| result.contains(text))
    };
    while said.last().is_some_and(repeated) {
        said.pop();
    }
    let mut groups: Vec<Group> = Vec::new();
    let say = |groups: &mut Vec<Group>, at: usize| {
        let key = format!("progress:message:{}", messages[at].id).into();
        let (entry, stamp) = (Entry::Said(at), messages[at].text.len() as u64);
        groups.push(Group { key, entry, stamp });
    };
    let call = |groups: &mut Vec<Group>, at: usize| {
        if let Some(Group {
            entry: Entry::Calls(group),
            ..
        }) = groups.last_mut()
        {
            group.all.push(at);
            group.shown.push(at);
            return;
        }
        let key = match at {
            NESTED => "tools:nested".into(),
            at => format!("tools:{}", named(at)).into(),
        };
        let entry = Entry::Calls(Calls {
            all: vec![at],
            shown: vec![at],
        });
        groups.push(Group {
            key,
            entry,
            stamp: 0,
        });
    };
    let mut said = said.into_iter().peekable();
    for (index, at) in calls.iter().enumerate() {
        while let Some((_, message)) = said.next_if(|(after, _)| *after <= index) {
            say(&mut groups, message);
        }
        call(&mut groups, *at);
    }
    said.for_each(|(_, message)| say(&mut groups, message));
    let mut agents = holder.agents.iter();
    if agents.any(|other| other.parent_id.as_ref() == Some(&agent.id)) {
        call(&mut groups, NESTED);
    }
    groups
}

/// A sub-agent at work, as the footer of the reply that waits for it lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub id: SharedString,
    pub name: SharedString,
    pub background: bool,
    /// Its latest call, by its block in the message that holds it, which says what it does now.
    pub latest: Option<usize>,
    pub calls: usize,
    /// The reply that holds it, where that is an earlier one.
    pub message: Option<SharedString>,
}

/// The sub-agents a reply still runs, in the order they were started, those in the background too
/// (`runningSubagents`), whatever became of the reply.
pub fn running(message: &Message, timeline: &Timeline) -> Vec<Running> {
    let mut holders: Vec<usize> = timeline.agents.values().copied().collect();
    holders.sort_unstable();
    holders.dedup();
    let agents = holders.into_iter().flat_map(|at| {
        let tool = tool_at(message, at);
        tool.map(|tool| tool.agents.as_slice()).unwrap_or_default()
    });
    agents
        .filter(|agent| agent.status == ActivityStatus::Running)
        .map(|agent| {
            let calls = timeline.calls_of.get(&agent.id);
            Running {
                id: agent.id.clone(),
                name: agent.name.clone(),
                background: is_background(agent),
                latest: calls.and_then(|calls| calls.last().copied()),
                calls: calls.map_or(0, Vec::len),
                message: None,
            }
        })
        .collect()
}

/// The replies that the running reply `id` took over, the nearest first (`carriedSubagents`): it
/// waits for what they left running, whose records stay with them. A running reply among them
/// lists its own.
pub fn taken_over<'a>(messages: &'a [Message], id: &str) -> Vec<&'a Message> {
    let find = |id: &str| messages.iter().rev().find(|message| message.id == id);
    let Some(running) = find(id).filter(|reply| reply.is_reply() && reply.is_running()) else {
        return Vec::new();
    };
    let mut chain: Vec<&Message> = Vec::new();
    let mut seen = HashSet::from([&running.id]);
    let mut next = running.took_over.as_ref();
    while let Some(earlier) = next.and_then(|id| find(id)) {
        if !earlier.is_reply() || earlier.is_running() || !seen.insert(&earlier.id) {
            break;
        }
        chain.push(earlier);
        next = earlier.took_over.as_ref();
    }
    chain
}

/// Whether a later reply that runs took the reply `id` over: its sub-agents and its background
/// work go on for that one.
pub fn is_carried(messages: &[Message], id: &str) -> bool {
    let takes = |reply: &&Message| reply.is_reply() && reply.is_running();
    let mut runs = messages.iter().rev().filter(takes);
    runs.any(|reply| {
        reply.took_over.is_some()
            && taken_over(messages, &reply.id)
                .iter()
                .any(|earlier| earlier.id == id)
    })
}

/// The call at `at` of a sub-agent's conversation: one of its reply's, or the one that stands for
/// the sub-agents it started.
pub fn call<'a>(found: Found<'a>, message: &'a Message, at: usize) -> Option<Cow<'a, Tool>> {
    if at == NESTED {
        return nested(found.holder, found.agent).map(Cow::Owned);
    }
    tool_at(message, at).map(Cow::Borrowed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AgentMessage;
    use serde_json::{Value, json};

    fn agent(value: Value) -> Agent {
        let mut agent = json!({ "id": "reader", "name": "Reader", "status": "running" });
        let more = value.as_object().unwrap().clone();
        agent.as_object_mut().unwrap().extend(more);
        serde_json::from_value(agent).unwrap()
    }

    fn holder(agents: &[Agent]) -> Tool {
        serde_json::from_value(json!({ "id": "claude:agents", "category": "agent",
            "name": "Sub-agents", "status": "running", "agents": agents }))
        .unwrap()
    }

    fn call(id: &str, parent: &str) -> Value {
        json!({ "type": "activity", "text": "Read", "tool": { "id": id, "category": "tool",
            "name": "Read", "status": "running", "parentId": parent } })
    }

    fn reply(id: &str, status: &str, holder: &Tool, calls: &[Value], more: Value) -> Message {
        let mut blocks = vec![json!({ "type": "activity", "text": "Sub-agents", "tool": holder })];
        blocks.extend(calls.iter().cloned());
        let mut reply = json!({ "id": id, "role": "assistant", "status": status,
            "createdAt": "", "blocks": blocks });
        let more = more.as_object().unwrap().clone();
        reply.as_object_mut().unwrap().extend(more);
        serde_json::from_value(reply).unwrap()
    }

    fn said(id: &str, text: &str, after: Option<u64>) -> AgentMessage {
        AgentMessage {
            id: id.to_owned().into(),
            text: text.to_owned().into(),
            complete: true,
            after,
        }
    }

    #[test]
    fn a_sub_agent_is_found_with_who_delegated_it_and_what_it_started() {
        let agents = holder(&[
            agent(json!({ "status": "complete" })),
            agent(json!({ "id": "checker", "name": "Checker", "parentId": "reader" })),
            agent(json!({ "id": "writer", "name": "Writer", "status": "error",
                "parentId": "reader" })),
            // A Codex sub-agent's parent is the root thread, which no record holds.
            agent(json!({ "id": "thread", "name": "Explorer", "parentId": "root" })),
        ]);
        let reply = reply("r", "running", &agents, &[], json!({}));
        let found = find(&reply, "checker").unwrap();
        assert_eq!(found.holder.id, "claude:agents");
        assert_eq!(
            delegating(found.holder, found.agent).unwrap().name,
            "Reader"
        );
        assert!(delegating(&agents, &agents.agents[3]).is_none());
        assert!(find(&reply, "missing").is_none());
        let started = nested(&agents, &agents.agents[0]).unwrap();
        assert_eq!(started.id, "claude:agents:reader");
        let names: Vec<_> = started
            .agents
            .iter()
            .map(|agent| agent.name.as_ref())
            .collect();
        assert_eq!(names, ["Checker", "Writer"]);
        assert_eq!(started.status, ActivityStatus::Running);
        assert!(nested(&agents, &agents.agents[1]).is_none());
        // It sums up its own, never the rest of the reply's.
        let done = holder(&[
            agent(json!({})),
            agent(json!({ "id": "checker", "status": "complete", "parentId": "reader" })),
            agent(json!({ "id": "writer", "status": "cancelled", "parentId": "reader" })),
        ]);
        let started = nested(&done, &done.agents[0]).unwrap();
        assert_eq!(started.status, ActivityStatus::Cancelled);
    }

    #[test]
    fn those_at_work_say_what_they_do_now() {
        let agents = holder(&[
            agent(json!({})),
            agent(json!({ "id": "done", "status": "complete" })),
            agent(json!({ "id": "watcher", "name": "Watcher", "background": true })),
        ]);
        let calls = [
            call("r1", "reader"),
            call("own", ""),
            call("r2", "reader"),
            call("d", "done"),
        ];
        let reply = reply("r", "running", &agents, &calls, json!({}));
        let running = running(&reply, &Timeline::of(&reply));
        let told: Vec<_> = running
            .iter()
            .map(|agent| {
                (
                    agent.id.as_ref(),
                    agent.background,
                    agent.latest,
                    agent.calls,
                )
            })
            .collect();
        assert_eq!(
            told,
            [("reader", false, Some(3), 2), ("watcher", true, None, 0)]
        );
    }

    #[test]
    fn a_running_reply_waits_for_what_those_it_took_over_left_running() {
        let none = holder(&[]);
        let took = |id: &str| json!({ "tookOver": id });
        let first = reply("first", "complete", &none, &[], json!({}));
        let second = reply("second", "complete", &none, &[], took("first"));
        let third = reply("third", "running", &none, &[], took("second"));
        let chat = [first.clone(), second.clone(), third.clone()];
        let ids = |chat: &[Message], id| -> Vec<String> {
            let chain = taken_over(chat, id);
            chain.iter().map(|reply| reply.id.to_string()).collect()
        };
        assert_eq!(ids(&chat, "third"), ["second", "first"]);
        assert!(is_carried(&chat, "first") && is_carried(&chat, "second"));
        assert!(!is_carried(&chat, "third"));
        // Once the reply that waits for them ends, nothing is carried.
        let ended = Message {
            status: Status::Complete,
            ..third.clone()
        };
        assert!(!is_carried(
            &[first.clone(), second.clone(), ended],
            "first"
        ));
        // A running reply in the chain lists its own.
        let lagging = Message {
            status: Status::Running,
            ..second
        };
        assert!(ids(&[first, lagging, third], "third").is_empty());
    }

    /// What each group of a conversation shows: calls by their blocks, a message by its text.
    fn shape(
        agent: &Agent,
        others: &[Agent],
        calls: &[usize],
        result: Option<&str>,
    ) -> Vec<String> {
        let mut agents = vec![agent.clone()];
        agents.extend(others.iter().cloned());
        let holder = holder(&agents);
        let found = Found {
            holder: &holder,
            agent,
        };
        let named = |at: usize| at.to_string().into();
        let groups = conversation(found, calls, named, result);
        let named = groups.iter().map(|group| match &group.entry {
            Entry::Calls(calls) => calls
                .shown
                .iter()
                .map(|at| {
                    if *at == NESTED {
                        "nested".into()
                    } else {
                        at.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(","),
            Entry::Said(at) => agent.messages.as_ref().unwrap()[*at].text.to_string(),
            other => panic!("a sub-agent has no {other:?}"),
        });
        named.collect()
    }

    #[test]
    fn messages_stand_among_the_calls_they_came_between() {
        let messages = vec![
            said("m1", "Looking at the files", Some(0)),
            said("m2", "Found the entry point", Some(2)),
            said("empty", "  ", Some(2)),
            said("m3", "Checking one more", Some(3)),
        ];
        let reader = Agent {
            messages: Some(messages),
            ..agent(json!({}))
        };
        assert_eq!(
            shape(&reader, &[], &[4, 6, 7], None),
            [
                "Looking at the files",
                "4,6",
                "Found the entry point",
                "7",
                "Checking one more"
            ]
        );
        // A place past the calls that are here ends the conversation.
        assert_eq!(
            shape(&reader, &[], &[4], None),
            [
                "Looking at the files",
                "4",
                "Found the entry point",
                "Checking one more"
            ]
        );
        // Saved before their places were, they follow the calls.
        let older = Agent {
            messages: Some(vec![said("m1", "First", None), said("m2", "Second", None)]),
            ..reader.clone()
        };
        assert_eq!(
            shape(&older, &[], &[1, 2], None),
            ["1,2", "First", "Second"]
        );
        let checker = agent(json!({ "id": "checker", "parentId": "reader" }));
        let with = shape(&reader, std::slice::from_ref(&checker), &[4], None);
        assert_eq!(with.last().unwrap(), "nested");
        // What it started joins the calls before it.
        assert_eq!(
            shape(&agent(json!({})), &[checker], &[4], None),
            ["4,nested"]
        );
    }

    #[test]
    fn closing_messages_are_left_to_the_result_that_repeats_them() {
        let reader = Agent {
            status: ActivityStatus::Complete,
            messages: Some(vec![
                said("m1", "Summary", Some(0)),
                said("m2", "Part one", Some(1)),
                said("m3", "Part two", Some(1)),
            ]),
            ..agent(json!({}))
        };
        let shape = |result| shape(&reader, &[], &[1], Some(result));
        assert_eq!(shape("  Part one\n\nPart two  "), ["Summary", "1"]);
        // What came before the last call stays, even where the result quotes it.
        assert_eq!(shape("Summary"), ["Summary", "1", "Part one", "Part two"]);
        assert_eq!(shape("Part two"), ["Summary", "1", "Part one"]);
    }

    #[test]
    fn a_conversation_reads_with_its_own_outcome_else_its_replys() {
        let with = |status: &str| agent(json!({ "status": status }));
        let of = |status, reply| standing(&with(status), reply);
        assert_eq!(of("running", Status::Running), Status::Running);
        assert_eq!(of("running", Status::Cancelled), Status::Cancelled);
        assert_eq!(of("complete", Status::Running), Status::Complete);
        assert_eq!(of("error", Status::Running), Status::Error);
        assert_eq!(of("blocked", Status::Running), Status::Error);
        assert_eq!(of("cancelled", Status::Complete), Status::Cancelled);
        assert_eq!(of("unknown", Status::Running), Status::Complete);
        let half = AgentMessage {
            complete: false,
            ..said("m", "Half", Some(0))
        };
        let partial = |status| Agent {
            messages: Some(vec![half.clone()]),
            ..with(status)
        };
        assert!(is_interrupted(&partial("cancelled")));
        assert!(!is_interrupted(&partial("running")));
        assert!(!is_interrupted(&with("complete")));
    }

    #[test]
    fn its_model_and_level_read_as_a_replys() {
        let of = |more| {
            let runs = runs(&agent(more));
            (
                runs.model.map(|model| model.to_string()),
                runs.reasoning.map(|level| level.to_string()),
            )
        };
        let both = |model: &str, level: &str| (Some(model.into()), Some(level.into()));
        let sonnet = json!({ "model": "claude-sonnet-5-5", "reasoning": "xhigh" });
        assert_eq!(of(sonnet), both("Sonnet 5.5", "Extra high"));
        let opus = json!({ "model": "claude-opus-5-5[1m]", "reasoning": "turbo" });
        assert_eq!(of(opus), both("Opus 5.5", "Turbo"));
        let sol = json!({ "model": "gpt-5.6-sol", "reasoning": "minimal" });
        assert_eq!(of(sol), both("GPT-5.6-Sol", "Minimal"));
        assert_eq!(of(json!({ "model": " ", "reasoning": "" })), (None, None));
    }

    #[test]
    fn a_report_is_shown_without_what_its_parents_model_read_around_it() {
        let with = |text: &str, texts: &[&str]| {
            let messages = texts.iter().map(|text| said("m", text, None)).collect();
            result(&Agent {
                result: Some(text.to_owned().into()),
                messages: Some(messages),
                ..agent(json!({ "status": "complete" }))
            })
        };
        let report = "## Found\n\n- one\n    - nested";
        let lines: Vec<String> = report
            .split('\n')
            .map(|line| {
                if line.is_empty() {
                    String::new()
                } else {
                    format!("  {line}")
                }
            })
            .collect();
        let framed = [
            "  <tools-used-before-summary>Read</tools-used-before-summary>",
            "  ",
            "[Subagent hand-back] The text below is the final report of a subagent:",
            &lines.join("\n"),
            "agentId: a2 (use SendMessage with to: 'a2' to continue this agent)",
            "<usage>subagent_tokens: 100",
            "duration_ms: 900</usage>",
        ];
        assert_eq!(with(&framed.join("\n"), &[]).unwrap(), report);
        let placeholder = "<persisted-output>\nOutput too large.\n</persisted-output>";
        let large = with(placeholder, &["Looking", "The whole report", " "]);
        assert_eq!(large.unwrap(), "The whole report");
        assert_eq!(with(placeholder, &[]), None);
        // One that quotes a frame, which names no agent after it, stays as it is.
        let quoted = "It wraps reports:\n[Subagent hand-back] The report:\n  line\nThat is all.";
        assert_eq!(with(quoted, &[]).unwrap(), quoted);
        assert_eq!(with("  Done  ", &[]).unwrap(), "Done");
        assert_eq!(with(" ", &[]), None);
    }
}
