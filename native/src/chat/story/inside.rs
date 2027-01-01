//! All there is of a step, beneath its line once a press opened it: what it was given, what it printed
//! whole, the pages and pictures it brought back.
use super::{
    came::{Returned, returned, seen},
    code::{self, Printed},
    items::Sort,
    saw,
    step::{Told, flips},
};
use crate::{
    format,
    kit::{El, Press, copy, el, ib, icon, many, sideways, soft},
    look::HasLook,
    model::{ActivityStatus, Message},
    text::{Said, highlight, selectable},
    ui::{Code, Lines as _, code_lines, scroll_box},
    viewers,
    work::{
        command::apart,
        lane::Lane,
        looks,
        outcome::{self, Outcome},
        outputs,
        printing::{self, Prints, Watches},
        subagents,
        visual::does,
    },
};
use gpui_kit::{App, Role, SharedString, Window, prelude::*};
use std::rc::Rc;

/// How many lines of something show before it scrolls by itself.
const TALL: usize = 18;
/// Claude Code says some seconds into a command where that prints. Where nobody said so by now, in
/// milliseconds, what it prints comes once it ends.
const LATE: u64 = 10_000;

/// The language of what a call is given as text of its own.
fn json(text: &SharedString) -> Code {
    let whole = serde_json::from_str::<serde_json::Value>(text);
    let written = whole
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok());
    let text = written.map_or(text.clone(), SharedString::from);
    let paints = highlight::language("json").map(|language| highlight::runs(language, &text));
    Code::new(text).painted(paints.unwrap_or_default())
}

/// A command in the colors of its shell, without what a hook of the CLI put before it.
fn shell(command: &str, shell: Option<&str>) -> Code {
    let body = apart(command).1;
    let language = match shell {
        Some("powershell") => "powershell",
        _ => "bash",
    };
    let paints = highlight::language(language).map(|language| highlight::runs(language, body));
    Code::new(body.to_owned()).painted(paints.unwrap_or_default())
}

/// What every step opens to beside what its line and what came of it say already.
struct Holds {
    facts: Vec<(SharedString, SharedString)>,
    detail: Option<SharedString>,
    notes: Vec<SharedString>,
}

impl Holds {
    /// `prints` tells that what it prints shows, which says all there is of how it gets on.
    fn of(lane: &Lane, message: &Message, told: &Told, prints: bool, cx: &App) -> Self {
        let tool = &told.tool;
        let mut facts: Vec<(SharedString, SharedString)> = Vec::new();
        let looks = does(tool, "glob") || does(tool, "grep");
        if let Some(query) = tool.query.clone().filter(|_| told.sort != Sort::Web) {
            facts.push((if looks { "Pattern" } else { "Query" }.into(), query));
        }
        if let Some(path) = &tool.path {
            facts.push((if looks { "Folder" } else { "Path" }.into(), path.clone()));
        }
        // How it went travels with what it printed.
        let own = tool.facts.iter();
        let own = own.filter(|fact| fact.label != "Exit code" || tool.output.is_none());
        facts.extend(own.map(|fact| (fact.label.clone(), fact.value.clone())));
        if let Some(code) = tool.output.as_ref().and_then(|output| output.exit_code) {
            facts.push(("Exit code".into(), code.to_string().into()));
        }
        if let Some(waited) = tool.wait_ms.filter(|waited| *waited >= 1000) {
            let waited = format::elapsed(waited as i64);
            facts.push(("Waited for earlier calls".into(), waited.into()));
        }
        let parent = tool.parent_id.as_ref().filter(|parent| !parent.is_empty());
        if let Some(parent) = parent {
            let found = subagents::find(message, parent);
            let name = found.map_or("sub-agent".into(), |found| found.agent.name.clone());
            facts.push(("By".into(), name));
        }
        let mut notes: Vec<SharedString> = Vec::new();
        if let Some(progress) = outcome::progress(tool).filter(|_| told.runs() && !prints) {
            let at = tool.progress.as_ref().map_or(0, |own| own.at_elapsed_ms);
            notes.push(format!("{progress} at {}", format::elapsed(at as i64)).into());
        }
        if told.waits {
            notes.push("Starts once earlier calls end.".into());
        }
        if tool.background == Some(true) {
            let goes_on = tool.status == ActivityStatus::Running;
            notes.push(match goes_on {
                false => "Ran in the background.".into(),
                true if message.is_running() || lane.is_carried(cx) => {
                    "Running in the background.".into()
                }
                true => "Left running; its outcome was not recorded.".into(),
            });
        }
        // What the line says already is not said again.
        let detail = tool.detail.clone().filter(|detail| !detail.is_empty());
        let detail = detail.filter(|detail| !told.says(detail));
        Self {
            facts,
            detail,
            notes,
        }
    }
}

/// A quiet line of what a step holds.
fn note(text: impl Into<SharedString>) -> El {
    el("p.aside").child(text.into())
}

/// Copies `text`, from the corner of its box. There it goes before the box's bar, which lies over it where there is
/// but one line.
fn copies(text: SharedString) -> El {
    ib("copy", "Copy")
        .class("in-copy")
        .press(move |_, _, cx| copy(text.to_string(), cx))
}

/// `lines` in a box that scrolls by itself where they are many.
fn boxed(
    id: SharedString,
    lines: Rc<Code>,
    set: crate::ui::Set,
    called: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let (count, text) = (lines.count(), lines.text().clone());
    let high = set.leading * TALL as f32;
    let lines = code_lines(format!("{id}/lines"), lines, set);
    let copy = copies(text.clone());
    if count > TALL {
        let inside = scroll_box(format!("{id}/box"))
            .both_ways()
            .stop(Role::Region, called, Some(text))
            .max_h(high)
            .child(lines);
        return el("div.printed.held").put(inside).child(copy);
    }
    let own = el("div.printed")
        .role("label")
        .says(format!("{called}: {text}"));
    let own = sideways(id, own.put(lines).still(copy), window, cx);
    el("div.printed-box").child(own)
}

/// Whether the command of a step still runs, beside its reply or after it too, so that more of what it
/// prints can come.
fn goes_on(told: &Told) -> bool {
    let beside = matches!(told.outcome, Outcome::Background | Outcome::Left);
    told.tool.command.is_some() && (told.runs() || beside)
}

/// Whether there is anything of the step `told` beside its line and what came of it.
pub fn holds(lane: &Lane, told: &Told, cx: &App) -> bool {
    let tool = &told.tool;
    let own = |message| {
        let own = Holds::of(lane, message, told, false, cx);
        own.detail.is_some() || !own.facts.is_empty() || !own.notes.is_empty()
    };
    // What it prints and what it returned has a command or an output, also where that is nothing.
    tool.command.is_some()
        || tool.input.is_some()
        || tool.output.is_some()
        || lane.message(cx).is_some_and(own)
}

/// All there is of the step `told`.
pub fn inside(lane: &Rc<Lane>, told: &Told, window: &mut Window, cx: &mut App) -> Vec<El> {
    let tool = &told.tool;
    let id = |part: &str| lane.key(format_args!("in/{}/{part}", tool.id));
    let prints = goes_on(told).then(|| {
        let waits = told.runs();
        let what = Watches {
            lines: true,
            ..Watches::default()
        };
        printing::watched(lane, tool, what, waits, id("printing"), window, cx)
    });
    let shows = matches!(prints, Some(Prints::Lines(_)));
    let Some(holds) = lane
        .message(cx)
        .map(|message| Holds::of(lane, message, told, shows, cx))
    else {
        return Vec::new();
    };
    let back = returned(lane, tool, cx);
    let shown = back.as_ref().and_then(|back| back.shown.clone());
    let mut parts: Vec<El> = Vec::new();
    if let Some(detail) = holds.detail {
        parts.push(el("p.in-says").put(selectable(id("detail"), detail)));
    }
    parts.extend(holds.notes.into_iter().map(note));
    if !holds.facts.is_empty() {
        let rows = holds
            .facts
            .into_iter()
            .enumerate()
            .flat_map(|(at, (label, value))| {
                let value = selectable(id(&format!("fact-{at}")), value);
                [el("dt").child(label), el("dd").put(value)]
            });
        parts.push(el("dl.in-facts").children(rows.collect::<Vec<_>>()));
    }
    // Whole, where the call's record shortened it.
    let whole = shown
        .as_ref()
        .and_then(|shown| shown.output.command.clone());
    if let Some(command) = whole.or(tool.command.clone()) {
        let code = Rc::new(shell(&command, tool.shell.as_deref()));
        let set = code::given(cx);
        parts.push(boxed(id("command"), code, set, "Command text", window, cx));
    }
    let whole = shown.as_ref().and_then(|shown| shown.output.input.clone());
    if let Some(input) = whole.or(tool.input.clone()) {
        let (code, set) = (Rc::new(json(&input)), code::given(cx));
        parts.push(boxed(id("input"), code, set, "Input text", window, cx));
    }
    match (prints, back) {
        // As it is printed, from where its reader is in it.
        (Some(Prints::Lines(code)), _) if code.count() > 0 => {
            parts.push(lines_of(lane, told, vec![code], true, window, cx));
        }
        (Some(Prints::Lines(_)), _) => parts.push(note("Nothing printed yet.")),
        // Its computer says so in a moment.
        (Some(Prints::Asked), None) => {}
        (Some(Prints::Unknown), None) if tool.own_elapsed().unwrap_or(0) < LATE => {}
        (_, Some(back)) => parts.extend(output(lane, told, &back, window, cx)),
        (_, None) => parts.extend(never_told(lane, told, window, cx)),
    }
    parts
}

/// What stands for a result there is none of: what was seen of the command while it ran, as of one whose
/// reply was stopped, or why there is nothing.
fn never_told(lane: &Rc<Lane>, told: &Told, window: &mut Window, cx: &mut App) -> Option<El> {
    let known = printing::known(lane, &told.tool, cx).filter(|_| !told.runs());
    match known.as_ref().and_then(Prints::something) {
        Some(code) => Some(lines_of(lane, told, vec![code], false, window, cx)),
        None => silent(lane, told, cx).map(note),
    }
}

/// Lines one after another as one text.
fn whole(streams: &[Rc<Code>]) -> SharedString {
    match streams {
        [one] => one.text().clone(),
        streams => {
            let texts: Vec<&str> = streams.iter().map(|code| code.text().as_ref()).collect();
            texts.join("\n").into()
        }
    }
}

/// What a command printed, or what a file holds, in a box that scrolls by itself where it is long, until its
/// reader has it unrolled. One whose lines still `come` stays at its end as they do.
fn lines_of(
    lane: &Rc<Lane>,
    told: &Told,
    streams: Vec<Rc<Code>>,
    come: bool,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let tool = &told.tool;
    let id = |part: &str| lane.key(format_args!("in/{}/{part}", tool.id));
    // Beside the lines of a file stands at most a note of its CLI's.
    let file = told.outcome == Outcome::Complete && looks::file(tool).is_some();
    let streams = match file {
        true => streams.into_iter().take(1).collect(),
        false => streams,
    };
    let expanded: SharedString = format!("expanded:{}", tool.id).into();
    let unrolled = !come && lane.is_open(&expanded, cx);
    let count: usize = streams.iter().map(|code| code.count()).sum();
    let text = whole(&streams);
    let (lines, high) = match streams.first().filter(|_| file) {
        Some(code) => {
            let set = code::read(code, cx);
            let high = set.leading * TALL as f32;
            (code_lines(id("output/lines"), code.clone(), set), high)
        }
        None => {
            // How one that runs goes nobody knows yet: a line that tells of an error stands out until then.
            let well = !come && told.sort == Sort::Run && told.outcome != Outcome::Error;
            let printed = Printed::new(streams, None, &cx.look()).went(well);
            let set = printed.set(cx);
            let high = set.leading * TALL as f32;
            (code_lines(id("output/lines"), Rc::new(printed), set), high)
        }
    };
    let called = if file {
        "File content text"
    } else {
        "Output text"
    };
    let copy = copies(text.clone());
    let own = match count > TALL && !unrolled {
        true => {
            let inside = scroll_box(id("output/box"))
                .both_ways()
                .stays_at_end(come)
                .stop(Role::Region, called, Some(text))
                .max_h(high)
                .child(lines);
            let own = el("div.printed.held").key(id("output/held"));
            own.put(inside).child(copy)
        }
        false => {
            let own = el("div.printed")
                .role("label")
                .says(format!("{called}: {text}"));
            sideways(id("output"), own.put(lines).still(copy), window, cx)
        }
    };
    let more = (count > TALL && !come).then(|| {
        let label = match unrolled {
            true => "Show less".to_owned(),
            false => format!("Show all {}", many(count, "line", "lines")),
        };
        el("button.dl-more")
            .key(id("expand"))
            .child(label)
            .press(flips(lane, &expanded))
    });
    el("div.printed-box").child(own).children(more)
}

/// What stands for a result there is nothing of.
fn silent(lane: &Lane, told: &Told, cx: &App) -> Option<&'static str> {
    let tool = &told.tool;
    if told.runs() {
        return tool
            .command
            .is_some()
            .then_some("What it prints comes once it ends.");
    }
    if tool.output.is_some() {
        let lost = lane
            .message(cx)
            .is_some_and(|message| message.run_id.is_none());
        return Some(if lost {
            "Its output is not kept."
        } else {
            "No output."
        });
    }
    let aside = tool.background == Some(true) || matches!(told.outcome, Outcome::Left);
    (tool.command.is_some() && !aside).then_some("Its output was not recorded.")
}

/// What a call returned, whole.
fn output(
    lane: &Rc<Lane>,
    told: &Told,
    back: &Returned,
    window: &mut Window,
    cx: &mut App,
) -> Vec<El> {
    let tool = &told.tool;
    let id = |part: &str| lane.key(format_args!("in/{}/{part}", tool.id));
    let mut parts: Vec<El> = Vec::new();
    if let Some(error) = &back.failed {
        let (asked, of) = (back.asked.clone(), lane.of.clone());
        let images = saw::pictures(lane, tool, None, "in", cx);
        let retry = move |_: &Press, _: &mut Window, cx: &mut App| {
            outputs::retry(&asked, &of, cx);
            viewers::read_again(&images, cx);
        };
        parts.push(
            note(error.clone())
                .class("is-bad")
                .child(soft("Retry").key(id("retry")).press(retry)),
        );
    }
    let Some(shown) = &back.shown else {
        if let Some(seen) = seen(lane, tool, back, cx) {
            parts.push(lines_of(lane, told, vec![seen], false, window, cx));
        } else if back.failed.is_none() && back.lines > 0 {
            let lines = "\n".repeat(back.lines.min(TALL));
            let blank = Printed::new(vec![Rc::new(Code::new(lines))], None, &cx.look());
            parts.push(super::came::printed(id("blank"), blank, window, cx));
        }
        if back.failed.is_none() && saw::count(tool) > 0 {
            let images = saw::pictures(lane, tool, None, "in", cx);
            parts.push(viewers::whole_images(images, cx));
        }
        return parts;
    };
    let streams = back.streams();
    let count: usize = streams.iter().map(|code| code.count()).sum();
    if count > 0 {
        parts.push(lines_of(lane, told, streams, false, window, cx));
    }
    let output = &shown.output;
    if !output.stdout.complete || !output.stderr.complete {
        let kept = format::bytes(output.stdout.bytes + output.stderr.bytes);
        let line = match back.asked.full {
            true => note("The first and last 8 MB of each stream."),
            false => {
                let name = format!("full:{}", tool.id).into();
                note(format!("The first and last part of {kept}.")).child(
                    soft("Show all of it")
                        .key(id("full"))
                        .press(flips(lane, &name)),
                )
            }
        };
        parts.push(line);
    }
    if !output.images.is_empty() {
        let images = saw::pictures(lane, tool, Some(output), "in", cx);
        parts.push(viewers::whole_images(images, cx));
    }
    if output.images_omitted > 0 {
        let count = many(output.images_omitted as usize, "image", "images");
        parts.push(note(format!("{count} could not be read.")).child(icon("image-off", 14.)));
    }
    if output.truncated {
        parts.push(note("Shortened by the provider."));
    }
    if count == 0 && output.images.is_empty() && back.failed.is_none() {
        parts.push(note("No output."));
    }
    parts
}

/// The text of what the open step `told` holds, as `inside` draws it.
pub fn said(lane: &Rc<Lane>, told: &Told, cx: &mut App) -> Vec<Said> {
    let tool = &told.tool;
    let prints = printing::known(lane, tool, cx);
    let prints = prints.as_ref().and_then(Prints::something);
    let Some(holds) = lane
        .message(cx)
        .map(|message| Holds::of(lane, message, told, prints.is_some(), cx))
    else {
        return Vec::new();
    };
    let back = returned(lane, tool, cx);
    let shown = back.as_ref().and_then(|back| back.shown.clone());
    let words = holds.detail.into_iter();
    let words = words.chain(holds.facts.into_iter().map(|(_, value)| value));
    let mut said: Vec<Said> = words.map(Said::plain).collect();
    let whole = shown
        .as_ref()
        .and_then(|shown| shown.output.command.clone());
    let command = whole.or(tool.command.clone());
    said.extend(command.map(|command| Code::new(apart(&command).1.to_owned()).said()));
    let whole = shown.as_ref().and_then(|shown| shown.output.input.clone());
    said.extend(
        whole
            .or(tool.input.clone())
            .map(|input| json(&input).said()),
    );
    let back = back.filter(|back| back.shown.is_some());
    if let Some(prints) = prints.filter(|_| goes_on(told) || back.is_none()) {
        said.push(prints.said());
    } else if let Some(back) = back {
        let streams = back.streams();
        match streams.as_slice() {
            [] => {}
            [one] => said.push(one.said()),
            _ => said.push(Printed::new(streams, None, &cx.look()).said()),
        }
    }
    said
}
