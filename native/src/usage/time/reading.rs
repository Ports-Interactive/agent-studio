//! Reads where the time of a reply, or of a whole chat, went (`timeReport` in
//! src/lib/time-report.ts): the shares its computer measured while it ran, the same as a timeline,
//! what each step of the reply's plan and each stretch between its notes took and was made of, its
//! sub-agents, and from the calls the reply recorded, those that ran longest, the kinds of command
//! they were, and those the model took longest to write.
use super::{
    kinds::{Family, Kind, Makeup, Spent, makeup},
    report::{Agent, Call, Group, Measurement, Part, Reply, Report, Slice, Span, Step, Timeline},
};
use crate::{
    model::{self, ActivityStatus, Block, Category, Message, TimeSpent, Tool},
    work::{
        command,
        visual::{Mark, visual},
    },
};
use agent_studio_core::command_reads::Act;
use gpui_kit::SharedString;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// Shorter than this, a group of calls or a stretch is not worth a row.
const WORTH: f64 = 1000.;

/// Calls that wait for someone: their time is the user's or the background work's.
pub(super) const WAITS: [&str; 11] = [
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

/// A note's first line as a label, without the Markdown marks around it (`noteLabel`).
pub fn note_label(note: &str) -> String {
    let line = note.lines().map(str::trim).find(|line| !line.is_empty());
    let line = line.unwrap_or("");
    let marks = |mark: char| line.chars().take_while(|letter| *letter == mark).count();
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let mark = match line.chars().next() {
        Some('#') if marks('#') <= 6 => marks('#'),
        Some('-' | '*' | '+') => 1,
        Some(_) if digits > 0 && line[digits..].starts_with(['.', ')']) => digits + 1,
        _ => 0,
    };
    let rest = &line[mark..];
    let line = match mark > 0 && rest.starts_with(char::is_whitespace) {
        true => rest.trim_start(),
        false => line,
    };
    let plain = line.replace("**", "").replace("__", "").replace('`', "");
    plain.trim().to_owned()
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

/// Adds calls that did the same thing together, in the order they are first met.
#[derive(Default)]
struct Calls {
    places: HashMap<String, usize>,
    calls: Vec<Call>,
}

impl Calls {
    fn add(&mut self, key: &str, call: &Call, ms: f64) {
        match self.places.get(key) {
            Some(place) => {
                let same = &mut self.calls[*place];
                same.ms += ms;
                same.count += 1;
                same.failed += call.failed;
            }
            None => {
                self.places.insert(key.to_owned(), self.calls.len());
                self.calls.push(Call { ms, ..call.clone() });
            }
        }
    }
}

/// Adds a call to those of its kind.
fn add(groups: &mut Vec<Group>, mark: Mark, ms: f64) {
    match groups.iter_mut().find(|known| known.mark == mark) {
        Some(same) => {
            same.ms += ms;
            same.count += 1;
        }
        None => groups.push(Group { mark, ms, count: 1 }),
    }
}

/// The longest first, those not worth a row left out.
fn longest<T>(mut rows: Vec<T>, ms: impl Fn(&T) -> f64) -> Vec<T> {
    rows.retain(|row| ms(row) >= WORTH);
    rows.sort_by(|one, other| ms(other).total_cmp(&ms(one)));
    rows
}

/// What a report adds up while it reads.
#[derive(Default)]
struct Reading {
    report: Report,
    spent: Vec<(Kind, f64)>,
    ran: Calls,
    written: Calls,
    timeline: Option<Timeline>,
    open: Option<Open>,
}

/// A reply whose calls are being read.
struct Open {
    /// Which of the report's replies it is, counted from one.
    reply: usize,
    slices: Vec<Slice>,
    length: f64,
    steps: Vec<Span>,
    agents: Vec<model::Agent>,
    /// The calls of its sub-agents, by the one that made them.
    children: HashMap<SharedString, Vec<Child>>,
}

/// How many blocks of a reply are read before the time is looked at.
const AT_ONCE: usize = 64;

/// Reads a chat's messages a while at a time, since a chat of thousands of calls takes longer than a
/// frame may. The report is of one reply, or of the chat (`timeReport`), its paths within a folder. A
/// running reply is left out, as it is of the chat's total time.
#[derive(Default)]
pub struct Reader {
    reading: Reading,
    folder: Option<String>,
    /// The one reply it reads; all of them without.
    only: Option<SharedString>,
    /// What the user asked last, which names the reply that answers it.
    asked: String,
    /// Where it is: a message, and a block of its.
    at: (usize, usize),
}

impl Reader {
    pub fn new(folder: Option<&str>, only: Option<SharedString>) -> Self {
        Self {
            folder: folder.map(str::to_owned),
            only,
            ..Self::default()
        }
    }

    /// Reads on until `budget` is over. Answers whether that was all.
    pub fn read(&mut self, messages: &[Message], budget: Duration) -> bool {
        let began = Instant::now();
        while let Some(message) = messages.get(self.at.0) {
            if !self.step(message) {
                self.at = (self.at.0 + 1, 0);
            }
            if began.elapsed() >= budget {
                break;
            }
        }
        self.at.0 >= messages.len()
    }

    /// Reads some of a message. Answers whether there is more of it.
    fn step(&mut self, message: &Message) -> bool {
        if !message.is_reply() {
            let said = message.blocks.iter().filter_map(|block| match block {
                Block::Markdown { text } => Some(note_label(text)),
                _ => None,
            });
            let mut said = said.filter(|label| !label.is_empty());
            self.asked = said.next().unwrap_or_default();
            return false;
        }
        let other = self.only.as_ref().is_some_and(|only| *only != message.id);
        if other || message.is_running() {
            return false;
        }
        let from = self.at.1;
        if from == 0 && !self.reading.begin(message, &self.asked) {
            return false;
        }
        let to = (from + AT_ONCE).min(message.blocks.len());
        let blocks = &message.blocks[from..to];
        self.reading.blocks(blocks, self.folder.as_deref());
        self.at.1 = to;
        if to < message.blocks.len() {
            return true;
        }
        self.reading.end(message);
        false
    }

    pub fn done(self) -> Report {
        self.reading.done()
    }
}

/// The report of all of `messages` at once.
#[cfg(test)]
pub fn report(messages: &[Message], folder: Option<&str>) -> Report {
    let mut reader = Reader::new(folder, None);
    while !reader.read(messages, Duration::MAX) {}
    reader.done()
}

/// A stretch from one mark to the next, the last one's to the reply's end.
fn stretches<'a, T>(
    marks: &'a [T],
    at: impl Fn(&T) -> f64 + 'a,
    length: f64,
) -> impl Iterator<Item = (&'a T, f64, f64)> {
    marks.iter().enumerate().map(move |(place, mark)| {
        let next = marks.get(place + 1).map_or(length, &at);
        (mark, at(mark).min(length), next.min(length))
    })
}

/// A reply's calls whose sub-agent made them: when each ran, where that is known, and for how long.
struct Child {
    run: Result<(f64, f64), f64>,
    reads: bool,
    failed: bool,
}

impl Reading {
    fn count(&mut self, kind: Kind, ms: f64) {
        match self.spent.iter_mut().find(|(known, _)| *known == kind) {
            Some((_, spent)) => *spent += ms,
            None => self.spent.push((kind, ms)),
        }
    }

    /// Reads a reply's own time. Answers whether it recorded any, and its calls are to be read.
    fn begin(&mut self, message: &Message, asked: &str) -> bool {
        let known = |ms: f64| ms.is_finite() && ms >= 0.;
        let duration = message.duration_ms.filter(|ms| known(*ms));
        let ledger = message.time();
        let mut own = Spent::default();
        let mut measured = 0.;
        for (name, ms) in ledger.into_iter().flat_map(|ledger| &ledger.spent) {
            let (kind, ms) = (Kind::of(name), *ms as f64);
            if ms > 0. {
                measured += ms;
                own[kind.family() as usize] += ms;
                self.count(kind, ms);
            }
        }
        let said = |count: fn(&TimeSpent) -> Option<u64>| ledger.and_then(count).unwrap_or(0);
        self.report.requests += said(|ledger| ledger.requests);
        self.report.retries += said(|ledger| ledger.retries);
        if duration.is_none() && measured == 0. {
            self.report.missing += 1;
            return false;
        }
        self.report.replies += 1;
        let reply = self.report.replies;
        // A ledger cut off with its reply, or none at all, leaves time it does not explain.
        let rest = duration.unwrap_or(measured) - measured;
        let unexplained = if rest >= WORTH { rest } else { 0. };
        if unexplained > 0. {
            own[Family::Unknown as usize] += unexplained;
            self.count(Kind::Unrecorded, unexplained);
        }
        let total = measured + unexplained;
        self.report.ms += total;
        self.report.list.push(Reply {
            id: message.id.clone(),
            label: match asked {
                "" => format!("Reply {reply}").into(),
                asked => asked.to_owned().into(),
            },
            ms: total,
            makeup: makeup(&own),
        });

        let slices = slices(ledger, total);
        let passed = slices.last().map_or(0., |last| last.start + last.ms);
        let length = if slices.is_empty() {
            total
        } else {
            passed.max(total)
        };
        let steps = self.steps(ledger, &slices, length, reply);
        self.open = Some(Open {
            reply,
            slices,
            length,
            steps,
            agents: Vec::new(),
            children: HashMap::new(),
        });
        true
    }

    /// Ends the reply whose blocks were read.
    fn end(&mut self, message: &Message) {
        let Some(open) = self.open.take() else {
            return;
        };
        let ledger = message.time();
        let labels = note_labels(message);
        self.notes(ledger, &open.slices, open.length, open.reply, &labels);
        let agents = self.agents(open.agents, open.children, open.reply);
        self.timeline = (!open.slices.is_empty()).then_some(Timeline {
            slices: open.slices,
            steps: open.steps,
            agents,
        });
    }

    /// The steps of a reply's plan, and where they lie along it.
    fn steps(
        &mut self,
        ledger: Option<&TimeSpent>,
        slices: &[Slice],
        length: f64,
        reply: usize,
    ) -> Vec<Span> {
        let marks = ledger.and_then(|ledger| ledger.steps.as_deref());
        let mut steps: Vec<(Step, Spent)> = Vec::new();
        let mut spans = Vec::new();
        let mut planned = 0.;
        for (mark, from, to) in stretches(marks.unwrap_or_default(), |mark| mark.at as f64, length)
        {
            let title = mark.title.as_ref().filter(|title| !title.is_empty());
            let Some(title) = title.filter(|_| to > from) else {
                continue;
            };
            planned += to - from;
            spans.push(Span {
                title: title.clone(),
                start: from,
                ms: to - from,
            });
            let place = steps.iter().position(|(step, _)| step.title == *title);
            let place = place.unwrap_or_else(|| {
                let step = Step {
                    title: title.clone(),
                    ms: 0.,
                    share: 0.,
                    makeup: Makeup::new(),
                    start: from,
                    stretches: 0,
                    reply,
                    rest: false,
                };
                steps.push((step, Spent::default()));
                steps.len() - 1
            });
            let (step, made) = &mut steps[place];
            step.ms += to - from;
            step.stretches += 1;
            for (made, ms) in made.iter_mut().zip(between(slices, from, to)) {
                *made += ms;
            }
        }
        // What no step covered is the reply's time less the steps'.
        let mut outside = between(slices, 0., length);
        let any = !steps.is_empty();
        for (step, made) in steps {
            for (outside, ms) in outside.iter_mut().zip(made) {
                *outside -= ms;
            }
            self.report.steps.push(Step {
                makeup: makeup(&made),
                ..step
            });
        }
        if any && length - planned >= WORTH {
            self.report.steps.push(Step {
                title: "Outside the plan".into(),
                ms: length - planned,
                share: 0.,
                makeup: makeup(&outside),
                start: 0.,
                stretches: 1,
                reply,
                rest: true,
            });
        }
        spans
    }

    /// The stretches between a reply's notes, each named by its own words.
    fn notes(
        &mut self,
        ledger: Option<&TimeSpent>,
        slices: &[Slice],
        length: f64,
        reply: usize,
        labels: &HashMap<&str, String>,
    ) {
        let marks = ledger.and_then(|ledger| ledger.notes.as_deref());
        let marks = marks.unwrap_or_default();
        let mut stretch = |title: SharedString, from: f64, to: f64, rest: bool| {
            self.report.notes.push(Step {
                title,
                ms: to - from,
                share: 0.,
                makeup: makeup(&between(slices, from, to)),
                start: from,
                stretches: 1,
                reply,
                rest,
            });
        };
        if let Some(first) = marks.first().map(|mark| (mark.at as f64).min(length))
            && first >= WORTH
        {
            stretch("Before the first note".into(), 0., first, true);
        }
        for (mark, from, to) in stretches(marks, |mark| mark.at as f64, length) {
            if to > from {
                let label = labels
                    .get(mark.id.as_ref())
                    .filter(|label| !label.is_empty());
                let label = label.map_or("Note", |label| label);
                stretch(label.to_owned().into(), from, to, false);
            }
        }
    }

    /// Reads the calls among a reply's blocks: its sub-agents, and the calls each of those made.
    fn blocks(&mut self, blocks: &[Block], folder: Option<&str>) {
        let Some(mut open) = self.open.take() else {
            return;
        };
        let reply = open.reply;
        let tools = blocks.iter().filter_map(|block| match block {
            Block::Activity(activity) => activity.tool.as_ref(),
            _ => None,
        });
        for tool in tools {
            // A release says whether its measurement ran beside other heavy work.
            if tool.name == "Release the computer" {
                let fact = |label: &str| {
                    let mut facts = tool.facts.iter();
                    let fact = facts.find(|fact| fact.label == label)?;
                    Some(fact.value.clone()).filter(|value| !value.is_empty())
                };
                if let Some(verdict) = fact("Measurement") {
                    self.report.measurements.push(Measurement {
                        reply,
                        clean: verdict == "Clean",
                        beside: fact("Ran beside"),
                    });
                }
            }
            if tool.category == Category::Agent {
                let own = tool.agents.iter().filter(|agent| {
                    let parent = agent.parent_id.as_deref().unwrap_or("");
                    !agent.id.is_empty() && parent.is_empty()
                });
                open.agents.extend(own.cloned());
                continue;
            }
            if tool.category == Category::Hook || tool.background == Some(true) {
                continue;
            }
            if let Some(elapsed) = tool.elapsed_ms
                && tool.status != ActivityStatus::Running
            {
                let child = self.call(tool, elapsed as f64, folder);
                if let (Some(parent), Some(child)) = (&tool.parent_id, child) {
                    open.children.entry(parent.clone()).or_default().push(child);
                }
            }
        }
        self.open = Some(open);
    }

    /// Counts a call that ended. Answers when it ran, for the sub-agent that made it.
    fn call(&mut self, tool: &Tool, elapsed: f64, folder: Option<&str>) -> Option<Child> {
        let wrote = tool.write_ms.map_or(0., |ms| ms as f64).min(elapsed);
        // What it waited for the calls before it in its message, which ran meanwhile.
        let waited = tool.wait_ms.map_or(0., |ms| ms as f64).min(elapsed - wrote);
        let own = elapsed - wrote - waited;
        let failed = matches!(tool.status, ActivityStatus::Error | ActivityStatus::Blocked);
        let waits = WAITS.contains(&tool.name.as_ref());
        let shown = visual(tool, folder, false);
        let call = Call {
            mark: shown.mark,
            title: shown.title,
            code: shown.code,
            detail: shown.detail,
            hint: shown.hint,
            ms: 0.,
            count: 1,
            failed: usize::from(failed),
        };
        let named = || {
            let detail = call.detail.as_deref().unwrap_or("");
            format!("{}\n{detail}", call.title)
        };
        let key = tool.command.as_ref().map_or_else(named, |c| c.to_string());
        if !waits {
            self.ran.add(&key, &call, own);
        }
        if wrote > 0. {
            self.written.add(&key, &call, wrote);
        }
        if waits {
            return None;
        }
        let command = tool.command.as_deref().filter(|own| !own.is_empty());
        let act = tool.act();
        match (act, command) {
            (Some(act), _) => {
                let mark = match act {
                    Act::Read => Mark::Read,
                    Act::Search => Mark::Search,
                    Act::List => Mark::List,
                    Act::Git => Mark::Git,
                };
                add(&mut self.report.reading, mark, own);
            }
            (None, Some(command)) => add(&mut self.report.commands, command::kind(command), own),
            (None, None) => {}
        }
        Some(Child {
            run: match tool.start_ms {
                Some(start) => {
                    let start = start as f64;
                    Ok((start + wrote + waited, start + elapsed))
                }
                None => Err(own),
            },
            reads: act.is_some(),
            failed,
        })
    }

    /// The reply's sub-agents with what each one's time was made of, and where they lie along it.
    fn agents(
        &mut self,
        agents: Vec<model::Agent>,
        children: HashMap<SharedString, Vec<Child>>,
        reply: usize,
    ) -> Vec<Span> {
        let mut spans = Vec::new();
        for agent in agents {
            let calls = children.get(&agent.id);
            let calls = calls.map_or(&[][..], Vec::as_slice);
            let took = |counts: fn(&Child) -> bool| {
                let calls = || calls.iter().filter(|call| counts(call));
                let exact = calls().filter_map(|call| call.run.ok()).collect();
                let loose: f64 = calls().filter_map(|call| call.run.err()).sum();
                covered(exact) + loose
            };
            let ms = agent.elapsed_ms.map(|ms| ms as f64);
            let start = agent.start_ms.map(|start| start as f64);
            // What it read beside another call counts as that one's time.
            let all = took(|_| true).min(ms.unwrap_or(f64::INFINITY));
            let work = took(|call| !call.reads).min(all);
            let mut made = Spent::default();
            made[Family::Work as usize] = work;
            made[Family::Reading as usize] = all - work;
            made[Family::Model as usize] = ms.map_or(0., |ms| ms - all);
            if let (Some(ms), Some(start)) = (ms.filter(|ms| *ms > 0.), start) {
                spans.push(Span {
                    title: agent.name.clone(),
                    start,
                    ms,
                });
            }
            self.report.agents.push(Agent {
                name: agent.name.clone(),
                task: agent.task.clone(),
                ms,
                start,
                status: agent.status,
                background: agent.background == Some(true),
                calls: calls.len(),
                failed: calls.iter().filter(|call| call.failed).count(),
                makeup: makeup(&made),
                reply,
            });
        }
        spans
    }

    fn done(self) -> Report {
        let mut report = self.report;
        report.timeline = self.timeline.filter(|_| report.replies == 1);
        report.ran = longest(self.ran.calls, |call| call.ms);
        report.written = longest(self.written.calls, |call| call.ms);
        report.reading = longest(report.reading, |group| group.ms);
        report.commands = longest(report.commands, |group| group.ms);
        // Sub-agents by how long they ran, those whose time is unknown last.
        let ran = |agent: &Agent| agent.ms.unwrap_or(-1.);
        report
            .agents
            .sort_by(|one, other| ran(other).total_cmp(&ran(one)));
        let whole = report.ms;
        let share = |ms: f64| if whole != 0. { ms / whole } else { 0. };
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

/// A reply's time in order, which says what any stretch of it was made of.
fn slices(ledger: Option<&TimeSpent>, total: f64) -> Vec<Slice> {
    let timeline = ledger.and_then(|ledger| ledger.timeline.as_ref());
    let runs = timeline.map_or(&[][..], |timeline| timeline.runs.as_chunks::<2>().0);
    let mut slices: Vec<Slice> = Vec::with_capacity(runs.len() + 1);
    let mut passed = 0.;
    for [kind, ms] in runs {
        if *ms == 0 {
            continue;
        }
        let kinds = timeline.map(|timeline| &timeline.kinds);
        let kind = kinds.and_then(|kinds| kinds.get(*kind as usize));
        slices.push(Slice {
            kind: Kind::of(kind.map_or("", |kind| kind)),
            start: passed,
            ms: *ms as f64,
        });
        passed += *ms as f64;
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

/// The first words of each of a reply's progress comments, by its id.
fn note_labels(message: &Message) -> HashMap<&str, String> {
    let notes = message.blocks.iter().filter_map(|block| match block {
        Block::Activity(activity) => {
            let progress = activity.progress.as_ref()?;
            Some((progress.id.as_ref(), note_label(&activity.text)))
        }
        _ => None,
    });
    notes.collect()
}
