//! A look inside the step a running reply is at, in a frame that keeps its height: the lines it writes,
//! reads or gets back, the pictures it sees, how its tests went, the pages it found, and who helps it.
use super::{
    came::{self, against, each, helper_now, returned},
    found,
    items::Sort,
    saw,
    step::Told,
};
use crate::{
    kit::{El, Tone, el, icon, meter, print},
    model::{Agent, Message, StepStatus, Tool, names},
    text::links,
    ui::{Code, Lines as _, ModelMark},
    viewers,
    work::{
        lane::Lane,
        looks,
        plan::Step,
        printing::{self, Watches},
    },
};
use gpui_kit::{App, Window};
use std::rc::Rc;

/// How many lines fit in it, how many rows of anything taller, and how many tests.
const LINES: usize = 5;
const ROWS: usize = 4;
const TESTS: usize = 64;

/// What there is to see of a call, or nothing yet.
pub fn glance(lane: &Rc<Lane>, told: &Told, window: &mut Window, cx: &mut App) -> Option<El> {
    let tool = &told.tool;
    if saw::count(tool) > 0 {
        return pictures(lane, tool, cx);
    }
    match told.sort {
        Sort::Edit => written(lane, tool, cx),
        Sort::Read | Sort::List | Sort::Git => read(lane, tool, cx),
        Sort::Find => found(lane, tool, cx),
        Sort::Web => pages(tool),
        Sort::Agents => helpers(lane, tool, cx),
        Sort::Test | Sort::Build | Sort::Run => match &told.score {
            Some(own) => Some(squares(each(&own.counted, TESTS))),
            None if told.runs() => going(lane, told, window, cx),
            None => printed(&returned(lane, tool, cx)?.streams()),
        },
        Sort::Other => None,
    }
}

/// The lines it changes, as a patch has them.
fn written(lane: &Rc<Lane>, tool: &Tool, cx: &App) -> Option<El> {
    let message = lane.message(cx)?;
    let work = lane.work.borrow();
    let edit = work.edit(message, &tool.id)?;
    let hunks = edit
        .files
        .iter()
        .flat_map(|file| file.hunks.iter().flatten());
    let lines = hunks.flat_map(|hunk| &hunk.lines).take(LINES);
    let rows = lines.map(|line| {
        let class = match line.as_bytes().first() {
            Some(b'+') => "add",
            Some(b'-') => "del",
            _ => "",
        };
        el("span")
            .class_if(!class.is_empty(), class)
            .child(some(line))
    });
    let rows: Vec<El> = rows.collect();
    (!rows.is_empty()).then(|| el("pre.diff").children(rows))
}

/// An empty line is as high as any.
fn some(line: &str) -> String {
    if line.trim().is_empty() {
        " ".into()
    } else {
        line.to_owned()
    }
}

fn numbered(rows: impl Iterator<Item = (Option<u64>, String)>) -> Option<El> {
    let rows = rows.map(|(number, line)| {
        let number = number.map(|number| number.to_string()).unwrap_or_default();
        el("span").child(el("i").child(number)).child(some(&line))
    });
    let rows: Vec<El> = rows.collect();
    (!rows.is_empty()).then(|| el("pre.look-code").children(rows))
}

/// The pictures it looked at.
fn pictures(lane: &Rc<Lane>, tool: &Tool, cx: &mut App) -> Option<El> {
    let mut images = saw::pictures(lane, tool, None, "glance", cx);
    images.truncate(ROWS);
    (!images.is_empty()).then(|| viewers::seen_images(images, cx))
}

/// The beginning of what it read, with the numbers of the lines where they are those of one file.
fn read(lane: &Rc<Lane>, tool: &Tool, cx: &mut App) -> Option<El> {
    let back = returned(lane, tool, cx)?;
    let code = back.streams().into_iter().next()?;
    let file = looks::file(tool).is_some();
    let lines = (0..code.count().min(ROWS)).map(|at| {
        let number = file.then(|| code.first.unwrap_or(1) + at as u64);
        (number, code.line(at).text.to_owned())
    });
    numbered(lines)
}

/// The first places of a search.
fn found(lane: &Rc<Lane>, tool: &Tool, cx: &mut App) -> Option<El> {
    let back = returned(lane, tool, cx)?;
    let places = found::places(&back.text()).into_iter().take(ROWS);
    numbered(places.map(|place| {
        let text = match place.line {
            Some(_) => place.text.trim_start().to_owned(),
            None => place.file,
        };
        (place.line, text)
    }))
}

fn pages(tool: &Tool) -> Option<El> {
    let rows = tool.sources.iter().take(ROWS).map(|page| {
        let title = if page.title.is_empty() {
            &page.url
        } else {
            &page.title
        };
        let site = links::site(&page.url).map(|site| {
            let own = site.origin.split_once("://").map_or("", |(_, own)| own);
            el("small").child(own.trim_start_matches("www.").to_owned())
        });
        let row = el("li")
            .child(icon("globe", 13.))
            .child(el("span").child(title.clone()));
        row.children(site)
    });
    let rows: Vec<El> = rows.collect();
    (!rows.is_empty()).then(|| el("ul.look-pages").children(rows))
}

/// The end of what a command printed.
fn printed(streams: &[Rc<Code>]) -> Option<El> {
    let mut lines: Vec<String> = Vec::new();
    for code in streams.iter().rev() {
        let left = LINES - lines.len();
        let from = code.count().saturating_sub(left);
        lines.splice(
            0..0,
            (from..code.count()).map(|at| code.line(at).text.to_owned()),
        );
        if lines.len() == LINES {
            break;
        }
    }
    let rows: Vec<El> = lines
        .iter()
        .map(|line| el("span").child(some(line)))
        .collect();
    (!rows.is_empty()).then(|| el("pre.look-out").children(rows))
}

/// A command that runs: its tests as they come in, the end of what it has printed, or how far it has come
/// against the last time, where it ran before. That tells more of a build and of tests nobody can count.
fn going(lane: &Rc<Lane>, told: &Told, window: &mut Window, cx: &mut App) -> Option<El> {
    let against = against(lane, told, cx);
    let what = Watches {
        lines: told.sort == Sort::Run || against.is_none(),
        tests: came::counts(told),
    };
    let lines = (what.lines || what.tests).then(|| {
        let id = lane.key(format_args!("glance/{}", told.tool.id));
        printing::watched(lane, &told.tool, what, true, id, window, cx).something()
    });
    let tested = printing::tested(lane, &told.tool, cx);
    if let Some(own) = tested.filter(|own| what.tests && own.count() > 0) {
        let mut tests = each(&own, TESTS);
        // One more for the test it is at, where nobody says how many there are.
        if own.all.is_none() && tests.len() < TESTS {
            tests.push(None);
        }
        return Some(squares(tests).class("going"));
    }
    let lines = lines.flatten().filter(|_| what.lines);
    Some(match (lines.and_then(|code| printed(&[code])), against) {
        (Some(lines), _) => lines,
        (None, Some((share, last))) => el("div.look-build")
            .child(meter(share, Tone::Goes))
            .child(el("small").child(format!("{last} last time"))),
        (None, None) => el("pre.look-out").child(el("span").child("…")),
    })
}

/// A square for each of `tests`, of which the first one to come is the one it is at.
fn squares(tests: Vec<Option<bool>>) -> El {
    let mut to_come = false;
    let kinds = tests.into_iter().map(|went| match went {
        None if std::mem::replace(&mut to_come, true) => 0,
        None => 3,
        Some(true) => 1,
        Some(false) => 2,
    });
    el("div.look-tests").boxes(&["i", "i.ok", "i.bad", "i.now"], kinds.collect())
}

/// Those a call started, and what each does now.
fn helpers(lane: &Rc<Lane>, tool: &Tool, cx: &App) -> Option<El> {
    let message = lane.message(cx)?;
    let rows = tool.agents.iter().take(ROWS).map(|agent| {
        el("li")
            .child(print(&mark(lane, message, agent, cx), 14., None))
            .child(el("span").child(agent.name.clone()))
            .child(el("small").child(helper_now(lane, agent, cx)))
    });
    let rows: Vec<El> = rows.collect();
    (!rows.is_empty()).then(|| el("ul.look-pages").children(rows))
}

/// The print of the model a sub-agent runs on.
pub fn mark(lane: &Lane, message: &Message, agent: &Agent, cx: &App) -> ModelMark {
    let provider = message.settings.as_ref().map(|own| own.provider);
    let provider = provider.unwrap_or(lane.of.chat.read(cx).settings.provider);
    let model = agent
        .model
        .clone()
        .unwrap_or_else(|| names::reply_model_name(message));
    ModelMark::of(provider, &model)
}

/// How much of a thought is looked at, from its end.
const THOUGHT: usize = 1500;

/// The end of what it thinks, as far as it has come.
pub fn thought(text: &str) -> El {
    el("div.look-think").child(ending(text).to_owned())
}

/// The last paragraphs of a long text, so that no line of them is set anew as more is written.
fn ending(text: &str) -> &str {
    let Some(from) = text.len().checked_sub(THOUGHT) else {
        return text;
    };
    let before = text.floor_char_boundary(from);
    let begins = text[..before].rfind('\n').map(|at| at + 1);
    // One long line is cut anew once in a while.
    let begins = begins.unwrap_or_else(|| text.floor_char_boundary(from / THOUGHT * THOUGHT));
    &text[begins..]
}

/// The first of the steps that show: the one before the one it is at.
fn first(steps: &[Step]) -> usize {
    let now = steps
        .iter()
        .position(|step| step.status == StepStatus::Running);
    let at = now.unwrap_or(steps.len());
    at.saturating_sub(1).min(steps.len().saturating_sub(ROWS))
}

/// The steps of its plan around the one it is at, for as long as it does nothing else to look at.
pub fn plan(steps: &[Step]) -> Option<El> {
    let rows = steps.iter().skip(first(steps)).take(ROWS).map(|step| {
        el("li")
            .class_if(step.status == StepStatus::Complete, "done")
            .class_if(step.status == StepStatus::Running, "now")
            .child(el("i"))
            .child(step.title.clone())
    });
    let rows: Vec<El> = rows.collect();
    (!rows.is_empty()).then(|| el("ul.look-plan").children(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_long_thought_shows() {
        assert_eq!(ending("Two tests fail."), "Two tests fail.");
        let long = format!("First.\n{}\nThen this.", "a".repeat(THOUGHT));
        assert_eq!(ending(&long).len(), THOUGHT + 11);
        // It begins at the same place while more of it is written.
        let one = "é".repeat(THOUGHT);
        let more = format!("{one}é");
        assert_eq!(
            one.len() - ending(&one).len(),
            more.len() - ending(&more).len()
        );
    }

    #[test]
    fn the_steps_around_the_one_it_is_at_show() {
        use StepStatus::{Complete, Pending, Running};
        let shown = |all: &[StepStatus]| {
            let steps = all.iter().map(|status| Step {
                title: "Look".into(),
                status: *status,
                active: None,
            });
            first(&steps.collect::<Vec<_>>())
        };
        assert_eq!(shown(&[]), 0);
        assert_eq!(shown(&[Running, Pending]), 0);
        assert_eq!(
            shown(&[Complete, Complete, Running, Pending, Pending, Pending]),
            1
        );
        assert_eq!(shown(&[Complete; 6]), 2);
    }
}
