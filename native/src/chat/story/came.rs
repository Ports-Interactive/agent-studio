//! What came of a step, beneath its line: the lines it changed, how tests went, what a command printed
//! last, what a search found, the pictures it saw, who it started. What was printed is kept by the
//! computer that ran it and read from there as the step comes on screen; its lines have their room until
//! then, so that nothing moves as they come.
use super::{
    code::{self, Changed, Printed},
    found::{self, Place},
    glance,
    items::Sort,
    saw,
    step::{Told, flips, opened},
};
use crate::{
    chat::open_agent,
    format,
    kit::{Child, El, Press, el, many, print, sideways, time},
    look::{HasLook, arranged::Pace},
    model::{ActivityStatus, Agent, HasModel, Message, Tool},
    text::{Said, links},
    ui::{Code, Lines as _, code_lines},
    work::{
        command,
        lane::Lane,
        looks,
        outcome::Outcome,
        outputs::{self, Asked, Read, Reads, Shown},
        printing::{self, Prints, Watches},
        subagents,
        tested::{Counted, Score, runs_tests},
        visual::{Mark, file_language},
    },
};
use gpui_kit::{App, SharedString, Window};
use std::rc::Rc;

/// How many lines of a change show until all of them are asked for, of what a command printed, and of
/// what a search found.
const CHANGED: usize = 11;
const LINES: usize = 5;
const PLACES: usize = 5;
/// How many pages a search on the web shows.
const PAGES: usize = 3;
/// How many tests have a square of their own.
const SQUARES: usize = 400;

/// What a call returned, as far as it was read.
pub struct Returned {
    pub asked: Asked,
    pub shown: Option<Rc<Shown>>,
    /// Why it could not be read.
    pub failed: Option<SharedString>,
    /// How many lines there are of it.
    pub lines: usize,
}

/// Has what the call `tool` returned read, all of it once its reader asked for that.
pub fn returned(lane: &Rc<Lane>, tool: &Tool, cx: &mut App) -> Option<Returned> {
    let summary = tool.output.as_ref()?;
    let cut = tool.command_truncated == Some(true) || tool.input_truncated == Some(true);
    if summary.bytes == 0 && summary.images.unwrap_or(0) == 0 && !cut {
        return None;
    }
    let run = lane.message(cx)?.run_id.clone()?;
    let full = lane.is_open(&format!("full:{}", tool.id), cx);
    let asked = Asked {
        run,
        tool: tool.id.clone(),
        full,
        size: summary.bytes,
    };
    let file = looks::file(tool);
    let reads = Reads {
        connection: lane.connection(cx),
        language: file.and_then(|(path, _)| file_language(path)),
        file: file.is_some(),
        from: file.and_then(|(_, first)| first),
        tests: tool
            .command
            .clone()
            .filter(|_| Sort::of(tool) == Sort::Test),
    };
    let read = outputs::read(&asked, reads, lane, cx);
    let (shown, failed) = match read {
        Read::Ready(shown) => (Some(shown), None),
        Read::Failed(error) => (None, Some(error)),
        Read::Reading => (None, None),
    };
    // A longer reading keeps what shows until it comes.
    let ends = Asked {
        full: false,
        ..asked.clone()
    };
    let shown = shown.or_else(|| outputs::known(&ends, cx).filter(|_| full));
    // One that still runs in the background has the words of its launch as yet.
    if shown.is_some() && tool.status != ActivityStatus::Running {
        printing::has_result(lane, tool, cx);
    }
    Some(Returned {
        lines: summary.lines as usize,
        asked,
        shown,
        failed,
    })
}

fn streams(shown: &Shown) -> Vec<Rc<Code>> {
    let both = [shown.stdout.clone(), shown.stderr.clone()].into_iter();
    both.filter(|code| code.count() > 0).collect()
}

fn text(shown: &Shown) -> String {
    let streams = streams(shown);
    let texts: Vec<&str> = streams.iter().map(|code| code.text().as_ref()).collect();
    texts.join("\n")
}

impl Returned {
    /// What it printed, one stream after the other.
    pub fn streams(&self) -> Vec<Rc<Code>> {
        self.shown.as_deref().map(streams).unwrap_or_default()
    }

    pub fn text(&self) -> String {
        self.shown.as_deref().map(text).unwrap_or_default()
    }
}

/// How the tests of the call `tool` went, where what it printed was read and says so.
pub fn score(lane: &Lane, message: &Message, tool: &Tool, cx: &App) -> Option<Rc<Score>> {
    let of = |full: bool| Asked {
        run: message.run_id.clone().unwrap_or_default(),
        tool: tool.id.clone(),
        full,
        size: tool.output.as_ref().map_or(0, |output| output.bytes),
    };
    let full = lane.is_open(&format!("full:{}", tool.id), cx);
    let shown = outputs::known(&of(full), cx).or_else(|| outputs::known(&of(false), cx))?;
    shown.score.clone()
}

/// Whether the tests of a command that runs are counted as they end.
pub fn counts(told: &Told) -> bool {
    told.sort == Sort::Test && told.tool.command.as_deref().is_some_and(runs_tests)
}

/// Lines of what a command printed, in their box.
pub fn printed(id: SharedString, lines: Printed, window: &mut Window, cx: &mut App) -> El {
    let set = lines.set(cx);
    let text: Vec<_> = (0..lines.count())
        .map(|at| lines.text(at).to_owned())
        .collect();
    let own = el("div.printed").role("label").says(text.join("\n"));
    let own = own.put(code_lines(format!("{id}/lines"), Rc::new(lines), set));
    sideways(id, own, window, cx)
}

/// What came of the call, beneath its line. `open` shows all of it.
pub fn came(
    lane: &Rc<Lane>,
    told: &Told,
    open: bool,
    window: &mut Window,
    cx: &mut App,
) -> Vec<El> {
    let tool = &told.tool;
    let id = |part: &str| lane.key(format_args!("came/{}/{part}", tool.id));
    let mut parts: Vec<El> = Vec::new();
    match told.sort {
        Sort::Edit => parts.extend(changes(lane, tool, open, window, cx)),
        Sort::Test | Sort::Build | Sort::Run => {
            let does = tool.command.as_deref().map(command::kind);
            // That it waited is all there is to tell, unless it went wrong.
            let quiet = matches!(does, Some(Mark::Wait));
            if told.runs() {
                parts.extend(last_time(lane, told, cx));
                // Read calmly, what it prints comes whole, once all of it is there. Tests are seen to come in.
                let what = Watches {
                    lines: cx.own().acts.pace == Pace::Live,
                    tests: counts(told),
                };
                let lines = what.lines;
                if !open && !quiet && (lines || what.tests) {
                    let id_ = id("printing");
                    let prints = printing::watched(lane, tool, what, true, id_, window, cx);
                    parts.extend(so_far(lane, told, id("tests"), cx).into_iter().flatten());
                    if let Some(code) = prints.something().filter(|_| lines) {
                        let lines = Printed::new(vec![code], Some(LINES), &cx.look());
                        parts.push(printed(id("printed"), lines, window, cx));
                    }
                }
                return parts;
            }
            // What it opens to shows all of it.
            if open {
                return parts;
            }
            let Some(back) = returned(lane, tool, cx) else {
                return parts;
            };
            if let Some(score) = &told.score {
                let mut parts = went(score, id("tests"));
                // The command failed though none of its tests did, and what it printed last says why.
                if told.is_bad() {
                    let lines = Printed::new(back.streams(), Some(LINES), &cx.look());
                    parts.push(printed(id("printed"), lines, window, cx));
                }
                return parts;
            }
            // Until what it printed is read, they stand as they were seen.
            if back.shown.is_none()
                && back.failed.is_none()
                && let Some(seen) = so_far(lane, told, id("tests"), cx)
            {
                return seen;
            }
            if quiet && told.outcome != Outcome::Error {
                return parts;
            }
            let streams = back.streams();
            let well = told.sort == Sort::Run && told.outcome != Outcome::Error;
            let seen = seen(lane, tool, &back, cx);
            let lines = match (back.shown.is_some(), seen) {
                (true, _) => Printed::new(streams, Some(LINES), &cx.look()).went(well),
                (_, Some(seen)) => Printed::new(vec![seen], Some(LINES), &cx.look()).went(well),
                _ => {
                    let room = "\n".repeat(back.lines.min(LINES));
                    Printed::new(vec![Rc::new(Code::new(room))], None, &cx.look())
                }
            };
            if !lines.is_empty() && back.failed.is_none() {
                parts.push(printed(id("printed"), lines, window, cx));
            }
        }
        Sort::Find => {
            let found = told.outcome == Outcome::Complete && looks::finds(tool);
            let back = found.then(|| returned(lane, tool, cx)).flatten();
            if let Some(back) = back.filter(|back| back.failed.is_none()) {
                parts.extend(places(lane, tool, &back, open));
            }
        }
        Sort::Web => parts.extend(pages(tool, open)),
        Sort::Agents => parts.extend(crew(lane, tool, cx)),
        // What it read is for the agent, and its line names it.
        Sort::Read | Sort::List | Sort::Git | Sort::Other => {}
    }
    let shows_why = matches!(told.outcome, Outcome::Error | Outcome::Blocked) && !open;
    if shows_why
        && parts.is_empty()
        && let Some(back) = returned(lane, tool, cx)
    {
        let lines = Printed::new(back.streams(), Some(LINES), &cx.look());
        if !lines.is_empty() {
            parts.push(printed(id("why"), lines, window, cx));
        }
    }
    // What it opens to shows them whole.
    if !open {
        parts.extend(saw::beneath(lane, &[tool], false, &opened(tool), cx));
    }
    parts
}

/// Whether more came of the call than `came` shows of it closed.
pub fn folds(lane: &Lane, told: &Told, cx: &App) -> bool {
    let tool = &told.tool;
    match told.sort {
        Sort::Edit => lane.message(cx).is_some_and(|message| {
            let work = lane.work.borrow();
            let files = work.edit(message, &tool.id).into_iter();
            let mut hunks = files
                .flat_map(|edit| &edit.files)
                .filter_map(|file| file.hunks.as_ref());
            hunks.any(|hunks| {
                let (all, shown) = code::folds(hunks, Some(CHANGED));
                shown < all
            })
        }),
        Sort::Web => tool.sources.len() > PAGES,
        // What was found is in what it returned, which `inside` shows.
        _ => false,
    }
}

/// Whether anything came of the call that stands there only once its row is open.
pub fn brings(lane: &Lane, told: &Told, cx: &App) -> bool {
    let tool = &told.tool;
    let changed = |message| {
        let work = lane.work.borrow();
        let edit = work.edit(message, &tool.id);
        let files = edit.into_iter().flat_map(|edit| &edit.files);
        let mut hunks = files.filter_map(|file| file.hunks.as_ref());
        hunks.any(|hunks| !hunks.is_empty())
    };
    !tool.sources.is_empty()
        || !tool.agents.is_empty()
        || told.sort == Sort::Edit && lane.message(cx).is_some_and(changed)
}

/// What was seen of a command as it ran, for as long as its result is on its way.
pub fn seen(lane: &Lane, tool: &Tool, back: &Returned, cx: &App) -> Option<Rc<Code>> {
    let waits = back.shown.is_none() && back.failed.is_none();
    let known = waits.then(|| printing::known(lane, tool, cx)).flatten();
    known.as_ref().and_then(Prints::something)
}

/// The lines each file was changed in.
fn changes(lane: &Rc<Lane>, tool: &Tool, open: bool, window: &mut Window, cx: &mut App) -> Vec<El> {
    let look = cx.look();
    let most = (!open).then_some(CHANGED);
    let files: Vec<(SharedString, Changed)> = {
        let Some(message) = lane.message(cx) else {
            return Vec::new();
        };
        let work = lane.work.borrow();
        let edit = work.edit(message, &tool.id);
        let files = edit.into_iter().flat_map(|edit| &edit.files);
        let files = files.filter_map(|file| {
            let hunks = file.hunks.as_ref().filter(|hunks| !hunks.is_empty())?;
            let changed = Changed::new(hunks, &file.path, most, &look);
            Some((file.path.clone(), changed))
        });
        files.collect()
    };
    let several = files.len() > 1;
    let folder = lane.folder(cx);
    let mut parts = Vec::new();
    for (at, (path, changed)) in files.into_iter().enumerate() {
        if several {
            let shown = crate::work::changes::relative_path(&path, folder.as_deref());
            let line = code::path(el("code.st-path"), &shown);
            parts.push(el("p.en-sum").child(line));
        }
        let id = lane.key(format_args!("came/{}/{at}", tool.id));
        let (hidden, set, told) = (changed.hidden(), changed.set(cx), changed.told());
        let lines = code_lines(format!("{id}/lines"), Rc::new(changed), set);
        let more = (hidden > 0).then(|| {
            el("button.dl-more")
                .key(format!("{id}/more"))
                .child(many(hidden, "more line", "more lines"))
                .press(flips(lane, &opened(tool)))
        });
        let own = el("div.dl")
            .role("group")
            .says(told)
            .put(lines)
            .children(more);
        parts.push(sideways(id, own, window, cx));
    }
    parts
}

/// How far a command that runs has come against the last time, in percent of the room for it, and how
/// long that took.
pub fn against(lane: &Lane, told: &Told, cx: &mut App) -> Option<(f64, String)> {
    let before = told.before? as f64;
    let began = {
        let message = lane.message(cx)?;
        format::parse(&message.created_at)? + told.tool.start_ms? as i64
    };
    let took = (cx.clock() - began).max(0) as f64;
    Some(((took / before * 86.).min(100.), time(before / 1000.)))
}

fn last_time(lane: &Lane, told: &Told, cx: &mut App) -> Option<El> {
    let (share, last) = against(lane, told, cx)?;
    Some(
        el("div.lasttime")
            .title(format!("Last time {last}"))
            .child(el("i").style(format!("width:{share}%")))
            .child(el("u").style("left:86%"))
            .child(el("small").child(format!("{last} last time"))),
    )
}

/// How the tests went that stand at up to `most` places, each for one or for so many of them: whether it passed, and
/// None of those to come, where it is known how many there are.
pub fn each(own: &Counted, most: usize) -> Vec<Option<bool>> {
    let count = own.count();
    let all = own.all.unwrap_or(0).max(count);
    let shown = all.min(most);
    let done = (count * shown).div_ceil(all.max(1));
    let mut went: Vec<_> = (0..shown).map(|at| (at < done).then_some(true)).collect();
    for at in &own.bad {
        went[at * shown / all] = Some(false);
    }
    went
}

/// A square for each test, or for so many of them.
pub fn squares(own: &Counted) -> El {
    let each = each(own, SQUARES);
    let size = match each.len() {
        91.. => 7,
        61.. => 9,
        _ => 11,
    };
    let kinds = each.into_iter().map(|went| match went {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    });
    el("div.sq")
        .own("--q", format!("{size}px"))
        .boxes(&["i", "i.ok", "i.bad"], kinds.collect())
}

/// How many passed and how many failed. None of those that passed is told of where a program says alone what failed.
pub fn score_line(own: &Counted) -> El {
    let count = |count: usize| format::count(count as i64);
    let (passed, failed) = (own.passed, own.failed());
    let passes = passed > 0 || failed == 0;
    el("p.score")
        .children(passes.then(|| el("b.add").child(format!("{} passed", count(passed)))))
        .children((failed > 0).then(|| el("b.del").child(format!("{} failed", count(failed)))))
}

/// How far tests have come that still run, or whose result is on its way, as far as what they print tells.
fn so_far(lane: &Lane, told: &Told, key: SharedString, cx: &App) -> Option<Vec<El>> {
    let own = printing::tested(lane, &told.tool, cx).filter(|_| counts(told))?;
    let of = |all: usize| el("span").child(format!("of {}", format::count(all as i64)));
    Some(vec![
        squares(&own).key(key).class("going"),
        score_line(&own).class("going").children(own.all.map(of)),
    ])
}

/// How tests went: a square for each, how many passed and failed, and what those are.
fn went(score: &Score, key: SharedString) -> Vec<El> {
    let Score { counted, fails } = score;
    let mut parts = vec![squares(counted).key(key), score_line(counted)];
    if !fails.is_empty() {
        let rows = fails.iter().take(PAGES).flat_map(|(name, why)| {
            let name = el("div.no").child(format!("✗ {name}"));
            let why = (!why.is_empty()).then(|| el("div.why").child(why.clone()));
            [Some(name), why].into_iter().flatten()
        });
        parts.push(el("div.printed").children(rows.collect::<Vec<_>>()));
    }
    parts
}

/// The places a search found, the first of them unless it is `open`.
fn places(lane: &Rc<Lane>, tool: &Tool, back: &Returned, open: bool) -> Option<El> {
    let blank = || Place {
        file: String::new(),
        line: None,
        text: " ".into(),
    };
    let mut found = match &back.shown {
        Some(_) => found::places(&back.text()),
        None => (0..back.lines.min(PLACES)).map(|_| blank()).collect(),
    };
    // Of a command only what its lines tell by their numbers is a place.
    let look = tool.looks().and_then(|reads| reads.looks.first());
    let told = back.shown.is_none() || found.iter().all(|place| place.line.is_some());
    if found.is_empty() || look.is_some() && !told {
        return None;
    }
    // One that searched a file alone leaves its name out.
    if let Some(path) = look.and_then(|look| look.path.as_deref()) {
        let nameless = found.iter_mut().filter(|place| place.file.is_empty());
        nameless.for_each(|place| place.file = path.to_owned());
    }
    let count = if open || found.len() == PLACES + 1 {
        found.len()
    } else {
        found.len().min(PLACES)
    };
    let text = look.and_then(|look| look.text.as_deref());
    let word = text.or(tool.query.as_deref()).unwrap_or_default();
    let rows = found[..count].iter().enumerate().map(|(at, place)| {
        let same = at > 0 && found[at - 1].file == place.file;
        let name = match same {
            true => SharedString::default(),
            false => code::name_of(&place.file),
        };
        // Of a file alone its folder tells more than its name.
        let text: Vec<Child> = match place.line {
            Some(_) => code::wanted(place.text.trim_start(), word),
            None => {
                let folders = place.file.len() - name.len();
                vec![place.file[..folders].to_owned().into()]
            }
        };
        let whole = match place.line {
            Some(line) => format!("{}:{line}", place.file),
            None => place.file.clone(),
        };
        el("div")
            .key(("place", at))
            .title(whole)
            .child(el("b").child(name))
            .child(el("i").child(place.line.map(|line| line.to_string()).unwrap_or_default()))
            .child(el("code").children(text))
    });
    let rows: Vec<El> = rows.collect();
    let more = (count < found.len()).then(|| {
        el("button.dl-more")
            .key("more")
            .child(format!(
                "{} more",
                format::count((found.len() - count) as i64)
            ))
            .press(flips(lane, &opened(tool)))
    });
    let own = el("div.printed.places-found").children(rows).children(more);
    Some(own)
}

/// The pages a search on the web found.
fn pages(tool: &Tool, open: bool) -> Option<El> {
    if tool.sources.is_empty() {
        return None;
    }
    let count = if open { tool.sources.len() } else { PAGES };
    let rows = tool
        .sources
        .iter()
        .take(count)
        .enumerate()
        .map(|(at, page)| {
            let site = links::site(&page.url);
            let title = if page.title.is_empty() {
                page.url.clone()
            } else {
                page.title.clone()
            };
            let url = page.url.clone();
            let press = move |_: &Press, _: &mut Window, cx: &mut App| {
                crate::work::open_link(&url, cx);
            };
            el("li")
                .child(
                    el("button")
                        .key(("page", at))
                        .title(page.url.clone())
                        .child(el("b").child(title))
                        .press(press),
                )
                .children(site.map(|site| {
                    let own = site.origin.split_once("://").map_or("", |(_, own)| own);
                    el("span").child(own.trim_start_matches("www.").to_owned())
                }))
        });
    Some(el("ul.found-pages").children(rows.collect::<Vec<_>>()))
}

/// What a sub-agent does now, or found.
pub fn helper_now(lane: &Lane, agent: &Agent, cx: &App) -> SharedString {
    let Some(message) = lane.message(cx) else {
        return SharedString::default();
    };
    let outcome = lane.agent_outcome(message, agent, cx);
    if matches!(outcome, Outcome::Running | Outcome::Background) {
        return crate::work::agent_does(message, agent).unwrap_or("Working".into());
    }
    match outcome {
        Outcome::Complete => {
            let found = subagents::result(agent);
            let line = found.as_deref().and_then(crate::work::first_line);
            line.unwrap_or("Done".into())
        }
        other => other.label().into(),
    }
}

/// The sub-agents a call started, and what each does or found.
fn crew(lane: &Rc<Lane>, tool: &Tool, cx: &App) -> Option<El> {
    if tool.agents.is_empty() {
        return None;
    }
    let message = lane.message(cx)?;
    let rows = tool.agents.iter().map(|agent| {
        let mark = glance::mark(lane, message, agent, cx);
        let (of, id) = (lane.of.clone(), agent.id.clone());
        let press = move |press: &Press, _: &mut Window, cx: &mut App| {
            let apart = press.event.modifiers().secondary(cx);
            open_agent(&of.chat_id, &id, apart, cx);
        };
        el("li").key(agent.id.clone()).child(
            el("button")
                .key("agent")
                .child(print(&mark, 14., None))
                .child(
                    el("span.both")
                        .child(el("span.crew-name").child(agent.name.clone()))
                        .child(el("small").child(helper_now(lane, agent, cx))),
                )
                .press(press),
        )
    });
    Some(el("ul.looked").children(rows.collect::<Vec<_>>()))
}

/// The text of what came of a call, as `came` draws it: one for each element whose text is chosen.
pub fn said(lane: &Rc<Lane>, told: &Told, open: bool, cx: &mut App) -> Vec<Said> {
    let look = cx.look();
    let tool = &told.tool;
    match told.sort {
        Sort::Edit => {
            let Some(message) = lane.message(cx) else {
                return Vec::new();
            };
            let work = lane.work.borrow();
            let edit = work.edit(message, &tool.id);
            let files = edit.into_iter().flat_map(|edit| &edit.files);
            let hunks = files.filter_map(|file| Some((file.hunks.as_ref()?, &file.path)));
            let hunks = hunks.filter(|(hunks, _)| !hunks.is_empty());
            let most = (!open).then_some(CHANGED);
            hunks
                .map(|(hunks, path)| Changed::new(hunks, path, most, &look).said())
                .collect()
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_test_stands_at_its_place() {
        let drawn = |passed, bad: &[usize], all, most| {
            let bad = bad.to_vec();
            let went = each(&Counted { passed, bad, all }, most).into_iter();
            let went = went.map(|went| went.map_or('_', |well| if well { '.' } else { 'F' }));
            went.collect::<String>()
        };
        assert_eq!(drawn(3, &[1], Some(6), 400), ".F..__");
        // Nobody says how many there are.
        assert_eq!(drawn(3, &[1], None, 400), ".F..");
        assert_eq!(drawn(0, &[0, 1, 2], None, 400), "FFF");
        // Where each stands for several, one that failed is seen, and nothing that is to come counts as over.
        let some = drawn(500, &[7], Some(1000), 100);
        assert_eq!(some, format!("F{}{}", ".".repeat(50), "_".repeat(49)));
        assert_eq!(drawn(0, &[], Some(5), 400), "_____");
        assert_eq!(drawn(0, &[0, 1, 2], Some(3), 2), "FF");
        assert_eq!(drawn(0, &[], None, 400), "");
    }
}
