//! What the graph, the settings and a run's history call things (src/lib/workflow-view.ts, and the
//! labels of src/lib/workflow-model.ts and workflow-schedule.ts).
use crate::format::{self, Look, Millis};
use agent_studio_core::workflows::{
    js,
    model::{
        AgentConfig, AskConfig, CommandConfig, ConditionConfig, ConfirmConfig, EndConfig, Every,
        Hours, LoopConfig, MessageConfig, Node, NotifyConfig, ReadConfig, Reads, RunStatus,
        Schedule, ScreenActionConfig, ScreenDataConfig, SetConfig, StartConfig, Target,
        TriggerKind, WaitConfig, WorkflowConfig, config, trigger_of,
    },
};

pub const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// The days as the settings show them, from Monday.
pub const WEEK: [u8; 7] = [1, 2, 3, 4, 5, 6, 0];

fn weekday(day: u8) -> &'static str {
    WEEKDAYS.get(usize::from(day)).copied().unwrap_or_default()
}

/// A trigger's days and hours in a few words: Mon–Fri 08:00–20:00, or Every day 22:00–06:00.
pub fn hours_label(hours: &Hours) -> String {
    let place = |day: u8| WEEK.iter().position(|known| *known == day);
    let chosen: Vec<u8> = WEEK
        .into_iter()
        .filter(|day| hours.days.contains(day))
        .collect();
    // Consecutive days from Monday read as a span once there are three of them.
    let mut spans: Vec<Vec<u8>> = Vec::new();
    for day in &chosen {
        let last = spans.last_mut();
        match last.filter(|span| {
            let before = span.last().and_then(|day| place(*day));
            before.map(|before| before + 1) == place(*day)
        }) {
            Some(span) => span.push(*day),
            None => spans.push(vec![*day]),
        }
    }
    let days = match chosen.len() {
        7 => "Every day".to_owned(),
        0 => "No days".to_owned(),
        _ => {
            let words = spans.iter().flat_map(|span| match span.as_slice() {
                [first, .., last] if span.len() >= 3 => {
                    vec![format!("{}–{}", weekday(*first), weekday(*last))]
                }
                days => days.iter().map(|day| weekday(*day).to_owned()).collect(),
            });
            words.collect::<Vec<_>>().join(", ")
        }
    };
    if hours.from == hours.to {
        days
    } else {
        format!("{days} {}–{}", hours.from, hours.to)
    }
}

/// A schedule in a few words: Every 2 hours, Daily at 09:00, Mon, Wed at 08:30.
pub fn schedule_label(schedule: &Schedule) -> String {
    let n = schedule.interval.max(1);
    match schedule.every {
        Every::Minutes if n == 1 => "Every minute".into(),
        Every::Minutes => format!("Every {n} minutes"),
        Every::Hours if n == 1 => "Every hour".into(),
        Every::Hours => format!("Every {n} hours"),
        Every::Days if n == 1 => format!("Daily at {}", schedule.at),
        Every::Days => format!("Every {n} days at {}", schedule.at),
        Every::Weeks => {
            let mut days = schedule.days.clone();
            days.sort_unstable();
            let days: Vec<&str> = days.into_iter().map(weekday).collect();
            let days = match days.is_empty() {
                true => "No days".into(),
                false => days.join(", "),
            };
            let every = match n {
                1 => String::new(),
                n => format!("Every {n} weeks, "),
            };
            format!("{every}{days} at {}", schedule.at)
        }
    }
}

pub fn status_name(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Running => "Running",
        RunStatus::Paused => "Paused",
        RunStatus::Completed => "Completed",
        RunStatus::Failed => "Failed",
        RunStatus::Stopped => "Stopped",
    }
}

/// When a run started or ended: its time today, else its day and time (`runTime`).
pub fn run_time(at: Option<&str>, now: Millis) -> String {
    let Some(at) = at.and_then(format::parse) else {
        return String::new();
    };
    let time = js::clock(at);
    if format::start_of_day(at) == format::start_of_day(now) {
        time
    } else {
        format!("{}, {time}", format::time(at, Look::MonthDay))
    }
}

/// Who the ids a step names are: computers, accounts and workflows.
pub trait Names {
    fn computer(&self, environment: &str) -> Option<String>;
    fn account(&self, connection: &str) -> Option<String>;
    fn workflow(&self, id: &str) -> Option<String>;
}

/// Nobody: every name falls back to what a thing is.
#[cfg(test)]
pub struct Nameless;

#[cfg(test)]
impl Names for Nameless {
    fn computer(&self, _: &str) -> Option<String> {
        None
    }
    fn account(&self, _: &str) -> Option<String> {
        None
    }
    fn workflow(&self, _: &str) -> Option<String> {
        None
    }
}

/// `parts` with a dot between those that say something.
pub fn dotted(parts: impl IntoIterator<Item = String>) -> String {
    let said: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    said.join(" · ")
}

fn or(text: String, otherwise: &str) -> String {
    if text.is_empty() {
        otherwise.into()
    } else {
        text
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// What starts a trigger's runs, in a few words.
fn trigger_summary(kind: TriggerKind, config: &StartConfig, names: &dyn Names) -> String {
    let computer =
        |id: &str, otherwise: &str| names.computer(id).unwrap_or_else(|| otherwise.into());
    match kind {
        TriggerKind::Manual => match config.inputs.len() {
            0 => "Run by hand".into(),
            count => format!("Run by hand · {count} input{}", plural(count)),
        },
        TriggerKind::Schedule => {
            let on = config.schedules.iter().filter(|schedule| schedule.enabled);
            let on: Vec<String> = on.map(schedule_label).collect();
            or(on.join(" · "), "No schedule")
        }
        TriggerKind::Chat => {
            let chat = &config.chat;
            let events = chat.events.iter().map(|event| chat_event(event).to_owned());
            let events = or(events.collect::<Vec<_>>().join(", "), "Nothing");
            let title = match js::trim(&chat.title) {
                "" => "any chat".into(),
                title => format!("“{title}”"),
            };
            let place = match chat.environment_id.as_str() {
                "" => String::new(),
                id => format!(" on {}", computer(id, "a computer")),
            };
            format!("{events} in {title}{place}")
        }
        TriggerKind::Workflow => {
            let ends = or(config.workflow.statuses.join(", "), "ends");
            format!("A run {ends}")
        }
        TriggerKind::Webhook => "A request to its URL".into(),
        TriggerKind::Computer => {
            // Its settings are read apart, since the core's trigger leaves them out.
            "A computer goes online".into()
        }
        TriggerKind::Usage => "A usage limit resets".into(),
        TriggerKind::Watch => {
            let watch = &config.watch;
            let unit = watch.unit.word();
            let every = match watch.every {
                1 => format!("Every {}", &unit[..unit.len() - 1]),
                every => format!("Every {every} {unit}"),
            };
            let place = watch.location.as_ref();
            let place = place.map(|place| computer(&place.environment_id, "A computer"));
            dotted([every, place.unwrap_or_default()])
        }
    }
}

/// What in a chat starts a Chat trigger (`chatEventLabels`).
pub fn chat_event(event: &str) -> &'static str {
    match event {
        "completed" => "A reply ends",
        "failed" => "A reply fails",
        "stopped" => "A reply stops",
        "question" => "A question",
        _ => "",
    }
}

/// A step's settings in a few words, for its card (`stepSummary`).
pub fn step_summary(node: &Node, names: &dyn Names) -> String {
    let of_chat = |target: Target, step: &str| match target {
        Target::Step => or(step.into(), "a step"),
        Target::Chat => "a chat".into(),
    };
    let place = |id: &str| names.computer(id).unwrap_or_default();
    match node.kind.as_str() {
        "start" => {
            let kind = trigger_of(node);
            let config: StartConfig = config(node, "start");
            let what = match kind {
                TriggerKind::Computer => computer_trigger(node, names),
                kind => trigger_summary(kind, &config, names),
            };
            // A trigger held to days and hours says when it starts runs.
            match config.hours.filter(|_| kind != TriggerKind::Manual) {
                Some(hours) => format!("{what} · {}", hours_label(&hours)),
                None => what,
            }
        }
        "confirm" => or(
            config::<ConfirmConfig>(node, "confirm").question,
            "An approval",
        ),
        "agent" | "screen" => {
            let choice = config::<AgentConfig>(node, "agent").choice;
            let mut agent = choice.provider.clone();
            if let Some(first) = agent.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            let runs = choice.location.as_ref();
            let runs = runs.map(|at| {
                at.execution_environment_id
                    .as_ref()
                    .unwrap_or(&at.environment_id)
            });
            let runs = runs.map_or_else(|| "This computer".into(), |at| place(at));
            dotted([agent, choice.model, runs])
        }
        "message" => {
            let config: MessageConfig = config(node, "message");
            let how = if config.mode == "steer" {
                "Steer"
            } else {
                "Message"
            };
            format!("{how} {}", of_chat(config.chat.target, &config.chat.step))
        }
        "read" => {
            let config: ReadConfig = config(node, "read");
            let what = match config.what {
                Reads::Reply => "Latest reply".into(),
                Reads::Chat => "Whole chat".into(),
                Reads::Messages => format!("Last {} messages", config.count),
            };
            format!(
                "{what} of {}",
                of_chat(config.chat.target, &config.chat.step)
            )
        }
        "condition" => {
            let config: ConditionConfig = config(node, "condition");
            match config.op.as_str() {
                "empty" | "notEmpty" | "true" => config.op,
                _ => format!("{} {}", config.op, config.right),
            }
        }
        "loop" => match config::<LoopConfig>(node, "loop").parallel {
            true => "All items at once".into(),
            false => "One item at a time".into(),
        },
        "wait" => {
            let config: WaitConfig = config(node, "wait");
            match config.mode.as_str() {
                "for" => format!("{} {}", js::number(config.amount), config.unit),
                _ => format!("Until {}", config.until),
            }
        }
        "ask" => or(config::<AskConfig>(node, "ask").question, "A question"),
        "notify" => or(config::<NotifyConfig>(node, "notify").title, "Notification"),
        "set" => {
            let values = config::<SetConfig>(node, "set").values.into_iter();
            let names: Vec<String> = values.map(|value| value.name).collect();
            or(names.join(", "), "No values")
        }
        "command" => {
            let config: CommandConfig = config(node, "command");
            let line = js::lines(&config.script).map(js::trim);
            let line = line.into_iter().find(|line| !line.is_empty());
            let line = line.unwrap_or("No command").to_owned();
            let runs = config.location.map(|at| place(&at.environment_id));
            dotted([line, runs.unwrap_or_default()])
        }
        "screenAction" => {
            let config: ScreenActionConfig = config(node, "screenAction");
            or(config.action, "An action")
        }
        "screenData" => {
            let config: ScreenDataConfig = config(node, "screenData");
            let does = if config.op == "load" { "Load" } else { "Save" };
            format!("{does} {}", config.key)
        }
        "workflow" => {
            let config: WorkflowConfig = config(node, "workflow");
            if config.kind == "dynamic" {
                let title = js::trim(&config.title);
                let goal = js::first_line(&config.goal);
                return or(
                    if title.is_empty() { goal } else { title }.into(),
                    "A dynamic workflow",
                );
            }
            let named = Some(config.workflow_id).filter(|id| !id.is_empty());
            let named = named.and_then(|id| names.workflow(&id));
            or(named.unwrap_or_default(), "Another workflow")
        }
        "merge" => "All branches".into(),
        "end" => match config::<EndConfig>(node, "end").status.as_str() {
            "failed" => "Fails the run".into(),
            _ => "Completes the run".into(),
        },
        kind => format!("Unknown step: {kind}"),
    }
}

fn computer_trigger(node: &Node, names: &dyn Names) -> String {
    let settings = super::steps::settings("start", &node.config);
    let computer = &settings["computer"];
    let id = computer["environmentId"].as_str().unwrap_or_default();
    let named = Some(id).filter(|id| !id.is_empty());
    let named = named.and_then(|id| names.computer(id));
    let event = computer["event"].as_str().unwrap_or("online");
    format!(
        "{} goes {event}",
        named.unwrap_or_else(|| "A computer".into())
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::steps::{self, new_node};
    use agent_studio_core::workflows::model::Position;
    use serde_json::{Value, json};
    use std::collections::HashSet;

    fn hours(days: &[u8], from: &str, to: &str) -> String {
        hours_label(&Hours {
            days: days.to_vec(),
            from: from.into(),
            to: to.into(),
            timezone: "UTC".into(),
        })
    }

    #[test]
    fn days_and_hours_read_as_spans() {
        assert_eq!(
            hours(&[1, 2, 3, 4, 5], "08:00", "20:00"),
            "Mon–Fri 08:00–20:00"
        );
        assert_eq!(
            hours(&[0, 1, 2, 3, 4, 5, 6], "22:00", "06:00"),
            "Every day 22:00–06:00"
        );
        assert_eq!(hours(&[0, 6, 1], "09:00", "09:00"), "Mon, Sat, Sun");
        assert_eq!(
            hours(&[1, 3, 4, 5], "09:00", "10:00"),
            "Mon, Wed–Fri 09:00–10:00"
        );
        assert_eq!(hours(&[], "09:00", "10:00"), "No days 09:00–10:00");
    }

    #[test]
    fn schedules_read_in_a_few_words() {
        let label = |every: Every, interval: u64, days: &[u8]| {
            schedule_label(&Schedule {
                id: "s".into(),
                enabled: true,
                every,
                interval,
                at: "09:00".into(),
                days: days.to_vec(),
                timezone: "UTC".into(),
                since: None,
            })
        };
        assert_eq!(label(Every::Minutes, 1, &[]), "Every minute");
        assert_eq!(label(Every::Hours, 2, &[]), "Every 2 hours");
        assert_eq!(label(Every::Days, 1, &[]), "Daily at 09:00");
        assert_eq!(label(Every::Days, 3, &[]), "Every 3 days at 09:00");
        assert_eq!(label(Every::Weeks, 1, &[3, 1]), "Mon, Wed at 09:00");
        assert_eq!(
            label(Every::Weeks, 2, &[]),
            "Every 2 weeks, No days at 09:00"
        );
    }

    struct Known;
    impl Names for Known {
        fn computer(&self, id: &str) -> Option<String> {
            (id == crate::workflows::fixtures::id("vps")).then(|| "VPS".into())
        }
        fn account(&self, _: &str) -> Option<String> {
            None
        }
        fn workflow(&self, id: &str) -> Option<String> {
            (id == crate::workflows::fixtures::id("w")).then(|| "Nightly".into())
        }
    }

    #[test]
    fn a_step_says_what_it_does() {
        let said = |kind: &str, config: Value| {
            let kind = steps::kind(kind).unwrap();
            let mut node = new_node(kind, Position::default(), &HashSet::new());
            let config = crate::workflows::fixtures::named(config);
            node.config.extend(config.as_object().unwrap().clone());
            step_summary(&node, &Known)
        };
        assert_eq!(said("start", json!({})), "Run by hand");
        assert_eq!(
            said(
                "start",
                json!({ "inputs": [{ "name": "a" }, { "name": "b" }] })
            ),
            "Run by hand · 2 inputs"
        );
        let nights =
            json!({ "days": [1, 2, 3, 4, 5], "from": "08:00", "to": "20:00", "timezone": "UTC" });
        assert_eq!(
            said(
                "start",
                json!({ "trigger": "watch", "hours": nights,
                "watch": { "script": "x", "every": 1, "unit": "hours" } })
            ),
            "Every hour · Mon–Fri 08:00–20:00"
        );
        assert_eq!(
            said(
                "start",
                json!({ "trigger": "chat",
                "chat": { "events": ["completed", "failed"], "title": "Nightly", "environmentId": "#vps" } })
            ),
            "A reply ends, A reply fails in “Nightly” on VPS"
        );
        assert_eq!(
            said(
                "start",
                json!({ "trigger": "computer",
                "computer": { "environmentId": "#vps", "event": "offline" } })
            ),
            "VPS goes offline"
        );
        assert_eq!(
            said(
                "agent",
                json!({ "provider": "codex", "model": "sol",
                "location": { "computerId": "#c", "environmentId": "#vps", "path": "" } })
            ),
            "Codex · sol · VPS"
        );
        assert_eq!(
            said("agent", json!({ "provider": "claude" })),
            "Claude · This computer"
        );
        assert_eq!(
            said("condition", json!({ "op": "contains", "right": "yes" })),
            "contains yes"
        );
        assert_eq!(
            said("condition", json!({ "op": "empty", "right": "yes" })),
            "empty"
        );
        assert_eq!(
            said("command", json!({ "script": "\n  gh pr list\nmore" })),
            "gh pr list"
        );
        assert_eq!(said("command", json!({})), "No command");
        assert_eq!(
            said(
                "wait",
                json!({ "mode": "for", "amount": 5, "unit": "minutes" })
            ),
            "5 minutes"
        );
        assert_eq!(said("workflow", json!({ "workflowId": "#w" })), "Nightly");
        assert_eq!(
            said(
                "workflow",
                json!({ "kind": "dynamic", "goal": "\nShip it\nnow" })
            ),
            "Ship it"
        );
        assert_eq!(
            said(
                "read",
                json!({ "what": "messages", "count": 3, "step": "review" })
            ),
            "Last 3 messages of review"
        );
    }
}
