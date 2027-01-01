//! The line of a step: what it did and to what, what it changed, how it went and how long it took. A
//! press on it opens all there is of the step.
use super::{code, items::Sort};
use crate::{
    kit::{Child, El, Press, el, icon, many, nums, time},
    model::{ActivityStatus, FilePatch, Message, Tool},
    work::{
        action::{self, Beside},
        lane::{self, Lane},
        looks,
        outcome::{self, Outcome},
        tested::Score,
    },
};
use agent_studio_core::command_reads::{
    Act, Reads, Said, Summary, lines_text, short_path, summary,
};
use gpui_kit::{App, SharedString, Window};
use std::rc::Rc;

/// Opens or closes `name` in the lane.
pub fn flips(
    lane: &Rc<Lane>,
    name: &SharedString,
) -> impl Fn(&Press, &mut Window, &mut App) + use<> {
    let (lane, name) = (lane.clone(), name.clone());
    move |_, _, cx| {
        let open = !lane.is_open(&name, cx);
        lane.set_open(&name, open, cx);
    }
}

/// The name a call is open under.
pub fn opened(tool: &Tool) -> SharedString {
    lane::name_of(&tool.id)
}

/// The sign of an entry, on the line that runs along them all.
pub fn sign(name: &str, faint: bool, going: bool, bad: bool) -> El {
    el("span.sg")
        .class_if(faint, "faint")
        .class_if(going, "going")
        .class_if(bad, "bad")
        .child(el("i.sg-in").child(icon(name, 15.)))
}

/// What some calls looked at, in the letters of code: paths with their folders quieter than their names,
/// and quieter still the numbers of lines and what stands between two.
pub fn looked(summary: &Summary) -> El {
    let mut parts: Vec<Child> = Vec::new();
    for Said { text, quiet } in &summary.said {
        // What a search looks for and what Git is asked are no paths.
        let path = !quiet && !text.starts_with('"') && !text.starts_with("git ");
        let name = text.trim_end_matches('/').rfind('/').filter(|_| path);
        let (faint, plain) = text.split_at(match (quiet, name) {
            (true, _) => text.len(),
            (false, name) => name.map_or(0, |at| at + 1),
        });
        if !faint.is_empty() {
            parts.push(el("i").child(faint.to_owned()).into());
        }
        if !plain.is_empty() {
            parts.push(plain.to_owned().into());
        }
    }
    let own = el("code.st-read").children(parts);
    own.title(summary.whole.clone()).says(summary.text())
}

/// What a call of the lane is, as far as its line tells.
pub struct Told {
    pub tool: Tool,
    pub sort: Sort,
    pub outcome: Outcome,
    pub waits: bool,
    verb: SharedString,
    what: Option<SharedString>,
    /// What it acts on is a path.
    path: bool,
    hint: Option<SharedString>,
    /// What it looked at, where that is all it did.
    pub reads: Option<Reads>,
    looked: Option<Summary>,
    /// What the command is for.
    why: Option<SharedString>,
    /// How long the same command took the last time it ran in this chat, in milliseconds.
    pub before: Option<u64>,
    /// How its tests went, once that was read.
    pub score: Option<Rc<Score>>,
}

impl Told {
    pub fn of(lane: &Lane, message: &Message, at: usize, cx: &App) -> Option<Self> {
        let tool = lane.call(message, at)?.into_owned();
        let sort = Sort::of(&tool);
        let outcome = lane.outcome(message, &tool, cx);
        let folder = lane.folder(cx);
        let beside = Beside {
            folder: folder.as_deref(),
            new_file: is_new(lane, message, &tool),
            ..Beside::default()
        };
        // What failed or was stopped says so at the end of its line.
        let said = match outcome {
            Outcome::Error | Outcome::Cancelled => Outcome::Complete,
            outcome => outcome,
        };
        let action = action::action(&tool, said, &beside);
        let reads = sort.looks().then_some(&tool).and_then(looks::looks);
        // The lines of one file alone stand beside its path, which gives way to them.
        let one = reads.as_ref().and_then(|reads| match &*reads.looks {
            [look] if look.act == Act::Read => {
                Some(short_path(look.path.as_deref()?, folder.as_deref()))
            }
            _ => None,
        });
        let command = tool.command.is_some();
        let looked = reads.as_ref().filter(|_| command && one.is_none());
        let looked = looked.and_then(|reads| summary(reads, folder.as_deref()));
        let described = tool.detail.clone().filter(|detail| !detail.is_empty());
        let why = sort.runs().then(|| match sort {
            Sort::Test => described.or(Some("Run the tests".into())),
            Sort::Build => described.or(Some("Build it".into())),
            _ => described,
        });
        let why = why.flatten().or_else(|| looks::purpose(&tool).cloned());
        let waits = outcome::waits(&tool, message.status);
        let score = (sort == Sort::Test).then(|| super::came::score(lane, message, &tool, cx));
        let ran = sort.runs() && !outcome.aside();
        Some(Self {
            before: ran.then(|| last_time(lane, message, &tool, cx)).flatten(),
            path: one.is_some() || action.code && sort == Sort::Edit,
            looked,
            waits,
            why: why.filter(|_| command),
            verb: match sort {
                Sort::Find => action.verb.trim_end_matches(" for").to_owned().into(),
                _ => action.verb,
            },
            what: one.map(SharedString::from).or(action.target),
            hint: action.hint,
            reads,
            sort,
            outcome,
            score: score.flatten(),
            tool,
        })
    }

    /// Whether it did not do what it was for. Tests that ran did, and how many failed says more, unless none did and the
    /// command failed all the same.
    pub fn is_bad(&self) -> bool {
        let found = self.score.as_ref().map_or(0, |own| own.counted.failed());
        self.outcome.failed() && found == 0
    }

    pub fn runs(&self) -> bool {
        self.outcome == Outcome::Running && !self.waits
    }

    pub fn icon(&self) -> &'static str {
        self.sort.icon(&self.tool)
    }

    /// How long it took, once that is worth telling.
    fn took(&self) -> Option<f64> {
        let took = self.tool.own_elapsed()?;
        (took >= 1000 && !self.waits && !self.outcome.aside()).then_some(took as f64 / 1000.)
    }

    pub fn verb(&self) -> SharedString {
        self.verb.clone()
    }

    /// What it acts on, with the lines of a file it read.
    pub fn what(&self) -> Option<SharedString> {
        match self.lines() {
            Some(lines) => Some(format!("{} {lines}", self.what.as_ref()?).into()),
            None => self.what.clone(),
        }
    }

    /// The lines of the one file it read, where they are known.
    fn lines(&self) -> Option<String> {
        let reads = self.reads.as_ref().filter(|_| !self.outcome.failed())?;
        let lines = match &*reads.looks {
            [look] if look.act == Act::Read && look.path.is_some() => lines_text(&look.lines),
            _ => return None,
        };
        (!lines.is_empty()).then_some(lines)
    }

    /// What it acts on, in the letters of code.
    pub fn path(&self) -> El {
        if let Some(looked) = &self.looked {
            return self::looked(looked);
        }
        let what = self.what.clone().unwrap_or_default();
        let own = el("code.st-path");
        let own = match self.path {
            true => code::path(own, &what).says(what),
            false => own.child(el("span").child(what)),
        };
        match &self.hint {
            Some(hint) => own.title(hint.clone()),
            None => own,
        }
    }

    /// Whether its line says `text` already.
    pub fn says(&self, text: &str) -> bool {
        self.why.as_deref() == Some(text) || self.what.as_deref() == Some(text)
    }

    /// That it did not go well, beside its line.
    pub fn failed(&self) -> Option<El> {
        let say = |text: &'static str| Some(el("b.del").child(text));
        let quiet = |text: &'static str| Some(el("span").child(text));
        match self.outcome {
            Outcome::Error => say("failed").filter(|_| self.is_bad()),
            Outcome::Blocked => say("blocked"),
            Outcome::Cancelled => quiet("stopped"),
            Outcome::Unknown => quiet("outcome unknown"),
            Outcome::Background => quiet("in the background"),
            Outcome::Left => quiet("left running"),
            Outcome::Running => quiet("waits").filter(|_| self.waits),
            Outcome::Complete => None,
        }
    }

    /// What a look brought, in a few words.
    pub fn brought(&self, places: Option<usize>) -> Option<String> {
        if self.sort == Sort::Read {
            return self.lines();
        }
        let summary = self.tool.output.as_ref()?;
        match self.sort {
            // How many lines a command prints says little of how many places it found.
            Sort::Find if self.outcome == Outcome::Complete && self.tool.command.is_none() => {
                let count = places.unwrap_or(summary.lines as usize);
                Some(many(count, "place", "places"))
            }
            _ => None,
        }
    }
}

/// Whether the call made the file it wrote.
fn is_new(lane: &Lane, message: &Message, tool: &Tool) -> bool {
    let work = lane.work.borrow();
    let edit = work.edit(message, &tool.id);
    edit.is_some_and(|edit| edit.files.len() == 1 && edit.files[0].kind == "added")
}

/// The line of a step, a button where it opens to something, as `open` tells of. `all` are the calls it
/// stands for, whose last is `told`.
pub fn line(told: &Told, all: &[&Tool], lane: &Lane, message: &Message, open: Option<bool>) -> El {
    let what = el("span.st-what");
    let what = match (&told.why, &told.what) {
        (Some(why), Some(_)) if told.reads.is_some() => {
            what.child(el("b").child(why.clone())).child(told.path())
        }
        (Some(why), Some(command)) => {
            let own = el("code").child(command.clone());
            what.child(el("b").child(why.clone()))
                .child(match &told.hint {
                    Some(hint) => own.title(hint.clone()),
                    None => own,
                })
        }
        (_, own) => what
            .child(el("span").child(told.verb.clone()))
            .children(own.is_some().then(|| told.path())),
    };
    let what = what.children(told.brought(None).map(|text| el("small").child(text)));
    // Lines added and removed, by every change of the file together.
    let changed = (told.sort == Sort::Edit).then(|| {
        let work = lane.work.borrow();
        let files = all.iter().filter_map(|tool| work.edit(message, &tool.id));
        counts(files.flat_map(|edit| &edit.files))
    });
    let changed = changed.filter(|(add, del)| add + del > 0);
    let took: f64 = match all.len() {
        1 => told.took().unwrap_or(0.),
        _ => {
            let all = all.iter().filter_map(|tool| tool.own_elapsed());
            all.sum::<u64>() as f64 / 1000.
        }
    };
    // How it did against the last time gives way before what it is for does: so both stand together, with how it
    // went between them.
    let mut failed = told.failed();
    let what = match against(told) {
        Some(less) => {
            let how = failed.take().map(|own| own.class("how"));
            what.children(how).child(el("span.less").child(less))
        }
        None => what,
    };
    let meta = el("span.st-meta")
        .children(changed.map(|(add, del)| nums(add, del)))
        .children(failed)
        .children((took >= 1.).then(|| el("time").child(time(took))));
    match open {
        Some(open) => el("button.st-head").expanded(open).child(what).child(meta),
        // Read as one line, as the button is.
        None => {
            let own = el("div.st-head").role("label").child(what).child(meta);
            let says = own.words(true);
            own.says(says)
        }
    }
}

/// How many lines some files gained and lost.
pub fn counts<'a>(files: impl Iterator<Item = &'a FilePatch>) -> (usize, usize) {
    let hunks = files.flat_map(|file| file.hunks.iter().flatten());
    let lines = hunks.flat_map(|hunk| &hunk.lines);
    lines.fold((0, 0), |(add, del), line| match line.as_bytes().first() {
        Some(b'+') => (add + 1, del),
        Some(b'-') => (add, del + 1),
        _ => (add, del),
    })
}

/// How long the command of `tool` took the last time it ran in this chat, in milliseconds.
fn last_time(lane: &Lane, message: &Message, tool: &Tool, cx: &App) -> Option<u64> {
    let command = tool.command.as_ref()?;
    let same = |own: &&Tool| {
        own.id != tool.id
            && own.command.as_ref() == Some(command)
            && matches!(own.status, ActivityStatus::Complete | ActivityStatus::Error)
            && own.own_elapsed().is_some_and(|took| took > 1000)
    };
    let messages = &lane.of.chat.read(cx).messages;
    let at = messages.iter().rposition(|own| own.id == message.id)?;
    let mut before = message.tools().rev().skip_while(|own| own.id != tool.id);
    let here = before.find(same);
    let found = here.or_else(|| {
        let earlier = messages[..at].iter().rev();
        earlier.flat_map(|own| own.tools().rev()).find(same)
    });
    found?.own_elapsed()
}

/// A finished command against the last time it ran.
fn against(told: &Told) -> Option<String> {
    if !matches!(told.outcome, Outcome::Complete | Outcome::Error) {
        return None;
    }
    let by = (told.before? as i64 - told.tool.own_elapsed()? as i64) as f64 / 1000.;
    Some(match by.abs() < 1. {
        true => "as fast as last time".into(),
        false => {
            let how = if by > 0. { "faster" } else { "slower" };
            format!("{} {how} than last time", time(by.abs().round()))
        }
    })
}
