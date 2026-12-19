//! Running calls only fold after their final row has passed, and only when the
//! reader isn't inspecting it. A folded row may become active again. The
//! compact view always allows revealing the complete set of running calls.
use super::{
    field,
    grammar::{self, Action},
    groups::Outcome,
    list,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use studio_domain::Status;
use studio_usage::{
    DateLabels, DateStyle, connected_tool, primary_command, relative_file_path, tool_visual_with,
};

#[derive(Default)]
pub(super) struct Memory {
    folded: HashSet<String>,
    summaries: HashMap<String, String>,
}
pub(super) enum Row<'a> {
    Summary(String, Vec<&'a Value>),
    More(usize),
    Call { again: bool, call: &'a Value },
}
impl Memory {
    pub fn rows<'a>(
        &mut self,
        key: &str,
        calls: &[&'a Value],
        last: bool,
        show_all: bool,
        opened: impl Fn(&str) -> bool,
    ) -> Vec<Row<'a>> {
        let mut summary = Vec::new();
        let mut rows = Vec::new();
        for (index, &tool) in calls.iter().enumerate() {
            let id = field(tool, "id");
            let open = opened(id);
            let current = !self.folded.contains(id) && ((last && index + 1 == calls.len()) || open);
            let running = Outcome::tool(tool, Status::Running) == Outcome::Running;
            if self.folded.contains(id) || (!running && !current) {
                self.folded.insert(id.into());
                summary.push(tool);
            }
            if running || current || open {
                rows.push(tool);
            }
        }
        let mut result = Vec::new();
        if let Some(first) = summary.first() {
            let id = self
                .summaries
                .entry(key.into())
                .or_insert_with(|| field(first, "id").into());
            result.push(Row::Summary(id.clone(), summary));
        }
        let hidden = if show_all {
            0
        } else {
            rows.len().saturating_sub(6)
        };
        if hidden != 0 {
            result.push(Row::More(hidden));
        }
        result.extend(rows.into_iter().skip(hidden).map(|call| {
            let again = self.summaries.get(key).is_some_and(|id| call["id"] == *id);
            Row::Call { again, call }
        }));
        result
    }
}

#[derive(Debug, Default)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct Label {
    pub icon: String,
    pub verb: String,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub target: Option<String>,
    #[cfg_attr(test, serde(skip_serializing_if = "std::ops::Not::not"))]
    pub code: bool,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub hint: Option<String>,
    #[cfg_attr(test, serde(skip_serializing_if = "Option::is_none"))]
    pub next: Option<String>,
}

pub(crate) fn resting(until: Option<i64>, now: i64) -> String {
    let Some(until) = until.filter(|end| *end > now) else {
        return "Resting".into();
    };
    let date = DateLabels::default();
    let Some(time) = date.local(until, DateStyle::Time) else {
        return "Resting".into();
    };
    if date.local(until, DateStyle::NumericDate) == date.local(now, DateStyle::NumericDate) {
        return format!("Resting until {time}");
    }
    let style = if until.abs_diff(now) < 6 * 86_400_000 {
        DateStyle::Weekday
    } else {
        DateStyle::MonthDay
    };
    if let Some(day) = date.local(until, style) {
        format!("Resting until {day} {time}")
    } else {
        format!("Resting until {time}")
    }
}

pub(super) fn label(
    call: &Value,
    status: Outcome,
    folder: Option<&str>,
    new_file: bool,
    writing: bool,
    now: i64,
) -> Label {
    let visual = tool_visual_with(call, folder, new_file);
    let mut row = Label {
        icon: visual.icon,
        ..Default::default()
    };
    let kind = Action::of(call);
    let text = |key: &str| call[key].as_str().map(str::to_owned);
    if status == Outcome::Running {
        if writing && row.icon == "question" {
            row.verb = "Writing a question".into();
            return row;
        }
        if kind == Action::Rest {
            row.verb = resting(call["until"].as_i64(), now);
            row.next = text("detail");
            return row;
        }
    }
    let name = field(call, "name");
    let named = grammar::named(name);
    let icon = grammar::icon(&row.icon);
    let artifact = if kind == Action::Tool && row.icon == "artifact" {
        grammar::artifact(&visual.title)
    } else {
        None
    };
    let forms = if matches!(kind, Action::Background | Action::BackgroundAgent) {
        kind.forms()
    } else {
        named
            .or_else(|| {
                (row.icon == "newFile")
                    .then(|| grammar::named("Write"))
                    .flatten()
            })
            .or(artifact)
            .or(icon.filter(|_| kind == Action::Tool || row.icon == "monitor"))
            .unwrap_or_else(|| kind.forms())
    };
    row.verb = forms[match status {
        Outcome::Running => 0,
        Outcome::Complete | Outcome::Background | Outcome::Left => 1,
        _ => 2,
    }]
    .into();
    match kind {
        Action::Command | Action::Background => {
            if let Some(command) = call["command"].as_str().filter(|s| !s.is_empty()) {
                let primary = primary_command(command);
                row.target = Some(if primary.more {
                    format!("{} …", primary.line)
                } else {
                    primary.line.into()
                });
                row.hint = Some(command.into());
                row.code = true;
            } else {
                row.target = text("detail");
            }
        }
        Action::Read | Action::Edit | Action::Image => {
            row.target = visual.detail;
            row.hint = visual.hint;
            row.code = true;
        }
        Action::Files => {
            row.code = true;
            if let Some(query) = text("query").filter(|v| !v.is_empty()) {
                row.target = Some(query);
                row.hint = visual.hint;
            } else {
                row.target = call["path"].as_str().map(|s| relative_file_path(s, folder));
                row.hint = text("path");
            }
        }
        Action::Search => row.target = text("query"),
        Action::Browse => {
            row.hint = visual.detail.clone();
            row.target = visual.detail;
        }
        Action::Agent | Action::BackgroundAgent => {
            let agents = list(call, "agents");
            let running = agents.iter().any(|a| a["status"] == "running");
            row.target = Some(
                agents
                    .iter()
                    .filter(|a| !running || a["status"] == "running")
                    .map(|a| field(a, "name"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        Action::Message | Action::Received => row.target = text("detail"),
        Action::Skill => row.target = name.strip_prefix("Skill: ").map(str::to_owned),
        Action::Hook => row.target = Some(name.into()),
        Action::HookContext => {
            row.target = visual.detail;
            row.code = true;
        }
        Action::Generated => row.hint = visual.detail,
        Action::Artifact => row.target = visual.detail,
        Action::Rest => {
            row.target = text("detail");
            row.hint = text("detail");
        }
        Action::Tool => {
            if artifact.is_some() {
                row.target = text("detail");
            } else if let Some(linked) = connected_tool(call) {
                row.target = Some(linked.name.into());
                row.hint = linked.server.map(str::to_owned);
            } else if row.icon == "workflow" {
                row.target = text("detail");
            } else if row.icon == "toolSearch" {
                row.target = text("query");
            } else if icon.is_none() && named.is_none() {
                row.target = Some(visual.title);
            }
        }
        Action::Directory => {}
    }
    row
}
