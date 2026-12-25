//! The line of a step: what it did and to what, what it changed, how it went and how long it took. A
//! press on it opens all there is of the step.
use super::{code, items::Sort};
use crate::{
    kit::{El, Press, el, icon, many, nums, time},
    model::{ActivityStatus, FilePatch, Message, Tool},
    work::{
        action::{self, Beside},
        lane::Lane,
        outcome::{self, Outcome},
    },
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
    format!("tool:{}", tool.id).into()
}

/// The sign of an entry, on the line that runs along them all.
pub fn sign(name: &str, faint: bool, going: bool, bad: bool) -> El {
    el("span.sg")
        .class_if(faint, "faint")
        .class_if(going, "going")
        .class_if(bad, "bad")
        .child(el("i.sg-in").child(icon(name, 15.)))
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
    /// What the command is for.
    why: Option<SharedString>,
    /// How long the same command took the last time it ran in this chat, in milliseconds.
    pub before: Option<u64>,
    /// How its tests went, once that was read.
    pub score: Option<super::found::Score>,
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
        let described = tool.detail.clone().filter(|detail| !detail.is_empty());
        let why = sort.runs().then(|| match sort {
            Sort::Test => described.or(Some("Run the tests".into())),
            Sort::Build => described.or(Some("Build it".into())),
            _ => described,
        });
        let waits = outcome::waits(&tool, lane.standing(message, cx));
        let score = (sort == Sort::Test).then(|| super::came::score(lane, message, &tool, cx));
        let ran = sort.runs() && !outcome.aside();
        Some(Self {
            before: ran.then(|| last_time(lane, message, &tool, cx)).flatten(),
            path: action.code && matches!(sort, Sort::Read | Sort::Edit),
            waits,
            why: why.flatten().filter(|_| tool.command.is_some()),
            verb: match sort {
                Sort::Find => action.verb.trim_end_matches(" for").to_owned().into(),
                _ => action.verb,
            },
            what: action.target,
            hint: action.hint,
            sort,
            outcome,
            score: score.flatten(),
            tool,
        })
    }

    /// Whether it did not do what it was for: tests that ran did, whatever they found.
    pub fn is_bad(&self) -> bool {
        self.outcome.failed() && self.score.is_none()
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

    pub fn what(&self) -> Option<SharedString> {
        self.what.clone()
    }

    /// What it acts on, in the letters of code.
    pub fn path(&self) -> El {
        let what = self.what.clone().unwrap_or_default();
        let own = el("code.st-path");
        let own = match self.path {
            true => code::path(own, &what),
            false => own.child(what),
        };
        match &self.hint {
            Some(hint) => own.title(hint.clone()),
            None => own,
        }
    }

    /// The name of the file it is about.
    pub fn name(&self) -> SharedString {
        code::name_of(self.what.as_deref().unwrap_or_default())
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
        let summary = self.tool.output.as_ref()?;
        match self.sort {
            Sort::Read if summary.lines > 0 && !self.outcome.failed() => {
                let fact = self
                    .tool
                    .facts
                    .iter()
                    .find(|fact| fact.label == "Start line");
                let from = fact
                    .and_then(|fact| fact.value.parse::<u64>().ok())
                    .unwrap_or(1);
                Some(match summary.lines {
                    1 => from.to_string(),
                    lines => format!("{from}–{}", from + lines - 1),
                })
            }
            Sort::Find if self.outcome == Outcome::Complete => {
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

/// The line of a step, a button that opens it. `all` are the calls it stands for, whose last is `told`.
pub fn line(told: &Told, all: &[&Tool], lane: &Lane, message: &Message, open: bool) -> El {
    let what = el("span.st-what");
    let what = match (&told.why, &told.what) {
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
    let meta = el("span.st-meta")
        .children(changed.map(|(add, del)| nums(add, del)))
        .children(told.failed())
        .children(against(told).map(|less| el("span.less").child(less)))
        .children((took >= 1.).then(|| el("time").child(time(took))));
    el("button.st-head").expanded(open).child(what).child(meta)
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
