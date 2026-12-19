//! Display labels derived from the original workflow settings. The complete
//! settings remain in the document, including long commands and templates.
use super::catalog::Catalog;
use serde_json::Value;
use studio_workflow::{WorkflowIndex, WorkflowNode, hours_label, node_spec, trigger_of};

pub(super) fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub(super) fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
pub(super) fn nonempty<'a>(word: &'a str, fallback: &'a str) -> &'a str {
    if word.is_empty() { fallback } else { word }
}
pub(super) fn join<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
pub(super) fn count(n: usize, item: &str) -> String {
    format!("{n} {item}{}", if n == 1 { "" } else { "s" })
}
pub(super) fn run_status(status: &str) -> &'static str {
    match status {
        "running" => "Running",
        "paused" => "Paused",
        "completed" => "Completed",
        "failed" => "Failed",
        "stopped" => "Stopped",
        _ => "",
    }
}
pub(super) fn event_label(event: &str) -> &'static str {
    match event {
        "completed" => "A reply ends",
        "failed" => "A reply fails",
        "stopped" => "A reply stops",
        "question" => "A question",
        _ => "",
    }
}
pub(super) const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

pub(super) fn schedule(schedule: &Value) -> String {
    let n = schedule["interval"].as_u64().unwrap_or(1).max(1);
    let at = string(&schedule["at"]);
    match string(&schedule["every"]) {
        "minutes" if n == 1 => "Every minute".into(),
        "minutes" => format!("Every {n} minutes"),
        "hours" if n == 1 => "Every hour".into(),
        "hours" => format!("Every {n} hours"),
        "days" if n == 1 => format!("Daily at {at}"),
        "days" => format!("Every {n} days at {at}"),
        _ => {
            let mut days: Vec<_> = list(&schedule["days"])
                .iter()
                .filter_map(Value::as_u64)
                .collect();
            days.sort();
            let label = days
                .iter()
                .filter_map(|d| DAYS.get(*d as usize).copied())
                .collect::<Vec<_>>()
                .join(", ");
            let weeks = if n == 1 {
                String::new()
            } else {
                format!("Every {n} weeks, ")
            };
            format!("{weeks}{} at {at}", nonempty(&label, "No days"))
        }
    }
}

fn where_at<'a>(catalog: &'a Catalog, location: &Value, execution: bool) -> &'a str {
    let env = if execution {
        location["executionEnvironmentId"].as_str()
    } else {
        None
    };
    catalog.computer_name(env.unwrap_or_else(|| string(&location["environmentId"])))
}
fn trigger(node: &WorkflowNode, catalog: &Catalog) -> String {
    let c = &node.config;
    let label = match trigger_of(node) {
        "schedule" => {
            let schedules = list(&c["schedules"])
                .iter()
                .filter(|s| s["enabled"] != false)
                .map(schedule)
                .collect::<Vec<_>>()
                .join(" · ");
            nonempty(&schedules, "No schedule").into()
        }
        "chat" => {
            let chat = &c["chat"];
            let events = list(&chat["events"])
                .iter()
                .map(|e| event_label(string(e)))
                .collect::<Vec<_>>()
                .join(", ");
            let title = string(&chat["title"]).trim();
            let which = if title.is_empty() {
                "any chat".into()
            } else {
                format!("“{title}”")
            };
            let place = if string(&chat["environmentId"]).is_empty() {
                String::new()
            } else {
                format!(
                    " on {}",
                    nonempty(where_at(catalog, chat, false), "a computer")
                )
            };
            format!("{} in {which}{place}", nonempty(&events, "Nothing"))
        }
        "workflow" => {
            let statuses = list(&c["workflow"]["statuses"])
                .iter()
                .map(string)
                .collect::<Vec<_>>()
                .join(", ");
            format!("A run {}", nonempty(&statuses, "ends"))
        }
        "webhook" => "A request to its URL".into(),
        "computer" => format!(
            "{} goes {}",
            nonempty(where_at(catalog, &c["computer"], false), "A computer"),
            string(&c["computer"]["event"])
        ),
        "usage" => "A usage limit resets".into(),
        "watch" => {
            let w = &c["watch"];
            let n = w["every"].as_u64().unwrap_or_default();
            let unit = string(&w["unit"]);
            let when = if n == 1 {
                format!("Every {}", unit.trim_end_matches('s'))
            } else {
                format!("Every {n} {unit}")
            };
            let place = w.get("location").map_or("", |loc| {
                nonempty(where_at(catalog, loc, false), "A computer")
            });
            join([&when, place])
        }
        _ => {
            let n = list(&c["inputs"]).len();
            return if n == 0 {
                "Run by hand".into()
            } else {
                format!("Run by hand · {}", count(n, "input"))
            };
        }
    };
    if let Some(hours) = c
        .get("hours")
        .and_then(|h| studio_domain::decode(h.clone()).ok())
    {
        format!("{label} · {}", hours_label(&hours))
    } else {
        label
    }
}

pub(super) fn step(node: &WorkflowNode, catalog: &Catalog, index: &WorkflowIndex) -> String {
    let c = &node.config;
    let field = |key: &str| string(&c[key]);
    let target = || {
        if field("target") == "step" {
            nonempty(field("step"), "a step")
        } else {
            "a chat"
        }
    };
    match node.kind.as_str() {
        "start" => trigger(node, catalog),
        "confirm" => nonempty(field("question"), "An approval").into(),
        "agent" | "screen" => {
            let name = match field("provider") {
                "claude" => "Claude",
                "codex" => "Codex",
                "gemini" => "Gemini",
                other => other,
            };
            let place = c
                .get("location")
                .map_or("This computer", |loc| where_at(catalog, loc, true));
            join([name, field("model"), place])
        }
        "message" => format!(
            "{} {}",
            if field("mode") == "steer" {
                "Steer"
            } else {
                "Message"
            },
            target()
        ),
        "read" => {
            let what = match field("what") {
                "reply" => "Latest reply".into(),
                "chat" => "Whole chat".into(),
                _ => format!("Last {} messages", c["count"]),
            };
            format!("{what} of {}", target())
        }
        "condition" => match field("op") {
            "empty" | "notEmpty" | "true" => field("op").into(),
            op => format!("{op} {}", field("right")),
        },
        "loop" => if c["parallel"] == true {
            "All items at once"
        } else {
            "One item at a time"
        }
        .into(),
        "wait" => {
            if field("mode") == "for" {
                format!(
                    "{} {}",
                    c["amount"].as_f64().unwrap_or_default(),
                    field("unit")
                )
            } else {
                format!("Until {}", field("until"))
            }
        }
        "ask" => nonempty(field("question"), "A question").into(),
        "notify" => nonempty(field("title"), "Notification").into(),
        "set" => nonempty(
            &list(&c["values"])
                .iter()
                .map(|v| string(&v["name"]))
                .collect::<Vec<_>>()
                .join(", "),
            "No values",
        )
        .into(),
        "command" => join([
            field("script")
                .lines()
                .map(str::trim)
                .find(|v| !v.is_empty())
                .unwrap_or("No command"),
            where_at(catalog, &c["location"], false),
        ]),
        "screenAction" => nonempty(field("action"), "An action").into(),
        "screenData" => format!(
            "{} {}",
            if field("op") == "load" {
                "Load"
            } else {
                "Save"
            },
            field("key")
        ),
        "workflow" if field("kind") == "dynamic" => nonempty(
            field("title").trim(),
            nonempty(
                field("goal").trim().lines().next().unwrap_or_default(),
                "A dynamic workflow",
            ),
        )
        .into(),
        "workflow" => index
            .summaries
            .get(field("workflowId"))
            .map(|s| s.title.clone())
            .unwrap_or_else(|| "Another workflow".into()),
        "merge" => "All branches".into(),
        "end" => if field("status") == "failed" {
            "Fails the run"
        } else {
            "Completes the run"
        }
        .into(),
        other => format!("Unknown step: {other}"),
    }
}
pub(super) fn icon_key(node: &WorkflowNode) -> String {
    if node.kind == "start" {
        format!("trigger:{}", trigger_of(node))
    } else {
        node_spec(&node.kind).map_or("step", |s| s.kind).into()
    }
}
pub(super) fn duration(start: &str, end: Option<&str>, now: u64) -> String {
    let parse = |s: &str| {
        s.parse::<jiff::Timestamp>()
            .ok()
            .map(|v| v.as_millisecond())
    };
    let Some(start) = parse(start) else {
        return String::new();
    };
    let Some(end) = end.map_or_else(|| i64::try_from(now).ok(), parse) else {
        return String::new();
    };
    if end < start {
        return String::new();
    }
    studio_usage::format_reply_time(end.abs_diff(start))
}
pub(super) fn local_time(at: &str, now: u64, zone: &str) -> String {
    let Ok(time) = at.parse::<jiff::Timestamp>() else {
        return String::new();
    };
    let now = jiff::Timestamp::from_millisecond(now as i64).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    let zone = jiff::tz::TimeZone::get(zone).unwrap_or(jiff::tz::TimeZone::UTC);
    let date = time.to_zoned(zone.clone());
    let pattern = if date.date() == now.to_zoned(zone).date() {
        "%H:%M"
    } else {
        "%b %-d, %H:%M"
    };
    date.strftime(pattern).to_string()
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn run_durations_use_live_or_recorded_clocks_and_skip_bad_snapshots() {
        let start = "1970-01-01T00:00:00Z";
        assert_eq!(duration(start, None, 4250), "4.3s");
        assert_eq!(
            duration(start, Some("1970-01-01T00:01:04Z"), 99_000),
            "1m 4s"
        );
        assert_eq!(duration(start, Some("1969-12-31T23:59:59Z"), 40), "");
        assert_eq!(duration(start, Some("not yet"), 4500), "");
        assert_eq!(duration("invalid", None, 4500), "");
    }
    #[test]
    fn schedule_and_time_labels_use_requested_clock() {
        assert_eq!(
            schedule(&json!({"interval":2,"every":"weeks","days":[5,1],"at":"10:10"})),
            "Every 2 weeks, Mon, Fri at 10:10"
        );
        assert_eq!(
            local_time("1970-01-01T03:00:00Z", 14_400_000, "America/Sao_Paulo"),
            "00:00"
        );
        assert_eq!(
            local_time("1970-01-01T03:00:00Z", 0, "America/Sao_Paulo"),
            "Jan 1, 00:00"
        );
        assert_eq!(local_time("invalid", 0, "UTC"), "");
    }
    #[test]
    fn every_catalog_type_has_a_description_and_never_shows_webhook_secret() {
        let catalog = Catalog::default();
        let index = WorkflowIndex::default();
        for spec in studio_workflow::node_catalog() {
            let mut node =
                studio_workflow::new_node(spec.kind, Default::default(), &Default::default())
                    .unwrap();
            assert!(!step(&node, &catalog, &index).starts_with("Unknown"));
            if node.kind == "start" {
                for (kind, _) in studio_workflow::TRIGGERS {
                    node.config["trigger"] = json!(kind);
                    node.config["webhook"]["secret"] = json!("dummy");
                    assert!(!step(&node, &catalog, &index).contains("dummy"));
                }
            }
        }
    }
}
