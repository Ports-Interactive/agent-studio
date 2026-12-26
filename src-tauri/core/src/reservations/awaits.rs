//! What an agent waits for in `pc_wait`, and how the wait ends: with whichever comes first of the
//! window of its measurement, its turn at a name, what becomes of its branch on a merge train, and
//! the computer, a slot or room for the work the gate turned back from it last. The rest keeps its
//! place in line, and the answer names it (requested 2026-12-26).
//!
//! Until then a chat's turn came before all else its agents waited for. In two days 40 waits of
//! chats in line for a project's pipeline went on until that turn came, though a build slot or the
//! computer had been free for them for 17 hours in all, and seven of them were sub-agents', which
//! had asked for no turn: told that their chat held it, one gave its chat's place in line away.
//!
//! So an agent waits for what it asked for itself. A sub-agent never waits for what is its chat's,
//! unless it asks for that turn too, which makes it the one that waits. A chat's own agent with
//! nothing of its own to wait for waits for what the chat's sub-agents asked for, since one may have
//! ended and left it that.

use super::*;

/// What the gate turned back from an agent last, until something like it goes ahead or its `pc_wait`
/// says that it may (`State::turned_away`).
#[derive(Clone, Copy, Debug)]
pub(super) struct TurnedAway {
    pub load: Load,
    /// What it weighs; none for a tool call, and for a command that neither builds nor runs.
    pub weight: Option<builds::Weight>,
}

/// What an agent waits for.
#[derive(Default)]
struct Awaits {
    /// The reservation of the computer whose window it waits for, by its place in line.
    window: Option<usize>,
    /// Its turns that have not come, by id.
    turns: Vec<String>,
    /// Its branch is on a merge train.
    car: bool,
    /// The gate turned back work of its.
    work: bool,
}
impl Awaits {
    /// What `asker` asked for or was refused itself, or with `all` what any agent of its chat asked for.
    fn of(state: &State, asker: Asker, all: bool) -> Self {
        let its = |chat: &str, agent: &Option<String>| {
            chat == asker.chat && (all || agent.as_deref() == asker.agent)
        };
        let mut cars = state.lines.values().flat_map(|line| {
            let riding = line.running.iter().flat_map(|train| &train.cars);
            line.waiting.iter().chain(riding)
        });
        Self {
            window: state
                .queue
                .iter()
                .position(|r| its(&r.conversation, &r.agent)),
            turns: state
                .turns
                .iter()
                .filter(|t| t.granted.is_none() && its(&t.conversation, &t.agent))
                .map(|t| t.id.clone())
                .collect(),
            car: cars.any(|car| its(&car.conversation, &car.agent)),
            work: place_of(state, asker).is_some() || state.turned_away.contains_key(&asker.who()),
        }
    }
    fn nothing(&self) -> bool {
        self.window.is_none() && self.turns.is_empty() && !self.car && !self.work
    }
    /// Whether `asker` waits for what any agent of its chat asked for: the chat's own, with nothing of
    /// its own to wait for.
    fn for_all(state: &State, asker: Asker) -> bool {
        asker.agent.is_none() && Self::of(state, asker, false).nothing()
    }
}

/// What a wait has seen so far.
struct Seen {
    began: Instant,
    /// `Awaits::for_all`, as it began.
    all: bool,
    window: bool,
    turns: Vec<String>,
    car: bool,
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
    /// Its reservation ended before its window opened.
    Ended,
    Waits {
        /// What for (`Broker::wait`'s `reason`).
        what: &'static str,
        /// A measurement holds its work.
        held: bool,
        /// When the holder of the computer hears what its window, still closed, waits for.
        report: Option<Instant>,
    },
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
        let mut seen = {
            let mut state = self.lock();
            let all = Awaits::for_all(&state, asker);
            // An outcome from before this wait began is no news of the branch it waits for.
            if asker.agent.is_none() && Awaits::of(&state, asker, all).car {
                state.outcomes.remove(asker.chat);
            }
            Seen {
                began: Instant::now(),
                all,
                window: false,
                turns: vec![],
                car: false,
                place: false,
            }
        };
        // While a measurement holds its work, its chat counts among those that wait for it.
        let mut guard = None;
        let mut heard = None;
        reason(None);
        let result = loop {
            // A message ends the wait: the agent reads it, and waits again when it must.
            if let Some(messages) = self.take_messages(asker, true) {
                let status = self.wait_status(asker);
                // What became of its branch was told now.
                if asker.agent.is_none() {
                    self.lock().outcomes.remove(asker.chat);
                }
                break Ok(format!("{messages}\n\n{status}"));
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
            let report = match look {
                Look::Came { window, rest } => {
                    let Some(window) = window else {
                        break Ok(rest);
                    };
                    let left = self.left_running().await;
                    let left = self.left_text(asker.chat, &left);
                    break Ok(sentences([format!("{window}{left}"), rest]));
                }
                Look::Ended => {
                    break Err("This chat's reservation ended before its window opened.".into())
                }
                Look::Waits { what, held, report } => {
                    if !held {
                        drop(guard.take());
                    }
                    if heard != Some(what) {
                        reason(Some(what));
                        heard = Some(what);
                    }
                    report
                }
            };
            // The window shows how many chats wait.
            if fresh {
                let snapshot = self.view(&self.lock());
                self.tell(&snapshot);
            }
            let pause = report.map(|at| at.saturating_duration_since(Instant::now()));
            tokio::select! {
                changed = changes.changed() => if changed.is_err() { break Err("Agent Studio stopped following reservations.".into()) },
                _ = cancel.cancelled() => break Err("Stopped while waiting for the computer.".into()),
                _ = tokio::time::sleep(pause.unwrap_or_default()), if pause.is_some() => {}
            }
        };
        if heard.is_some() {
            reason(None);
        }
        result
    }

    /// What came for `asker` of what it waits for, or what it still waits for. `was_held`: a
    /// measurement held its work until now.
    fn look_for(&self, state: &mut State, asker: Asker, seen: &mut Seen, was_held: bool) -> Look {
        if let Some(text) = self.asked_to_hand_over(state, asker.chat) {
            return Look::Came {
                window: None,
                rest: text,
            };
        }
        let now = Awaits::of(state, asker, seen.all);
        if seen.window && now.window.is_none() {
            return Look::Ended;
        }
        let held = holds_wait(state, asker);
        let after = duration(seen.began.elapsed());
        let mut waits: Vec<&'static str> = vec![];
        let (mut window, mut came) = (None, vec![]);
        // The work the gate turned back.
        if let Some(wait) = place_of(state, asker).map(|at| &mut state.slots[at]) {
            if let Some(at) = wait.granted.filter(|_| !held) {
                wait.told = true;
                let left = duration(GRANT.saturating_sub(at.elapsed()));
                let after = match seen.place {
                    true => format!(" after {after}"),
                    false => String::new(),
                };
                came.push(match wait.weight {
                    builds::Weight::Run => format!("Room for your game or test run is free{after}: run it now. The room waits {left} for it."),
                    _ => format!("A build slot is free for you{after}: run your build now. The slot waits {left} for it."),
                });
                state.turned_away.remove(&asker.who());
            } else {
                seen.place = true;
                waits.push(if held { "held" } else { "slot" });
            }
        } else if now.work && held {
            waits.push("held");
        } else if now.work {
            came.push(self.free_text(state, asker, was_held.then_some(after.as_str())));
            state.turned_away.remove(&asker.who());
        }
        let work = !waits.is_empty();
        // The window of its measurement. One it heard of ends the wait again, as it holds the others'
        // work until it is released, unless its own waits for room.
        let mut report = None;
        if let Some(at) = now.window {
            seen.window = true;
            let reservation = &mut state.queue[at];
            let heard = reservation.told == reservation.opened;
            if reservation.opened.is_none() {
                waits.push("held");
                // Holding other chats' new work, it hears every `HOLD_REPORT` what it waits for,
                // counted from this wait on.
                let since = reservation.holding.filter(|_| at == 0);
                let every = state.hold_report.unwrap_or(HOLD_REPORT);
                report = since.map(|since| since.max(seen.began) + every);
            } else if !(heard && work) {
                // The agent that reserved hears it too, where another waited.
                if reservation.agent.as_deref() == asker.agent {
                    reservation.told = reservation.opened;
                }
                window = Some(self.opened_text(&state.queue[at], seen.began.elapsed()));
            }
        }
        // Its turns.
        if !now.turns.is_empty() {
            waits.push("turn");
        }
        for id in &now.turns {
            if !seen.turns.contains(id) {
                seen.turns.push(id.clone());
            }
        }
        let mut its_turn = false;
        for turn in state.turns.iter_mut() {
            if turn.granted.is_some() && seen.turns.contains(&turn.id) {
                its_turn = true;
                turn.told |= turn.agent.as_deref() == asker.agent;
                came.push(format!(
                    "Your turn came after {after}: this chat holds {} now. Release it with pc_release ({}) as soon as you are done.",
                    turn.name,
                    release_hint(turn)
                ));
            }
        }
        // Its branch on a merge train, which lands it or gives it back.
        if now.car {
            seen.car = true;
            waits.push("turn");
        } else if seen.car {
            came.push(match state.outcomes.get(asker.chat) {
                Some(outcome) => capitalized(outcome),
                None => "This chat has no branch on a merge train any more.".into(),
            });
        }
        if window.is_some() || !came.is_empty() {
            came.extend(self.still(state, asker, seen.all, its_turn));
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
        if let Some(&what) = waits.first() {
            return Look::Waits {
                what,
                held: work && held,
                report,
            };
        }
        // What it waited for went, as a turn another agent of its chat released.
        if seen.place || !seen.turns.is_empty() {
            return Look::Came {
                window: None,
                rest: "This chat no longer waits for a build slot or a turn.".into(),
            };
        }
        // Nothing of its was turned back: it waits for whatever it may want to run.
        if held {
            return Look::Waits {
                what: "held",
                held: true,
                report: None,
            };
        }
        Look::Came {
            window: None,
            rest: self.free_text(state, asker, was_held.then_some(after.as_str())),
        }
    }

    /// What `chat` hears while the holder of the computer asks it to hand over what it holds.
    fn asked_to_hand_over(&self, state: &State, chat: &str) -> Option<String> {
        let first = state.queue.first().filter(|r| r.conversation != chat)?;
        let mut asks = first.asks.iter();
        asks.find(|a| a.conversation == chat && a.ended.is_none() && !a.closing)?;
        Some(format!(
            "{} asked this chat to hand over what it holds for its measurement ({}). Your commands run again until you do: finish what you need, then call pc_release.",
            capitalized(&self.named(&first.conversation)),
            first.purpose
        ))
    }

    /// That what `asker` wants to run may, `after` a measurement held it for that long.
    fn free_text(&self, state: &State, asker: Asker, after: Option<&str>) -> String {
        let mut text = match (state.queue.first(), after) {
            // Older work goes on, so what ends soon may start again.
            (Some(first), _) if first.conversation != asker.chat && first.holding.is_some() => {
                format!(
                    "Your command may run now, though the computer is still reserved: run it. {} until the measurement ends.",
                    capitalized(waiting_work(first.scope, true))
                )
            }
            (_, Some(after)) => {
                format!("The computer is free again after {after}: run your command or tool call now.")
            }
            (Some(_), None) => "A measurement waits for a moment when no other chat runs heavy work, and holds nothing yet: run your command or tool call now.".into(),
            (None, None) => "The computer is not reserved: run your command or tool call now.".to_string(),
        };
        // A sub-agent told to wait for its chat's turn has to ask for it.
        if asker.agent.is_some() && Awaits::of(state, asker, false).turns.is_empty() {
            let its = |t: &&Turn| t.conversation == asker.chat && t.granted.is_none();
            for turn in state.turns.iter().filter(its) {
                text.push_str(&format!(
                    " This chat waits for its turn at {}: to wait for it here, ask for it with pc_reserve.",
                    turn.name
                ));
            }
        }
        text
    }

    /// What `asker` still waits for, or with `all` any agent of its chat, and what to do about it; None
    /// when nothing. An agent whose turn came (`its_turn`) has work to run too, which a measurement holds
    /// but for Git's landing steps.
    fn still(&self, state: &State, asker: Asker, all: bool, its_turn: bool) -> Option<String> {
        let now = Awaits::of(state, asker, all);
        let mut waits: Vec<(String, &str)> = vec![];
        if now
            .window
            .is_some_and(|at| state.queue[at].opened.is_none())
        {
            waits.push(("your window has not opened yet".into(), " to wait for it"));
        }
        let place = place_of(state, asker).map(|at| &state.slots[at]);
        if (now.work || its_turn) && holds_wait(state, asker) {
            let reserved = "the computer is still reserved";
            waits.push((reserved.into(), " before running what waits for it"));
        } else if let Some(wait) = place.filter(|w| w.granted.is_none()) {
            let waiting = match wait.weight {
                builds::Weight::Run => "your game or test run still waits for room",
                _ => "your build still waits for a slot",
            };
            waits.push((waiting.into(), " before running it"));
        }
        for turn in state.turns.iter().filter(|t| now.turns.contains(&t.id)) {
            let waiting = format!("your turn at {} has not come yet", turn.name);
            waits.push((waiting, " to wait for it"));
        }
        if now.car {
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

    /// Where `asker` stands after reading its messages in `pc_wait`.
    pub(super) fn wait_status(&self, asker: Asker) -> String {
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
            return "Your window is open: measure now, then call pc_release.".into();
        }
        if open.is_none() && first.is_some_and(asked) {
            return "Your commands and tool calls run again until you hand over with pc_release."
                .into();
        }
        if let Some(still) = self.still(&state, asker, all, false) {
            return still;
        }
        // Nothing of its was turned back, or that may go now.
        if holds_wait(&state, asker) {
            "The computer is still reserved: call pc_wait again before running what waits for it."
        } else if state.outcomes.contains_key(asker.chat) {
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
            r.conversation == asker.chat && r.holding.is_some() && r.opened.is_none()
        });
        let mut text = self.wait_status(asker);
        let waits = text.contains("call pc_wait again");
        if holds {
            text.push_str(" Meanwhile your reservation holds other chats' new work: wait for your window now, or call pc_release and reserve again once you are ready to measure.");
        }
        if waits {
            text.push_str(" Do not end your turn while you still wait: once nothing else is left to do, call pc_wait and wait for its answer.");
        }
        text
    }

    /// The gate turned back what `asker` wanted to run, which its next `pc_wait` ends for.
    pub(super) fn turned_away(&self, asker: Asker, load: Load, weight: Option<builds::Weight>) {
        let what = TurnedAway { load, weight };
        self.lock().turned_away.insert(asker.who(), what);
    }

    /// Something of `asker`'s that weighs `weight` goes ahead: it waits for the like no more. A build
    /// turned back stays what it waits for while a command of another kind runs.
    pub(super) fn went_ahead(&self, asker: Asker, weight: Option<builds::Weight>) {
        let (mut state, who) = (self.lock(), asker.who());
        let last = state.turned_away.get(&who);
        if last.is_some_and(|last| last.weight == weight) {
            state.turned_away.remove(&who);
        }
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
        asks, broker_with, command, free_room, heard, little_memory, room_for_one, sub, Told,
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
        let answer = tokio::time::timeout(Duration::from_secs(5), waiting).await;
        answer.expect("within five seconds").unwrap().unwrap()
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
            format!("{FREE} This chat waits for its turn at {LANDING}: to wait for it here, ask for it with pc_reserve.")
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
        assert!(broker.release(one).is_none());
        broker.tool("run-ui", &built);
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        assert!(broker.release(one).is_some());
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
            broker.wait_status("art".into()),
            "Your build still waits for a slot, your turn at the landing of my/game has not come yet and your turn at the art folder has not come yet: call pc_wait again, which returns with whichever comes first."
        );
        assert_eq!(broker.wait_status("ui".into()), FREE);
    }
}
