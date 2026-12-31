//! What a chat waits for on this computer, and who holds that up (`pcHold` in
//! src/lib/pc-reservations.ts): the computer another chat reserved, its own measurement's window, a
//! place in line, a build slot, room to run, its turn at a name or a merge train. Once a wait ends,
//! what it waited for is under way (active.rs).
use super::words::{named, plain, plural};
use crate::{
    format::{self, Millis},
    model::reservations::{
        Car, Phase, Reservation, Scope, Slot, Snapshot, Train, Turn, Weight, Why,
    },
};
use gpui_kit::SharedString;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Another chat reserved the computer to measure.
    Computer,
    /// Its own reservation, first in line, waits for its window.
    Window,
    /// Its own reservation waits behind another chat's.
    Line,
    /// Its build waits for a slot.
    Slot,
    /// Its run, or its build of a few files, waits for free memory, or its heavy work for a place.
    Room,
    /// It waits for its turn at a name.
    Turn,
    /// Its branch waits for a repository's merge train.
    Train,
}

/// Work that holds a wait up: another chat's command or call, a build, a chat handing over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    /// The chat whose work it is, or a merge train; none for work outside Agent Studio.
    pub chat: Option<SharedString>,
    /// What it runs: a description, then its command in backticks.
    pub label: SharedString,
    pub since: Option<Millis>,
    /// A chat asked to hand over what it holds, rather than a command.
    pub hand_over: bool,
    /// The memory it holds.
    pub bytes: Option<u64>,
}

/// Whose reservation or turn is waited for, and what that chat does.
#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub chat: SharedString,
    pub does: SharedString,
    pub purpose: SharedString,
    pub since: Option<Millis>,
}

/// Where a measurement stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Measure {
    pub phase: Phase,
    pub scope: Scope,
    pub opened_at: Option<Millis>,
    pub minutes: Option<f64>,
    pub holds_at: Option<Millis>,
}

impl Measure {
    fn of(reservation: &Reservation) -> Self {
        Self {
            phase: reservation.phase,
            scope: reservation.scope,
            opened_at: reservation.opened_at,
            minutes: reservation.minutes,
            holds_at: reservation.holds_at,
        }
    }
}

/// A short fact, whose value may name a command or a branch in backticks.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub label: &'static str,
    pub value: SharedString,
    /// It takes a row of its own and wraps.
    pub wide: bool,
}

fn fact(label: &'static str, value: impl Into<SharedString>) -> Fact {
    Fact {
        label,
        value: value.into(),
        wide: false,
    }
}

fn wide(label: &'static str, value: impl Into<SharedString>) -> Fact {
    Fact {
        wide: true,
        ..fact(label, value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    pub kind: Kind,
    pub heading: SharedString,
    /// It in one line, for the chat's row in the sidebar.
    pub detail: SharedString,
    /// When the wait began, where known.
    pub since: Option<Millis>,
    /// What it waited for is free: its work goes now.
    pub ready: bool,
    pub holder: Option<Holder>,
    /// The measurement it waits for, or its own.
    pub measure: Option<Measure>,
    /// The turn its holder holds, whose note says when it may end.
    pub turn: Option<Turn>,
    /// Why it waits, where the work below does not say it alone.
    pub reason: Option<SharedString>,
    /// What holds it up now, under its heading.
    pub work: Vec<Held>,
    pub work_heading: Option<&'static str>,
    pub facts: Vec<Fact>,
}

impl Hold {
    fn new(
        kind: Kind,
        heading: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        since: Option<Millis>,
    ) -> Self {
        Self {
            kind,
            heading: heading.into(),
            detail: detail.into(),
            since,
            ready: false,
            holder: None,
            measure: None,
            turn: None,
            reason: None,
            work: Vec::new(),
            work_heading: None,
            facts: Vec::new(),
        }
    }

    /// Waits for the window of `reservation` to open, and for what keeps it closed.
    fn behind(mut self, reservation: &Reservation) -> Self {
        self.measure = Some(Measure::of(reservation));
        if reservation.phase != Phase::Open {
            let blockers = reservation.waiting_for.iter().map(|blocker| Held {
                chat: Some(blocker.conversation_id.clone()),
                label: blocker.label.clone(),
                since: blocker.since,
                hand_over: blocker.hand_over,
                bytes: None,
            });
            self.work = blockers.collect();
        }
        self.work_heading = (!self.work.is_empty()).then_some("Its measurement waits for");
        self
    }

    /// Waits for `reservation`, another chat's.
    fn held_by(mut self, reservation: &Reservation) -> Self {
        let what = match reservation.scope {
            Scope::Gpu => "reserved the GPU to measure",
            Scope::Computer => "reserved the computer to measure",
        };
        self.holder = Some(Holder {
            chat: reservation.conversation_id.clone(),
            does: what.into(),
            purpose: reservation.purpose.clone(),
            since: reservation.opened_at.or(Some(reservation.asked_at)),
        });
        self.behind(reservation)
    }
}

/// A turn's name as other words name it.
pub fn turn_name(turn: &Turn) -> SharedString {
    match turn.landing {
        true => "the landing turn".into(),
        false => turn.name.clone(),
    }
}

/// The repository a landing turn lands on.
pub fn lands_on(name: &str) -> SharedString {
    let repository = name.strip_prefix("the landing of ").unwrap_or(name);
    repository.to_owned().into()
}

/// What `chat` waits for on this computer now, with why and on whose work. `title` names a chat.
pub fn hold(now: &Snapshot, chat: &str, title: &dyn Fn(&str) -> SharedString) -> Option<Hold> {
    let title = |id: &str| named(id, title);
    let line = now.reservations.iter();
    let line = line
        .enumerate()
        .find(|(_, one)| one.conversation_id == chat);
    let first = now.reservations.first();
    match line {
        Some((0, first)) if first.phase != Phase::Open => return Some(own_window(now, first)),
        Some((at, mine)) if at > 0 => return Some(in_line(first?, at, mine, &title)),
        _ => {}
    }
    if let Some(first) = first.filter(|_| now.waiting.iter().any(|id| id == chat)) {
        return Some(for_computer(now, first, chat, &title));
    }
    if let Some(at) = now
        .slots
        .iter()
        .position(|slot| slot.conversation_id == chat)
    {
        return Some(for_room(now, at));
    }
    let waits = |turn: &&Turn| turn.conversation_id == chat && turn.granted_at.is_none();
    if let Some(turn) = now.turns.iter().find(waits) {
        return Some(for_turn(now, turn, &title));
    }
    now.trains.iter().find_map(|train| {
        let next = |car: &&Car| car.conversation_id == chat && !car.riding;
        let car = train.cars.iter().find(next)?;
        Some(for_train(train, car))
    })
}

fn own_window(now: &Snapshot, first: &Reservation) -> Hold {
    let heading = match first.phase {
        Phase::Lull => "Waiting for a lull to measure",
        _ => "Waiting for other chats to finish",
    };
    let after = now.reservations.len() - 1;
    let mut hold = Hold::new(
        Kind::Window,
        heading,
        first.purpose.clone(),
        Some(first.asked_at),
    )
    .behind(first);
    hold.facts.push(wide("To measure", first.purpose.clone()));
    if first.scope == Scope::Gpu {
        hold.facts.push(fact("Holds", "GPU work only"));
    }
    if first.held > 0 {
        hold.facts
            .push(fact("Chats waiting", first.held.to_string()));
    }
    hold.facts.extend(in_line_after(after));
    hold
}

fn in_line_after(count: usize) -> Option<Fact> {
    (count > 0).then(|| fact("In line after it", plural(count, "chat", "chats")))
}

fn in_line(
    first: &Reservation,
    ahead: usize,
    mine: &Reservation,
    title: &dyn Fn(&str) -> SharedString,
) -> Hold {
    let place = match ahead {
        1 => "Next".to_owned(),
        ahead => format!("{ahead} ahead"),
    };
    let detail = format!(
        "{place}, behind {}: {}",
        title(&first.conversation_id),
        first.purpose
    );
    let heading = "In line to reserve the computer";
    let mut hold = Hold::new(Kind::Line, heading, detail, Some(mine.asked_at)).held_by(first);
    hold.facts = vec![
        fact("Place", place),
        wide("To measure", mine.purpose.clone()),
    ];
    hold
}

fn for_computer(
    now: &Snapshot,
    first: &Reservation,
    chat: &str,
    title: &dyn Fn(&str) -> SharedString,
) -> Hold {
    let wait = now.waits.iter().find(|wait| wait.conversation_id == chat);
    let detail = format!(
        "{} reserved it: {}",
        title(&first.conversation_id),
        first.purpose
    );
    let since = wait.map(|wait| wait.since);
    let mut hold =
        Hold::new(Kind::Computer, "Waiting for the computer", detail, since).held_by(first);
    if let Some(label) = wait.and_then(|wait| wait.label.clone()) {
        hold.facts.push(wide("Waiting to run", label));
    }
    let others = now.waiting.iter().filter(|id| *id != chat).count();
    if others > 0 {
        let others = plural(others, "chat", "chats");
        hold.facts.push(fact("Also waiting", others));
    }
    hold.facts.extend(in_line_after(now.reservations.len() - 1));
    hold
}

/// What the work a grant went to is called where nothing says it.
fn unnamed(weight: Weight) -> &'static str {
    match weight {
        Weight::Build => "A build",
        Weight::Light => "A build of a few files",
        Weight::Run => "A game or test run",
        Weight::Heavy => "A build or test run",
    }
}

fn for_room(now: &Snapshot, at: usize) -> Hold {
    let slot = &now.slots[at];
    // One a place is kept for already is ahead of nobody.
    let before = now.slots[..at].iter();
    let ahead = before.filter(|slot| !slot.granted).count();
    let room = slot.weight != Weight::Build;
    // A build waits for the builds running; work short of memory for what holds it. All that ends gives
    // a place to the next, so for one its own in line says more than any of what runs.
    let place = matches!(
        slot.why,
        Some(Why::Busy | Why::Free | Why::Turn | Why::Computer)
    );
    let heavy = slot.weight == Weight::Heavy || place;
    let memory = !heavy && (room || matches!(slot.why, Some(Why::Memory | Why::Compilers)));
    let heading = match (slot.granted, slot.weight) {
        (true, Weight::Heavy) => "Its turn has come",
        (true, Weight::Run) => "Room for its run is free",
        (true, _) => "A build slot is free",
        (false, _) if slot.why == Some(Why::Free) => "Waiting for free memory",
        (false, _) if slot.why == Some(Why::Computer) => "Waiting for the computer",
        (false, Weight::Heavy) => "Waiting for its turn",
        (false, _) if place => "Waiting for its turn",
        (false, Weight::Run) => "Waiting for room for a game or test run",
        (false, Weight::Light) => "Waiting for room for a build of a few files",
        (false, Weight::Build) => "Waiting for a build slot",
    };
    let place = match ahead {
        0 => "First in line".to_owned(),
        ahead => format!("{ahead} ahead in line"),
    };
    let kind = if room { Kind::Room } else { Kind::Slot };
    let detail = format!("{place} · {}", plain(&slot.label));
    let mut hold = Hold::new(kind, heading, detail, Some(slot.since));
    if slot.granted {
        hold.ready = true;
        hold.reason = Some("Kept for it for two minutes".into());
        hold.facts.push(wide("Runs", slot.label.clone()));
        return hold;
    }
    hold.reason = slot_reason(slot, now).map(Into::into);
    hold.work = if heavy {
        Vec::new()
    } else if memory {
        now.grants
            .iter()
            .map(|grant| Held {
                chat: Some(grant.conversation_id.clone()),
                label: grant
                    .label
                    .clone()
                    .unwrap_or_else(|| unnamed(grant.weight).into()),
                since: Some(grant.since),
                bytes: Some(grant.bytes),
                ..Held::default()
            })
            .collect()
    } else {
        let running = now.builds.iter().flat_map(|builds| &builds.running);
        running
            .map(|build| Held {
                chat: build.conversation_id.clone(),
                label: build.label.clone(),
                ..Held::default()
            })
            .collect()
    };
    let named = if memory {
        "Memory held by"
    } else {
        "Builds running"
    };
    hold.work_heading = (!hold.work.is_empty()).then_some(named);
    hold.facts.push(wide("Waiting to run", slot.label.clone()));
    let place = match ahead {
        0 => "First".to_owned(),
        ahead => format!("{ahead} ahead"),
    };
    hold.facts.push(fact("Place", place));
    let free = now.builds.as_ref().and_then(|builds| builds.available);
    if let Some(free) = free.filter(|_| memory) {
        hold.facts.push(fact("Free now", format::bytes(free)));
    }
    hold
}

fn for_turn(now: &Snapshot, turn: &Turn, title: &dyn Fn(&str) -> SharedString) -> Hold {
    let same = || now.turns.iter().filter(|other| other.same_name(turn));
    let holder = same().find(|other| other.granted_at.is_some());
    let waiting = same().filter(|other| other.granted_at.is_none());
    let ahead = waiting.take_while(|other| other.id != turn.id).count();
    let name = turn_name(turn);
    let detail = match holder {
        Some(holder) => format!(
            "{} holds {name}: {}",
            title(&holder.conversation_id),
            holder.purpose
        )
        .into(),
        None => name.clone(),
    };
    let heading = "Waiting for its turn";
    let mut hold = Hold::new(Kind::Turn, heading, detail, Some(turn.asked_at));
    hold.holder = holder.map(|holder| Holder {
        chat: holder.conversation_id.clone(),
        does: format!("holds {name}").into(),
        purpose: holder.purpose.clone(),
        since: holder.granted_at,
    });
    hold.turn = holder.cloned();
    hold.facts.push(match turn.landing {
        true => fact("Lands on", lands_on(&turn.name)),
        false => fact("Name", turn.name.clone()),
    });
    let place = match ahead {
        0 => "Next".to_owned(),
        ahead => format!("{ahead} ahead"),
    };
    hold.facts.push(fact("Place", place));
    if !turn.purpose.is_empty() {
        hold.facts.push(wide("For", turn.purpose.clone()));
    }
    hold
}

fn for_train(train: &Train, car: &Car) -> Hold {
    let waiting = train.cars.iter().filter(|other| !other.riding);
    let ahead = waiting.take_while(|other| other.id != car.id).count();
    let place = match (ahead, train.started_at) {
        (0, Some(_)) => "Next, after the train running now".to_owned(),
        (0, None) => "Next".to_owned(),
        (ahead, _) => format!("{ahead} ahead in line"),
    };
    let detail = [place.as_str(), &car.branch, &train.repository].join(" · ");
    let heading = "Waiting for the merge train";
    let mut hold = Hold::new(Kind::Train, heading, detail, Some(car.queued_at));
    hold.reason = Some(match train.started_at {
        Some(_) => "A train is landing other branches now".into(),
        None => "The train waits for the landing turn and a build slot".into(),
    });
    let riding = train.cars.iter().filter(|other| other.riding);
    hold.work = riding
        .map(|other| Held {
            chat: Some(other.conversation_id.clone()),
            label: format!("`{}` · {}", other.branch, other.purpose).into(),
            since: train.started_at,
            ..Held::default()
        })
        .collect();
    hold.work_heading = (!hold.work.is_empty()).then_some("On the train now");
    hold.facts = vec![
        fact("Branch", format!("`{}`", car.branch)),
        fact("Repository", train.repository.clone()),
        fact("Place", place),
    ];
    hold
}

/// Why a build or a run waits for room, from the reason the gate last gave it. One a slot is kept for does
/// not.
pub fn slot_reason(slot: &Slot, now: &Snapshot) -> Option<String> {
    if slot.granted {
        return None;
    }
    let free = slot
        .need
        .map(|need| format!("{} of free", format::bytes(need)));
    let free = free.as_deref().unwrap_or("more");
    Some(match slot.why? {
        Why::Line => {
            let place = |of: &Slot| (of.id.clone(), of.conversation_id.clone());
            let before = now.slots.iter();
            let before = before.take_while(|other| place(other) != place(slot));
            let builds = before.filter(|other| other.weight == Weight::Build && !other.granted);
            let count = builds.count().max(1);
            format!(
                "{} ahead of it",
                plural(count, "build waits", "builds wait")
            )
        }
        Why::Free => match slot.need.map(format::bytes) {
            Some(kept) => format!("Less than {kept} of memory would stay free for you"),
            None => "Too little memory would stay free for you".into(),
        },
        Why::Turn => "Others go before it".into(),
        Why::Computer => "Another chat measures this computer".into(),
        Why::Memory => {
            format!("It may need {free} memory beside the builds running")
        }
        Why::Busy => match now.heavy.as_ref().map(|heavy| heavy.most) {
            Some(1) => "One build or test runs at a time".into(),
            Some(most) if most > 1 => format!("No more than {most} builds and tests run at once"),
            _ => "As many builds and tests run as may at once".into(),
        },
        Why::Processor => "The builds running keep the processor busy".into(),
        Why::Slots => "As many builds run as this computer’s cores allow".into(),
        Why::Ramp => "The last build started is still taking its memory".into(),
        Why::Compilers => {
            "It waits a few minutes for memory for two compilers, then starts with what there is"
                .into()
        }
        Why::Room => format!("It needs {free} memory to start"),
    })
}

#[cfg(test)]
mod tests;
