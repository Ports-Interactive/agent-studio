//! One entry of a reply's work, on the line that hangs from its model's print: what the agent said, a
//! thought, or a step with what came of it.
use super::{
    came, inside,
    items::{Item, Sort, What, summed, words},
    saw,
    step::{self, Told, flips, looked, opened, sign},
    tree::{Around, Leaf, around, leaf},
};
use crate::{
    chat::{Piece, answer::artifacts},
    kit::{El, el, icon, many, nums, time, tokens},
    look::{
        HasLook,
        arranged::{Thoughts, Work},
    },
    model::{Block, Compaction, Message, Tool},
    text::{Artifacts, Said, markdown},
    ui::made_of,
    work::{
        self, compaction,
        lane::Lane,
        looks,
        outcome::{self, Outcome},
        tally::Kind,
        timeline::tool_at,
    },
};
use agent_studio_core::{
    command_reads::{Act, summary},
    restart::NOTICE,
};
use gpui_kit::{App, SharedString, Window};
use std::{collections::HashSet, rc::Rc};

/// How an entry is shown.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq)]
pub struct Shows {
    /// Among others on a line, or by itself below the work.
    pub free: bool,
    /// It is what the agent does now.
    pub going: bool,
}

/// The entry `item` of a reply.
pub fn entry(lane: &Rc<Lane>, item: &Item, shows: Shows, cx: &App) -> Leaf {
    let message = lane.message(cx);
    let calls = match &item.what {
        What::Looks(calls) | What::Step(calls) | What::Group(calls) => &calls[..],
        _ => &[],
    };
    let calls = calls.iter().filter_map(|at| tool_at(message?, *at));
    let calls = calls.map(|tool| tool.id.as_ref());
    let generation = work::generation_of(&lane.of.message, calls, cx);
    let status = message.map(|message| message.status as u8);
    let version = made_of((item.stamp, shows, generation, status, &lane.name));
    let sign: fn() -> El = match (&item.what, shows.free) {
        (What::Said(_), false) => || el("section.en.says-en"),
        (What::Said(_), true) => || el("section.en.says-en.free"),
        (What::Note(_) | What::Compaction(_), _) => || el("section.en.card-en"),
        _ => || el("section.en"),
    };
    let (own, what) = (lane.clone(), item.what.clone());
    let (of, held) = (lane.clone(), item.what.clone());
    let says = matches!(item.what, What::Said(_));
    leaf(
        lane.key(&item.key),
        version,
        sign,
        move |section, window, cx| draw(&own, &what, shows, section, window, cx),
    )
    .told_whole()
    .told_of_work()
    .words(says)
    .begins(says.then(|| item.key.clone()))
    .goes_on(prints_on(lane, &item.what, cx))
    .says(move |cx| said(&of, &held, cx))
}

/// Whether `what` is an open command the agent waits for, which shows what that prints.
fn prints_on(lane: &Lane, what: &What, cx: &App) -> bool {
    let (What::Step(calls), Some(message)) = (what, lane.message(cx)) else {
        return false;
    };
    let call = |at: Option<&usize>| lane.call(message, *at?);
    let (Some(first), Some(last)) = (call(calls.first()), call(calls.last())) else {
        return false;
    };
    let runs = lane.outcome(message, &last, cx) == Outcome::Running
        && !outcome::waits(&last, message.status);
    last.command.is_some() && runs && lane.is_open(&opened(&first), cx)
}

/// Something of another part of the window as an entry, such as a question or a page it made.
pub fn card(piece: Piece, free: bool) -> Leaf {
    let sign: fn() -> El = match free {
        true => || el("section.en.card-en.free").child(el("span")),
        false => || el("section.en.card-en").child(el("span")),
    };
    Leaf::holding(piece, sign, |section, card| {
        section.child(el("div").put(card))
    })
}

/// As `card`, for a card of the story's own.
pub fn placed(leaf: Leaf, free: bool) -> Around {
    let section = around(move || match free {
        true => el("section.en.card-en.free").child(el("span")),
        false => el("section.en.card-en").child(el("span")),
    });
    section.child(around(|| el("div")).child(leaf))
}

fn draw(
    lane: &Rc<Lane>,
    what: &What,
    shows: Shows,
    section: El,
    window: &mut Window,
    cx: &mut App,
) -> El {
    match what {
        What::Said(at) => {
            let text = said_text(lane, *at, cx);
            let words = markdown(lane.key(format_args!("said/{at}")), text);
            let words = words.artifacts(artifacts(&lane.of, cx));
            let words = words.on_failure(work::failing);
            section.child(el("span")).child(el("div.prose").put(words))
        }
        What::Thought(at) => thought(lane, *at, shows, section, cx),
        What::Note(at) => {
            let text = lane.message(cx).map(|message| {
                let block = message.blocks.get(*at);
                block.map(work::timeline::note).unwrap_or_default()
            });
            let restarts = text.as_deref() == Some(NOTICE);
            let mark = if restarts { "rotate-cw" } else { "info" };
            let line = el("p.aside").child(icon(mark, 14.));
            section
                .child(el("span"))
                .child(el("div").child(line.child(text.unwrap_or_default())))
        }
        What::Compaction(at) => {
            let found = lane.message(cx).and_then(|message| {
                let compaction = message.compactions.get(*at)?.clone();
                Some((compaction, message.is_running()))
            });
            let own = found.map(|(compaction, runs)| compacted(&compaction, runs));
            section.child(el("span")).child(el("div").children(own))
        }
        What::Looks(calls) if calls.len() > 1 => files(lane, calls, section, window, cx),
        What::Looks(calls) | What::Step(calls) => steps(lane, calls, section, window, cx),
        What::Group(calls) => group(lane, calls, section, window, cx),
        // What it shows has entries of its own (`stretch::entries`).
        What::Sent(_) => section,
    }
}

/// What the agent said at the block `at`.
fn said_text(lane: &Lane, at: usize, cx: &App) -> SharedString {
    let message = lane.message(cx);
    message
        .map(|message| words(message, at))
        .unwrap_or_default()
}

/// What a thought is open under, by its block.
fn thought_name(at: usize) -> SharedString {
    format!("thought:{at}").into()
}

/// The text of a thought, in `own`.
fn thinks(lane: &Lane, at: usize, own: El, cx: &App) -> El {
    let text = lane.message(cx).map(|message| words(message, at));
    let id = lane.key(format_args!("thought/{at}"));
    let words = markdown(id, text.unwrap_or_default()).reasoning();
    own.put(words.on_failure(work::failing))
}

fn thought(lane: &Rc<Lane>, at: usize, shows: Shows, section: El, cx: &App) -> El {
    let words = thinks(lane, at, el("div.thought"), cx);
    let section = section.child(sign("brain", true, shows.going, false));
    if cx.own().chat.thoughts != Thoughts::Grouped {
        return section.child(words);
    }
    let name = thought_name(at);
    let open = lane.is_open(&name, cx);
    let verb = if shows.going { "Thinking" } else { "Thought" };
    let head = el("button.st-head")
        .key(lane.key(&name))
        .expanded(open)
        .child(el("span.st-what").child(el("span").child(verb)))
        .child(el("span.st-meta"))
        .press(flips(lane, &name));
    section.child(el("div").child(head).children(open.then_some(words)))
}

/// Where the context was compacted, or how far that is.
pub fn compacted(own: &Compaction, runs: bool) -> El {
    if runs && compaction::is_running(own) {
        let before = own
            .pre_tokens
            .map(|before| el("small").child(format!("{} of context", tokens(before as f64))));
        return el("div.hold.compacting").child(el("i.light.work")).child(
            el("span")
                .child(el("b").child("Compacting"))
                .children(before),
        );
    }
    let sizes = match (own.pre_tokens, own.post_tokens) {
        (Some(before), Some(after)) => {
            format!(", {} to {}", tokens(before as f64), tokens(after as f64))
        }
        (Some(before), None) => format!(" from {}", tokens(before as f64)),
        _ => String::new(),
    };
    let how = if compaction::is_running(own) {
        "Compaction interrupted"
    } else {
        "Compacted"
    };
    el("p.aside")
        .child(icon("fold-vertical", 14.))
        .child(format!("{how}{sizes}"))
}

/// Files read one after another.
fn files(
    lane: &Rc<Lane>,
    calls: &Rc<[usize]>,
    section: El,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let told: Vec<Told> = {
        let Some(message) = lane.message(cx) else {
            return section;
        };
        let told = calls
            .iter()
            .filter_map(|at| Told::of(lane, message, *at, cx));
        told.collect()
    };
    let Some(first) = told.first() else {
        return section;
    };
    let runs = told.iter().any(Told::runs);
    let name = SharedString::from(format!("looks:{}", first.tool.id));
    let open = lane.is_open(&name, cx);
    let folder = lane.folder(cx);
    let folder = folder.as_deref();
    // A picture says below which file it is.
    let unseen = told.iter().filter(|own| saw::count(&own.tool) == 0);
    let unseen = looks::all(unseen.filter_map(|own| own.reads.as_ref()), folder);
    let names = summary(&unseen, folder);
    let took: u64 = told.iter().filter_map(|own| own.tool.own_elapsed()).sum();
    let took = took as f64 / 1000.;
    let images = told.iter().all(|own| Kind::of(&own.tool) == Kind::Image);
    let (now, done, count) = match images {
        true => ("Viewing", "Viewed", many(told.len(), "image", "images")),
        false => {
            let reads = told.iter().filter_map(|own| own.reads.as_ref());
            let files = looks::count(reads, Act::Read, folder);
            ("Reading", "Read", many(files, "file", "files"))
        }
    };
    let verb = if runs { now } else { done };
    let what = el("span.st-what")
        .child(el("span").child(format!("{verb} {count}")))
        .children(names.filter(|_| !open).map(|names| looked(&names)));
    let head = el("button.st-head")
        .key(lane.key(&name))
        .expanded(open)
        .child(what)
        .child(el("span.st-meta").children((took >= 1.).then(|| el("time").child(time(took)))))
        .press(flips(lane, &name));
    let bad = told.iter().any(|own| own.is_bad());
    let tools: Vec<&Tool> = told.iter().map(|own| &own.tool).collect();
    let pictures = saw::beneath(lane, &tools, open, &name, cx);
    let mut rows: Vec<El> = Vec::new();
    for own in told.iter().filter(|_| open) {
        let name = opened(&own.tool);
        let is_open = lane.is_open(&name, cx);
        let row = el("button")
            .key(lane.key(&name))
            .expanded(is_open)
            .child(icon(own.icon(), 13.))
            .child(own.path())
            .children(own.failed())
            .children(own.brought(None).map(|text| el("small").child(text)))
            .press(flips(lane, &name));
        let holds = match is_open {
            true => inside::inside(lane, own, window, cx),
            false => Vec::new(),
        };
        rows.push(el("li").child(row).children(holds));
    }
    section
        .child(sign(
            if images { "images" } else { "files" },
            false,
            runs,
            bad,
        ))
        .child(
            el("div")
                .child(head)
                .children(pictures)
                .children((!rows.is_empty()).then(|| el("ul.looked").children(rows))),
        )
}

/// A step, or the changes of one file one after another.
fn steps(
    lane: &Rc<Lane>,
    calls: &Rc<[usize]>,
    section: El,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let Some(told) = lane.message(cx).map(|message| {
        let told = calls
            .iter()
            .filter_map(|at| Told::of(lane, message, *at, cx));
        told.collect::<Vec<_>>()
    }) else {
        return section;
    };
    let Some(first) = told.first() else {
        return section;
    };
    let name = opened(&first.tool);
    // The lines a change is about are all there is of most.
    let tells_all = |own: &Told| own.sort == Sort::Edit && own.outcome == Outcome::Complete;
    let mut each = told.iter();
    let opens = each
        .any(|own| came::folds(lane, own, cx) || !tells_all(own) && inside::holds(lane, own, cx));
    let open = opens && lane.is_open(&name, cx);
    let runs = told.iter().any(Told::runs);
    let bad = told.iter().any(|own| own.is_bad());
    // Those who work for it are listed themselves.
    let (last, all) = (
        told.last().unwrap_or(first),
        told.iter().map(|own| &own.tool),
    );
    let all: Vec<&Tool> = all.collect();
    let agents = began(lane, &all, cx).filter(|_| last.sort == Sort::Agents && !bad);
    let head = match agents {
        // Each says what it does below, and has a page of its own.
        Some((verb, agents)) => el("p.en-sum").child(format!("{verb} {agents}")),
        None => {
            let Some(message) = lane.message(cx) else {
                return section;
            };
            let head = step::line(last, &all, lane, message, opens.then_some(open));
            let head = head.key(lane.key(&name));
            match opens {
                true => head.press(flips(lane, &name)),
                false => head,
            }
        }
    };
    let mut parts = vec![head];
    for own in &told {
        parts.extend(came::came(lane, own, open, window, cx));
    }
    if open {
        for own in told.iter().filter(|own| !tells_all(own)) {
            parts.extend(inside::inside(lane, own, window, cx));
        }
    }
    let waits = told.iter().any(|own| own.waits) && !runs;
    section
        .child(sign(last.icon(), waits, runs, bad))
        .child(el("div").children(parts))
}

/// One of the steps a group sums up.
enum Step {
    Call(Box<Told>),
    /// What it thought between them, by its block.
    Thought(usize),
}

impl Step {
    fn of(lane: &Lane, message: &Message, at: usize, cx: &App) -> Option<Self> {
        match message.blocks.get(at)? {
            Block::Reasoning(_) => Some(Self::Thought(at)),
            _ => Told::of(lane, message, at, cx).map(|told| Self::Call(told.into())),
        }
    }

    fn icon(&self) -> &'static str {
        match self {
            Self::Call(told) => told.icon(),
            Self::Thought(_) => "brain",
        }
    }
}

/// What a group is open under, by the first of its steps.
fn group_name(steps: &[Step]) -> Option<SharedString> {
    Some(match steps.first()? {
        Step::Call(told) => format!("work:{}", told.tool.id).into(),
        Step::Thought(at) => format!("work:{}", thought_name(*at)).into(),
    })
}

/// Whether a group shows a row for each of its steps.
fn shows_steps(lane: &Lane, name: &SharedString, cx: &App) -> bool {
    let all = cx.own().chat.work == Work::All;
    lane.left(name, cx).unwrap_or(all)
}

/// Steps one after another in one line, which opens to a row for each (`Work`).
fn group(
    lane: &Rc<Lane>,
    calls: &Rc<[usize]>,
    section: El,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let Some((steps, sum)) = lane.message(cx).map(|message| {
        let steps = calls
            .iter()
            .filter_map(|at| Step::of(lane, message, *at, cx));
        let failed = |tool: &Tool| Some(came::score(lane, message, tool, cx)?.counted.failed());
        let folder = lane.folder(cx);
        let sum = summed(message, calls, folder.as_deref(), failed);
        (steps.collect::<Vec<_>>(), sum)
    }) else {
        return section;
    };
    let Some(name) = group_name(&steps) else {
        return section;
    };
    let open = shows_steps(lane, &name, cx);
    let is_edit = |own: &&Step| matches!(own, Step::Call(told) if told.sort == Sort::Edit);
    let sum_icon = steps
        .iter()
        .find(is_edit)
        .or(steps.last())
        .map_or("terminal", Step::icon);
    let (of, named) = (lane.clone(), name.clone());
    let head = el("button.work-sum")
        .key(lane.key(&name))
        .expanded(open)
        .child(icon(sum_icon, 15.))
        .child(el("span").child(sum))
        .child(
            icon("chevron-right", 13.)
                .class("turn")
                .class_if(open, "down"),
        )
        .press(move |_, _, cx| of.set_open(&named, !open, cx));
    let mut rows: Vec<El> = Vec::new();
    for own in steps.iter().filter(|_| open) {
        rows.push(match own {
            Step::Call(told) => row(lane, told, window, cx),
            Step::Thought(at) => thought_row(lane, *at, cx),
        });
    }
    let rows = (!rows.is_empty()).then(|| el("ul").children(rows));
    section.child(el("div.work").child(head).children(rows))
}

/// A thought of an open group.
fn thought_row(lane: &Rc<Lane>, at: usize, cx: &App) -> El {
    let name = thought_name(at);
    let open = lane.is_open(&name, cx);
    let button = el("button")
        .key(lane.key(&name))
        .expanded(open)
        .child(icon("brain", 14.))
        .child(el("span").child("Thought"))
        .press(flips(lane, &name));
    let words = open.then(|| el("div.call-in").child(thinks(lane, at, el("div.look-think"), cx)));
    el("li.call").child(button).children(words)
}

/// What calls did with the sub-agents they hold: one that a reply before this had already was woken again.
fn began(lane: &Lane, all: &[&Tool], cx: &App) -> Option<(&'static str, String)> {
    let agents: Vec<&str> = all
        .iter()
        .flat_map(|tool| tool.agents.iter().map(|agent| agent.id.as_ref()))
        .collect();
    if agents.is_empty() {
        return None;
    }
    let messages = lane.of.chat.read(cx).messages.iter();
    let before = messages.take_while(|own| own.id != lane.of.message);
    let holders = before.flat_map(|own| own.tools().filter(|tool| !tool.agents.is_empty()));
    let known = holders.flat_map(|tool| tool.agents.iter().map(|agent| agent.id.as_ref()));
    let known: HashSet<&str> = known.collect();
    let woken = agents.iter().filter(|id| known.contains(*id)).count();
    let started = agents.len() - woken;
    Some(match (started, woken) {
        (0, _) => ("Woke", many(woken, "agent", "agents")),
        (_, 0) => ("Started", many(started, "agent", "agents")),
        _ => (
            "Started",
            format!("{}, woke {woken}", many(started, "agent", "agents")),
        ),
    })
}

/// A call of an open group.
fn row(lane: &Rc<Lane>, told: &Told, window: &mut Window, cx: &mut App) -> El {
    let name = opened(&told.tool);
    let opens = came::brings(lane, told, cx) || inside::holds(lane, told, cx);
    let open = opens && lane.is_open(&name, cx);
    let changed = lane.message(cx).and_then(|message| {
        let work = lane.work.borrow();
        let edit = work.edit(message, &told.tool.id)?;
        Some(step::counts(edit.files.iter()))
    });
    let took = told.tool.own_elapsed().unwrap_or(0) as f64 / 1000.;
    let helps = began(lane, &[&told.tool], cx);
    let failed = told
        .score
        .as_ref()
        .map(|score| score.counted.failed())
        .filter(|failed| *failed > 0);
    let verb = match (told.sort, &helps) {
        (Sort::Agents, Some((verb, _))) => (*verb).into(),
        (Sort::Test, _) if told.score.is_some() => "Tested".into(),
        _ => told.verb(),
    };
    let what = match helps {
        Some((_, agents)) => Some(agents.into()),
        None => told.what(),
    };
    let bad = match failed {
        Some(failed) => Some(many(failed, "failure", "failures")),
        None => told.is_bad().then(|| "Failed".to_owned()),
    };
    let line = match opens {
        true => el("button").expanded(open).press(flips(lane, &name)),
        false => el("div.call-line"),
    };
    let line = line
        .key(lane.key(&name))
        .child(icon(told.icon(), 14.))
        .child(el("span").child(verb))
        .children(what.map(|what: SharedString| el("code").child(what)))
        .children(changed.map(|(add, del)| nums(add, del)))
        .children(
            bad.clone()
                .map(|bad| el("span.nums.how").child(el("b.del").child(bad))),
        )
        .child(el("time").child(time(took.max(1.))));
    let mut holds = Vec::new();
    if open {
        holds.extend(came::came(lane, told, true, window, cx));
        holds.extend(inside::inside(lane, told, window, cx));
    }
    el("li.call")
        .class_if(bad.is_some(), "bad")
        .child(line)
        .children((!holds.is_empty()).then(|| el("div.call-in").children(holds)))
}

/// The text of an entry, as it is drawn.
fn said(lane: &Rc<Lane>, what: &What, cx: &mut App) -> Vec<Said> {
    let thought = |at: usize, cx: &mut App| {
        let text = lane.message(cx).map(|message| words(message, at));
        Said::markdown(&text.unwrap_or_default(), Artifacts::Code, cx)
    };
    let calls = match what {
        What::Said(at) => {
            let (text, artifacts) = (said_text(lane, *at, cx), artifacts(&lane.of, cx));
            return vec![Said::markdown(&text, artifacts, cx)];
        }
        What::Thought(at) => {
            let grouped = cx.own().chat.thoughts == Thoughts::Grouped;
            if grouped && !lane.is_open(&thought_name(*at), cx) {
                return Vec::new();
            }
            return vec![thought(*at, cx)];
        }
        What::Note(_) | What::Compaction(_) | What::Sent(_) => return Vec::new(),
        What::Looks(calls) | What::Step(calls) | What::Group(calls) => calls,
    };
    let steps: Vec<Step> = lane.message(cx).map_or(Vec::new(), |message| {
        let steps = calls
            .iter()
            .filter_map(|at| Step::of(lane, message, *at, cx));
        steps.collect()
    });
    // What is folded says nothing.
    let folded = match (what, steps.as_slice()) {
        (_, []) => true,
        (What::Looks(_), [Step::Call(first), _, ..]) => {
            !lane.is_open(&format!("looks:{}", first.tool.id), cx)
        }
        (What::Group(_), all) => group_name(all).is_none_or(|name| !shows_steps(lane, &name, cx)),
        _ => false,
    };
    if folded {
        return Vec::new();
    }
    let is_step = match what {
        What::Looks(calls) => calls.len() == 1,
        what => matches!(what, What::Step(_)),
    };
    // The changes of one file open as one.
    let first = steps.iter().find_map(|step| match step {
        Step::Call(told) => Some(opened(&told.tool)),
        Step::Thought(_) => None,
    });
    let mut said = Vec::new();
    for step in &steps {
        let own = match step {
            Step::Call(own) => own,
            Step::Thought(at) => {
                if lane.is_open(&thought_name(*at), cx) {
                    said.push(thought(*at, cx));
                }
                continue;
            }
        };
        let name = first
            .clone()
            .filter(|_| is_step)
            .unwrap_or_else(|| opened(&own.tool));
        let open = lane.is_open(&name, cx);
        if is_step || open {
            said.extend(came::said(lane, own, open, cx));
        }
        let whole = own.sort != Sort::Edit || own.outcome != Outcome::Complete;
        if open && whole {
            said.extend(inside::said(lane, own, cx));
        }
    }
    said
}
