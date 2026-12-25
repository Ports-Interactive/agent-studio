//! What a finished reply took and changed, in one quiet line that opens the side panel, and what can be
//! done with it.
use super::{
    told_time, took,
    tree::{Leaf, leaf},
};
use crate::{
    chat::{Of, is_pointed},
    composer,
    frame::{self, At},
    history,
    kit::{El, copy, el, ib, many, minus},
    look::arranged::Tab,
    model::{HasModel, Message, Status},
    ui::made_of,
    usage,
    work::{self, plan::progress, timeline::answer},
};
use gpui_kit::{App, Window};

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
    failed && last && !of.read_only && !others && !busy
}

/// Whether the reply `of` can be tried again.
pub fn retries(of: &Of, cx: &App) -> bool {
    let busy = of.chat.read(cx).running().is_some();
    of.read(cx)
        .is_some_and(|message| retried(of, message, busy, cx))
}

/// The line under the reply, once it ended.
pub fn after(of: &Of, cx: &mut App) -> Option<Leaf> {
    let message = of.read(cx).filter(|message| !message.is_running())?;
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

fn fill(of: &Of, line: El, cx: &mut App) -> El {
    let edited = work::edited_by(of, cx);
    let Some(message) = of.read(cx) else {
        return line;
    };
    let offers = Offers::of(of, message, cx);
    let spent = usage::spend(of.chat.read(cx), message, cx);
    let stopped = message.status == Status::Cancelled;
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
    let known = taken.is_some() || cost.is_some();
    let time = known.then(|| {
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
    let memories = edited.memories.files.len();
    let remembered = (memories > 0).then(|| {
        el("button")
            .key(key("memories"))
            .title("What it wrote down for later")
            .child(many(memories, "memory", "memories"))
            .press(show(Tab::Changes, Some("memories")))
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
        .children(remembered)
        .children(steps)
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
