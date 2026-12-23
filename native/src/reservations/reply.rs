//! What a running reply shows of this computer (MessageView.svelte): the card of what it waits for and
//! that of what it has under way, at the end of its live work, where a reader who follows the chat
//! sees them, and what its heading says meanwhile.
use super::{
    active::{self, Active, active},
    active_card::ActiveCard,
    hold::{self, Hold, hold},
    hold_card::HoldCard,
    title,
};
use crate::{
    chat::{Of, Piece},
    model::{ActivityStatus, HasModel, Message},
};
use gpui_kit::{App, IntoElement, SharedString};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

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

/// What a running reply waits for or has under way on this computer, at the end of its live work.
/// While its agent waits in a call, the first of them stands in place of that call's row
/// (`takes_row`).
pub fn pieces(of: &Of, cx: &mut App) -> Vec<Piece> {
    let shown = Shown::of(of, cx);
    let hold = shown.hold.map(|hold| {
        let key = of.key("hold");
        let (id, own, hold) = (key.clone(), of.chat_id.clone(), Rc::new(hold));
        Piece::new(key, version(&hold), move |_, _| {
            HoldCard {
                id: id.clone().into(),
                hold: hold.clone(),
                own: own.clone(),
            }
            .into_any_element()
        })
    });
    let under_way = (!shown.under_way.is_empty()).then(|| {
        let key = of.key("under-way");
        let (id, items) = (key.clone(), Rc::new(shown.under_way));
        Piece::new(key, version(&items), move |_, _| {
            ActiveCard {
                id: id.clone().into(),
                items: items.clone(),
            }
            .into_any_element()
        })
    });
    let pieces = match shown.call {
        Some(_) => [hold, under_way],
        None => [under_way, hold],
    };
    pieces.into_iter().flatten().collect()
}

/// What `super::cards` answers.
#[cfg(any(feature = "pictures", feature = "checks"))]
pub(super) fn cards(
    name: &'static str,
    now: &crate::model::reservations::Snapshot,
    chat: &str,
    cx: &App,
) -> Vec<gpui_kit::AnyElement> {
    let hold = hold(now, chat, &|id| title(id, cx)).map(|hold| {
        HoldCard {
            id: name.into(),
            hold: Rc::new(hold),
            own: chat.to_owned().into(),
        }
        .into_any_element()
    });
    let items = active(now, chat);
    let under_way = (!items.is_empty()).then(|| {
        ActiveCard {
            id: name.into(),
            items: Rc::new(items),
        }
        .into_any_element()
    });
    [hold, under_way].into_iter().flatten().collect()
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
