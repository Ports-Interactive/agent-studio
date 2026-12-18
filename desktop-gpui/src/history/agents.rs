//! Delegated work belongs to the original message, including after a takeover.
//! Build only the active subagent's transcript. Child output is never replayed
//! into the answer or copied to the next reply.
use super::{field, groups::Outcome, list, timeline::Group};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::Arc,
};
use studio_domain::{Message, Properties, Role, Status};
use studio_usage::format_model_name;

/// Streaming changes a message's Arc frequently. The takeover graph depends
/// only on order, ownership and reply state, never on the appended text.
struct Origin {
    id: String,
    parent: String,
    role: Role,
    status: Status,
}
impl Origin {
    fn of(m: &Message) -> Self {
        Self {
            id: m.id.clone(),
            parent: m.string("tookOver").into(),
            role: m.role,
            status: m.status,
        }
    }
    fn matches(&self, m: &Message) -> bool {
        self.id == m.id
            && self.status == m.status
            && self.role == m.role
            && self.parent == m.string("tookOver")
    }
}

#[derive(Default)]
pub(super) struct Handovers {
    inherited: HashMap<usize, Vec<usize>>,
    earlier: HashSet<usize>,
    pub latest: Option<usize>,
    pub durations: Vec<(Option<u64>, usize)>,
    origins: HashMap<usize, Origin>,
    length: usize,
}
impl Handovers {
    pub fn current(&self, messages: &[Arc<Message>], index: usize) -> bool {
        self.length == messages.len()
            && messages.get(index).is_some_and(|m| {
                (!m.running() || self.origins.contains_key(&index))
                    && (m.role != Role::Assistant || self.latest.is_some_and(|last| index <= last))
            })
            && self.origins.iter().all(|(&i, s)| s.matches(&messages[i]))
    }
    pub fn read(messages: &[Arc<Message>]) -> Self {
        let mut earlier = HashSet::new();
        let mut inherited = HashMap::new();
        let mut origins = HashMap::new();
        let mut ids = None;
        let mut latest = None;
        let (mut duration, mut missing) = (None, 0usize);
        let mut durations = Vec::with_capacity(messages.len());
        for (index, m) in messages.iter().enumerate() {
            if m.role == Role::Assistant && !m.running() {
                match m.get("durationMs").as_u64() {
                    Some(t) => duration = Some(t.saturating_add(duration.unwrap_or_default())),
                    None => missing += 1,
                }
            }
            durations.push((duration, missing));
            if m.role == Role::Assistant {
                latest = Some(index);
            }
            if m.running() || index == 0 || index + 1 == messages.len() {
                origins.insert(index, Origin::of(m));
            }
            let mut previous = m.string("tookOver");
            if !m.running() || previous.is_empty() {
                continue;
            }
            let ids = ids.get_or_insert_with(|| {
                messages
                    .iter()
                    .enumerate()
                    .map(|(i, m)| (m.id.as_str(), i))
                    .collect::<HashMap<_, _>>()
            });
            let mut seen = HashSet::from([index]);
            while let Some(&i) = ids.get(previous) {
                let source = &messages[i];
                origins.entry(i).or_insert_with(|| Origin::of(source));
                if source.role != Role::Assistant || source.running() || !seen.insert(i) {
                    break;
                }
                earlier.insert(i);
                inherited.entry(index).or_insert_with(Vec::new).push(i);
                previous = source.string("tookOver");
            }
        }
        if let Some(i) = latest {
            origins.entry(i).or_insert_with(|| Origin::of(&messages[i]));
        }
        Self {
            inherited,
            earlier,
            latest,
            durations,
            origins,
            length: messages.len(),
        }
    }
    pub fn carried(&self, index: usize) -> bool {
        self.earlier.contains(&index)
    }
    pub fn earlier<'a>(&self, index: usize, messages: &'a [Arc<Message>]) -> Vec<&'a Message> {
        self.inherited
            .get(&index)
            .into_iter()
            .flatten()
            .filter_map(|&i| messages.get(i).map(Arc::as_ref))
            .collect()
    }
}
pub(super) struct Running<'a> {
    pub id: &'a str,
    pub message: &'a str,
    pub name: &'a str,
    pub background: bool,
    pub calls: usize,
    pub latest: Option<&'a Value>,
}

pub(super) fn running<'a>(message: &'a Message, earlier: &[&'a Message]) -> Vec<Running<'a>> {
    let mut rows = Vec::new();
    if !message.running() {
        return rows;
    }
    for item in std::iter::once(message).chain(earlier.iter().copied()) {
        let mut by_parent = HashMap::<&str, (usize, &Value)>::new();
        let start = rows.len();
        for call in item.blocks.iter().filter_map(|b| b.tool()) {
            if let Some(owner) = call["parentId"].as_str().filter(|owner| !owner.is_empty()) {
                let entry = by_parent.entry(owner).or_insert((0, call));
                entry.0 += 1;
                entry.1 = call;
            }
            for agent in list(call, "agents")
                .iter()
                .filter(|a| a["status"] == "running")
            {
                rows.push(Running {
                    id: field(agent, "id"),
                    message: &item.id,
                    name: field(agent, "name"),
                    background: agent["background"] == true,
                    calls: 0,
                    latest: None,
                });
            }
        }
        for row in &mut rows[start..] {
            if let Some((calls, latest)) = by_parent.get(row.id) {
                row.calls = *calls;
                row.latest = Some(*latest);
            }
        }
    }
    rows
}
pub(super) struct Conversation<'a> {
    pub agent: &'a Value,
    pub parent: Option<&'a Value>,
    pub provider: &'static str,
    pub model: Option<String>,
    pub reasoning: Option<String>,
    pub status: Outcome,
    pub reply: Status,
    pub live: bool,
    pub calls: Vec<&'a Value>,
    pub result: Option<Cow<'a, str>>,
    pub interrupted: bool,
    nested: Option<Value>,
    children: Vec<&'a Value>,
}
fn reasoning(level: &str) -> Option<String> {
    let level = level.trim();
    let mut chars = level.chars();
    Some(if level == "xhigh" {
        "Extra high".into()
    } else {
        chars.next()?.to_uppercase().collect::<String>() + chars.as_str()
    })
}
fn result(agent: &Value) -> Option<Cow<'_, str>> {
    let report = field(agent, "result").trim();
    if report.is_empty() {
        return None;
    }
    if report.starts_with("<persisted-output>") || report.starts_with("<truncated-output>") {
        return list(agent, "messages")
            .iter()
            .rev()
            .map(|m| field(m, "text").trim())
            .find(|s| !s.is_empty())
            .map(Cow::Borrowed);
    }
    // 1.x once saved a parent-model hand-back rather than the child's report.
    // A quoted frame without a real agent id after it is ordinary answer text.
    let mut lines = report.split('\n');
    if lines.any(|s| s.starts_with("[Subagent hand-back]")) {
        let mut body = Vec::new();
        for row in lines {
            if let Some(s) = row.strip_prefix("  ") {
                body.push(s);
            } else if row.trim().is_empty() {
                body.push("");
            } else if row.starts_with("agentId: ") {
                return Some(Cow::Owned(body.join("\n").trim().to_owned()));
            } else {
                break;
            }
        }
    }
    Some(Cow::Borrowed(report))
}
fn nested(holder: &Value, id: &str) -> Option<Value> {
    let mut statuses = HashSet::new();
    let mut agents = Vec::new();
    for agent in list(holder, "agents")
        .iter()
        .filter(|a| a["parentId"] == id)
    {
        statuses.insert(field(agent, "status"));
        // The nested group is an index into the real holder. Keep no second
        // copy of the children's messages, task descriptions or results.
        let mut item = json!({});
        for key in [
            "id",
            "agentId",
            "name",
            "parentId",
            "status",
            "background",
            "model",
            "reasoning",
        ] {
            if let Some(value) = agent.get(key) {
                item[key] = value.clone();
            }
        }
        agents.push(item);
    }
    if agents.is_empty() {
        return None;
    }
    let status = if statuses.contains("running") {
        "running"
    } else if statuses.contains("error") || statuses.contains("blocked") {
        "error"
    } else if statuses.contains("unknown") {
        "unknown"
    } else if statuses.contains("cancelled") {
        "cancelled"
    } else {
        "complete"
    };
    Some(json!({
        "name":holder["name"],"id":format!("{}:{id}",field(holder,"id")),
        "category":holder["category"],"status":status,"agents":agents,"background":false,
        "revision":holder["revision"],"facts":[],"sources":[]
    }))
}
impl<'a> Conversation<'a> {
    pub fn find(message: &'a Message, id: &str, carried: bool) -> Option<Self> {
        let tools = message
            .blocks
            .iter()
            .filter_map(|b| b.tool())
            .collect::<Vec<_>>();
        let (&holder, agent) = tools
            .iter()
            .find_map(|h| Some((h, list(h, "agents").iter().find(|a| a["id"] == id)?)))?;
        let parent = agent["parentId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .and_then(|id| list(holder, "agents").iter().find(|a| a["id"] == id));
        let provider = match field(holder, "id").split(':').next() {
            Some("gemini") => "gemini",
            Some("codex") => "codex",
            _ => "claude",
        };
        let model = agent["model"]
            .as_str()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(format_model_name);
        let reasoning = reasoning(field(agent, "reasoning"));
        let parent_status = if carried {
            Status::Running
        } else {
            message.status
        };
        let status = Outcome::item(agent, parent_status);
        let live = agent["status"] == "running" && parent_status == Status::Running;
        let reply = match field(agent, "status") {
            "running" => parent_status,
            "blocked" | "error" => Status::Error,
            "cancelled" => Status::Cancelled,
            _ => Status::Complete,
        };
        let calls = tools
            .iter()
            .copied()
            .filter(|t| t["parentId"] == id)
            .collect();
        let nested = nested(holder, id);
        let mut children = Vec::new();
        if let Some(group) = &nested {
            let ids = list(group, "agents")
                .iter()
                .map(|a| field(a, "id"))
                .collect::<HashSet<_>>();
            children.extend(
                tools
                    .into_iter()
                    .filter(|t| ids.contains(field(t, "parentId"))),
            );
        }
        let interrupted = agent["status"] != "running"
            && list(agent, "messages")
                .iter()
                .any(|m| m["complete"] != true);
        let result = if live { None } else { result(agent) };
        Some(Self {
            agent,
            parent,
            provider,
            model,
            reasoning,
            status,
            reply,
            live,
            calls,
            result,
            interrupted,
            nested,
            children,
        })
    }
    pub fn tools(&self) -> Vec<&Value> {
        self.calls
            .iter()
            .copied()
            .chain(self.nested.as_ref())
            .chain(self.children.iter().copied())
            .collect()
    }
    pub fn groups(&self) -> Vec<Group<'_>> {
        let mut messages = list(self.agent, "messages")
            .iter()
            .enumerate()
            .filter_map(|(index, m)| {
                let text = field(m, "text");
                let at = m["after"]
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(self.calls.len())
                    .min(self.calls.len());
                (!text.trim().is_empty()).then_some((at, index, text))
            })
            .collect::<Vec<_>>();
        messages.sort_by_key(|m| m.0);
        if let Some(result) = &self.result {
            while messages.last().is_some_and(|(at, _, text)| {
                *at == self.calls.len() && result.contains(text.trim())
            }) {
                messages.pop();
            }
        }
        let mut messages = messages.into_iter().peekable();
        let mut groups = Vec::new();
        for n in 0..=self.calls.len() {
            while let Some((_, index, text)) = messages.next_if(|(at, _, _)| *at <= n) {
                groups.push(Group::Note {
                    index,
                    text,
                    progress: true,
                });
            }
            if let Some(call) = self.calls.get(n).copied().or(self.nested.as_ref()) {
                if let Some(Group::Calls(calls)) = groups.last_mut() {
                    calls.push(call);
                } else {
                    groups.push(Group::Calls(vec![call]));
                }
            }
        }
        groups
    }
}
