//! Summaries use only explicit operation metadata. A failed command inside a
//! successful subagent is its own issue and does not turn the agent row red.
use super::{changes, field, grammar::Action, list};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use studio_domain::Status;
use studio_usage::tool_visual;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(test, derive(serde::Serialize))]
#[cfg_attr(test, serde(rename_all = "lowercase"))]
pub(super) enum Outcome {
    Running,
    Complete,
    Error,
    Blocked,
    Cancelled,
    Unknown,
    Background,
    Left,
}
const ISSUES: [Outcome; 4] = [
    Outcome::Error,
    Outcome::Blocked,
    Outcome::Cancelled,
    Outcome::Unknown,
];
impl Outcome {
    pub fn item(item: &Value, status: Status) -> Self {
        Self::read(item, status, false)
    }
    pub fn tool(tool: &Value, status: Status) -> Self {
        let agents = list(tool, "agents");
        let inherited = !agents.is_empty()
            && agents
                .iter()
                .all(|a| a["status"] != "running" || a["background"] == true);
        Self::read(tool, status, inherited)
    }
    fn read(item: &Value, status: Status, inherited: bool) -> Self {
        match field(item, "status") {
            "running" if inherited || item["background"] == true => match status {
                Status::Running => Self::Background,
                Status::Complete => Self::Left,
                _ => Self::Unknown,
            },
            "running" => match status {
                Status::Running => Self::Running,
                Status::Cancelled => Self::Cancelled,
                _ => Self::Unknown,
            },
            "complete" => Self::Complete,
            "blocked" => Self::Blocked,
            "cancelled" => Self::Cancelled,
            "error" => Self::Error,
            _ => Self::Unknown,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Complete => "Completed",
            Self::Error => "Failed",
            Self::Blocked => "Blocked",
            Self::Cancelled => "Stopped",
            Self::Unknown => "Outcome unconfirmed",
            Self::Background => "In background",
            Self::Left => "Left running",
        }
    }
    pub fn failure(self) -> bool {
        matches!(self, Self::Error | Self::Blocked)
    }
}

fn count(kind: Action, calls: &[&Value]) -> usize {
    match kind {
        Action::Artifact => calls
            .iter()
            .map(|t| {
                list(t, "facts")
                    .iter()
                    .find(|f| f["label"] == "Link")
                    .and_then(|f| f["value"].as_str())
                    .or_else(|| t["detail"].as_str())
                    .unwrap_or_else(|| field(t, "id"))
            })
            .collect::<HashSet<_>>()
            .len(),
        Action::Agent | Action::BackgroundAgent => {
            let mut ids = HashSet::new();
            for t in calls {
                let agents = list(t, "agents");
                if agents.is_empty() {
                    ids.insert(field(t, "id"));
                }
                for a in agents {
                    ids.insert(a["agentId"].as_str().unwrap_or_else(|| field(a, "id")));
                }
            }
            ids.len()
        }
        Action::Read | Action::Edit => {
            let mut paths = HashSet::new();
            let mut unnamed = 0;
            for t in calls {
                let mut any = false;
                let facts = list(t, "facts")
                    .iter()
                    .filter(|f| matches!(field(f, "label"), "Files" | "Also read"))
                    .flat_map(|f| field(f, "value").split('\n'));
                for path in std::iter::once(field(t, "path"))
                    .chain(facts)
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                {
                    paths.insert(changes::key(path));
                    any = true;
                }
                unnamed += usize::from(!any);
            }
            paths.len() + unnamed
        }
        _ => calls.len(),
    }
}

pub(super) struct Calls<'a> {
    owners: HashSet<&'a str>,
    by_parent: HashMap<&'a str, Vec<(usize, &'a Value)>>,
}
impl<'a> Calls<'a> {
    pub fn new(tools: &[&'a Value]) -> Self {
        let mut owners = HashSet::new();
        let mut by_parent = HashMap::<_, Vec<_>>::new();
        for (index, &call) in tools.iter().enumerate() {
            owners.extend(list(call, "agents").iter().map(|a| field(a, "id")));
            if let Some(parent) = call["parentId"].as_str().filter(|id| !id.is_empty()) {
                by_parent.entry(parent).or_default().push((index, call));
            }
        }
        Self { owners, by_parent }
    }
    pub fn top(&self, tool: &Value) -> bool {
        let parent = field(tool, "parentId");
        parent.is_empty() || !self.owners.contains(parent)
    }
    pub fn latest(&self, tool: &Value) -> Option<&'a Value> {
        list(tool, "agents")
            .iter()
            .filter(|a| a["status"] == "running")
            .filter_map(|a| self.by_parent.get(field(a, "id"))?.last())
            .max_by_key(|(i, _)| *i)
            .map(|(_, call)| *call)
    }
    fn issues(&self, children: HashMap<&str, bool>, status: Status) -> HashMap<Outcome, usize> {
        let mut result = HashMap::new();
        for (parent, background) in children {
            for (_, tool) in self.by_parent.get(parent).into_iter().flatten() {
                let agents = list(tool, "agents");
                if agents.is_empty() {
                    *result
                        .entry(Outcome::read(tool, status, background))
                        .or_default() += 1;
                }
                for agent in agents {
                    *result.entry(Outcome::item(agent, status)).or_default() += 1;
                }
            }
        }
        result
    }
}

#[derive(Debug)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct Label {
    pub text: String,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub failed: Option<Outcome>,
}
#[derive(Debug)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct ChildIssue {
    pub status: Outcome,
    pub count: usize,
}
impl ChildIssue {
    pub fn label(&self) -> String {
        let word = match self.status {
            Outcome::Error => "failed",
            Outcome::Blocked => "blocked",
            Outcome::Cancelled => "stopped",
            _ => "unconfirmed",
        };
        format!(
            "{} {} {word}",
            self.count,
            if self.count == 1 { "call" } else { "calls" }
        )
    }
}

#[derive(Debug)]
#[cfg_attr(test, derive(serde::Serialize))]
#[cfg_attr(test, serde(rename_all = "camelCase"))]
pub(super) struct Summary {
    pub parts: Vec<Label>,
    pub running: bool,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub issue: Option<Outcome>,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub unfinished: Option<Outcome>,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub child_issue: Option<ChildIssue>,
}
#[derive(Default)]
struct Kind<'a> {
    calls: Vec<&'a Value>,
    statuses: HashSet<Outcome>,
}
impl Summary {
    pub fn label(&self) -> String {
        self.parts.iter().map(|span| span.text.as_str()).collect()
    }
}
fn add(parts: &mut Vec<Label>, text: &str, failed: Option<Outcome>) {
    if failed.is_none()
        && let Some(last) = parts.last_mut().filter(|last| last.failed.is_none())
    {
        last.text.push_str(text);
    } else {
        parts.push(Label {
            text: text.to_owned(),
            failed,
        });
    }
}
pub(super) fn icon(tools: &[&Value]) -> String {
    let Some(first) = tools.first() else {
        return "tool".into();
    };
    let kind = Action::of(first);
    if matches!(kind, Action::Background | Action::BackgroundAgent) {
        return kind.icon().into();
    }
    let icon = tool_visual(first, None).icon;
    if tools[1..]
        .iter()
        .any(|t| Action::of(t) == kind && tool_visual(t, None).icon != icon)
    {
        kind.icon().into()
    } else {
        icon
    }
}
pub(super) fn summarize(tools: &[&Value], reply: Status, all: &Calls<'_>) -> Summary {
    let mut order = Vec::new();
    let mut kinds: HashMap<Action, Kind<'_>> = HashMap::new();
    let mut children = HashMap::new();
    for &tool in tools {
        let action = Action::of(tool);
        let kind = kinds.entry(action).or_insert_with(|| {
            order.push(action);
            Kind::default()
        });
        kind.calls.push(tool);
        let agents = list(tool, "agents");
        if agents.is_empty() {
            kind.statuses.insert(Outcome::item(tool, reply));
        }
        for agent in agents {
            kind.statuses.insert(Outcome::item(agent, reply));
            *children.entry(field(agent, "id")).or_insert(false) |= agent["background"] == true;
        }
    }
    let statuses = kinds
        .values()
        .flat_map(|k| k.statuses.iter().copied())
        .collect::<HashSet<_>>();
    let nested = all.issues(children, reply);
    let running = statuses.contains(&Outcome::Running) || nested.contains_key(&Outcome::Running);
    let issue = ISSUES.into_iter().find(|s| statuses.contains(s));
    let unfinished = [Outcome::Cancelled, Outcome::Unknown]
        .into_iter()
        .find(|s| statuses.contains(s));
    let child_issue = if issue.is_none() {
        ISSUES.into_iter().find_map(|status| {
            nested.get(&status).map(|count| ChildIssue {
                status,
                count: *count,
            })
        })
    } else {
        None
    };
    let mut parts = Vec::new();
    for (i, action) in order.iter().enumerate() {
        let kind = &kinds[action];
        let failed = [Outcome::Error, Outcome::Blocked]
            .into_iter()
            .find(|s| kind.statuses.contains(s));
        let mut text = action.phrase(count(*action, &kind.calls), running, issue.is_some());
        if i == 0 {
            if let Some(ch) = text.get_mut(..1) {
                ch.make_ascii_uppercase();
            }
        } else {
            add(
                &mut parts,
                if i + 1 < order.len() {
                    ", "
                } else if order.len() > 2 {
                    ", and "
                } else {
                    " and "
                },
                None,
            );
        }
        add(&mut parts, &text, failed);
    }
    Summary {
        parts,
        running,
        issue,
        unfinished,
        child_issue,
    }
}
