//! What an agent waits for in `pc_wait`, and how the wait ends: with whichever comes first of the
//! window of its measurement, its turn at a name, what becomes of its branch on a merge train, and
//! the computer, a slot or room for the work the gate turned back from it. The rest keeps its place in
//! line, and the answer names it (requested 2026-12-26).
//!
//! Until then a chat's turn came before all else its agents waited for. In two days 40 waits of
//! chats in line for a project's pipeline went on until that turn came, though a build slot or the
//! computer had been free for them for 17 hours in all, and seven of them were sub-agents', which
//! had asked for no turn: told that their chat held it, one gave its chat's place in line away.
//!
//! So an agent waits for what it asked for itself. A sub-agent never waits for what is its chat's,
//! unless it asks for that too, which makes it the one that waits. A chat's own agent with nothing of
//! its own to wait for waits for what the chat's sub-agents asked for, since one may have ended and
//! left it that. What a wait began to wait for it goes on waiting for, though another agent of the chat
//! asks for the same meanwhile.

use super::*;

/// What the gate turned back from an agent, until something like it goes ahead or its `pc_wait` says
/// that it may (`State::turned_away`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TurnedAway {
    pub load: Load,
    /// What it weighs; none for a tool call, and for a command that neither builds nor runs.
    pub weight: Option<builds::Weight>,
    /// It draws on the GPU, so a measurement of GPU work alone holds it too.
    pub renders: bool,
}
impl TurnedAway {
    /// Whether `other`, which went ahead, is work like it: of the same weight, and as heavy at least. A
    /// build turned back stays what its agent waits for while a command that builds nothing runs, and a
    /// long one while one that soon ends does.
    fn like(&self, other: &TurnedAway) -> bool {
        let as_heavy = other.load.as_heavy_as(self.load);
        self.weight == other.weight && as_heavy && (other.renders || !self.renders)
    }
}

/// What an agent waits for.
struct Awaits {
    /// The reservation of the computer whose window it waits for, by its place in line.
    window: Option<usize>,
    /// Its turns that have not come, by id.
    turns: Vec<String>,
    /// Its branches on merge trains, by the ids of their cars.
    cars: Vec<String>,
    /// The gate turned back work of its.
    work: bool,
}
impl Awaits {
    /// What `asker` asked for or was refused itself, or with `all` what any agent of its chat asked for.
    fn of(state: &State, asker: Asker, all: bool) -> Self {
        let its = |chat: &str, agent: &Option<String>| {
            chat == asker.chat && (all || agent.as_deref() == asker.agent)
        };
        let mut queue = state.queue.iter();
        let turns = state.turns.iter();
        let turns = turns.filter(|t| t.granted.is_none() && its(&t.conversation, &t.agent));
        let cars = cars(state).filter(|car| its(&car.conversation, &car.agent));
        Self {
            window: queue.position(|r| its(&r.conversation, &r.agent)),
            turns: turns.map(|turn| turn.id.clone()).collect(),
            cars: cars.map(|car| car.id.clone()).collect(),
            work: places(state, asker).next().is_some()
                || state.turned_away.contains_key(&asker.who()),
        }
    }
    fn nothing(&self) -> bool {
        self.window.is_none() && self.turns.is_empty() && self.cars.is_empty() && !self.work
    }
    /// Whether `asker` waits for what any agent of its chat asked for: the chat's own, with nothing of
    /// its own to wait for.
    fn for_all(state: &State, asker: Asker) -> bool {
        asker.agent.is_none() && Self::of(state, asker, false).nothing()
    }
}

/// The branches on merge trains, waiting or on their way.
fn cars(state: &State) -> impl Iterator<Item = &train::Car> {
    state.lines.values().flat_map(|line| {
        let riding = line.running.iter().flat_map(|train| &train.cars);
        line.waiting.iter().chain(riding)
    })
}
/// Where `asker`'s builds and runs wait for a slot or for room.
fn places<'a>(state: &'a State, asker: Asker<'a>) -> impl Iterator<Item = &'a SlotWait> {
    state.slots.iter().filter(move |wait| wait.of(asker))
}
/// What the gate turned back from `asker`.
fn refused_of(state: &State, asker: Asker) -> Vec<TurnedAway> {
    let refused = state.turned_away.get(&asker.who());
    refused.cloned().unwrap_or_default()
}
/// What of it waits in no line for a slot or for room: work heavier than what waits there a measurement
/// may hold though that may start.
fn refused(state: &State, asker: Asker) -> Vec<TurnedAway> {
    let in_line = |one: &TurnedAway| {
        places(state, asker).any(|wait| {
            let as_heavy = wait.load.as_heavy_as(one.load);
            one.weight == Some(wait.weight) && as_heavy
        })
    };
    let mut refused = refused_of(state, asker);
    refused.retain(|one| !in_line(one));
    refused
}
/// Whether a measurement holds what the gate turned back from `asker`.
fn holds(state: &State, asker: Asker, one: &TurnedAway) -> bool {
    let first = state.queue.first();
    first.is_some_and(|r| r.holds(asker.chat, one.renders, one.load))
}
/// Whether a measurement holds whatever `asker` may want to run: one of GPU work alone lets most of it,
/// and turns the rest back, and so does one while older work keeps its window closed.
fn holds_all(state: &State, asker: Asker) -> bool {
    let first = state.queue.first();
    first.is_some_and(|r| r.holds(asker.chat, false, Load::SOON))
}
fn holds_place(state: &State, wait: &SlotWait) -> bool {
    let first = state.queue.first();
    first.is_some_and(|r| r.holds_place(wait))
}
/// The agent `who` no longer waits for what the gate turned back that `over` picks.
pub(super) fn no_longer(
    state: &mut State,
    who: (String, Option<String>),
    over: impl Fn(&TurnedAway) -> bool,
) {
    let Some(refused) = state.turned_away.get_mut(&who) else {
        return;
    };
    refused.retain(|one| !over(one));
    if refused.is_empty() {
        state.turned_away.remove(&who);
    }
}
/// When the own agent of a chat next hears of what came for another of its agents and that one left
/// unheard so far (`UNHEARD`): one that ended without a word, as a Codex sub-agent does, hears nothing.
fn hears_next(state: &State, asker: Asker) -> Option<Instant> {
    if asker.agent.is_some() {
        return None;
    }
    let queue = state.queue.iter();
    let windows = queue.filter(|r| r.conversation == asker.chat);
    let windows = windows.filter(|r| r.told != r.opened && r.own_heard != r.opened);
    let turns = state.turns.iter().filter(|t| t.conversation == asker.chat);
    let turns = turns.filter(|t| !t.told && !t.own_heard);
    let messages = state.messages.iter();
    let branches = messages.filter(|m| m.to == asker.chat && m.branch && !m.own_heard);
    let came = windows.filter_map(|r| r.opened);
    let came = came.chain(turns.filter_map(|t| t.granted));
    let came = came.chain(branches.map(|m| m.came));
    came.min().map(|at| at + UNHEARD)
}

/// What a wait has seen so far.
struct Seen {
    began: Instant,
    /// `Awaits::for_all`, as it began.
    all: bool,
    /// Its chat's reservation, whichever agent asked for it last, and whether its window was open.
    window: bool,
    opened: bool,
    turns: Vec<String>,
    cars: Vec<String>,
    /// Its work was waiting for a slot or for room.
    place: bool,
}

/// What one look at the computer finds for a wait.
enum Look {
    /// What it waited for came, as its agent hears it: the window first, which names what other chats
    /// left running, then the rest.
    Came {
        window: Option<String>,
        rest: String,
    },
    /// A message for its agent came meanwhile.
    Mail,
    /// Its chat's reservation ended, which its agent hears as an error.
    Ended(String),
    Waits {
        /// What for (`Broker::wait`'s `reason`).
        what: &'static str,
        /// A measurement holds its work.
        held: bool,
        /// When to look again though nothing changed: the holder of the computer hears what its window,
        /// still closed, waits for, and a chat's own agent what another left unheard.
        again: Option<Instant>,
    },
}

/// Tells a reply what its agent waits for (`Broker::wait`'s `reason`), and once the wait is over,
/// however it ends, that it waits no more.
struct Telling<'a> {
    reason: &'a (dyn Fn(Option<&'static str>) + Send + Sync),
    told: Option<&'static str>,
}
impl<'a> Telling<'a> {
    fn new(reason: &'a (dyn Fn(Option<&'static str>) + Send + Sync)) -> Self {
        reason(None);
        Self { reason, told: None }
    }
    fn tell(&mut self, what: &'static str) {
        if self.told != Some(what) {
            (self.reason)(Some(what));
            self.told = Some(what);
        }
    }
}
impl Drop for Telling<'_> {
    fn drop(&mut self) {
        if self.told.is_some() {
            (self.reason)(None);
        }
    }
}

impl Broker {
    /// Waits for whichever comes first of what `asker` waits for (`Awaits`). The answer says how long
    /// it waited, what came and what still waits. `reason` hears what the agent waits for meanwhile, for
    /// its reply's time report, and None once it no longer waits: the work the gate turned back first,
    /// held by a measurement (`held`) or short of a slot or of room (`slot`), then the window of its own
    /// measurement (`held`), then its turn at a name or its branch on a merge train (`turn`). A
    /// measurement that holds the computer while the agent waits for its turn alone holds nothing it
    /// waits for, and does not count (until 2026-11-26, 43 of one chat's 172 minutes in line read as
    /// held).
    pub async fn wait<'a>(
        &self,
        asker: impl Into<Asker<'a>>,
        cancel: &CancellationToken,
        reason: &(dyn Fn(Option<&'static str>) + Send + Sync),
    ) -> Result<String, String> {
        let asker = asker.into();
        let mut changes = self.version.subscribe();
        // What comes for the agent once this wait began, the wait tells it (`grant_news`); what came
        // before, it hears as a message at once.
        let mut listening = None;
        let mut seen = Seen {
            began: Instant::now(),
            all: Awaits::for_all(&self.lock(), asker),
            window: false,
            opened: false,
            turns: vec![],
            cars: vec![],
            place: false,
        };
        let mut telling = Telling::new(reason);
        // While a measurement holds its work, its chat counts among those that wait for it.
        let mut guard = None;
        loop {
            // A message ends the wait: the agent reads it, and waits again when it must.
            if let Some((taken, branch)) = self.take_messages(asker, true) {
                let messages = self.heard(asker.chat, taken);
                let status = self.wait_status(asker, branch);
                return Ok(format!("{messages}\n\n{status}"));
            }
            listening.get_or_insert_with(|| Listening::new(self, asker));
            let mut fresh = false;
            let look = {
                let mut state = self.lock();
                let look = self.look_for(&mut state, asker, &mut seen, guard.is_some());
                let held = matches!(look, Look::Waits { held: true, .. });
                if held && guard.is_none() {
                    state.next += 1;
                    let id = state.next;
                    state.waits.push(Wait {
                        id,
                        conversation: asker.chat.into(),
                        from: Instant::now(),
                        until: None,
                    });
                    guard = Some(WaitGuard { broker: self, id });
                    fresh = true;
                }
                look
            };
            let again = match look {
                Look::Came { window, rest } => {
                    let Some(window) = window else {
                        return Ok(rest);
                    };
                    let left = self.left_running().await;
                    let left = self.left_text(asker.chat, &left);
                    return Ok(sentences([format!("{window}{left}"), rest]));
                }
                Look::Mail => continue,
                Look::Ended(why) => return Err(why),
                Look::Waits { what, held, again } => {
                    if !held {
                        drop(guard.take());
                    }
                    telling.tell(what);
                    again
                }
            };
            // The window shows how many chats wait.
            if fresh {
                let snapshot = self.view(&self.lock());
                self.tell(&snapshot);
            }
            let pause = again.map(|at| at.saturating_duration_since(Instant::now()));
            tokio::select! {
                changed = changes.changed() => if changed.is_err() {
                    return Err("Agent Studio stopped following reservations.".into());
                },
                _ = cancel.cancelled() => return Err("Stopped while waiting for the computer.".into()),
                _ = tokio::time::sleep(pause.unwrap_or_default()), if pause.is_some() => {}
            }
        }
    }

    /// What came for `asker` of what it waits for, or what it still waits for. `was_held`: a
    /// measurement held its work until now.
    fn look_for(&self, state: &mut State, asker: Asker, seen: &mut Seen, was_held: bool) -> Look {
        // It took those there were, and looks at the rest only now.
        if state.messages.iter().any(|m| m.reaches(asker, true)) {
            return Look::Mail;
        }
        if let Some(text) = self.asked_to_hand_over(state, asker) {
            return Look::Came {
                window: None,
                rest: text,
            };
        }
        let after = duration(seen.began.elapsed());
        let mut waits: Vec<&'static str> = vec![];
        let (mut window, mut came) = (None, vec![]);

        // The work the gate turned back: in line for a slot or for room, or held by a measurement alone.
        let mut held = false;
        let kept: Vec<bool> = state.slots.iter().map(|w| holds_place(state, w)).collect();
        let mut told: Vec<(builds::Weight, Load)> = vec![];
        // Slots it heard of before, which end no wait for something else: it may want them no more.
        let mut again: Vec<String> = vec![];
        for (wait, kept) in state.slots.iter_mut().zip(kept) {
            if !wait.of(asker) {
                continue;
            }
            let Some(at) = wait.granted.filter(|_| !kept) else {
                seen.place = true;
                held |= kept;
                waits.push(if kept { "held" } else { "slot" });
                continue;
            };
            let heard = std::mem::replace(&mut wait.told, true);
            told.push((wait.weight, wait.load));
            let left = duration(GRANT.saturating_sub(at.elapsed()));
            let after = match seen.place {
                true => format!(" after {after}"),
                false => String::new(),
            };
            let free = match wait.weight {
                builds::Weight::Run => format!("Room for your game or test run is free{after}: run it now. The room waits {left} for it."),
                builds::Weight::Heavy => format!("There is a place for your command{after}: run it now. The place waits {left} for it."),
                _ => format!("A build slot is free for you{after}: run your build now. The slot waits {left} for it."),
            };
            if heard {
                again.push(free);
            } else {
                came.push(free);
            }
        }
        let (kept, free): (Vec<TurnedAway>, Vec<TurnedAway>) = refused(state, asker)
            .into_iter()
            .partition(|one| holds(state, asker, one));
        if !kept.is_empty() {
            held = true;
            waits.push("held");
        }
        if !free.is_empty() {
            came.push(self.free_text(state, asker, was_held.then_some(after.as_str())));
        }
        // It hears of these once.
        no_longer(state, asker.who(), |one| {
            let slot = |(weight, load): &(builds::Weight, Load)| {
                one.weight == Some(*weight) && load.as_heavy_as(one.load)
            };
            free.contains(one) || told.iter().any(slot)
        });
        let work = !waits.is_empty();

        // The window of its measurement, which another agent of its chat may have asked for since.
        let now = Awaits::of(state, asker, seen.all);
        let its = |agent: &Option<String>| agent.as_deref() == asker.agent;
        let mut report = None;
        let reserved = now.window.or_else(|| {
            let mut queue = state.queue.iter();
            queue.position(|r| seen.window && r.conversation == asker.chat)
        });
        let ended = seen.window && reserved.is_none();
        if let Some(at) = reserved {
            seen.window = true;
            let reservation = &mut state.queue[at];
            let own = asker.agent.is_none();
            let heard = reservation.told == reservation.opened
                || (own && reservation.own_heard == reservation.opened);
            if reservation.opened.is_none() {
                waits.push("held");
                // Holding other chats' new work, it hears every `HOLD_REPORT` what it waits for,
                // counted from this wait on.
                let since = reservation.holding.filter(|_| at == 0);
                let every = state.hold_report.unwrap_or(HOLD_REPORT);
                report = since.map(|since| since.max(seen.began) + every);
            } else {
                seen.opened = true;
                // One it heard of ends the wait again, as it holds the others' work until it is
                // released, unless its own waits for room.
                if !(heard && work) {
                    let its = its(&reservation.agent);
                    // The agent that reserved hears it too, where another waited, and measures.
                    if its {
                        reservation.told = reservation.opened;
                    }
                    if own {
                        reservation.own_heard = reservation.opened;
                    }
                    let reservation = &state.queue[at];
                    match its {
                        true => window = Some(self.opened_text(reservation, seen.began.elapsed())),
                        false => {
                            let after = format!(" after {after}");
                            came.push(self.another_s_window(reservation, &after));
                        }
                    }
                }
            }
        }

        // Its turns: those it began to wait for, and one that came before this wait first looked.
        for id in now.turns {
            if !seen.turns.contains(&id) {
                seen.turns.push(id);
            }
        }
        let (mut its_turn, mut landing) = (false, false);
        for turn in state.turns.iter_mut() {
            let awaited = seen.turns.contains(&turn.id);
            let its = turn.conversation == asker.chat && its(&turn.agent);
            if turn.granted.is_none() {
                if awaited {
                    waits.push("turn");
                }
                continue;
            }
            if !awaited && !(its && !turn.told) {
                continue;
            }
            turn.told |= its;
            turn.own_heard |= asker.agent.is_none();
            its_turn = true;
            landing |= turn.landing;
            let after = match awaited {
                true => format!(" after {after}"),
                false => String::new(),
            };
            came.push(match its {
                true => format!(
                    "Your turn came{after}: this chat holds {} now. Release it with pc_release ({}) as soon as you are done.",
                    turn.name,
                    release_hint(turn)
                ),
                false => another_s_turn(turn, &after),
            });
        }

        // Its branches on a merge train: what becomes of one is a message, unless it was taken off.
        for id in now.cars {
            if !seen.cars.contains(&id) {
                seen.cars.push(id);
            }
        }
        let riding: HashSet<&String> = cars(state).map(|car| &car.id).collect();
        let before = seen.cars.len();
        seen.cars.retain(|id| riding.contains(id));
        let off = seen.cars.len() < before;
        if off {
            // One that another agent of its chat queued, or queued again since, is that one's to read.
            let messages = state.messages.iter_mut();
            let outcomes = messages.filter(|m| m.to == asker.chat && m.branch && !m.own_heard);
            for outcome in outcomes {
                outcome.own_heard |= asker.agent.is_none();
                came.push(capitalized(&outcome.text));
            }
        }
        if !seen.cars.is_empty() {
            waits.push("turn");
        } else if off && came.is_empty() {
            came.push("This chat has no branch on a merge train any more: the agent that queued it heard what became of it.".into());
        }

        if !again.is_empty() && (!came.is_empty() || waits.is_empty()) {
            again.append(&mut came);
            came = again;
        }

        if window.is_some() || !came.is_empty() || ended {
            // Its window open, it measures and releases first: the rest it hears of then.
            let still = match window.is_some() && !work {
                true => None,
                false => self.still(state, asker, seen.all, its_turn.then_some(landing)),
            };
            came.extend(still);
            if ended {
                let before = if seen.opened {
                    ""
                } else {
                    " before its window opened"
                };
                came.insert(0, format!("This chat's reservation ended{before}."));
                return Look::Ended(sentences(came));
            }
            return Look::Came {
                window,
                rest: sentences(came),
            };
        }
        if report.is_some_and(|at| Instant::now() >= at) {
            return Look::Came {
                window: None,
                rest: self.holding_text(state, asker.chat),
            };
        }
        let again = report.into_iter().chain(hears_next(state, asker)).min();
        if let Some(&what) = waits.first() {
            return Look::Waits { what, held, again };
        }
        // What it waited for went, as a turn another agent of its chat released.
        if seen.place || !seen.turns.is_empty() {
            return Look::Came {
                window: None,
                rest: "This chat no longer waits for a build slot or a turn.".into(),
            };
        }
        // Nothing of its was turned back: it waits for whatever it may want to run, but only while nothing
        // may. Agents call pc_wait with the edit before their build, out of habit: in five days of December 34
        // such waits lasted seven hours, for a third of which what they ran next might have started.
        if holds_all(state, asker) {
            return Look::Waits {
                what: "held",
                held: true,
                again,
            };
        }
        Look::Came {
            window: None,
            rest: self.free_text(state, asker, was_held.then_some(after.as_str())),
        }
    }

    /// What `asker` hears while the holder of the computer asks its chat to hand over what it holds. A
    /// sub-agent hears it once, and waits on for its own work: the chat's own agent hears it too.
    fn asked_to_hand_over(&self, state: &mut State, asker: Asker) -> Option<String> {
        let first = state.queue.first_mut();
        let first = first.filter(|r| r.conversation != asker.chat)?;
        let mut asks = first.asks.iter_mut();
        let ask = asks.find(|a| a.conversation == asker.chat && a.ended.is_none() && !a.closing)?;
        if let Some(agent) = asker.agent {
            if ask.heard.iter().any(|heard| heard == agent) {
                return None;
            }
            ask.heard.push(agent.into());
        }
        Some(format!(
            "{} asked this chat to hand over what it holds for its measurement ({}). Your commands run again until you do: finish what you need, then call pc_release.",
            capitalized(&self.named(&first.conversation)),
            first.purpose
        ))
    }

    /// That what `asker` wants to run may, `after` a measurement held it for that long.
    fn free_text(&self, state: &State, asker: Asker, after: Option<&str>) -> String {
        let first = state.queue.first();
        let closed = |r: &&Reservation| r.conversation == asker.chat && r.opened.is_none();
        let reserved = state.queue.iter().find(closed);
        let mut text = match (first, after) {
            // Told to run its command, an agent that is to measure would do so beside the others.
            _ if reserved.is_some_and(|r| asker.agent.is_some() && r.agent.as_deref() != asker.agent) => {
                "This chat reserved the computer to measure, and its window has not opened yet: to wait for it here, call pc_reserve, which keeps the chat's place in line. What measures nothing may run now.".to_string()
            }
            _ if reserved.is_some() => {
                "What measures nothing may run now: this chat's window has not opened yet.".into()
            }
            (Some(first), _) if first.conversation == asker.chat => {
                "This chat holds the computer: run your command or tool call now.".into()
            }
            // Other work keeps its window closed, beside which some may start.
            (Some(first), _) if first.holding.is_some() => {
                let waits = waiting_work(first.scope, first.lets);
                let ends = held_until(first, first.lets, "the measurement");
                match refused_of(state, asker).is_empty() {
                    true => format!("Nothing of yours waits: run your command or tool call, and call pc_wait again if it is refused. The computer is still reserved, and {waits} {ends}."),
                    false => format!("Your command may run now, though the computer is still reserved: run it. {} {ends}.", capitalized(waits)),
                }
            }
            (_, Some(after)) => {
                format!("The computer is free again after {after}: run your command or tool call now.")
            }
            (Some(_), None) => "A measurement waits for a moment when no other chat runs heavy work, and holds nothing yet: run your command or tool call now.".into(),
            (None, None) => "The computer is not reserved: run your command or tool call now.".into(),
        };
        // A sub-agent told to wait for its chat's turn has to ask for it.
        if asker.agent.is_some() && Awaits::of(state, asker, false).turns.is_empty() {
            let its = |t: &&Turn| t.conversation == asker.chat && t.granted.is_none();
            for turn in state.turns.iter().filter(its) {
                text.push_str(&format!(
                    " This chat waits for its turn at {}: to wait for it here, ask for it with pc_reserve ({}).",
                    turn.name,
                    release_hint(turn)
                ));
            }
        }
        text
    }

    /// What `asker` still waits for, or with `all` any agent of its chat, and what to do about it; None
    /// when nothing. An agent whose turn came (`its_turn`: whether to land) has work to run too, which a
    /// measurement holds but for Git's landing steps.
    fn still(
        &self,
        state: &State,
        asker: Asker,
        all: bool,
        its_turn: Option<bool>,
    ) -> Option<String> {
        let now = Awaits::of(state, asker, all);
        let mut waits: Vec<(String, &str)> = vec![];
        let closed = |at: usize| state.queue[at].opened.is_none();
        if now.window.is_some_and(closed) {
            waits.push(("your window has not opened yet".into(), " to wait for it"));
        }
        let mut turned_back = refused(state, asker).into_iter();
        if turned_back.any(|one| holds(state, asker, &one))
            || places(state, asker).any(|wait| holds_place(state, wait))
            || (its_turn.is_some() && holds_all(state, asker))
        {
            let mut reserved = "the computer is still reserved".to_string();
            if its_turn == Some(true) {
                reserved.push_str(" (Git's landing steps run all the same)");
            }
            waits.push((reserved, " before running what waits for it"));
        }
        for wait in places(state, asker) {
            if wait.granted.is_some() || holds_place(state, wait) {
                continue;
            }
            let waiting = match wait.weight {
                builds::Weight::Run => "your game or test run still waits for room",
                builds::Weight::Heavy => "your command still waits for a place",
                _ => "your build still waits for a slot",
            };
            waits.push((waiting.into(), " before running it"));
        }
        for turn in state.turns.iter().filter(|t| now.turns.contains(&t.id)) {
            let waiting = format!("your turn at {} has not come yet", turn.name);
            waits.push((waiting, " to wait for it"));
        }
        if !now.cars.is_empty() {
            let waiting = "your branch is still on a merge train";
            waits.push((waiting.into(), " to wait for what becomes of it"));
        }
        let then = match &waits[..] {
            [] => return None,
            [(_, then)] => then,
            _ => ", which returns with whichever comes first",
        };
        let waits: Vec<&str> = waits.iter().map(|(waiting, _)| waiting.as_str()).collect();
        Some(format!(
            "{}: call pc_wait again{then}.",
            capitalized(&listed(&waits))
        ))
    }

    /// Where `asker` stands after reading its messages in `pc_wait`, which said what became of a
    /// `branch` of its on a merge train, or not.
    pub(super) fn wait_status(&self, asker: Asker, branch: bool) -> String {
        let state = self.lock();
        let all = Awaits::for_all(&state, asker);
        let now = Awaits::of(&state, asker, all);
        let first = state.queue.first();
        let open = now.window.map(|at| state.queue[at].opened.is_some());
        let asked = |r: &Reservation| {
            let mut asks = r.asks.iter();
            asks.any(|a| a.conversation == asker.chat && a.ended.is_none())
        };
        if open == Some(true) {
            let its = |at: usize| state.queue[at].agent.as_deref() == asker.agent;
            return match now.window.is_some_and(its) {
                true => "Your window is open: measure now, then call pc_release.",
                false => "The window that another agent of this chat reserved is open: release it with pc_release unless that agent measures now.",
            }
            .into();
        }
        if open.is_none() && first.is_some_and(asked) {
            return "Your commands and tool calls run again until you hand over with pc_release."
                .into();
        }
        if let Some(still) = self.still(&state, asker, all, None) {
            return still;
        }
        // Nothing of its was turned back, or that may go now.
        if !now.work && holds_all(&state, asker) {
            "The computer is still reserved: call pc_wait again before running what waits for it."
        } else if branch {
            "This chat's branch is off the merge train: nothing more to wait for."
        } else if first.is_some_and(|r| r.holding.is_some()) {
            "Your command may run now, though the computer is still reserved."
        } else {
            "The computer is not reserved: run your command or tool call now."
        }
        .into()
    }

    /// Where `asker` stands, for an agent that went on working beside its `pc_wait`
    /// (`tools::CodexWait`), with what its own reservation does to the others meanwhile. An agent
    /// that still waits for something hears not to end its turn instead, which a Claude chat's
    /// `pc_wait`, holding its turn until it returns, never lets it do (requested 2026-12-16).
    pub(super) fn went_on_status(&self, asker: Asker) -> String {
        let holds = self.lock().queue.first().is_some_and(|r| {
            let its = r.conversation == asker.chat && r.agent.as_deref() == asker.agent;
            its && r.holding.is_some() && r.opened.is_none()
        });
        let mut text = self.wait_status(asker, false);
        let waits = text.contains("call pc_wait again");
        if holds {
            text.push_str(" Meanwhile your reservation holds other chats' new work: wait for your window now, or call pc_release and reserve again once you are ready to measure.");
        }
        if waits {
            text.push_str(" Do not end your turn while you still wait: once nothing else is left to do, call pc_wait and wait for its answer.");
        }
        text
    }

    /// The gate turned back what `asker` wanted to run, or will: its `pc_wait` ends once that may.
    pub(super) fn turned_away(
        &self,
        asker: Asker,
        load: Load,
        weight: Option<builds::Weight>,
        renders: bool,
    ) {
        let what = TurnedAway {
            load,
            weight,
            renders,
        };
        let mut state = self.lock();
        let refused = state.turned_away.entry(asker.who()).or_default();
        if !refused.contains(&what) {
            refused.push(what);
        }
    }

    /// Something of `asker`'s that loads the computer goes ahead: it waits for the like no more, nor for
    /// what only a measurement held that holds it no longer.
    pub(super) fn went_ahead(
        &self,
        asker: Asker,
        load: Load,
        weight: Option<builds::Weight>,
        renders: bool,
    ) {
        let what = TurnedAway {
            load,
            weight,
            renders,
        };
        let mut state = self.lock();
        let refused = refused_of(&state, asker);
        let over = |one: &TurnedAway| {
            one.like(&what) || (one.weight.is_none() && !holds(&state, asker, one))
        };
        let over: Vec<TurnedAway> = refused.into_iter().filter(over).collect();
        no_longer(&mut state, asker.who(), |one| over.contains(one));
    }
}

/// Sentences as one text, the empty ones left out.
fn sentences(all: impl IntoIterator<Item = String>) -> String {
    let all: Vec<String> = all.into_iter().filter(|text| !text.is_empty()).collect();
    all.join(" ")
}

/// "a", "a and b", "a, b and c".
fn listed(all: &[&str]) -> String {
    match all {
        [] => String::new(),
        [one] => one.to_string(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{
        asks, broker_with, command, free_room, heard, little_memory, quiet, rails,
        repository_with_train, room_for_one, sub, Told,
    };
    use super::*;
    use tokio::task::JoinHandle;

    const LANDING: &str = "the landing of my/game";
    const ITS_TURN: &str =
        "Your turn at the landing of my/game has not come yet: call pc_wait again to wait for it.";
    const FREE: &str = "The computer is not reserved: run your command or tool call now.";

    type Waiting = JoinHandle<Result<String, String>>;

    /// "ui" builds on a computer with room for one build, and holds the landing "art" is in line for.
    fn in_line() -> (Arc<Broker>, ToolActivity) {
        let broker = broker_with(vec![], None);
        broker.read_with(room_for_one);
        let (build, built) = command("build", "cargo build --release");
        for (run, chat) in [("run-ui", "ui"), ("run-art", "art")] {
            broker.run_started(run, chat);
            broker.take_turn(run, chat, "main", LANDING, true, "Push");
        }
        broker.tool("run-ui", &build);
        (broker, built)
    }
    /// The same with that build done and "bench" measuring, which refused `asker` its tests.
    fn in_line_and_refused(asker: Asker) -> Arc<Broker> {
        let (broker, built) = in_line();
        broker.tool("run-ui", &built);
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        assert!(asks(&broker, asker, "npm test", "claude:1").is_some());
        broker
    }
    /// `asker` waits, beside what its reply hears of that.
    fn waits(broker: &Arc<Broker>, asker: Asker<'static>) -> (Waiting, Told) {
        let ((told, tell), broker) = (heard(), broker.clone());
        let cancel = CancellationToken::new();
        let wait = async move { broker.wait(asker, &cancel, &tell).await };
        (tokio::spawn(wait), told)
    }
    async fn a_moment() {
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    async fn answer(waiting: Waiting) -> String {
        let answer = tokio::time::timeout(Duration::from_secs(60), waiting).await;
        answer.expect("within a minute").unwrap().unwrap()
    }
    /// The chats in line for a name, its holder first.
    fn line(broker: &Broker) -> Vec<String> {
        let turns = broker.snapshot().turns.into_iter();
        turns.map(|turn| turn.conversation_id).collect()
    }

    /// The wait of a chat in line for a project's pipeline went on until its turn came, an hour or two
    /// after the slot for its build had.
    #[tokio::test]
    async fn a_wait_ends_with_whichever_comes_first_and_the_rest_keeps_its_place() {
        let (broker, built) = in_line();
        assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_some());
        let (waiting, told) = waits(&broker, "art".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        broker.tool("run-ui", &built);
        let slot = answer(waiting).await;
        assert!(
            slot.starts_with("A build slot is free for you after") && slot.ends_with(ITS_TURN),
            "{slot}"
        );
        assert_eq!(*told.lock().unwrap(), [None, Some("slot"), None]);
        assert_eq!(line(&broker), ["ui", "art"]);
        // Its build under way, it waits for its turn.
        assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_none());
        let (waiting, told) = waits(&broker, "art".into());
        a_moment().await;
        broker.release_turns("ui", Some("main")).unwrap();
        let turn = answer(waiting).await;
        assert!(
            turn.starts_with("Your turn came after")
                && turn.ends_with(
                    "Release it with pc_release (landing: true) as soon as you are done."
                ),
            "{turn}"
        );
        assert_eq!(*told.lock().unwrap(), [None, Some("turn"), None]);
    }

    #[tokio::test]
    async fn a_turn_that_comes_first_leaves_the_build_its_place_in_line() {
        let (broker, _) = in_line();
        let place = asks(&broker, "art".into(), "cargo test", "claude:1").unwrap();
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.release_turns("ui", Some("main")).unwrap();
        let turn = answer(waiting).await;
        assert!(
            turn.starts_with("Your turn came after")
                && turn.ends_with(
                    "Your build still waits for a slot: call pc_wait again before running it."
                ),
            "{turn}"
        );
        let slots = broker.snapshot().slots;
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].id, format!("slot-{}", place.place.unwrap()));
    }

    #[tokio::test]
    async fn a_wait_hears_of_all_that_came_at_once() {
        let (broker, _) = in_line();
        assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_some());
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        {
            let mut state = broker.lock();
            Broker::grant_slots(&mut state, &mut free_room(40 << 30), Instant::now());
        }
        broker.release_turns("ui", Some("main")).unwrap();
        let both = answer(waiting).await;
        assert!(
            both.starts_with("A build slot is free for you after")
                && both.contains(" Your turn came after")
                && !both.contains("call pc_wait again"),
            "{both}"
        );
        // Neither is told again.
        assert!(broker.deliver("art").is_none());
    }

    #[tokio::test]
    async fn a_wait_ends_with_the_measurement_that_refused_a_command_though_a_turn_is_awaited() {
        let broker = in_line_and_refused("art".into());
        let (waiting, told) = waits(&broker, "art".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        assert_eq!(broker.snapshot().reservations[0].held, 1);
        broker.release("bench").unwrap();
        let free = answer(waiting).await;
        assert!(
            free.starts_with("The computer is free again after")
                && free.ends_with(&format!(": run your command or tool call now. {ITS_TURN}")),
            "{free}"
        );
        assert_eq!(*told.lock().unwrap(), [None, Some("held"), None]);
        assert_eq!(line(&broker), ["ui", "art"]);
    }

    /// An agent takes a while to ask: what refused it is over by then, and it hears so at once rather
    /// than once its turn comes.
    #[tokio::test]
    async fn a_wait_that_begins_after_the_measurement_ended_says_so_at_once() {
        let broker = in_line_and_refused("art".into());
        broker.release("bench").unwrap();
        assert_eq!(
            answer(waits(&broker, "art".into()).0).await,
            format!("{FREE} {ITS_TURN}")
        );
        // Told so once, it waits for its turn.
        let (waiting, told) = waits(&broker, "art".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        assert_eq!(*told.lock().unwrap(), [None, Some("turn")]);
        waiting.abort();
        // What it was refused runs meanwhile, or its reply ends: it waits for that no more.
        for ends in [false, true] {
            let broker = in_line_and_refused("art".into());
            broker.release("bench").unwrap();
            match ends {
                true => broker.run_ended("run-art"),
                false => assert!(asks(&broker, "art".into(), "npm test", "claude:1").is_none()),
            }
            assert!(broker.lock().turned_away.is_empty(), "{ends}");
        }
    }

    #[tokio::test]
    async fn a_wait_that_begins_after_the_slot_went_to_the_next_says_so_at_once() {
        let (broker, _) = in_line();
        assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_some());
        // Another kind of command goes ahead, which is not what it waits for.
        assert!(asks(&broker, "art".into(), "npm test", "claude:2").is_none());
        for at in [Instant::now(), Instant::now() + GRANT] {
            let mut state = broker.lock();
            Broker::grant_slots(&mut state, &mut free_room(40 << 30), at);
        }
        assert!(broker.snapshot().slots.is_empty());
        assert_eq!(
            answer(waits(&broker, "art".into()).0).await,
            format!("{FREE} {ITS_TURN}")
        );
    }

    /// Seven sub-agents waited until their chat's turn came, over eight hours in all, and each was
    /// told that this chat held it.
    #[tokio::test]
    async fn a_sub_agent_waits_for_what_was_refused_to_it_and_not_for_its_chat_s_turn() {
        let one = sub("art", "one");
        let broker = in_line_and_refused(one);
        let (waiting, _) = waits(&broker, one);
        a_moment().await;
        broker.release_turns("ui", Some("main")).unwrap();
        a_moment().await;
        assert!(!waiting.is_finished());
        let own = broker
            .deliver("art")
            .expect("its chat's own agent hears it");
        assert!(own.contains("Your turn came: this chat holds"), "{own}");
        broker.release("bench").unwrap();
        let free = answer(waiting).await;
        assert!(
            free.starts_with("The computer is free again after")
                && free.ends_with(": run your command or tool call now."),
            "{free}"
        );
    }

    #[tokio::test]
    async fn a_sub_agent_waits_for_its_chat_s_turn_once_it_asks_for_it() {
        let ((broker, _), one) = (in_line(), sub("art", "one"));
        assert_eq!(
            answer(waits(&broker, one).0).await,
            format!("{FREE} This chat waits for its turn at {LANDING}: to wait for it here, ask for it with pc_reserve (landing: true).")
        );
        broker.take_turn("run-art", one, "main", LANDING, true, "Push");
        assert_eq!(line(&broker), ["ui", "art"]);
        let (waiting, _) = waits(&broker, one);
        a_moment().await;
        assert!(!waiting.is_finished());
        broker.release_turns("ui", Some("main")).unwrap();
        let turn = answer(waiting).await;
        assert!(turn.starts_with("Your turn came after"), "{turn}");
    }

    /// A sub-agent that ended may have left its chat in line.
    #[tokio::test]
    async fn a_chat_s_own_agent_waits_for_what_its_sub_agents_asked_for_with_nothing_of_its_own() {
        let one = sub("art", "one");
        for busy in [false, true] {
            let (broker, _) = in_line();
            broker.take_turn("run-art", one, "main", LANDING, true, "Push");
            if busy {
                assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_some());
            }
            let (waiting, told) = waits(&broker, "art".into());
            a_moment().await;
            let what = if busy { "slot" } else { "turn" };
            assert_eq!(*told.lock().unwrap(), [None, Some(what)]);
            broker.release_turns("ui", Some("main")).unwrap();
            a_moment().await;
            assert_eq!(waiting.is_finished(), !busy);
            // The one that asked hears it too.
            let its = broker.deliver(one).expect("a message");
            assert!(its.contains("Your turn came: this chat holds"), "{its}");
            waiting.abort();
        }
    }

    #[tokio::test]
    async fn a_wait_for_a_window_ends_with_the_slot_its_build_waits_for() {
        let (broker, built) = in_line();
        let (tests, tested) = command("tests", "npm test");
        broker.tool("run-art", &tests);
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        assert!(asks(&broker, "bench".into(), "cargo build", "claude:1").is_some());
        let (waiting, told) = waits(&broker, "bench".into());
        a_moment().await;
        broker.tool("run-ui", &built);
        let slot = answer(waiting).await;
        assert!(
            slot.starts_with("A build slot is free for you after")
                && slot.ends_with(
                    "Your window has not opened yet: call pc_wait again to wait for it."
                ),
            "{slot}"
        );
        assert_eq!(*told.lock().unwrap(), [None, Some("slot"), None]);
        assert!(asks(&broker, "bench".into(), "cargo build", "claude:1").is_none());
        let (waiting, told) = waits(&broker, "bench".into());
        a_moment().await;
        broker.tool("run-art", &tested);
        let open = answer(waiting).await;
        assert!(open.starts_with("The window is open:"), "{open}");
        assert_eq!(*told.lock().unwrap(), [None, Some("held"), None]);
    }

    /// The window open and heard of, a measured run that waits for room waits: its wait came back at
    /// once with the window until then, and the run was refused again.
    #[tokio::test]
    async fn a_measured_run_waits_for_room_with_its_window_open() {
        let broker = broker_with(vec![], None);
        broker.read_with(little_memory);
        broker.run_started("run-bench", "bench");
        let run = "UnrealEditor-Cmd.exe Game.uproject -ExecCmds=\"Automation RunTests Game\"";
        assert!(asks(&broker, sub("bench", "one"), run, "claude:1").is_none());
        broker.reserve("run-bench", "bench", "Frame timing", None);
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        assert!(asks(&broker, "bench".into(), run, "claude:2").is_some());
        let (waiting, told) = waits(&broker, "bench".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        assert_eq!(*told.lock().unwrap(), [None, Some("slot")]);
        waiting.abort();
        // With nothing of its own to wait for, the wait says again that the computer is held.
        broker.lock().slots.clear();
        broker.lock().turned_away.clear();
        let open = answer(waits(&broker, "bench".into()).0).await;
        assert!(open.starts_with("The window is open:"), "{open}");
    }

    /// Told that its chat's turn had come, a sub-agent released it: its chat lost its place in a line
    /// of over an hour. Of four that gave up such a place, the three that meant to had named it.
    #[tokio::test]
    async fn a_release_that_names_nothing_gives_up_no_place_in_line() {
        let ((broker, built), one) = (in_line(), sub("art", "one"));
        assert!(broker.release_turns("art", None).is_none());
        assert_eq!(
            broker.nothing_released("art".into()),
            format!("Released nothing: this chat is in line for {LANDING} (landing: true). Name it to give it up.")
        );
        assert_eq!(line(&broker), ["ui", "art"]);
        broker.release_turns("ui", None).unwrap();
        assert_eq!(line(&broker), ["art"]);
        // A sub-agent gives back what it asked for itself, or what it names.
        assert!(broker.release_turns(one, None).is_none());
        assert_eq!(
            broker.nothing_released(one),
            format!("Released nothing: this chat holds {LANDING} (landing: true). Name it to give it up.")
        );
        broker.take_turn("run-art", one, "main", LANDING, true, "Push");
        assert!(broker.release_turns(one, None).is_some());
        broker.take_turn("run-ui", "ui", "main", LANDING, true, "Push");
        broker.take_turn("run-art", "art", "main", LANDING, true, "Push");
        let left = broker.release_turns(one, Some("main")).unwrap();
        assert!(left.starts_with("Left the line for"), "{left}");
        assert_eq!(
            broker.nothing_released(one),
            "This chat holds no reservation."
        );
        // Nor does it end its chat's measurement before that began.
        broker.reserve("run-art", "art", "Frame timing", None);
        assert_eq!(
            broker.release_unnamed(one).unwrap_err(),
            "Released nothing: another agent of this chat reserved the computer (Frame timing), and gives that up itself."
        );
        broker.tool("run-ui", &built);
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        assert!(broker.release_unnamed(one).is_ok());
    }

    /// A chat that held its landing turn and waited in line to measure gave up that place with the
    /// `pc_release` that was to end its turn.
    #[test]
    fn a_release_that_names_nothing_gives_back_what_is_held_before_a_place_in_line() {
        let (broker, _) = in_line();
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker.reserve("run-ui", "ui", "Loading times", None);
        let measures = || -> Vec<String> {
            let reservations = broker.snapshot().reservations.into_iter();
            reservations.map(|r| r.conversation_id).collect()
        };
        let released = broker.release_unnamed("ui".into()).unwrap();
        assert!(released.starts_with("Released the landing"), "{released}");
        assert_eq!((line(&broker), measures().len()), (vec!["art".into()], 2));
        broker.release_unnamed("ui".into()).unwrap();
        assert_eq!(measures(), ["bench"]);
        assert_eq!(
            broker.release_unnamed("ui".into()).unwrap_err(),
            "This chat holds no reservation."
        );
        // The computer before a name, but for a sub-agent the name it asked for itself before the
        // window its chat's own agent opened.
        for (asker, first) in [
            ("bench".into(), "Released: "),
            (sub("bench", "one"), "Released x"),
        ] {
            let broker = broker_with(vec![], None);
            broker.run_started("run-bench", "bench");
            broker.reserve("run-bench", "bench", "Frame timing", None);
            broker.take_turn("run-bench", asker, "name:x", "x", false, "Edit");
            assert_eq!(broker.snapshot().reservations[0].phase, "open");
            let text = broker.release_unnamed(asker).unwrap();
            let computer = broker.snapshot().reservations.is_empty();
            assert_eq!(computer, asker.agent.is_none(), "{first}: {text}");
            broker.release_unnamed(asker).unwrap();
            assert!(
                broker.snapshot().reservations.is_empty() && broker.snapshot().turns.is_empty()
            );
        }
    }

    /// A message to a chat whose reply only waits begins its next reply before that one ends: its turn
    /// went with the reply that had ended, minutes later, though the chat worked on.
    #[test]
    fn a_turn_goes_on_with_the_reply_that_takes_its_chat_over() {
        let (broker, _) = in_line();
        broker.run_started("run-art-2", "art");
        broker.run_ended("run-art");
        assert!(broker.snapshot().turns[1].kept_until.is_none());
        broker.watch_at(None, &[], Instant::now() + TURN_KEEP);
        assert_eq!(line(&broker), ["ui", "art"]);
        // That one ended too, it waits for the chat's next.
        broker.run_ended("run-art-2");
        assert!(broker.snapshot().turns[1].kept_until.is_some());
        broker.watch_at(None, &[], Instant::now() + TURN_KEEP);
        assert_eq!(line(&broker), ["ui"]);
    }

    /// Two agents of a chat may both ask for its turn or its measurement: the wait of the first ended
    /// with that, and told that the measurement was over.
    #[tokio::test]
    async fn a_wait_goes_on_though_another_agent_of_its_chat_asks_for_the_same() {
        let ((broker, built), one) = (in_line(), sub("art", "one"));
        let (own, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.take_turn("run-art", one, "main", LANDING, true, "Push");
        let (its, _) = waits(&broker, one);
        a_moment().await;
        assert!(!own.is_finished() && !its.is_finished());
        broker.release_turns("ui", Some("main")).unwrap();
        for (waiting, says) in [
            (own, "This chat's turn came after"),
            (its, "Your turn came after"),
        ] {
            let came = answer(waiting).await;
            assert!(came.starts_with(says), "{came}");
        }
        assert!(broker.deliver("art").is_none() && broker.deliver(one).is_none());
        // So with a measurement.
        for ends in [false, true] {
            let _ = broker.release("art");
            let (build, _) = command("build", "cargo build --release");
            broker.tool("run-ui", &build);
            broker.reserve("run-art", "art", "Frame timing", None);
            let (own, _) = waits(&broker, "art".into());
            a_moment().await;
            broker.reserve("run-art", one, "Frame timing", None);
            a_moment().await;
            assert!(!own.is_finished());
            match ends {
                false => {
                    broker.tool("run-ui", &built);
                    // Which the one that asked last measures in.
                    let open = answer(own).await;
                    assert!(
                        open.starts_with("The window that another agent of this chat reserved (Frame timing) is open after"),
                        "{open}"
                    );
                    {
                        // Told so in its wait, it hears it no second time, however long the other
                        // leaves it unheard.
                        let mut state = broker.lock();
                        let first = &mut state.queue[0];
                        let long = Instant::now().checked_sub(UNHEARD);
                        first.own_heard = first.own_heard.filter(|at| Some(*at) == first.opened);
                        first.own_heard = first.own_heard.and(long);
                        first.opened = long;
                    }
                    assert!(broker.deliver("art").is_none());
                    assert!(broker
                        .deliver(one)
                        .unwrap()
                        .contains("The window of your reservation"));
                }
                true => {
                    broker.release("art").unwrap();
                    assert_eq!(
                        own.await.unwrap().unwrap_err(),
                        "This chat's reservation ended before its window opened."
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn a_wait_whose_measurement_ends_names_what_it_still_waits_for() {
        let (broker, _) = in_line();
        broker.reserve("run-art", "art", "Frame timing", None);
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.release("art").unwrap();
        assert_eq!(
            waiting.await.unwrap().unwrap_err(),
            format!("This chat's reservation ended before its window opened. {ITS_TURN}")
        );
        // With its window open and heard of, it waits for the room its run needs until that ends.
        let broker = broker_with(vec![], None);
        broker.read_with(little_memory);
        broker.run_started("run-bench", "bench");
        let run = "UnrealEditor-Cmd.exe Game.uproject -ExecCmds=\"Automation RunTests Game\"";
        assert!(asks(&broker, sub("bench", "one"), run, "claude:1").is_none());
        broker.reserve("run-bench", "bench", "Frame timing", None);
        assert!(asks(&broker, "bench".into(), run, "claude:2").is_some());
        let (waiting, _) = waits(&broker, "bench".into());
        a_moment().await;
        broker.release("bench").unwrap();
        assert_eq!(
            waiting.await.unwrap().unwrap_err(),
            "This chat's reservation ended. Your game or test run still waits for room: call pc_wait again before running it."
        );
    }

    /// Told to run its command, a sub-agent that was to measure ran beside the work its chat's window
    /// still waited for.
    #[tokio::test]
    async fn a_sub_agent_hears_how_to_wait_for_the_window_its_chat_reserved() {
        let ((broker, built), one) = (in_line(), sub("bench", "one"));
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        let told = answer(waits(&broker, one).0).await;
        assert_eq!(told, "This chat reserved the computer to measure, and its window has not opened yet: to wait for it here, call pc_reserve, which keeps the chat's place in line. What measures nothing may run now.");
        broker.tool("run-ui", &built);
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        assert_eq!(
            answer(waits(&broker, one).0).await,
            "This chat holds the computer: run your command or tool call now."
        );
    }

    /// One refusal was kept, the last: a tool call turned back after a build made its wait forget that
    /// build, and a quick command that ran forgot them both.
    #[tokio::test]
    async fn a_wait_ends_for_all_the_gate_turned_back_until_the_like_of_it_ran() {
        let broker = in_line_and_refused("art".into());
        let build = TurnedAway {
            load: Load::UNKNOWN,
            weight: Some(builds::Weight::Build),
            renders: false,
        };
        assert!(asks(&broker, "art".into(), "cargo test", "claude:2").is_some());
        let tool = broker.gate_call("art", "unreal-mcp", "play", Some("claude:3"), "pc_wait");
        assert!(tool.is_some());
        let refused = |broker: &Broker| {
            let state = broker.lock();
            let refused = state.turned_away.get(&("art".into(), None));
            refused.cloned().unwrap_or_default()
        };
        let test = TurnedAway {
            weight: None,
            ..build
        };
        let tool = TurnedAway {
            renders: true,
            ..test
        };
        assert_eq!(refused(&broker), [test, build, tool]);
        // Its test runs once nothing holds it, and the tool call is waited for no more either.
        broker.release("bench").unwrap();
        assert!(asks(&broker, "art".into(), "npm test", "claude:4").is_none());
        assert_eq!(refused(&broker), [build]);
        // The build outlives work of another kind, and a build that soon ends.
        broker.went_ahead("art".into(), Load::Heavy, Some(builds::Weight::Run), true);
        broker.went_ahead("art".into(), Load::SOON, build.weight, false);
        assert_eq!(refused(&broker), [build]);
        assert_eq!(
            answer(waits(&broker, "art".into()).0).await,
            format!("{FREE} {ITS_TURN}")
        );
        assert_eq!(refused(&broker), []);
        // One that weighs nothing is kept while a measurement holds it still, as one of GPU work alone
        // holds a tool call and no build.
        broker.reserve_scoped("run-bench", "bench", "GPU passes", None, Scope::Gpu);
        broker.turned_away("art".into(), Load::UNKNOWN, None, true);
        broker.turned_away("art".into(), Load::UNKNOWN, None, false);
        broker.went_ahead("art".into(), Load::Heavy, build.weight, false);
        assert_eq!(refused(&broker), [tool]);
        broker.went_ahead("art".into(), Load::Heavy, None, false);
        assert_eq!(refused(&broker), [tool]);
        broker.went_ahead("art".into(), Load::Heavy, None, true);
        assert_eq!(refused(&broker), []);
    }

    /// Agents called pc_wait with the edit before their build, out of habit, and waited for all of another
    /// chat's measurement, though nothing of theirs had been turned back and that build might have started.
    #[tokio::test]
    async fn an_agent_nothing_was_turned_back_from_waits_only_while_nothing_may_start() {
        let broker = broker_with(vec![], None);
        broker.run_started("run-ui", "ui");
        let (suite, passed) = command("suite", "npm run verify");
        broker.tool("run-ui", &suite);
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker.run_started("run-art", "art");
        let (waiting, _) = waits(&broker, "art".into());
        let heard = tokio::time::timeout(Duration::from_secs(5), answer(waiting)).await;
        let heard = heard.expect("older work runs, and what ends soon may start beside it");
        assert!(heard.starts_with("Nothing of yours waits"), "{heard}");
        // As the last of what was let in ends, and while the other chat measures, nothing may start.
        let (late, ended) = command("late", "node patch.mjs");
        broker.tool("run-art", &late);
        broker.tool("run-ui", &passed);
        broker.run_started("run-api", "api");
        let (waiting, _) = waits(&broker, "api".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        broker.tool("run-art", &ended);
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        a_moment().await;
        assert!(!waiting.is_finished());
        broker.release("bench").unwrap();
        let heard = answer(waiting).await;
        assert!(heard.starts_with("The computer is free again"), "{heard}");
    }

    /// Git's landing step was refused before its chat held the turn, which lets it run: its next wait
    /// ended at once for a step long done.
    #[tokio::test]
    async fn a_landing_step_that_ran_is_waited_for_no_more() {
        let (broker, _) = in_line();
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker.tool("run-ui", &command("build", "cargo build --release").1);
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        assert!(asks(&broker, "art".into(), "git push origin main", "claude:1").is_some());
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.release_turns("ui", Some("main")).unwrap();
        let turn = answer(waiting).await;
        assert!(
            turn.ends_with("The computer is still reserved (Git's landing steps run all the same): call pc_wait again before running what waits for it."),
            "{turn}"
        );
        assert!(asks(&broker, "art".into(), "git push origin main", "claude:2").is_none());
        assert!(broker.lock().turned_away.is_empty());
    }

    /// A chat that handed over is told to call `pc_wait` before it runs anything: one in line for a
    /// turn waited for that instead.
    #[tokio::test]
    async fn a_chat_that_handed_over_waits_for_the_measurement_beside_its_turn() {
        let (broker, _) = in_line();
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker
            .message("bench", "art", "Close the editor.", true)
            .unwrap();
        broker.deliver("art").unwrap();
        broker.hand_over("art").await.unwrap().unwrap();
        let (waiting, told) = waits(&broker, "art".into());
        a_moment().await;
        assert_eq!(*told.lock().unwrap(), [None, Some("held")]);
        broker.release("bench").unwrap();
        let free = answer(waiting).await;
        assert!(
            free.starts_with("The computer is free again after") && free.ends_with(ITS_TURN),
            "{free}"
        );
    }

    /// A sub-agent waits in `pc_wait` while its chat's own agent, which it holds up, cannot read: what
    /// other chats write reaches it. What Agent Studio tells that agent did too, and was lost to it.
    #[tokio::test]
    async fn a_sub_agent_that_waits_leaves_its_chat_s_notices_to_its_chat() {
        let one = sub("art", "one");
        let broker = in_line_and_refused(one);
        let (waiting, _) = waits(&broker, one);
        a_moment().await;
        let notice = Message::notice("art", "your work may have stalled.".into());
        broker.lock().messages.push(notice);
        broker.version.send_modify(|version| *version += 1);
        a_moment().await;
        assert!(!waiting.is_finished());
        broker.message("ui", "art", "Main moved.", false).unwrap();
        let read = answer(waiting).await;
        assert!(
            read.contains("Main moved.") && !read.contains("stalled"),
            "{read}"
        );
        // Read, it leaves the sidebar, and stays for the chat's own agent, which may be at work.
        assert!(broker.snapshot().messages.is_empty());
        assert!(!broker.status("ui", None).contains("is not read yet"));
        assert!(broker.deliver(one).is_none());
        let (waiting, _) = waits(&broker, one);
        a_moment().await;
        assert!(!waiting.is_finished());
        let own = broker.deliver("art").unwrap();
        assert!(
            own.contains("stalled") && own.contains("Main moved."),
            "{own}"
        );
        assert!(broker.lock().messages.is_empty());
        // Read by one of its agents, it is no message its reply ended without reading.
        broker.message("ui", "art", "And again.", false).unwrap();
        assert!(answer(waiting).await.contains("And again."));
        broker.run_ended("run-art");
        assert!(broker.lock().messages.is_empty());
    }

    /// An ask to hand over that a sub-agent's wait took was never told to its chat's own agent, whose
    /// commands ran on while the window waited for it.
    #[tokio::test]
    async fn an_ask_to_hand_over_that_a_sub_agent_reads_reaches_its_chat_s_own_agent() {
        for handed in [false, true] {
            let ((broker, _), one) = (in_line(), sub("art", "one"));
            broker.run_started("run-bench", "bench");
            broker.reserve("run-bench", "bench", "Frame timing", None);
            broker.take_turn("run-art", one, "main", LANDING, true, "Push");
            broker
                .message("bench", "art", "Close the editor.", true)
                .unwrap();
            assert!(answer(waits(&broker, one).0)
                .await
                .contains("Close the editor."));
            if handed {
                // Its sub-agent handed over: nothing is asked of its own any more.
                broker.hand_over(one).await.unwrap().unwrap();
            }
            let own = broker.deliver("art");
            assert_eq!(
                own.is_some_and(|own| own.contains("Close the editor.")),
                !handed
            );
        }
    }

    /// Reserved and waiting for its window, an agent whose earlier refusal was over was told to run its
    /// command now: a measured run began beside the work its window still waited for.
    #[tokio::test]
    async fn an_agent_that_is_to_measure_is_not_told_to_run_before_its_window_opens() {
        let (broker, _) = in_line();
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        assert!(asks(&broker, "art".into(), "npm test", "claude:1").is_some());
        broker.reserve("run-art", "art", "Loading times", None);
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.release("bench").unwrap();
        assert_eq!(
            answer(waiting).await,
            "What measures nothing may run now: this chat's window has not opened yet. Your window has not opened yet and your turn at the landing of my/game has not come yet: call pc_wait again, which returns with whichever comes first."
        );
    }

    /// A measurement of GPU work alone lets builds and headless tests run: agents that waited for what an
    /// earlier one had refused, or for nothing of their own, waited it out all the same.
    #[tokio::test]
    async fn a_measurement_of_gpu_work_alone_holds_no_wait_for_what_it_lets_run() {
        let broker = in_line_and_refused("art".into());
        broker.run_started("run-gpu", "gpu");
        broker.reserve_scoped("run-gpu", "gpu", "GPU passes", None, Scope::Gpu);
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.release("bench").unwrap();
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        let free = answer(waiting).await;
        assert!(
            free.starts_with("Your command may run now, though the computer is still reserved: run it. Other chats' games")
                && free.ends_with(ITS_TURN),
            "{free}"
        );
        // Nothing of another's was turned back: it may try.
        broker.run_started("run-new", "new");
        let free = answer(waits(&broker, "new".into()).0).await;
        assert!(free.starts_with("Nothing of yours waits"), "{free}");
        // What it did turn back waits.
        let play = broker.gate_call("new", "unreal-mcp", "play", Some("claude:9"), "pc_wait");
        assert!(play.is_some());
        let (waiting, told) = waits(&broker, "new".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        assert_eq!(*told.lock().unwrap(), [None, Some("held")]);
    }

    /// An agent in line for a turn that wanted its build no more was told of the slot by every wait, one
    /// after the other, for the two minutes the slot was kept.
    #[tokio::test]
    async fn a_slot_an_agent_heard_of_ends_no_second_wait_for_something_else() {
        let (broker, built) = in_line();
        assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_some());
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.tool("run-ui", &built);
        assert!(answer(waiting)
            .await
            .starts_with("A build slot is free for you"));
        let (waiting, told) = waits(&broker, "art".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        assert_eq!(*told.lock().unwrap(), [None, Some("turn")]);
        // What comes then names the slot too, while it is kept.
        broker.release_turns("ui", Some("main")).unwrap();
        let turn = answer(waiting).await;
        assert!(
            turn.starts_with("A build slot is free for you")
                && turn.contains("Your turn came after"),
            "{turn}"
        );
        // With nothing else to wait for, each says so.
        for _ in 0..2 {
            let slot = answer(waits(&broker, "art".into()).0).await;
            assert!(slot.starts_with("A build slot is free for you"), "{slot}");
        }
    }

    /// The slot of a build that soon ends hid that the same build, left in the background, was held by a
    /// measurement: told to run it, its agent was refused again.
    #[tokio::test]
    async fn a_place_in_line_hides_no_refusal_of_heavier_work() {
        let (broker, _) = in_line();
        assert!(asks(&broker, "art".into(), "cargo test", "claude:1").is_some());
        {
            let mut state = broker.lock();
            state.slots[0].load = Load::SOON;
            state.slots[0].granted = Some(Instant::now());
        }
        let build = Some(builds::Weight::Build);
        broker.turned_away("art".into(), Load::UNKNOWN, build, false);
        let refused = |broker: &Broker| refused(&broker.lock(), "art".into()).len();
        assert_eq!(refused(&broker), 1);
        broker.lock().slots[0].load = Load::UNKNOWN;
        assert_eq!(refused(&broker), 0);
    }

    /// Told to call `pc_wait` again for its turn while its window is open, an agent's every wait returned
    /// at once with that window.
    #[tokio::test]
    async fn with_its_window_open_an_agent_measures_before_it_waits_for_the_rest() {
        let (broker, built) = in_line();
        broker.reserve("run-art", "art", "Frame timing", None);
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.tool("run-ui", &built);
        let open = answer(waiting).await;
        assert!(
            open.starts_with("The window is open:") && !open.contains("call pc_wait again"),
            "{open}"
        );
    }

    /// A sub-agent's waits all returned at once while its chat was asked to hand over, which only its
    /// chat's own agent may be able to do.
    #[tokio::test]
    async fn a_sub_agent_hears_once_that_its_chat_is_asked_to_hand_over() {
        let ((broker, _), one) = (in_line(), sub("art", "one"));
        broker.take_turn("run-art", one, "main", LANDING, true, "Push");
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker
            .message("bench", "art", "Close the editor.", true)
            .unwrap();
        // Read by another agent of its chat, or by itself.
        for read in [true, false] {
            if read {
                broker.deliver("art").unwrap();
            } else {
                broker.lock().queue[0].asks[0].heard.clear();
                broker.message("bench", "art", "Please.", true).unwrap();
            }
            let asked = answer(waits(&broker, one).0).await;
            assert!(asked.contains("hand over"), "{asked}");
            let (waiting, told) = waits(&broker, one);
            a_moment().await;
            assert!(!waiting.is_finished());
            assert_eq!(*told.lock().unwrap(), [None, Some("turn")]);
            waiting.abort();
        }
        // The chat's own agent reads what the other left it, then hears it with every wait, until it
        // hands over.
        assert!(broker.deliver("art").unwrap().contains("Please."));
        for _ in 0..2 {
            let asked = answer(waits(&broker, "art".into()).0).await;
            assert!(
                asked.contains("finish what you need, then call pc_release"),
                "{asked}"
            );
        }
    }

    /// A Codex sub-agent ends without a word: a turn or a window that came for it stayed unheard for as
    /// long as its chat's own agent waited for something else.
    #[tokio::test]
    async fn a_chat_s_own_agent_hears_while_it_waits_what_another_left_unheard() {
        for window in [false, true] {
            let ((broker, built), one) = (in_line(), sub("art", "one"));
            broker.take_turn(
                "run-art",
                "art",
                "name:art",
                "the art folder",
                false,
                "Edit",
            );
            broker.take_turn("run-ui", "ui", "name:ui", "the ui folder", false, "Edit");
            broker.take_turn("run-art", "art", "name:ui", "the ui folder", false, "Edit");
            match window {
                true => {
                    broker.release_turns("art", Some("main")).unwrap();
                    broker.reserve("run-art", one, "Frame timing", None);
                }
                false => {
                    broker.take_turn("run-art", one, "main", LANDING, true, "Push");
                }
            }
            let (waiting, told) = waits(&broker, "art".into());
            a_moment().await;
            broker.release_turns("ui", Some("main")).unwrap();
            broker.tool("run-ui", &built);
            a_moment().await;
            assert!(!waiting.is_finished(), "{window}");
            // A moment before it was left unheard for `UNHEARD`.
            {
                let mut state = broker.lock();
                let soon = Instant::now() + Duration::from_millis(300);
                let came = soon.checked_sub(UNHEARD).unwrap();
                match window {
                    true => state.queue[0].opened = Some(came),
                    false => {
                        let its = |t: &&mut Turn| t.agent.is_some();
                        state.turns.iter_mut().find(its).unwrap().granted = Some(came);
                    }
                }
            }
            broker.version.send_modify(|version| *version += 1);
            a_moment().await;
            assert!(!waiting.is_finished(), "{window}");
            let heard = answer(waiting).await;
            let what = match window {
                true => "Agent Studio: The window that another agent of this chat reserved (Frame timing) is open:",
                false => "Agent Studio: This chat's turn came, which another agent of it asked for: it holds the landing of my/game now",
            };
            assert!(heard.starts_with(what), "{heard}");
            // Once, and the other hears it too, where it was only busy.
            assert!(broker.deliver("art").is_none());
            assert!(broker.deliver(one).unwrap().contains(match window {
                true => "The window of your reservation (Frame timing) is open",
                false => "Your turn came: this chat holds the landing of my/game now",
            }));
            assert_eq!(told.lock().unwrap().last(), Some(&None));
        }
    }

    /// What its chat's own agent heard in a wait came again as a message, once the sub-agent that had
    /// asked for the turn left it unheard for a while.
    #[tokio::test]
    async fn a_turn_the_own_agent_heard_of_for_another_comes_to_it_once() {
        let ((broker, _), one) = (in_line(), sub("art", "one"));
        broker.take_turn("run-art", one, "main", LANDING, true, "Push");
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        broker.release_turns("ui", Some("main")).unwrap();
        let came = answer(waiting).await;
        assert!(
            came.starts_with("This chat's turn came after")
                && came.contains("which another agent of it asked for: it holds the landing of my/game now (Push)"),
            "{came}"
        );
        broker.lock().turns[0].granted = Instant::now().checked_sub(UNHEARD);
        assert!(broker.deliver("art").is_none());
        assert!(broker.deliver(one).unwrap().contains("Your turn came"));
    }

    /// A turn that came between an agent's question and the first look of its wait was told by neither.
    #[tokio::test]
    async fn a_turn_that_came_just_before_a_wait_looks_is_heard_there() {
        let (broker, _) = in_line();
        broker.release_turns("ui", Some("main")).unwrap();
        let mut seen = Seen {
            began: Instant::now(),
            all: false,
            window: false,
            opened: false,
            turns: vec![],
            cars: vec![],
            place: false,
        };
        let _listening = Listening::new(&broker, "art".into());
        let look = broker.look_for(&mut broker.lock(), "art".into(), &mut seen, false);
        let Look::Came { rest, .. } = look else {
            panic!("it came");
        };
        assert!(
            rest.starts_with("Your turn came: this chat holds"),
            "{rest}"
        );
        assert!(broker.lock().turns[0].told);
    }

    /// A Codex agent that goes on working drops its wait: its reply's time counted on as waiting.
    #[tokio::test]
    async fn a_reply_hears_that_its_agent_waits_no_more_though_its_wait_was_dropped() {
        let (broker, _) = in_line();
        let (waiting, told) = waits(&broker, "art".into());
        a_moment().await;
        waiting.abort();
        assert!(waiting.await.unwrap_err().is_cancelled());
        assert_eq!(*told.lock().unwrap(), [None, Some("turn"), None]);
    }

    #[test]
    fn a_wait_names_each_place_in_line_and_whose_window_holds_others() {
        let (broker, _) = in_line();
        broker.read_with(little_memory);
        let run = "UnrealEditor-Cmd.exe Game.uproject -ExecCmds=\"Automation RunTests Game\"";
        // Another's run holds the memory there is.
        assert!(asks(&broker, "ui".into(), run, "claude:0").is_none());
        asks(&broker, "art".into(), "cargo test", "claude:1").unwrap();
        asks(&broker, "art".into(), run, "claude:2").unwrap();
        assert_eq!(
            broker.wait_status("art".into(), false),
            "Your build still waits for a slot, your game or test run still waits for room and your turn at the landing of my/game has not come yet: call pc_wait again, which returns with whichever comes first."
        );
        // An agent that went on working hears what its own reservation does to others, not its chat's.
        broker.reserve("run-art", "art", "Frame timing", None);
        let own = broker.went_on_status("art".into());
        let one = broker.went_on_status(sub("art", "one"));
        let holds = "Meanwhile your reservation holds other chats' new work";
        assert!(own.contains(holds) && !one.contains(holds), "{own} / {one}");
    }

    /// What became of a branch came to whichever agent of its chat waited first, and to its own agent
    /// again; a sub-agent that queued another heard nothing.
    #[tokio::test]
    async fn each_agent_hears_what_became_of_the_branch_it_queued() {
        let folder = tempfile::tempdir().unwrap();
        let (_, trees) =
            repository_with_train(folder.path(), &["worktree-rivers", "worktree-bags"]);
        let one = sub("bench", "one");
        // The sub-agent waits too, ended before or after, or says nothing more.
        for ends in ["waits", "ended", "ends", "silent"] {
            let broker = broker_with(vec![], None);
            let mut rails = rails(&broker);
            broker.run_started("run-bench", "bench");
            broker.land("bench", &trees[0], "Fed rivers").unwrap();
            broker.land(one, &trees[1], "Bags").unwrap();
            broker.regrant();
            let ride = rails.next().await;
            assert_eq!(ride.cars.len(), 2);
            let own = waits(&broker, "bench".into()).0;
            let its = (ends == "waits").then(|| waits(&broker, one).0);
            a_moment().await;
            if ends == "ended" {
                broker.agent_ended(one);
            }
            rails
                .outcomes
                .send(Ok(train::Outcome {
                    landed: vec![ride.cars[0].id.clone()],
                    sha: Some("c".repeat(40)),
                    ejected: vec![train::Ejected {
                        id: ride.cars[1].id.clone(),
                        reason: "it conflicts".into(),
                        log: None,
                    }],
                    requeue: vec![],
                    note: None,
                }))
                .unwrap();
            let own = answer(own).await;
            assert!(
                own.contains("your branch worktree-rivers (aaaaaaaaaa) landed"),
                "{own}"
            );
            assert_eq!(own.contains("worktree-bags"), ends == "ended", "{own}");
            assert!(own.ends_with("nothing more to wait for."), "{own}");
            if let Some(its) = its {
                let its = answer(its).await;
                assert!(
                    its.contains("worktree-bags") && !its.contains("rivers"),
                    "{its}"
                );
                assert!(its.ends_with("nothing more to wait for."), "{its}");
            }
            assert!(broker.deliver("bench").is_none());
            if ends == "ends" {
                // Its chat's own agent waits on, and hears it at once.
                broker.take_turn("run-bench", "bench", "main", LANDING, true, "Push");
                broker.release_turns("bench", None);
                broker.run_started("run-ui", "ui");
                broker.take_turn("run-ui", "ui", "main", LANDING, true, "Push");
                broker.take_turn("run-bench", "bench", "main", LANDING, true, "Push");
                let own = waits(&broker, "bench".into()).0;
                a_moment().await;
                assert!(!own.is_finished());
                broker.agent_ended(one);
                assert!(answer(own).await.contains("worktree-bags"));
            }
            if ends == "silent" {
                // The chat's own agent reads what the other left unread, and so does that one, or the
                // chat's next reply.
                let unread = || {
                    broker.lock().messages[0].came = Instant::now().checked_sub(UNHEARD).unwrap()
                };
                broker.lock().messages[0].came = Instant::now();
                assert!(!broker.has_mail("bench", None));
                broker.run_ended("run-bench");
                broker.run_started("run-bench-2", "bench");
                assert!(broker.has_mail("bench", None));
                broker.lock().messages[0].agent = Some("one".into());
                unread();
                assert!(broker.deliver("bench").unwrap().contains("worktree-bags"));
                assert!(broker.deliver("bench").is_none());
                assert!(broker.deliver(one).unwrap().contains("worktree-bags"));
            }
            assert!(broker.lock().messages.is_empty());
        }
    }

    /// With nothing of its own to wait for, a chat's own agent waits for its sub-agent's branch, and
    /// both hear what became of it.
    #[tokio::test]
    async fn a_chat_s_own_agent_hears_too_what_became_of_the_branch_it_waited_for() {
        let folder = tempfile::tempdir().unwrap();
        let (_, trees) = repository_with_train(folder.path(), &["worktree-bags"]);
        let broker = broker_with(vec![], None);
        let mut rails = rails(&broker);
        let one = sub("bench", "one");
        broker.run_started("run-bench", "bench");
        broker.land(one, &trees[0], "Bags").unwrap();
        // It takes off only what it queued itself, which the chat's own agent may too.
        assert!(broker.withdraw(sub("bench", "two")).is_none());
        broker.regrant();
        let ride = rails.next().await;
        let (own, told) = waits(&broker, "bench".into());
        a_moment().await;
        assert_eq!(*told.lock().unwrap(), [None, Some("turn")]);
        rails
            .outcomes
            .send(Ok(train::Outcome {
                landed: vec![ride.cars[0].id.clone()],
                ..train::Outcome::default()
            }))
            .unwrap();
        let own = answer(own).await;
        assert!(
            own.starts_with("Your branch worktree-bags (aaaaaaaaaa) landed on main"),
            "{own}"
        );
        // Not again, once the sub-agent leaves it unread; and that one reads it.
        broker.lock().messages[0].came = Instant::now().checked_sub(UNHEARD).unwrap();
        assert!(!broker.has_mail("bench", None));
        let its = broker.wait(one, &CancellationToken::new(), &quiet).await;
        assert!(its
            .unwrap()
            .contains("your branch worktree-bags (aaaaaaaaaa) landed"));
    }

    #[test]
    fn a_wait_names_all_that_it_still_waits_for() {
        let (broker, _) = in_line();
        asks(&broker, "art".into(), "cargo test", "claude:1").unwrap();
        broker.take_turn("run-ui", "ui", "name:art", "the art folder", false, "Edit");
        broker.take_turn(
            "run-art",
            "art",
            "name:art",
            "the art folder",
            false,
            "Edit",
        );
        assert_eq!(
            broker.wait_status("art".into(), false),
            "Your build still waits for a slot, your turn at the landing of my/game has not come yet and your turn at the art folder has not come yet: call pc_wait again, which returns with whichever comes first."
        );
        assert_eq!(broker.wait_status("ui".into(), false), FREE);
    }

    /// What an ended sub-agent was refused is waited for by nobody, and what it asked for wakes its chat's
    /// own agent, which waits for it now.
    #[tokio::test]
    async fn a_sub_agent_that_ends_leaves_what_it_asked_for_and_nothing_else() {
        let one = sub("art", "one");
        let broker = in_line_and_refused(one);
        broker.take_turn("run-art", one, "main", LANDING, true, "Push");
        broker.release_turns("ui", Some("main")).unwrap();
        broker.take_turn("run-art", "art", "name:x", "x", false, "Edit");
        broker.take_turn("run-ui", "ui", "name:y", "y", false, "Edit");
        broker.take_turn("run-art", "art", "name:y", "y", false, "Edit");
        let (waiting, _) = waits(&broker, "art".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        broker.agent_ended(one);
        let turn = answer(waiting).await;
        assert!(turn.contains("Your turn came"), "{turn}");
        assert!(broker.lock().turned_away.is_empty());
    }

    /// Told to call `pc_wait` before it runs a command, a chat that had its background work stopped for a
    /// measurement waits for that to end.
    #[tokio::test]
    async fn a_chat_that_stopped_its_background_work_waits_for_the_measurement() {
        let (broker, _) = in_line();
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker.stop_background("art").await.unwrap();
        let (waiting, told) = waits(&broker, "art".into());
        a_moment().await;
        assert!(!waiting.is_finished());
        assert_eq!(*told.lock().unwrap(), [None, Some("held")]);
    }
}
