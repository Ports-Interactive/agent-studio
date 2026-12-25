//! What a chat does, as the one light that its row, its tab and Now show: whether it needs its user,
//! works, waits for something, or has ended with something they have not seen. Its shape says as much
//! as its color. An envelope takes its place while a message from another chat waits in it.
use super::{actions, marks, state::lists, watch::watch};
use crate::{
    format::{self, Millis},
    kit::{El, el, icon},
    model::{HasModel, Message, Place, Row, Status, limits},
    reservations::{self, MarkKind},
    work, workflows,
};
use gpui_kit::{App, SharedString};

/// What a chat does now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// It asks its user something.
    Asks,
    /// Its reply failed, and nobody has seen that.
    Failed,
    Works,
    /// It waits for something else, with so much of that left, from 0 to 1.
    Waits(f32),
    /// It ended with something its user has not seen.
    Done,
}

/// A chat's light, and what it is for.
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub state: Option<State>,
    pub why: SharedString,
    /// A message of another chat waits in it.
    pub mail: bool,
}

impl Light {
    /// Whether it needs its user now.
    pub fn needs(&self) -> bool {
        matches!(self.state, Some(State::Asks | State::Failed))
    }

    pub fn draw(&self) -> Option<El> {
        if self.mail && !self.needs() {
            let own = el("span.letter").title("A message from another chat");
            return Some(own.child(icon("mail", 14.)));
        }
        let own = el("i.light").title(self.why.clone());
        Some(match self.state? {
            State::Asks => own.class("needs").child("?"),
            State::Failed => own.class("needs").class("bad").child("!"),
            State::Works => own.class("work"),
            State::Waits(left) => {
                let left = (left.clamp(0., 1.) * 100.).round();
                own.class("wait").own("--left", format!("{left}%"))
            }
            State::Done => own.class("done"),
        })
    }
}

/// How much of the wait until `until` is left, of what a five-hour limit takes at most.
fn left(until: Millis, now: Millis, whole: Millis) -> f32 {
    ((until - now) as f32 / whole.max(1) as f32).clamp(0.04, 1.)
}

const FIVE_HOURS: Millis = 5 * 60 * 60 * 1000;

/// The light of the chat `id`: of a comparison, that of the run that speaks for it.
pub fn of(id: &SharedString, cx: &mut App) -> Light {
    let board = lists(cx).update(cx, |lists, cx| lists.board(cx));
    let watch = watch(cx);
    let model = cx.model().clone();
    let workspace = model.workspace.read(cx);
    let quiet = Light {
        state: None,
        why: SharedString::default(),
        mail: false,
    };
    let Some(row) = workspace.row(id).cloned() else {
        return quiet;
    };
    let now = model.clock.read(cx).now();
    let board = board.borrow();
    let runs: Vec<SharedString> = match board.compared.of(id) {
        Some(comparison) => {
            let runs = comparison.runs.iter();
            runs.map(|run| run.conversation_id.clone()).collect()
        }
        None => vec![id.clone()],
    };
    let voice: Row = board.compared.voice(&row, |id| workspace.row(id), now).clone();
    let mail = board.mail.get(id).is_some_and(|mail| !mail.is_empty());
    drop(board);
    let unread = watch.read(cx).is_unread(id);
    let lit = |state: State, why: String| Light {
        state: Some(state),
        why: why.into(),
        mail,
    };
    let reply = voice.running();
    if reply.is_some_and(Message::awaits_answer) {
        return lit(State::Asks, "Waits for you".into());
    }
    if reply.is_none() && limits::at_limit(&voice, now) {
        let until = limits::limited_until(&voice).unwrap_or(now);
        let why = limits::notes(&voice, now).join(", ");
        return lit(State::Waits(left(until, now, FIVE_HOURS)), why);
    }
    let names: Vec<&str> = runs.iter().map(AsRef::as_ref).collect();
    let marks = reservations::marks(&names, cx);
    let waits = |mark: &&reservations::Mark| {
        matches!(mark.kind, MarkKind::Waiting | MarkKind::Turn) && !mark.measuring
    };
    let waits = marks.iter().find(waits);
    if let Some(waits) = waits {
        return lit(State::Waits(0.5), waits.title.to_string());
    }
    if let Some(reply) = reply {
        if let Some((until, next)) = reply.rests() {
            let until = until as Millis;
            let began = format::parse(&reply.created_at).unwrap_or(now);
            let why = match next {
                Some(next) => format!("Rests: {next}"),
                None => marks::resting_note(until, now),
            };
            return lit(State::Waits(left(until, now, until - began)), why);
        }
        let why = match marks.first() {
            _ if reply.is_compacting() => "Compacting".to_owned(),
            Some(mark) => mark.title.to_string(),
            None => "Working".to_owned(),
        };
        return lit(State::Works, why);
    }
    let monitors = runs.iter().map(|run| work::monitors(run, cx));
    let watches: usize = monitors.map(|own| own.running).sum();
    if watches > 0 {
        let why = match watches {
            1 => "A monitor watches".to_owned(),
            several => format!("{several} monitors watch"),
        };
        return lit(State::Waits(1.), why);
    }
    if let Some(mark) = marks.first() {
        return lit(State::Works, mark.title.to_string());
    }
    if unread {
        let failed = voice.last().is_some_and(|last| last.status == Status::Error);
        return match failed {
            true => lit(State::Failed, "Failed".into()),
            false => lit(State::Done, "New reply".into()),
        };
    }
    let snoozed = actions::snoozed(id, cx).is_some();
    Light {
        state: None,
        why: if snoozed { "Snoozed".into() } else { SharedString::default() },
        mail,
    }
}

/// The light of the workflow or run `id`.
pub fn of_flow(id: &str, cx: &App) -> Light {
    let runs = workflows::running(cx);
    let mut own = runs.iter().filter(|run| run.id == id || run.definition.as_deref() == Some(id));
    let run = own.next_back();
    let (state, why) = match run {
        Some(run) if run.asks => (Some(State::Asks), "Waits for you"),
        Some(run) if run.status == "paused" => (Some(State::Waits(0.5)), "Paused"),
        Some(_) => (Some(State::Works), "Running"),
        None => (None, ""),
    };
    Light {
        state,
        why: why.into(),
        mail: false,
    }
}

/// The chats of Active in the order the list has them, whatever is folded there.
pub fn active_chats(cx: &mut App) -> Vec<SharedString> {
    let board = lists(cx).update(cx, |lists, cx| lists.board(cx));
    let board = board.borrow();
    let group = &board.groups.active;
    let pinned = group.pinned.iter().map(|chat| chat.id.clone());
    let folders = board.folders.iter();
    let folders = folders.map(|(at, place)| &group.sections[*at].folders[*place]);
    let chats = folders.flat_map(|folder| folder.chats.iter().cloned());
    pinned.chain(chats).collect()
}

/// The chats that lie under the row of `id`, which its agent started.
pub fn under(id: &SharedString, cx: &mut App) -> Vec<SharedString> {
    let board = lists(cx).update(cx, |lists, cx| lists.board(cx));
    board.borrow().under.rows.get(id).cloned().unwrap_or_default()
}

fn open(id: &SharedString, cx: &mut App) {
    actions::open(id, cx);
}

/// Opens the chat after the one that shows, or the one before it, as the list has them.
pub fn step(on: bool, cx: &mut App) {
    let all = active_chats(cx);
    if all.is_empty() {
        return;
    }
    let shown = cx.model().nav.read(cx).chat().cloned();
    let at = shown.and_then(|shown| all.iter().position(|id| *id == shown));
    let to = match (at, on) {
        (None, true) => 0,
        (None, false) => all.len() - 1,
        (Some(at), true) => (at + 1) % all.len(),
        (Some(at), false) => (at + all.len() - 1) % all.len(),
    };
    open(&all[to], cx);
}

/// Opens the next chat that needs its user, and answers whether there is one.
pub fn next_that_needs(cx: &mut App) -> bool {
    let all = active_chats(cx).into_iter();
    let all: Vec<_> = all.flat_map(|id| [vec![id.clone()], under(&id, cx)].concat()).collect();
    let need: Vec<SharedString> = all.into_iter().filter(|id| of(id, cx).needs()).collect();
    let shown = cx.model().nav.read(cx).chat().cloned();
    let at = shown.and_then(|shown| need.iter().position(|id| *id == shown));
    let next = need.get(at.map_or(0, |at| (at + 1) % need.len()));
    if let Some(id) = next {
        open(id, cx);
        return true;
    }
    // A workflow may wait for them too.
    let waits = workflows::running(cx).into_iter().find(|run| run.asks);
    let Some(run) = waits else { return false };
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.go(Place::Workflow(run.id.clone()), cx));
    true
}
