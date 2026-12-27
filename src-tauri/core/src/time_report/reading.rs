//! Reads where the time of a chat's replies went (`timeReport` in src/lib/time-report.ts): the shares
//! their computer measured while they ran, what each step of a reply's plan and each stretch between
//! its notes took and was made of, its sub-agents, and from the calls it recorded, those that ran
//! longest, the kinds of command they were, and those the model took longest to write.
use super::{
    apart::{tell_reading, Own},
    calls::{fact, looks_at, shown, Shown},
    kinds::{makeup, Family, Kind, Makeup, Spent},
};
use crate::{
    command_kind,
    command_reads::{self, Act},
    relay_sync::json::{get, list, text, truthy},
    workflows::js,
};
use serde_json::Value;
use std::collections::HashMap;

/// Shorter than this, a group of calls or a stretch is not worth a row.
const WORTH: f64 = 1000.;

/// Calls that wait for someone: their time is the user's or the background work's.
const WAITS: [&str; 11] = [
    "AskUserQuestion",
    "studio_ask_user",
    "mcp__agent_studio__studio_ask_user",
    "EnterPlanMode",
    "ExitPlanMode",
    "Wait for background tasks",
    "await_background_tasks",
    "mcp__agent_studio__await_background_tasks",
    "Wait for the computer",
    "Wait for a workflow run",
    "Wait for chats",
];

/// A kind's part of the time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Part {
    pub kind: Kind,
    pub ms: f64,
    pub share: f64,
}

/// Calls that did the same thing, together.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Call {
    pub shown: Shown,
    pub ms: f64,
    pub count: usize,
    pub failed: usize,
}

/// A step of a reply's plan, or the stretch a note of the model's began.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Step {
    pub title: String,
    pub ms: f64,
    pub share: f64,
    pub makeup: Makeup,
    /// Which of the report's replies it belongs to, counted from one.
    pub reply: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Agent {
    pub name: String,
    /// Unknown for one that still runs, or that ran before this was recorded.
    pub ms: Option<f64>,
    /// How it ended, in a word, for one that did not simply finish.
    pub outcome: &'static str,
    pub calls: usize,
    pub failed: usize,
    /// What it read, its other calls, and the rest, which is its model.
    pub makeup: Makeup,
}

/// Commands of a kind, or calls that looked at something alike.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Group<T> {
    pub kind: T,
    pub ms: f64,
    pub count: usize,
}

fn add<T: PartialEq>(groups: &mut Vec<Group<T>>, kind: T, ms: f64) {
    match groups.iter_mut().find(|known| known.kind == kind) {
        Some(same) => {
            same.ms += ms;
            same.count += 1;
        }
        None => groups.push(Group { kind, ms, count: 1 }),
    }
}

/// A reply the report covers, named by what was asked.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Reply {
    pub id: String,
    pub label: String,
    pub ms: f64,
    pub makeup: Makeup,
    pub running: bool,
}

/// A measurement a reply made with the computer reserved: whether it ran beside other heavy work, and
/// what that was.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Measurement {
    pub reply: usize,
    pub clean: bool,
    pub beside: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Report {
    /// The replies' recorded time, with how many replies it covers and how many recorded none.
    pub ms: f64,
    pub replies: usize,
    pub missing: usize,
    /// One of them still goes on.
    pub running: bool,
    /// By kind, largest first, kinds that took no time left out.
    pub parts: Vec<Part>,
    /// The same by family.
    pub families: Makeup,
    pub requests: f64,
    pub retries: f64,
    /// The plan's steps in the order they began, then what no step covered.
    pub steps: Vec<Step>,
    /// The stretches between the model's notes, in order.
    pub notes: Vec<Step>,
    pub agents: Vec<Agent>,
    /// Commands by what they did, longest first, but those that only looked.
    pub commands: Vec<Group<command_kind::Kind>>,
    /// What only looked, by what it looked at, longest first.
    pub reading: Vec<Group<Act>>,
    /// By the time the calls themselves ran, longest first.
    pub ran: Vec<Call>,
    /// By the time the model took to write them, longest first.
    pub written: Vec<Call>,
    /// Each reply the report covers, in order.
    pub list: Vec<Reply>,
    pub measurements: Vec<Measurement>,
}

fn number(value: Option<&Value>) -> Option<f64> {
    let number = value.and_then(Value::as_f64);
    number.filter(|number| number.is_finite() && *number >= 0.)
}

/// A note's first line as a label, without the Markdown marks around it (`noteLabel`).
fn note_label(note: &str) -> String {
    let line = js::first_line(note);
    let hashes = line.bytes().take_while(|byte| *byte == b'#').count();
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let mark = match line.bytes().next() {
        Some(b'#') if hashes <= 6 => hashes,
        Some(b'-' | b'*' | b'+') => 1,
        Some(_) if digits > 0 && line[digits..].starts_with(['.', ')']) => digits + 1,
        _ => 0,
    };
    let rest = &line[mark..];
    let line = match mark > 0 && rest.starts_with(js::space) {
        true => rest.trim_start_matches(js::space),
        false => line,
    };
    js::trim(&line.replace("**", "").replace("__", "").replace('`', "")).to_owned()
}

/// How much these stretches cover, each moment counted once where they overlap.
fn covered(mut stretches: Vec<(f64, f64)>) -> f64 {
    stretches.sort_by(|one, other| one.0.total_cmp(&other.0));
    let (mut total, mut end) = (0., f64::NEG_INFINITY);
    for (from, to) in stretches {
        if to > end {
            total += to - from.max(end);
            end = to;
        }
    }
    total
}

/// A stretch of a reply's timeline.
pub(super) struct Slice {
    pub kind: Kind,
    pub start: f64,
    pub ms: f64,
}

/// A reply's time in order, which says what any stretch of it was made of.
fn slices(ledger: &Value, total: f64) -> Vec<Slice> {
    let kinds = list(&ledger["timeline"], "kinds");
    let mut slices = Vec::new();
    let mut passed = 0.;
    for [kind, ms] in list(&ledger["timeline"], "runs").as_chunks::<2>().0 {
        let Some(ms) = number(Some(ms)).filter(|ms| *ms > 0.) else {
            continue;
        };
        let kind = kind.as_u64().and_then(|kind| kinds.get(kind as usize));
        slices.push(Slice {
            kind: Kind::of(kind.and_then(Value::as_str).unwrap_or_default()),
            start: passed,
            ms,
        });
        passed += ms;
    }
    if !slices.is_empty() && total - passed >= WORTH {
        slices.push(Slice {
            kind: Kind::Unrecorded,
            start: passed,
            ms: total - passed,
        });
    }
    slices
}

fn between(slices: &[Slice], from: f64, to: f64) -> Spent {
    let mut made = Spent::default();
    let first = slices.partition_point(|slice| slice.start + slice.ms <= from);
    for slice in slices[first..].iter().take_while(|slice| slice.start < to) {
        let overlap = to.min(slice.start + slice.ms) - from.max(slice.start);
        if overlap > 0. {
            made[slice.kind.family() as usize] += overlap;
        }
    }
    made
}

/// Each mark of a ledger with the stretch it holds: until the next one, the last until the reply's
/// end.
fn stretches<'a>(ledger: &'a Value, marks: &str, length: f64) -> Vec<(&'a Value, f64, f64)> {
    let marks = list(ledger, marks);
    let at = |mark: &Value| number(mark.get("at")).unwrap_or(0.).min(length);
    let ends = marks.iter().skip(1).map(at).chain([length]);
    marks
        .iter()
        .zip(ends)
        .map(|(mark, end)| (mark, at(mark), end))
        .collect()
}

/// Adds calls that did the same thing together, in the order they are first met.
#[derive(Default)]
struct Calls {
    places: HashMap<String, usize>,
    calls: Vec<Call>,
}

impl Calls {
    fn add(&mut self, key: &str, shown: &Shown, ms: f64, failed: bool) {
        match self.places.get(key) {
            Some(place) => {
                let same = &mut self.calls[*place];
                same.ms += ms;
                same.count += 1;
                same.failed += usize::from(failed);
            }
            None => {
                self.places.insert(key.to_owned(), self.calls.len());
                self.calls.push(Call {
                    shown: shown.clone(),
                    ms,
                    count: 1,
                    failed: usize::from(failed),
                });
            }
        }
    }
}

/// The longest first, those not worth a row left out.
fn longest<T>(mut rows: Vec<T>, ms: impl Fn(&T) -> f64) -> Vec<T> {
    rows.retain(|row| ms(row) >= WORTH);
    rows.sort_by(|one, other| ms(other).total_cmp(&ms(one)));
    rows
}

/// A call one of a reply's sub-agents made: when it ran, where that is known, and for how long.
struct Child {
    run: Result<(f64, f64), f64>,
    reads: bool,
    failed: bool,
}

/// Reads a chat's messages one after another into the report of them.
#[derive(Default)]
pub(super) struct Reader {
    folder: Option<String>,
    /// Whether a reply that still runs counts, as it stands. The windows leave it out.
    running: bool,
    /// What the user asked last, which names the reply that answers it.
    asked: String,
    report: Report,
    spent: Vec<(Kind, f64)>,
    ran: Calls,
    written: Calls,
}

/// What the blocks of a reply hold: the first words of each of its notes, by their ids, and the calls
/// of its own.
#[derive(Default)]
struct Held<'a> {
    labels: HashMap<&'a str, String>,
    own: Vec<Own>,
}

impl Reader {
    /// A reader of a chat that works in `folder`, whose paths show within it.
    pub fn new(folder: Option<&str>, running: bool) -> Self {
        Self {
            folder: folder
                .filter(|folder| !folder.is_empty())
                .map(str::to_owned),
            running,
            ..Self::default()
        }
    }

    /// Reads the chat's next message.
    pub fn read(&mut self, message: &Value) {
        if text(message, "role") == Some("user") {
            let blocks = list(message, "blocks").iter();
            let mut said = blocks
                .filter(|block| text(block, "type") == Some("markdown"))
                .map(|block| note_label(text(block, "text").unwrap_or_default()))
                .filter(|label| !label.is_empty());
            self.asked = said.next().unwrap_or_default();
            return;
        }
        let running = text(message, "status") == Some("running");
        if text(message, "role") != Some("assistant") || (running && !self.running) {
            return;
        }
        self.reply(message, running);
    }

    fn reply(&mut self, message: &Value, running: bool) {
        let duration = number(message.get("durationMs"));
        let ledger = &message["timeSpent"];
        let named = ledger["spent"].as_object().into_iter().flatten();
        let mut spent: Vec<(Kind, f64)> = named
            .filter_map(|(name, ms)| Some((Kind::of(name), number(Some(ms))?)))
            .filter(|(_, ms)| *ms > 0.)
            .collect();
        let measured: f64 = spent.iter().map(|(_, ms)| ms).sum();
        self.report.requests += number(ledger.get("requests")).unwrap_or(0.);
        self.report.retries += number(ledger.get("retries")).unwrap_or(0.);
        if duration.is_none() && measured == 0. {
            self.report.missing += 1;
            return;
        }
        self.report.replies += 1;
        self.report.running |= running;
        let reply = self.report.replies;
        // A ledger cut off with its reply, or none at all, leaves time it does not explain.
        let rest = duration.unwrap_or(measured) - measured;
        let unexplained = if rest >= WORTH { rest } else { 0. };
        if unexplained > 0. {
            spent.push((Kind::Unrecorded, unexplained));
        }
        let total = measured + unexplained;
        self.report.ms += total;
        let mut slices = slices(ledger, total);
        let held = self.calls(list(message, "blocks"), reply);
        if number(ledger.get("version")).is_some_and(|version| version < 2.) {
            tell_reading(&mut spent, &mut slices, &held.own);
        }
        let mut own = Spent::default();
        for (kind, ms) in spent {
            own[kind.family() as usize] += ms;
            match self.spent.iter_mut().find(|(known, _)| *known == kind) {
                Some((_, spent)) => *spent += ms,
                None => self.spent.push((kind, ms)),
            }
        }
        self.report.list.push(Reply {
            id: text(message, "id").unwrap_or_default().to_owned(),
            label: match self.asked.as_str() {
                "" => format!("Reply {reply}"),
                asked => asked.to_owned(),
            },
            ms: total,
            makeup: makeup(&own),
            running,
        });

        let passed = slices.last().map_or(0., |last| last.start + last.ms);
        let length = passed.max(total);
        self.steps(ledger, &slices, length, reply);
        self.notes(ledger, &slices, length, reply, &held.labels);
    }

    /// What each step of a reply's plan took, and what none covered.
    fn steps(&mut self, ledger: &Value, slices: &[Slice], length: f64, reply: usize) {
        let mut steps: Vec<(&str, f64, Spent)> = Vec::new();
        let mut planned = 0.;
        for (mark, from, to) in stretches(ledger, "steps", length) {
            let title = text(mark, "title").filter(|title| !title.is_empty());
            let Some(title) = title.filter(|_| to > from) else {
                continue;
            };
            planned += to - from;
            let known = steps.iter().position(|(known, ..)| *known == title);
            let known = known.unwrap_or_else(|| {
                steps.push((title, 0., Spent::default()));
                steps.len() - 1
            });
            let (_, ms, made) = &mut steps[known];
            *ms += to - from;
            for (made, ms) in made.iter_mut().zip(between(slices, from, to)) {
                *made += ms;
            }
        }
        // What no step covered is the reply's time less the steps'.
        let mut outside = between(slices, 0., length);
        let mut rows = Vec::new();
        for (title, ms, made) in steps {
            for (outside, ms) in outside.iter_mut().zip(made) {
                *outside -= ms;
            }
            rows.push((title, ms, made));
        }
        if !rows.is_empty() && length - planned >= WORTH {
            rows.push(("Outside the plan", length - planned, outside));
        }
        let rows = rows.into_iter().map(|(title, ms, made)| Step {
            title: title.to_owned(),
            ms,
            share: 0.,
            makeup: makeup(&made),
            reply,
        });
        self.report.steps.extend(rows);
    }

    /// The stretches between a reply's notes, each named by its own words.
    fn notes(
        &mut self,
        ledger: &Value,
        slices: &[Slice],
        length: f64,
        reply: usize,
        labels: &HashMap<&str, String>,
    ) {
        let mut stretch = |title: &str, from: f64, to: f64| {
            self.report.notes.push(Step {
                title: title.to_owned(),
                ms: to - from,
                share: 0.,
                makeup: makeup(&between(slices, from, to)),
                reply,
            });
        };
        let notes = stretches(ledger, "notes", length);
        if let Some((_, first, _)) = notes.first().filter(|(_, first, _)| *first >= WORTH) {
            stretch("Before the first note", 0., *first);
        }
        for (mark, from, to) in notes {
            if to > from {
                let label = text(mark, "id").and_then(|id| labels.get(id));
                let label = label.filter(|label| !label.is_empty());
                stretch(label.map_or("Note", String::as_str), from, to);
            }
        }
    }

    /// Reads what a reply recorded: its calls, its sub-agents with the calls each of those made, and
    /// its notes.
    fn calls<'a>(&mut self, blocks: &'a [Value], reply: usize) -> Held<'a> {
        let mut held = Held::default();
        let mut children: HashMap<&str, Vec<Child>> = HashMap::new();
        let mut agents = Vec::new();
        for block in blocks {
            if let Some(progress) = block.get("progress").filter(|note| note.is_object()) {
                if let Some(id) = text(progress, "id").filter(|id| !id.is_empty()) {
                    let said = text(block, "text").unwrap_or_default();
                    held.labels.insert(id, note_label(said));
                }
                continue;
            }
            let Some(tool) = block.get("tool").filter(|tool| tool.is_object()) else {
                continue;
            };
            // A release says whether its measurement ran beside other heavy work.
            if text(tool, "name") == Some("Release the computer") {
                let told = |label| fact(tool, label).filter(|value| !value.is_empty());
                if let Some(verdict) = told("Measurement") {
                    self.report.measurements.push(Measurement {
                        reply,
                        clean: verdict == "Clean",
                        beside: told("Ran beside").map(str::to_owned),
                    });
                }
            }
            match text(tool, "category") {
                Some("agent") => {
                    let given =
                        |agent: &&Value, field| text(agent, field).is_some_and(|id| !id.is_empty());
                    let own = list(tool, "agents").iter();
                    agents
                        .extend(own.filter(|agent| given(agent, "id") && !given(agent, "parentId")))
                }
                Some("hook") => {}
                _ if truthy(tool.get("background")) => {}
                _ => {
                    let Some(call) = self.call(tool) else {
                        continue;
                    };
                    match text(tool, "parentId").filter(|id| !id.is_empty()) {
                        Some(parent) => children.entry(parent).or_default().push(call),
                        None => held.own.push(Own {
                            command: truthy(tool.get("commandRun")),
                            reads: call.reads,
                            run: call.run,
                        }),
                    }
                }
            }
        }
        for agent in agents {
            let calls = text(agent, "id").and_then(|id| children.get(id));
            self.agent(agent, calls.map_or(&[], Vec::as_slice));
        }
        held
    }

    /// Counts a call that ended. Answers when it ran, but for one that waited for someone.
    fn call(&mut self, tool: &Value) -> Option<Child> {
        let elapsed = number(tool.get("elapsedMs"))?;
        if text(tool, "status") == Some("running") {
            return None;
        }
        let wrote = number(tool.get("writeMs")).unwrap_or(0.).min(elapsed);
        // What it waited for the calls before it in its message, which ran meanwhile.
        let waited = number(tool.get("waitMs")).unwrap_or(0.);
        let waited = waited.min(elapsed - wrote);
        let own = elapsed - wrote - waited;
        let failed = matches!(text(tool, "status"), Some("error" | "blocked"));
        let waits = WAITS.contains(&text(tool, "name").unwrap_or_default());
        let looks = looks_at(tool);
        let shown = shown(tool, looks.as_ref(), self.folder.as_deref());
        let command = get(tool, "command").and_then(Value::as_str);
        let named = || format!("{}\n{}", shown.title, shown.detail.as_deref().unwrap_or(""));
        let key = command.map_or_else(named, str::to_owned);
        if !waits {
            self.ran.add(&key, &shown, own, failed);
        }
        if wrote > 0. {
            self.written.add(&key, &shown, wrote, failed);
        }
        if waits {
            return None;
        }
        // What it looked at, by its command or by what its tool does.
        let command = command.filter(|command| !command.is_empty());
        let act = match command {
            Some(_) => looks.as_ref().map(command_reads::Reads::act),
            None => match text(tool, "operation") {
                Some("read" | "viewImage") => Some(Act::Read),
                Some("glob" | "grep") => Some(Act::Search),
                _ => None,
            },
        };
        match (act, command) {
            (Some(act), _) => add(&mut self.report.reading, act, own),
            (None, Some(command)) => {
                add(&mut self.report.commands, command_kind::kind(command), own)
            }
            (None, None) => {}
        }
        Some(Child {
            run: match number(tool.get("startMs")) {
                Some(start) => Ok((start + wrote + waited, start + elapsed)),
                None => Err(own),
            },
            reads: act.is_some(),
            failed,
        })
    }

    /// A sub-agent with what its time was made of.
    fn agent(&mut self, agent: &Value, calls: &[Child]) {
        let ms = number(agent.get("elapsedMs"));
        let took = |counts: fn(&Child) -> bool| {
            let calls = || calls.iter().filter(|call| counts(call));
            let exact = calls().filter_map(|call| call.run.ok()).collect();
            let loose: f64 = calls().filter_map(|call| call.run.err()).sum();
            covered(exact) + loose
        };
        // What it read beside another call counts as that one's time.
        let all = took(|_| true).min(ms.unwrap_or(f64::INFINITY));
        let work = took(|call| !call.reads).min(all);
        let mut made = Spent::default();
        made[Family::Work as usize] = work;
        made[Family::Reading as usize] = all - work;
        made[Family::Model as usize] = ms.map_or(0., |ms| ms - all);
        self.report.agents.push(Agent {
            name: text(agent, "name").unwrap_or("Sub-agent").to_owned(),
            ms,
            outcome: match text(agent, "status").unwrap_or("unknown") {
                "running" if agent["background"] == true => "In background",
                "running" => "Running",
                "error" => "Failed",
                "blocked" => "Blocked",
                "cancelled" => "Stopped",
                "unknown" => "Unconfirmed",
                _ => "",
            },
            calls: calls.len(),
            failed: calls.iter().filter(|call| call.failed).count(),
            makeup: makeup(&made),
        });
    }

    pub fn done(self) -> Report {
        let mut report = self.report;
        report.ran = longest(self.ran.calls, |call| call.ms);
        report.written = longest(self.written.calls, |call| call.ms);
        report.commands = longest(report.commands, |group| group.ms);
        report.reading = longest(report.reading, |group| group.ms);
        // Sub-agents by how long they ran, those whose time is unknown last.
        let ran = |agent: &Agent| agent.ms.unwrap_or(-1.);
        let agents = &mut report.agents;
        agents.sort_by(|one, other| ran(other).total_cmp(&ran(one)));
        let whole = report.ms;
        let share = |ms: f64| if whole > 0. { ms / whole } else { 0. };
        for step in report.steps.iter_mut().chain(&mut report.notes) {
            step.share = share(step.ms);
        }
        let parts = self.spent.into_iter().map(|(kind, ms)| Part {
            kind,
            ms,
            share: share(ms),
        });
        report.parts = parts.collect();
        report.parts.sort_by(|one, other| {
            // What was not recorded says the least, whatever its size.
            let last = |part: &Part| part.kind == Kind::Unrecorded;
            let recorded = last(one).cmp(&last(other));
            recorded.then(other.ms.total_cmp(&one.ms))
        });
        let mut families = Spent::default();
        for part in &report.parts {
            families[part.kind.family() as usize] += part.ms;
        }
        report.families = makeup(&families);
        report
    }
}
