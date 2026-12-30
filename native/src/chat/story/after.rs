//! What a finished reply took and changed, in one quiet line that opens the side panel, and what can be
//! done with it. Below that stand the skills it used and the memories it wrote, by name.
use super::{
    told_time, took,
    tree::{Leaf, leaf},
};
use crate::{
    chat::{Of, is_pointed},
    composer,
    frame::{self, At},
    history,
    kit::{El, copy, el, ib, icon, many, minus, nums},
    look::arranged::Tab,
    model::{HasModel, Message, Status},
    panel::{at_memory, at_skill, moment_name},
    ui::made_of,
    usage,
    work::{
        self,
        changes::ChangeKind,
        known::{self, Known, Written},
        plan::progress,
        timeline::answer,
    },
};
use gpui_kit::{App, SharedString, Window};

/// How many names of written memories the line says, and how many its hint tells of any.
const NAMED: usize = 4;
const TOLD: usize = 12;

/// What a reply takes from its reader now.
#[derive(Clone, Copy, Debug, Hash, PartialEq)]
struct Offers {
    undone: bool,
    undo: bool,
    fork: bool,
    retry: bool,
    /// What the chat was cannot change now: a reply of it runs, messages wait for that, or it changes
    /// already.
    busy: bool,
}

impl Offers {
    fn of(of: &Of, message: &Message, cx: &App) -> Self {
        let chat = of.chat.read(cx);
        let busy = chat.running().is_some();
        let settings = cx.model().workspace.read(cx).settings();
        let mut waiting = settings.queued_messages.iter();
        let waits =
            waiting.any(|queued| queued.conversation_id == of.chat_id && queued.held != Some(true));
        let edits = message.file_changes.as_ref();
        let edits = edits.is_some_and(|changes| !changes.edits.is_empty());
        let ours = !of.read_only;
        Self {
            undone: message.all_undone(),
            undo: ours && edits && message.run_id.is_some() && !message.all_undone(),
            fork: ours,
            retry: retried(of, message, busy, cx),
            busy: busy || waits || history::is_busy(&of.chat_id, cx),
        }
    }
}

/// Whether the message before a reply that failed or was stopped can be answered again: the last of its
/// chat, and one the user sent rather than another chat or a report of background work.
fn retried(of: &Of, message: &Message, busy: bool, cx: &App) -> bool {
    let messages = &of.chat.read(cx).messages;
    let last = messages.last().is_some_and(|last| last.id == message.id);
    let before = messages.len().checked_sub(2).map(|at| &messages[at]);
    let others = before.is_some_and(|sent| sent.from_chat.is_some() || sent.from_work.is_some());
    let failed = matches!(message.status, Status::Error | Status::Cancelled);
    // One that a stop cut off goes on from there, rather than answering its message anew.
    let failed = failed && message.cut_off().is_none();
    failed && last && !of.read_only && !others && !busy
}

/// Whether the reply `of` can be tried again.
pub fn retries(of: &Of, cx: &App) -> bool {
    let busy = of.chat.read(cx).running().is_some();
    of.read(cx)
        .is_some_and(|message| retried(of, message, busy, cx))
}

/// The line under what a sub-agent came to: how it ended where it did not finish, how long it took and
/// how many calls it made. The rest that can be done with a reply is done with that of its chat.
fn of_sub_agent(of: &Of, message: &Message, cx: &App) -> Leaf {
    let ended = of.chat.read(cx).ended.get(&of.message).copied();
    let taken = message.duration_ms.map(|_| told_time(took(message, 0)));
    let calls = message.tools().filter(|tool| {
        // The one that stands for those it started is none it made.
        tool.parent_id.is_none() && tool.agents.is_empty()
    });
    let calls = Some(calls.count()).filter(|count| *count > 0);
    let calls = calls.map(|count| many(count, "call", "calls"));
    let text = answer(message).into_owned();
    let (own, version) = (of.clone(), made_of((message.changes, ended)));
    let draw = move |line: El, _: &mut Window, cx: &mut App| {
        let text = text.clone();
        let copies = (!text.is_empty()).then(|| {
            ib("copy", "Copy")
                .key(own.key("after/copy"))
                .press(move |_, _, cx| copy(text.clone(), cx))
        });
        let said = [taken.clone(), calls.clone()].into_iter().flatten();
        line.children(ended.map(|ended| el("span.stopped").child(ended)))
            .child(el("span.took").children(said.map(|own| el("span").child(own))))
            .child(
                el("span.hovered")
                    .class_if(is_pointed(&own.message, cx), "on")
                    .children(copies),
            )
    };
    leaf(of.key("after"), version, || el("div.after"), draw).shows_more(of.message.clone())
}

/// The line under the reply, once it ended.
pub fn after(of: &Of, cx: &mut App) -> Option<Leaf> {
    let message = of.read(cx).filter(|message| !message.is_running())?;
    if of.within(cx).is_some() {
        return Some(of_sub_agent(of, message, cx));
    }
    let version = made_of((message.changes, Offers::of(of, message, cx)));
    let own = of.clone();
    let line = leaf(
        of.key("after"),
        version,
        || el("div.after"),
        move |line, _, cx| fill(&own, line, cx),
    );
    Some(line.shows_more(of.message.clone()))
}

/// Some names, one below the other, and how many more there are.
fn names<'a>(all: impl Iterator<Item = &'a SharedString>) -> String {
    let all: Vec<&str> = all.map(|name| name.as_ref()).collect();
    let mut told = all[..all.len().min(TOLD)].join("\n");
    if all.len() > TOLD {
        told.push_str(&format!("\nand {} more", all.len() - TOLD));
    }
    told
}

/// Shows what the reply knew in the side panel, or one of these.
fn shows(at: At) -> impl Fn(&crate::kit::Press, &mut Window, &mut App) + 'static {
    move |_, _, cx| frame::show_in_panel(Tab::Context, Some(at.clone()), cx)
}

/// What leads to the memories the reply only opened, and how many they are in words.
fn opened(of: &Of, known: &Known) -> (El, String) {
    let own = el("button")
        .key(of.key("after/read"))
        .title(names(known.read.iter().map(|own| &own.name)))
        .press(shows(At::of("reply", of.message.clone())));
    (own, many(known.read.len(), "memory read", "memories read"))
}

/// The line below that, for a reply that used a skill or wrote a memory.
pub fn knew(of: &Of, cx: &mut App) -> Option<Leaf> {
    if of.within(cx).is_some() {
        return None;
    }
    let message = of.read(cx).filter(|message| !message.is_running())?;
    let version = message.changes;
    if !known::of_reply(of, cx).is_named() {
        return None;
    }
    let own = of.clone();
    let draw = move |line: El, _: &mut Window, cx: &mut App| {
        let known = known::of_reply(&own, cx);
        line.children(named(&own, &known))
    };
    Some(leaf(of.key("knew"), version, || el("div.after.knew"), draw))
}

/// What became of a memory, after its name.
fn became(own: &Written) -> Option<El> {
    match own.file.kind {
        ChangeKind::Added => Some(el("small").child("New")),
        ChangeKind::Deleted => Some(el("small.gone").child("Deleted")),
        _ => {
            let (added, removed) = own.file.counts?;
            Some(nums(added as usize, removed as usize))
        }
    }
}

fn named(of: &Of, known: &Known) -> Vec<El> {
    let mut all: Vec<El> = Vec::new();
    let when = |what: &str, at: Option<u64>| match at {
        Some(at) => format!("{what}, {}", moment_name(at)),
        None => what.to_owned(),
    };
    let called = known::names_of(known.skills.iter());
    // Two that nothing tells apart are two all the same.
    let nth = |name: &str, at: usize| {
        let before = known.skills[..at].iter();
        match before.filter(|own| own.name == name).count() {
            0 => String::new(),
            before => format!("/{before}"),
        }
    };
    for (at, (skill, name)) in known.skills.iter().zip(called).enumerate() {
        all.push(
            el("button")
                .key(of.key(format_args!("after/skill/{name}{}", nth(&skill.name, at))))
                .title(when("Skill", skill.at))
                .children((at == 0).then(|| icon("sparkles", 14.)))
                .child(el("span").child(name))
                .press(shows(at_skill(&of.message, &skill.named()))),
        );
    }
    let wrote: Vec<&Written> = known.named().collect();
    for (at, own) in wrote.iter().take(NAMED).enumerate() {
        // Of one that is gone only the lines it had are there to show.
        let leads = match own.file.kind {
            ChangeKind::Deleted => At::of("reply", of.message.clone()),
            _ => at_memory(&of.message, &own.memory.path),
        };
        all.push(
            el("button")
                .key(of.key(format_args!("after/wrote/{}", own.memory.name)))
                .title(when("Written", own.memory.at))
                .children((at == 0).then(|| icon("brain", 14.)))
                .child(el("span").child(own.memory.name.clone()))
                .children(became(own))
                .press(shows(leads)),
        );
    }
    if wrote.len() > NAMED {
        let more = wrote[NAMED..].iter().map(|own| &own.memory.name);
        all.push(
            el("button")
                .key(of.key("after/wrote"))
                .title(names(more))
                .child(format!("{} more", wrote.len() - NAMED))
                .press(shows(At::of("reply", of.message.clone()))),
        );
    }
    if !known.read.is_empty() {
        let (own, says) = opened(of, known);
        // The icon tells what is counted where no name beside it does.
        all.push(
            own.says(says)
                .children(wrote.is_empty().then(|| icon("brain", 14.)))
                .child(format!("{} read", known.read.len())),
        );
    }
    all
}

fn fill(of: &Of, line: El, cx: &mut App) -> El {
    let edited = work::edited_by(of, cx);
    let known = known::of_reply(of, cx);
    let Some(message) = of.read(cx) else {
        return line;
    };
    let offers = Offers::of(of, message, cx);
    let spent = usage::spend(of.chat.read(cx), message, cx);
    let stopped = message.status == Status::Cancelled && message.cut_off().is_none();
    let taken = message.duration_ms.map(|_| told_time(took(message, 0)));
    let files = &edited.files.files;
    let counts = files.iter().filter_map(|file| file.counts);
    let (add, del) = counts.fold((0, 0), |(add, del), own| (add + own.0, del + own.1));
    let plan = progress(message);
    let (text, run) = (answer(message).into_owned(), message.run_id.clone());
    let show = |tab: Tab, kind: Option<&'static str>| {
        let id = of.message.clone();
        move |_: &crate::kit::Press, _: &mut Window, cx: &mut App| {
            let at = kind.map(|kind| At::of(kind, id.clone()));
            frame::show_in_panel(tab, at, cx);
        }
    };
    let key = |part: &str| of.key(format_args!("after/{part}"));
    let cost = spent.cost();
    let time = (taken.is_some() || cost.is_some()).then(|| {
        el("button")
            .key(key("time"))
            .title("Time and cost")
            .children(taken)
            .children(cost.map(|cost| el("span").child(cost)))
            .press(show(Tab::Work, Some("time")))
    });
    let changed = (!files.is_empty()).then(|| {
        el("button")
            .key(key("files"))
            .title("Its changes")
            .child(many(files.len(), "file", "files"))
            .children((add > 0).then(|| el("b.add").child(format!("+{add}"))))
            .children((del > 0).then(|| el("b.del").child(minus(del as usize))))
            .press(show(Tab::Changes, Some("reply")))
    });
    // What it only opened stands here where nothing is named below.
    let read = (!known.read.is_empty() && !known.is_named()).then(|| {
        let (own, says) = opened(of, &known);
        own.child(says)
    });
    let steps = plan.map(|plan| {
        el("button")
            .key(key("plan"))
            .title("Its plan")
            .child(format!("Plan {}/{}", plan.count, plan.total))
            .press(show(Tab::Work, Some("plan")))
    });
    let (chat, message) = (of.chat_id.clone(), of.message.clone());
    let copies = ib("copy", "Copy")
        .key(key("copy"))
        .press(move |_, _, cx| copy(text.clone(), cx));
    let forks = offers.fork.then(|| {
        let (chat, message) = (chat.clone(), message.clone());
        ib("git-fork", "Fork from here")
            .key(key("fork"))
            .disabled(history::is_busy(&chat, cx))
            .press(move |_, _, cx| history::fork(&chat, Some(&message), cx))
    });
    let undoes = offers.undo.then(|| {
        let chat = chat.clone();
        ib("undo-2", "Undo edits")
            .key(key("undo"))
            .disabled(offers.busy)
            .press(move |_, _, cx| history::undo_files(&chat, run.as_ref(), cx))
    });
    let again = offers.retry.then(|| {
        let goes = composer::can_send(&chat, cx);
        el("button")
            .key(key("retry"))
            .disabled(!goes)
            .child("Retry")
            .press(move |_, _, cx| composer::retry(&chat, cx))
    });
    line.children(stopped.then(|| el("span.stopped").child("Stopped")))
        .children(time)
        .children(changed)
        .children(steps)
        .children(read)
        .children(
            offers
                .undone
                .then(|| el("span.stopped").child("Edits undone")),
        )
        .children(again)
        .child(
            el("span.hovered")
                .class_if(is_pointed(&of.message, cx), "on")
                .child(copies)
                .children(forks)
                .children(undoes),
        )
}
