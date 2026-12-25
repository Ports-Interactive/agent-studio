//! What a running reply shows of this computer (MessageView.svelte): the card of what it waits for and
//! that of what it has under way, at the end of its live work, where a reader who follows the chat
//! sees them, and what its heading says meanwhile.
use super::{
    active::{self, Active, active, turn_note},
    hold::{self, Hold, hold},
    title,
    words::{plain, sentence, short_label},
};
use crate::{
    chat::{Of, Piece},
    frame,
    kit::{El, el, soft, time},
    model::{ActivityStatus, HasModel, Message},
};
use gpui_kit::{App, IntoElement, SharedString};
use std::hash::{DefaultHasher, Hash, Hasher};

/// What a running reply waits for and has under way here.
#[derive(Default)]
struct Shown {
    hold: Option<Hold>,
    under_way: Vec<Active>,
    /// Its agent's call that waits (`pc_wait`), whose row a card takes.
    call: Option<SharedString>,
    /// It waits for nothing but its branch's arrival.
    arrives: bool,
}

/// The call of the reply's own agent that waits on this computer now.
fn waiting_call(reply: &Message) -> Option<SharedString> {
    let call = reply.tools().rfind(|tool| {
        tool.status == ActivityStatus::Running
            && tool.parent_id.is_none()
            && (tool.operation.as_deref() == Some("pcWait") || tool.name == "Wait for the computer")
    })?;
    Some(call.id.clone())
}

impl Shown {
    fn of(of: &Of, cx: &App) -> Self {
        let standing = cx.model().reservations.read(cx);
        let reply = of.read(cx);
        let Some(reply) = reply
            .filter(|reply| standing.names(&of.chat_id) && reply.is_reply() && reply.is_running())
        else {
            return Self::default();
        };
        let now = standing.now();
        let hold = hold(now, &of.chat_id, &|id| title(id, cx));
        let under_way = active(now, &of.chat_id);
        let rides = under_way
            .iter()
            .any(|item| item.kind == active::Kind::Train);
        let call = (hold.is_some() || rides)
            .then(|| waiting_call(reply))
            .flatten();
        // A chat whose own measurement waits for its window waits only while its agent does: before
        // that it may still build what it measures.
        let hold = hold.filter(|hold| hold.kind != hold::Kind::Window || call.is_some());
        let arrives = hold.is_none() && call.is_some() && rides;
        Self {
            // A call that waits for neither keeps its row.
            call: call.filter(|_| hold.is_some() || arrives),
            hold,
            under_way,
            arrives,
        }
    }
}

/// A number for what a card is made of, the names in it included.
fn version(of: &impl std::fmt::Debug) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{of:?}").hash(&mut hasher);
    hasher.finish()
}

/// What a running reply waits for on this computer, and what it holds of it: that others wait for a
/// measurement or a turn of its own. What it builds and runs its step says.
pub fn pieces(of: &Of, cx: &mut App) -> Vec<Piece> {
    let shown = Shown::of(of, cx);
    let held = shown.under_way.into_iter().filter(|item| match item.kind {
        active::Kind::Measuring | active::Kind::Train | active::Kind::Turn => true,
        active::Kind::Build | active::Kind::Tests | active::Kind::Game => false,
    });
    let held = held.map(|item| {
        let key = of.key(format_args!("holds/{}", item.id));
        let name = key.clone();
        Piece::new(key, version(&item), move |_, cx| {
            holds(&name, &item, cx).into_any_element()
        })
    });
    let mut pieces: Vec<Piece> = held.collect();
    pieces.extend(shown.hold.map(|hold| {
        let key = of.key("hold");
        let (name, own) = (key.clone(), of.chat_id.clone());
        Piece::new(key, version(&hold), move |_, cx| {
            waits(&name, &hold, &own, cx).into_any_element()
        })
    }));
    pieces
}

/// Opens what runs on this computer, and what waits there.
fn what_runs(name: &SharedString) -> El {
    let button = soft("What runs").key(format!("{name}/what-runs"));
    button.press(|_, _, cx| frame::go_usage("computer", cx))
}

/// What it waits for: why, what for, and who holds that up.
fn waits(name: &SharedString, hold: &Hold, own: &SharedString, cx: &mut App) -> El {
    let what = hold.facts.iter().find(|fact| fact.wide);
    let place = hold.facts.iter().find(|fact| fact.label == "Place");
    let holder = hold.holder.as_ref().map(|holder| {
        let who = title(&holder.chat, cx);
        match holder.purpose.is_empty() {
            true => format!("{who} {}", holder.does),
            false => format!("{who} {}: {}", holder.does, plain(&holder.purpose)),
        }
    });
    let work = hold.work.first().map(|work| {
        let who = work.chat.as_ref().filter(|chat| *chat != own);
        let does = plain(&short_label(&work.label));
        match who {
            Some(chat) => format!("{}: {does}", title(chat, cx)),
            None => does,
        }
    });
    let waited = holder.or(work).or(place.map(|place| match &*place.value {
        "First" | "Next" => "The first in line".to_owned(),
        value => format!("{value} in line"),
    }));
    let note = hold.turn.as_ref().and_then(|turn| turn_note(turn, cx.clock()));
    let small = |text: String| el("small").child(text);
    let since = hold.since.map(|at| (cx.clock() - at).max(0) as f64 / 1000.);
    let light = match hold.ready {
        true => el("i.light.work"),
        false => el("i.light.wait"),
    };
    el("div.hold")
        .key(name.clone())
        .role("status")
        .child(light)
        .child(
            el("span")
                .child(el("b").child(hold.heading.clone()))
                .children(what.map(|what| el("code").child(plain(&short_label(&what.value)))))
                .children(waited.map(small))
                .children(hold.reason.as_ref().map(|reason| small(plain(reason))))
                .children(note.map(|note| small(sentence(&note)))),
        )
        .children(since.map(|since| el("time").child(time(since))))
        .child(what_runs(name))
}

/// What it holds that others wait for.
fn holds(name: &SharedString, item: &Active, cx: &mut App) -> El {
    let since = item.since.map(|at| (cx.clock() - at).max(0) as f64 / 1000.);
    let purpose = item.purpose.as_ref().filter(|purpose| !purpose.is_empty());
    let note = item.turn.as_ref().and_then(|turn| turn_note(turn, cx.clock()));
    let small = |text: String| el("small").child(text);
    el("div.hold")
        .key(name.clone())
        .role("status")
        .child(el("i.light.work"))
        .child(
            el("span")
                .child(el("b").child(item.heading.clone()))
                .children(purpose.map(|purpose| small(plain(purpose))))
                .children(note.map(|note| small(sentence(&note)))),
        )
        .children(since.map(|since| el("time").child(time(since))))
        .child(what_runs(name))
}

/// What `super::cards` answers.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub(super) fn cards(
    name: &'static str,
    now: &crate::model::reservations::Snapshot,
    chat: &str,
    cx: &mut App,
) -> Vec<gpui_kit::AnyElement> {
    let hold = hold(now, chat, &|id| title(id, cx));
    let (name, own) = (SharedString::from(name), SharedString::from(chat.to_owned()));
    let mut drawn: Vec<gpui_kit::AnyElement> = active(now, chat)
        .iter()
        .map(|item| holds(&format!("{name}/{}", item.id).into(), item, cx).into_any_element())
        .collect();
    drawn.extend(hold.map(|hold| waits(&name, &hold, &own, cx).into_any_element()));
    drawn
}

/// The call of a running reply whose row the first of `pieces` takes the place of, where one does:
/// `work` leaves that row out and puts the piece there, and the others at the end.
pub fn takes_row(of: &Of, cx: &App) -> Option<SharedString> {
    Shown::of(of, cx).call
}

/// What a running reply's heading says in place of Responding, unless it waits for its user.
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub says: SharedString,
    pub sign: LiveSign,
}

/// What stands before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveSign {
    /// An hourglass, all of it in the warning color.
    Waits,
    /// An hourglass in the color of a reply at work: what it waited for is free.
    Ready,
    /// The spinner of a reply at work.
    Runs,
}

pub fn live_label(of: &Of, cx: &App) -> Option<Live> {
    let shown = Shown::of(of, cx);
    if let Some(hold) = shown.hold {
        return Some(Live {
            says: hold.heading,
            sign: if hold.ready {
                LiveSign::Ready
            } else {
                LiveSign::Waits
            },
        });
    }
    let mut under_way = shown.under_way.into_iter();
    let rides = under_way.find(|item| item.kind == active::Kind::Train);
    rides.filter(|_| shown.arrives).map(|rides| Live {
        says: rides.heading,
        sign: LiveSign::Runs,
    })
}
