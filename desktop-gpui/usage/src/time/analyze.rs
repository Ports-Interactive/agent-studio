use super::*;
use crate::{command_kind, tool_visual, tools::fact};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use std::{
    cmp::Reverse,
    collections::HashMap,
    sync::{Arc, LazyLock},
};
use studio_domain::{Block, Message, Properties, Role};

// Match the report's presentation threshold, including an unexplained
// subsecond remainder between two legacy clocks. The saved data stays intact.
const WORTH_A_ROW: u64 = 1_000;

fn ratio(ms: u64, total: u64) -> f64 {
    if total == 0 {
        0.
    } else {
        ms as f64 / total as f64
    }
}
#[derive(Default)]
struct Score([u64; TimeFamily::ALL.len()]);
impl Score {
    fn add(&mut self, family: TimeFamily, ms: u64) {
        let n = &mut self.0[family as usize];
        *n = n.saturating_add(ms);
    }
    fn remove(&mut self, other: &Self) {
        for (own, spent) in self.0.iter_mut().zip(other.0) {
            *own = own.saturating_sub(spent);
        }
    }
    fn makeup(&self) -> Makeup {
        let total = self.0.iter().copied().fold(0, u64::saturating_add);
        TimeFamily::ALL
            .into_iter()
            .zip(self.0)
            .filter(|(_, ms)| *ms > 0)
            .map(|(family, ms)| FamilyTime {
                family,
                ms,
                name: family.name().into(),
                share: ratio(ms, total),
            })
            .collect()
    }
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn note_label(text: &str) -> String {
    static LEADING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:#{1,6}|[-*+]|[0-9]+[.)])\s+").unwrap());
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    LEADING
        .replace(line, "")
        .replace("**", "")
        .replace("__", "")
        .replace('\x60', "")
        .trim()
        .into()
}
fn waits(name: &str) -> bool {
    matches!(
        name,
        "AskUserQuestion"
            | "studio_ask_user"
            | "mcp__agent_studio__studio_ask_user"
            | "EnterPlanMode"
            | "ExitPlanMode"
            | "Wait for background tasks"
            | "await_background_tasks"
            | "mcp__agent_studio__await_background_tasks"
            | "Wait for the computer"
            | "Wait for a workflow run"
    )
}

struct Timeline {
    slices: Vec<TimeSlice>,
    length: u64,
}
impl Timeline {
    fn read(ledger: &Value, total: u64) -> Self {
        let timeline = &ledger["timeline"];
        let kinds = list(&timeline["kinds"]);
        let mut slices = Vec::new();
        let mut passed = 0_u64;
        for pair in list(&timeline["runs"]).as_chunks::<2>().0 {
            let Some(ms) = pair[1].as_u64().filter(|n| *n > 0) else {
                continue;
            };
            let name = pair[0]
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| kinds.get(i))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let kind = TimeKind::parse(name);
            slices.push(TimeSlice {
                kind,
                family: kind.family(),
                start: passed,
                ms,
            });
            passed = passed.saturating_add(ms);
        }
        if !slices.is_empty() && total.saturating_sub(passed) >= WORTH_A_ROW {
            slices.push(TimeSlice {
                kind: TimeKind::Unrecorded,
                family: TimeFamily::Unknown,
                start: passed,
                ms: total - passed,
            });
        }
        Self {
            slices,
            length: passed.max(total),
        }
    }
    /// Notes partition the reply. Jump to the first overlapping run so a large
    /// chat does not have to re-scan its timeline for every step and note.
    fn count(&self, from: u64, to: u64, out: &mut Score) {
        let start = self
            .slices
            .partition_point(|s| s.start.saturating_add(s.ms) <= from);
        for s in self.slices[start..].iter().take_while(|s| s.start < to) {
            let end = s.start.saturating_add(s.ms).min(to);
            out.add(s.family, end.saturating_sub(from.max(s.start)));
        }
    }
    fn stretches<'a>(
        &self,
        marks: &'a Value,
    ) -> impl Iterator<Item = (&'a Value, u64, u64)> + use<'a> {
        let length = self.length;
        let list = list(marks);
        list.iter().enumerate().filter_map(move |(i, mark)| {
            let from = mark["at"].as_u64()?.min(length);
            let to = list
                .get(i + 1)
                .and_then(|m| m["at"].as_u64())
                .unwrap_or(length)
                .min(length);
            Some((mark, from, to))
        })
    }
    fn plans(&self, marks: &Value, reply: usize, output: &mut Vec<TimeStep>) -> Vec<TimeSpan> {
        let mut steps = IndexMap::<&str, (TimeStep, Score)>::new();
        let mut spans = Vec::new();
        let mut planned = 0u64;
        for (mark, from, to) in self.stretches(marks) {
            let Some(title) = mark["title"]
                .as_str()
                .filter(|s| !s.is_empty() && to > from)
            else {
                continue;
            };
            let ms = to - from;
            planned = planned.saturating_add(ms);
            spans.push(TimeSpan {
                title: title.into(),
                start: from,
                ms,
            });
            let (step, score) = steps.entry(title).or_insert_with(|| {
                (
                    TimeStep {
                        title: title.into(),
                        ms: 0,
                        share: 0.,
                        makeup: Vec::new(),
                        start: from,
                        stretches: 0,
                        reply,
                        rest: false,
                    },
                    Score::default(),
                )
            });
            step.ms = step.ms.saturating_add(ms);
            step.stretches += 1;
            self.count(from, to, score);
        }
        if !steps.is_empty() {
            let mut outside = Score::default();
            self.count(0, self.length, &mut outside);
            for (mut step, score) in steps.into_values() {
                step.makeup = score.makeup();
                output.push(step);
                outside.remove(&score);
            }
            if self.length.saturating_sub(planned) >= WORTH_A_ROW {
                output.push(TimeStep {
                    title: "Outside the plan".into(),
                    ms: self.length - planned,
                    share: 0.,
                    makeup: outside.makeup(),
                    start: 0,
                    stretches: 1,
                    reply,
                    rest: true,
                });
            }
        }
        spans
    }
    fn notes(
        &self,
        marks: &Value,
        labels: &HashMap<&str, String>,
        reply: usize,
        output: &mut Vec<TimeStep>,
    ) {
        let mut record = |title: &str, from: u64, to: u64, rest: bool| {
            let mut score = Score::default();
            self.count(from, to, &mut score);
            output.push(TimeStep {
                title: title.into(),
                ms: to - from,
                share: 0.,
                makeup: score.makeup(),
                start: from,
                stretches: 1,
                reply,
                rest,
            });
        };
        for (i, (mark, from, to)) in self.stretches(marks).enumerate() {
            if i == 0 && from >= WORTH_A_ROW {
                record("Before the first note", 0, from, true);
            }
            if to > from {
                let title = mark["id"]
                    .as_str()
                    .and_then(|id| labels.get(id))
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Note");
                record(title, from, to, false);
            }
        }
    }
}

#[derive(Default)]
struct ChildCalls {
    intervals: Vec<(u64, u64)>,
    loose: u64,
    failed: usize,
    count: usize,
}
impl ChildCalls {
    fn push(&mut self, start: Option<u64>, elapsed: u64, wrote: u64, failed: bool) {
        self.failed += usize::from(failed);
        self.count += 1;
        if let Some(start) = start {
            self.intervals
                .push((start.saturating_add(wrote), start.saturating_add(elapsed)));
        } else {
            self.loose = self.loose.saturating_add(elapsed - wrote);
        }
    }
    fn makeup(&mut self, duration: Option<u64>) -> Makeup {
        self.intervals.sort_unstable();
        let mut work = self.loose;
        let mut end = 0u64;
        for &(from, to) in &self.intervals {
            work = work.saturating_add(to.saturating_sub(from.max(end)));
            end = end.max(to);
        }
        let mut score = Score::default();
        score.add(TimeFamily::Work, work.min(duration.unwrap_or(u64::MAX)));
        if let Some(ms) = duration {
            score.add(TimeFamily::Model, ms.saturating_sub(work));
        }
        score.makeup()
    }
}
type Calls = IndexMap<String, TimedCall>;
fn group(calls: &mut Calls, key: &str, visual: &ToolVisual, ms: u64, failed: bool) {
    if let Some(item) = calls.get_mut(key) {
        item.ms = item.ms.saturating_add(ms);
        item.count += 1;
        item.failed += usize::from(failed);
    } else {
        calls.insert(
            key.into(),
            TimedCall {
                visual: visual.clone(),
                ms,
                count: 1,
                failed: usize::from(failed),
            },
        );
    }
}
#[derive(Default)]
struct Reader<'a> {
    folder: Option<&'a str>,
    report: TimeReport,
    spent: IndexMap<TimeKind, u64>,
    ran: Calls,
    written: Calls,
    commands: IndexMap<&'static str, CommandGroup>,
    label: String,
}
impl Reader<'_> {
    fn add(&mut self, kind: TimeKind, ms: u64, own: &mut Score) {
        own.add(kind.family(), ms);
        let n = self.spent.entry(kind).or_default();
        *n = n.saturating_add(ms);
    }
    fn tool<'a>(&mut self, tool: &'a Value, children: &mut HashMap<&'a str, ChildCalls>) {
        if tool["category"] == "hook" || tool["background"] == true || tool["status"] == "running" {
            return;
        }
        let Some(elapsed) = tool["elapsedMs"].as_u64() else {
            return;
        };
        let wrote = tool["writeMs"].as_u64().unwrap_or_default().min(elapsed);
        let failed = matches!(tool["status"].as_str(), Some("error" | "blocked"));
        let waited = waits(tool["name"].as_str().unwrap_or_default());
        if !waited && let Some(parent) = tool["parentId"].as_str().filter(|s| !s.is_empty()) {
            children.entry(parent).or_default().push(
                tool["startMs"].as_u64(),
                elapsed,
                wrote,
                failed,
            );
        }
        let mut visual = tool_visual(tool, self.folder);
        visual.detail = visual.detail.filter(|s| !s.is_empty());
        visual.hint = visual.hint.filter(|s| !s.is_empty());
        let command = tool["command"].as_str();
        let fallback;
        let key = if let Some(name) = command {
            name
        } else {
            fallback = format!(
                "{}\n{}",
                visual.title,
                visual.detail.as_deref().unwrap_or_default()
            );
            &fallback
        };
        if !waited {
            group(&mut self.ran, key, &visual, elapsed - wrote, failed);
        }
        if wrote > 0 {
            group(&mut self.written, key, &visual, wrote, failed);
        }
        if let Some(cmd) = command.filter(|s| !s.is_empty() && !waited) {
            let icon = command_kind(cmd);
            let item = self.commands.entry(icon).or_insert_with(|| CommandGroup {
                icon: icon.into(),
                name: command_group_name(icon).into(),
                ms: 0,
                count: 0,
            });
            item.ms = item.ms.saturating_add(elapsed - wrote);
            item.count += 1;
        }
    }
    fn blocks(&mut self, message: &Message, timeline: &Timeline, notes: &Value) -> Vec<TimeSpan> {
        let reply = self.report.replies;
        let mut labels = HashMap::new();
        let mut children = HashMap::new();
        let mut agents = Vec::new();
        for block in &message.blocks {
            if let Some(id) = block.progress_id() {
                if !id.is_empty() {
                    labels.insert(id, note_label(block.text()));
                }
                continue;
            }
            let Some(tool) = block.tool() else {
                continue;
            };
            if tool["name"] == "Release the computer"
                && let Some(value) = fact(tool, "Measurement").filter(|s| !s.is_empty())
            {
                self.report.measurements.push(TimedMeasurement {
                    reply,
                    clean: value == "Clean",
                    beside: fact(tool, "Ran beside")
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                });
            }
            if tool["category"] == "agent" {
                for agent in list(&tool["agents"]) {
                    if let Some(id) = agent["id"].as_str().filter(|s| !s.is_empty())
                        && agent["parentId"].as_str().unwrap_or_default().is_empty()
                    {
                        agents.push((id, agent));
                    }
                }
                continue;
            }
            self.tool(tool, &mut children);
        }
        timeline.notes(notes, &labels, reply, &mut self.report.notes);
        let mut spans = Vec::new();
        for (id, agent) in agents {
            let name = agent["name"].as_str().unwrap_or("Sub-agent");
            let ms = agent["elapsedMs"].as_u64();
            let start = agent["startMs"].as_u64();
            let calls = children.entry(id).or_default();
            self.report.agents.push(TimedAgent {
                name: name.into(),
                ms,
                start,
                reply,
                calls: calls.count,
                failed: calls.failed,
                makeup: calls.makeup(ms),
                task: agent["task"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
                status: agent["status"].as_str().unwrap_or("unknown").into(),
                background: agent["background"] == true,
            });
            if let (Some(ms), Some(start)) = (ms.filter(|v| *v > 0), start) {
                spans.push(TimeSpan {
                    title: name.into(),
                    start,
                    ms,
                });
            }
        }
        spans
    }
    fn message(&mut self, message: &Message) {
        if message.role == Role::User {
            self.label = message
                .blocks
                .iter()
                .filter_map(|b| match b.as_ref() {
                    Block::Markdown { text, .. } => Some(note_label(text)),
                    _ => None,
                })
                .find(|s| !s.is_empty())
                .unwrap_or_default();
            return;
        }
        if message.role != Role::Assistant || message.running() {
            return;
        }
        let duration = message.get("durationMs").as_u64();
        let ledger = message.get("timeSpent");
        let mut measured = 0u64;
        let mut own = Score::default();
        if let Some(spent) = ledger["spent"].as_object() {
            for (key, value) in spent {
                if let Some(ms) = value.as_u64().filter(|n| *n > 0) {
                    measured = measured.saturating_add(ms);
                    self.add(TimeKind::parse(key), ms, &mut own);
                }
            }
        }
        self.report.requests = self
            .report
            .requests
            .saturating_add(ledger["requests"].as_u64().unwrap_or_default());
        self.report.retries = self
            .report
            .retries
            .saturating_add(ledger["retries"].as_u64().unwrap_or_default());
        if duration.is_none() && measured == 0 {
            self.report.missing += 1;
            return;
        }
        self.report.replies += 1;
        let reply = self.report.replies;
        let rest = duration.unwrap_or(measured).saturating_sub(measured);
        let total = if rest >= WORTH_A_ROW {
            self.add(TimeKind::Unrecorded, rest, &mut own);
            measured + rest
        } else {
            measured
        };
        self.report.ms = self.report.ms.saturating_add(total);
        self.report.list.push(ReplyTime {
            id: message.id.clone(),
            ms: total,
            makeup: own.makeup(),
            label: if self.label.is_empty() {
                format!("Reply {reply}")
            } else {
                self.label.clone()
            },
        });

        let timeline = Timeline::read(ledger, total);
        let plans = timeline.plans(&ledger["steps"], reply, &mut self.report.steps);
        let agents = self.blocks(message, &timeline, &ledger["notes"]);
        if reply == 1 && !timeline.slices.is_empty() {
            self.report.timeline = Some(timeline.slices);
            self.report.step_spans = Some(plans);
            self.report.agent_spans = Some(agents);
        } else if reply == 2 {
            self.report.timeline = None;
            self.report.step_spans = None;
            self.report.agent_spans = None;
        }
    }

    fn finish(self) -> TimeReport {
        fn longest<T>(items: impl Iterator<Item = T>, milliseconds: fn(&T) -> u64) -> Vec<T> {
            let mut rows = items
                .filter(|i| milliseconds(i) >= WORTH_A_ROW)
                .collect::<Vec<_>>();
            rows.sort_by_key(|i| Reverse(milliseconds(i)));
            rows
        }
        let mut report = self.report;
        report.ran = longest(self.ran.into_values(), |c| c.ms);
        report.written = longest(self.written.into_values(), |c| c.ms);
        report.commands = longest(self.commands.into_values(), |g| g.ms);
        report.agents.sort_by_key(|a| Reverse(a.ms));
        for step in report.steps.iter_mut().chain(&mut report.notes) {
            step.share = ratio(step.ms, report.ms);
        }
        let mut families = Score::default();
        for (kind, ms) in self.spent {
            let family = kind.family();
            families.add(family, ms);
            report.parts.push(TimePart {
                kind,
                family,
                ms,
                name: kind.name().into(),
                share: ratio(ms, report.ms),
            });
        }
        report
            .parts
            .sort_by_key(|p| (p.kind == TimeKind::Unrecorded, Reverse(p.ms)));
        report.families = families.makeup();
        report
    }
}

pub fn time_report(messages: &[Arc<Message>], folder: Option<&str>) -> TimeReport {
    let mut reader = Reader {
        folder,
        ..Default::default()
    };
    for message in messages {
        reader.message(message);
    }
    reader.finish()
}
