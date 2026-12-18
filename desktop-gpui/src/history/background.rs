//! Background command and Monitor listings. Only the provider's description
//! labels a run. Commands and arbitrary host fields do not enter this cache.
use super::field;
use serde_json::Value;
use std::collections::HashSet;
use studio_domain::Message;

#[derive(Default)]
pub(super) struct Snapshot {
    at: u64,
    runs: Vec<HostRun>,
    pub monitored: bool,
}
struct HostRun {
    id: String,
    run: String,
    monitor: bool,
    label: String,
    elapsed: u64,
}

#[derive(Debug, PartialEq)]
pub(super) struct Background<'a> {
    pub id: &'a str,
    pub monitor: bool,
    pub label: &'a str,
    pub elapsed: Option<u64>,
    pub live: bool,
}
impl Snapshot {
    pub fn read(value: &Value, at: u64) -> Option<(&str, Self)> {
        let chat = value["conversationId"]
            .as_str()
            .filter(|id| !id.is_empty())?;
        if value["kind"] != "snapshot" {
            return None;
        }
        let mut snapshot = Self {
            at,
            monitored: value["monitored"] == true,
            ..Default::default()
        };
        for entry in value["runs"].as_array()? {
            let monitor = match field(entry, "kind") {
                "monitor" => true,
                "command" => false,
                _ => return None,
            };
            snapshot.monitored |= monitor;
            snapshot.runs.push(HostRun {
                id: entry["id"].as_str().filter(|s| !s.is_empty())?.into(),
                run: entry["runId"].as_str().filter(|s| !s.is_empty())?.into(),
                monitor,
                label: entry["label"].as_str()?.into(),
                elapsed: entry["elapsedMs"].as_u64()?,
            });
        }
        Some((chat, snapshot))
    }
    pub fn rows<'a>(
        &'a self,
        message: &'a Message,
        earlier: &[&'a Message],
        latest: bool,
        carried: bool,
        now: u64,
    ) -> Vec<Background<'a>> {
        let mut rows = Vec::new();
        if carried {
            return rows;
        }
        let mut seen = HashSet::new();
        if message.running() {
            for tool in still_runs(message) {
                let row = launch(tool, tool["elapsedMs"].as_u64(), false);
                seen.insert(row.id);
                rows.push(row);
            }
        }
        let host =
            |rows: &mut Vec<Background<'a>>, seen: &mut HashSet<&'a str>, run: Option<&str>| {
                for r in &self.runs {
                    if run.is_some_and(|id| id != r.run) || !seen.insert(&r.id) {
                        continue;
                    }
                    rows.push(Background {
                        id: &r.id,
                        monitor: r.monitor,
                        label: &r.label,
                        elapsed: Some(r.elapsed.saturating_add(now.saturating_sub(self.at))),
                        live: true,
                    });
                }
            };
        if latest {
            if let Some(run) = &message.run_id {
                host(&mut rows, &mut seen, Some(run));
            }
            // The host may report runs started by the CLI itself between replies.
            host(&mut rows, &mut seen, None);
        }
        for parent in earlier {
            if let Some(run) = &parent.run_id {
                host(&mut rows, &mut seen, Some(run));
            }
            let began = parent
                .created_at
                .parse::<jiff::Timestamp>()
                .ok()
                .map(|t| t.as_millisecond());
            for tool in still_runs(parent) {
                if !seen.insert(field(tool, "id")) {
                    continue;
                }
                let elapsed = began.zip(tool["startMs"].as_u64()).map(|(start, offset)| {
                    let start = start as i128 + offset as i128;
                    (now as i128 - start).clamp(0, u64::MAX as i128) as u64
                });
                rows.push(launch(tool, elapsed, elapsed.is_some()));
            }
        }
        rows
    }
}

fn still_runs(m: &Message) -> impl Iterator<Item = &Value> {
    m.blocks
        .iter()
        .filter_map(|b| b.tool())
        .filter(|t| t["background"] == true && t["status"] == "running")
}
fn launch(call: &Value, elapsed: Option<u64>, live: bool) -> Background<'_> {
    let monitor = call["operation"] == "monitor";
    let label = call["detail"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(if monitor {
            "Monitor"
        } else {
            "Background command"
        });
    Background {
        id: field(call, "id"),
        monitor,
        label,
        elapsed,
        live,
    }
}

pub(super) fn elapsed(ms: u64) -> String {
    let seconds = ms / 1000;
    let minutes = seconds / 60;
    if minutes >= 60 {
        format!("{}h {}m", minutes / 60, minutes % 60)
    } else if minutes > 0 {
        format!("{minutes}m {}s", seconds % 60)
    } else {
        format!("{seconds}s")
    }
}
