//! What other chats still start while a measurement holds them and older work, begun before that,
//! keeps its window closed: whatever usually ends soon (requested 2026-12-25, hours after another
//! chat's test run of half an hour had kept a window closed with nineteen chats waiting, who could
//! have built and tested all that time).
//!
//! It delays that window by what still runs as the older work ends, and spares the others the wait
//! for all of it. docs/decisions/short-work-goes-on-before-a-measurement.md has what a month of
//! real measurements says of both, and what was tried instead.
//!
//! Once the older work no longer keeps the window closed everything waits, as ever, and the window
//! opens as the last of what was let in ends. So older work must count only while it works by itself.
//! Whether work is idle is told of a chat, not of its commands: a build let in would wake its chat's
//! idle server, which let in the next one. What tells are the readings made while that chat ran nothing
//! newer (`Alone`).
use super::*;

/// How long what usually ends soon takes at most. The texts agents read say five minutes.
pub(super) const SOON: Duration = Duration::from_secs(5 * 60);
/// How many of a kind's last times are kept.
const TIMES_KEPT: usize = 10;
/// The file beside the history that keeps how long each kind of build and run took.
pub(super) const TIMES: &str = "times.json";
/// How many times must have said that work ends soon where one does not tell: an engine's tests, what
/// `cargo run` starts, or several things in one command, of which the last may not have run.
const OFTEN: usize = 5;
/// Over about how long readings tell whether older work works by itself (`Alone::works`).
const LATELY: Duration = Duration::from_secs(60);

/// How much a command or an MCP tool call loads the computer, to a measurement that holds others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Load {
    /// It reads, lists, searches or asks Git (`light`): it runs even beside an open window.
    Light,
    /// It usually ends within `SOON`: it runs while older work keeps the window closed.
    Soon,
    Heavy,
}

/// What a command builds and runs, by how long that takes (`builds::paces`), and where: its
/// repository, every checkout and worktree of one sharing it, as a build's memory is kept
/// (`build_kind`), or the folder its CLI names where this computer reads none, as for a chat inside
/// WSL.
pub(super) struct Timed {
    parts: Vec<builds::Pace>,
    place: Option<String>,
}
impl Timed {
    /// None for a command that neither builds nor runs.
    pub fn of(command: &str, folders: &[&Path]) -> Option<Self> {
        let parts = builds::paces(command);
        if parts.is_empty() {
            return None;
        }
        let here = folders.iter().find(|folder| folder.is_dir());
        let place = here.and_then(|folder| named::repository(folder));
        let folder = || {
            let folder = here.or(folders.first())?;
            Some(folder.to_string_lossy().into_owned())
        };
        let place = place.or_else(folder).map(|place| named::key(&place));
        Some(Self { parts, place })
    }

    /// The kind its time is kept under. None where no folder is known.
    pub fn kind(&self) -> Option<String> {
        let kinds: Vec<&str> = self.parts.iter().map(|part| part.kind.as_str()).collect();
        self.placed(&kinds.join(", "))
    }
    fn placed(&self, kind: &str) -> Option<String> {
        let place = self.place.as_ref()?;
        Some(format!("{kind} in {place}"))
    }

    /// Whether it usually ends within `SOON`, by what `times` says the last ones of each kind took:
    /// `Broker::load`.
    fn ends_soon(&self, times: &HashMap<String, Vec<u64>>, awaited: bool) -> bool {
        if self.parts.iter().any(|part| part.stays) {
            return false;
        }
        // What one of a kind usually takes at most, and whether that was seen often enough to tell: of
        // one that builds alone, `once`.
        let usual = |kind: Option<String>, once: bool| {
            let times = times.get(&kind?)?;
            Some((builds::usual_most(times)?, once || times.len() >= OFTEN))
        };
        let builds = matches!(self.parts.as_slice(), [part] if !part.run);
        match usual(self.kind(), builds) {
            Some((most, _)) if most > ms(SOON) => return false,
            Some((_, true)) => return true,
            _ => {}
        }
        let mut most = 0;
        for part in &self.parts {
            match usual(self.placed(&part.kind), !part.run) {
                Some((took, true)) => most += took,
                _ if part.run => return false,
                _ => {}
            }
        }
        awaited && most <= ms(SOON)
    }
}

impl Broker {
    /// How much `command`, which is not light, loads the computer, by what it builds and runs
    /// (`timed`) and whether its agent waits for it (`Start::awaited`).
    ///
    /// A build or a test run ends soon where its kind usually does. One nobody timed yet does by its
    /// parts, where its agent waits for it: a build whose kind is unknown, as 97.7% of the first ones
    /// of their kind did in a month, but no run whose kind is, which may be an engine's whole suite, nor
    /// one timed fewer than `OFTEN` times: where those said it ends soon it took longer 2 times of 18,
    /// and 10 of 698 where more did. A game or an editor never does, since its program may stay as its
    /// command returns.
    ///
    /// What neither builds nor runs ends soon where its agent waits for it, however much time that
    /// gave it: of 89,000 such commands 1% took longer than `SOON`. Of those left in the background 44%
    /// did, and what their scripts took before does not tell which. A server never does
    /// (`builds::lasts`), whatever builds it first.
    pub(super) fn load(&self, command: &str, timed: Option<&Timed>, awaited: bool) -> Load {
        let soon = match timed {
            None => awaited,
            Some(timed) => timed.ends_soon(&self.lock().times, awaited),
        };
        match soon && builds::lasts(command) != Some(true) {
            true => Load::Soon,
            false => Load::Heavy,
        }
    }

    /// Keeps that work of `kind` took `took` until it ended, and saves it beside the history. Work that
    /// `failed` may have ended early, by a compiler's error or its user's Stop, which Claude Code
    /// reports as a failure too: it tells no more than that its kind may take that long, so it counts
    /// only where it took longer than the kind usually does, or than `SOON` before that is known.
    pub(super) fn keep_time(&self, state: &mut State, kind: String, took: Duration, failed: bool) {
        let times = state.times.entry(kind).or_default();
        let usual = builds::usual_most(times).unwrap_or(ms(SOON));
        if !failed || ms(took) > usual {
            times.push(ms(took));
            let over = times.len().saturating_sub(TIMES_KEPT);
            times.drain(..over);
        }
        state.times.retain(|_, times| !times.is_empty());
        self.save_kinds(TIMES, &state.times);
    }
}

/// What the last reading of a chat's work found (`last_read`).
pub(super) struct LastRead {
    /// The time it tells of.
    pub from: Instant,
    pub until: Instant,
    pub busy: bool,
}

/// What readings found of a chat's older work, of those made while the chat ran nothing newer, which
/// they would tell of as well.
#[derive(Default)]
pub(super) struct Alone {
    /// When the chat last ran something newer.
    beside: Option<Instant>,
    /// When the last of these readings was made.
    read: Option<Instant>,
    /// For how long the last of them found the work idle.
    idle: Duration,
    /// How much longer they must find no pause until `LATELY` has passed since its last one, beside
    /// which a window opens.
    paused: Duration,
    /// How much of about `LATELY` they found it idle, the last of them the most.
    rests: f64,
}
impl Alone {
    fn heard(&mut self, read: &LastRead) {
        // Something newer ran on for up to `TICK` after it was last seen.
        let after = |beside| read.from.saturating_duration_since(beside) >= TICK;
        if self.read.is_some_and(|at| at >= read.until) || !self.beside.is_none_or(after) {
            return;
        }
        let told = read.until.saturating_duration_since(read.from);
        self.read = Some(read.until);
        let (idle, rests) = match read.busy {
            true => (Duration::ZERO, 0.0),
            false => (self.idle + told, 1.0),
        };
        self.idle = idle;
        self.paused = match idle >= IDLE_FOR {
            true => LATELY,
            false => self.paused.saturating_sub(told),
        };
        let weight = told.as_secs_f64() / (told + LATELY).as_secs_f64();
        self.rests += (rests - self.rests) * weight;
    }

    /// Whether that work works by itself at `now`: it does not pause, and lately it made no pause in
    /// which a window would have opened, or worked for half of the time at least, as a long job does
    /// that waits for something once, and a watcher does not. Where no reading could tell for `SOON`,
    /// since the last or since others were `held`, it is taken not to.
    fn works(&self, held: Instant, now: Instant) -> bool {
        let told = self.read.unwrap_or(held);
        let works = self.idle < IDLE_FOR && (self.paused.is_zero() || self.rests <= 0.5);
        works && now.saturating_duration_since(told) < SOON
    }
}

impl Reservation {
    /// Whether it holds `load` of `conversation`, which `renders` or not: work of every chat but its
    /// own, from when it began to, or once that chat handed over, and but of one asked to hand over,
    /// which finishes what it needs first. One of GPU work alone holds only what renders. What usually
    /// ends soon runs while older work keeps its window closed, unless its chat handed over, whose
    /// commands wait from then on.
    pub(super) fn holds(&self, conversation: &str, renders: bool, load: Load) -> bool {
        let over = self.handed_over(conversation);
        let runs = match load {
            Load::Light => true,
            Load::Soon => self.waits_for_older_work() && !over,
            Load::Heavy => false,
        };
        !runs
            && (self.holding.is_some() || over)
            && (self.scope == Scope::Computer || renders)
            && self.conversation != conversation
            && !self
                .asks
                .iter()
                .any(|a| a.conversation == conversation && a.ended.is_none() && !a.closing)
    }

    /// Whether it holds the build or run that waits at `place` in line.
    pub(super) fn holds_place(&self, place: &SlotWait) -> bool {
        self.holds(&place.conversation, place.renders, place.load)
    }

    /// Whether its own chat's builds go before the others in line, whose window waits for them: once
    /// it holds the others.
    pub(super) fn goes_first(&self, conversation: &str) -> bool {
        self.holding.is_some() && self.conversation == conversation
    }

    /// Notes, while its window waits, what other chats run at `now`, `items`, and what the last reading
    /// of each found (`Alone`). What runs until it holds the others is the older work.
    pub(super) fn note_work(
        &mut self,
        items: &[Item],
        reads: Vec<(String, LastRead)>,
        now: Instant,
    ) {
        // What an ended reply left running keeps no window closed, and none of it is older work: once
        // its chat replies again, it would wake.
        let work = || items.iter().filter(|item| item.in_progress && !item.light);
        if self.holding.is_none() {
            for item in work() {
                // What was read before it began tells nothing of it.
                if self.older.insert(item.key.clone()) {
                    self.alone.remove(&item.conversation);
                }
            }
        }
        let newer = work().filter(|item| self.newer(item));
        let newer: HashSet<&String> = newer.map(|item| &item.conversation).collect();
        for (chat, read) in reads {
            let beside = newer.contains(&chat);
            let alone = self.alone.entry(chat).or_default();
            match beside {
                true => alone.beside = Some(now),
                false => alone.heard(&read),
            }
        }
    }

    /// Whether `item` began since it holds the others.
    fn newer(&self, item: &Item) -> bool {
        self.holding.is_some() && !self.older.contains(&item.key)
    }

    /// Whether `item`, which keeps its window closed at `now`, does as older work: all of it until it
    /// holds the others, and from then on what ran by then, while that works by itself as far as readings
    /// tell. Nothing does once the window had opened, which closes again only for a chat asked to hand
    /// over.
    pub(super) fn is_older(&self, item: &Item, now: Instant) -> bool {
        let Some(held) = self.holding else {
            return true;
        };
        let works = |alone: &Alone| alone.works(held, now);
        let alone = self.alone.get(&item.conversation);
        !self.had_opened && self.older.contains(&item.key) && alone.is_none_or(works)
    }

    /// Whether `item` is a command let in beside older work: one of a running reply, begun since it holds
    /// the others, unless its chat is asked to hand over, whose commands run until it does.
    pub(super) fn let_in(&self, item: &Item) -> bool {
        let asked = |ask: &Ask| ask.ended.is_none() && ask.conversation == item.conversation;
        let command = !item.kept && !item.key.starts_with(ASK);
        self.newer(item) && command && !self.asks.iter().any(asked)
    }

    /// Whether it holds other chats' work with its window still closed by older work. Once none does
    /// every new command waits, so the window opens as the last of those let in ends.
    pub(super) fn waits_for_older_work(&self) -> bool {
        let mut open = self.blockers.iter().filter(|span| span.until.is_none());
        self.opened.is_none() && self.holding.is_some() && open.any(|span| span.older)
    }

    /// Since when what `span` tells of has kept its window closed: it may have become older work, or
    /// ceased to be, meanwhile (`track`).
    pub(super) fn since(&self, span: &Span) -> Instant {
        let before = self.blockers.iter().rev().filter(|s| s.key == span.key);
        before.fold(span.from, |from, earlier| match earlier.until {
            Some(until) if until == from => earlier.from,
            _ => from,
        })
    }

    /// What of other chats' work kept its window closed until it opened, or until `now`: the older
    /// work, and what else did for the time no older work ran. What came and went beside that kept
    /// nothing closed, and only counts (`meanwhile`).
    pub(super) fn kept_closed(&self, now: Instant) -> Vec<Span> {
        let end = self.opened.unwrap_or(now);
        let (older, since): (Vec<Span>, Vec<Span>) = self.ran().partition(|span| span.older);
        let covered = Stretches::of(&older, end);
        let alone = since.into_iter().flat_map(|span| {
            let outside = covered.outside(span.from, span.until.unwrap_or(end));
            let of = move |(from, until)| Span {
                from,
                until: Some(until),
                ..span.clone()
            };
            outside.into_iter().map(of).collect::<Vec<_>>()
        });
        let mut kept = older;
        kept.extend(alone);
        kept
    }

    /// What other chats were let in with while it held them, until its window opened, or until `now`,
    /// and how long that alone kept it closed. None when nothing was.
    pub(super) fn meanwhile(&self, now: Instant) -> Option<Meanwhile> {
        let end = self.opened.unwrap_or(now);
        let (let_in, rest): (Vec<Span>, Vec<Span>) = self.ran().partition(|span| span.let_in);
        if let_in.is_empty() {
            return None;
        }
        let closed = |span: &Span| span.older || span.key.starts_with(ASK);
        let closed: Vec<Span> = rest.into_iter().filter(closed).collect();
        let covered = Stretches::of(&closed, end);
        let alone = Stretches::of(&let_in, end).0.into_iter();
        let later = alone.flat_map(|(from, until)| covered.outside(from, until));
        let distinct = |of: fn(&Span) -> &str| {
            let each: HashSet<&str> = let_in.iter().map(of).collect();
            each.len()
        };
        Some(Meanwhile {
            commands: distinct(|span| &span.key),
            chats: distinct(|span| &span.conversation),
            later: later.map(|(from, until)| until - from).sum(),
        })
    }

    /// What kept its window closed, but for commands the gate refused, which never ran though Claude
    /// Code reported them as started.
    fn ran(&self) -> impl Iterator<Item = Span> + '_ {
        let ran = self.blockers.iter();
        ran.filter(|span| !self.refused_calls.contains(&span.key))
            .cloned()
    }
}

/// What came of letting work start while older work kept a window closed, for the history.
#[derive(Debug, PartialEq)]
pub(super) struct Meanwhile {
    commands: usize,
    chats: usize,
    /// How much later the window opened for it.
    later: Duration,
}
impl Meanwhile {
    pub fn record(&self) -> Value {
        json!({"commands": self.commands, "chats": self.chats, "laterMs": ms(self.later)})
    }
}

/// Stretches of time, in order, with time between each two.
struct Stretches(Vec<(Instant, Instant)>);
impl Stretches {
    /// When any of `spans` ran, by `end`.
    fn of(spans: &[Span], end: Instant) -> Self {
        let ran = |span: &Span| (span.from, span.until.unwrap_or(end).min(end));
        let mut each: Vec<(Instant, Instant)> = spans.iter().map(ran).collect();
        each.retain(|(from, until)| from < until);
        each.sort();
        let mut all: Vec<(Instant, Instant)> = vec![];
        for (from, until) in each {
            match all.last_mut().filter(|last| last.1 >= from) {
                Some(last) => last.1 = last.1.max(until),
                None => all.push((from, until)),
            }
        }
        Self(all)
    }
    /// What of the time between `from` and `until` lies outside them.
    fn outside(&self, mut from: Instant, until: Instant) -> Vec<(Instant, Instant)> {
        let mut outside = vec![];
        for (begins, ends) in &self.0 {
            if *begins > from {
                outside.push((from, until.min(*begins)));
            }
            from = from.max(*ends);
            if from >= until {
                break;
            }
        }
        outside.push((from, until));
        outside.retain(|(from, until)| from < until);
        outside
    }
}

impl Call {
    /// The call that runs `command`, as the gate reads it.
    pub(super) fn of(command: &str, weight: Option<builds::Weight>) -> Self {
        Self {
            label: command_label(command),
            command: command.into(),
            silent: false,
            light: false,
            renders: builds::renders(command),
            weight,
            run: weight.and_then(|_| builds::run_kind(command)),
            background: false,
            stepped: false,
            monitor: false,
            lasts: builds::lasts(command),
            since: epoch_ms(),
            begun: Instant::now(),
            unreported: false,
            agent: None,
            read: (0, 0),
        }
    }

    /// Whether it may go on at `now` though its chat's work is idle, so that a window waits for it: a
    /// build or a test run waits for a lock that other work holds, and compiles as that ends. It does for
    /// as long as such work usually takes at most.
    pub(super) fn may_go_on(&self, now: Instant) -> bool {
        let builds = self.weight.is_some() && matches!(self.run, None | Some("tests"));
        builds && now.saturating_duration_since(self.begun) < SOON
    }
}

/// Counts the call `id` of `chat`, which the gate lets start while a window is still closed, as running
/// from now on: Codex reports a command a moment after its hook answered, in which a window could open
/// beside it. As it is reported, what its CLI says takes over (`Broker::tool`); until then it counts for
/// as long as its chat's work goes on (`forget_unreported`), and takes a build slot by its compilers
/// alone, since nothing tells its end.
pub(super) fn count(state: &mut State, chat: &str, id: Option<&str>, call: impl FnOnce() -> Call) {
    let closed = |r: &Reservation| r.opened.is_none() && r.conversation != chat;
    let Some(id) = id.filter(|_| state.queue.first().is_some_and(closed)) else {
        return;
    };
    let known = |run: &Run| run.calls.contains_key(id);
    if state.runs.values().any(known) {
        return;
    }
    if let Some(run) = state.runs.values_mut().find(|r| r.conversation == chat) {
        let call = Call {
            unreported: true,
            ..call()
        };
        run.calls.insert(id.into(), call);
        began(state, id);
    }
}

/// Lets go of the calls nothing was reported of (`count`) whose chat's work has gone idle since, or
/// that would have ended by `now` if they took no longer than what ends soon; of all of them once no
/// window waits.
pub(super) fn forget_unreported(state: &mut State, now: Instant) {
    let closed = state.queue.first().is_some_and(|r| r.opened.is_none());
    let unreported = state.runs.values().filter(|run| {
        let mut calls = run.calls.values();
        calls.any(|call| call.unreported)
    });
    let chats: HashSet<String> = unreported.map(|run| run.conversation.clone()).collect();
    let idle: HashSet<String> = chats
        .into_iter()
        .filter(|chat| idle_now(state, chat, now))
        .collect();
    for run in state.runs.values_mut() {
        let idle = idle.contains(&run.conversation);
        run.calls.retain(|_, call| {
            let ran = now.saturating_duration_since(call.begun);
            !call.unreported || (closed && ran < SOON && !(idle && ran >= IDLE_FOR))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::behind::tests::{left, listed, look, reads};
    use super::super::tests::{command, quiet, room_for_one};
    use super::*;
    use crate::background_work::watch;
    use crate::protocol::{activity::ToolDecoder, workflow::WorkflowDecoder};
    use std::ops::RangeInclusive;

    const MINUTE: u64 = 60_000;
    /// A folder this computer does not read, as a chat inside WSL works in.
    const GAME: &str = "/home/me/Game";
    const SERVE: &str = "npm run dev -- --port 1485";

    /// A broker that holds other chats at once, their history kept in `history`.
    fn broker(history: Option<PathBuf>) -> Arc<Broker> {
        let broker = Broker::new(
            Box::new(|_| {}),
            Box::new(|c| (c == "bench").then(|| "Chunk benchmark".into())),
            Box::new(Vec::new),
            history,
        );
        broker
            .set_settings(Settings {
                lull_minutes: 0.0,
                ..Default::default()
            })
            .unwrap();
        broker
    }
    /// Has `chat` run `run` as its call `id`: how it ended, later.
    fn runs(broker: &Broker, chat: &str, id: &str, run: &str) -> ToolActivity {
        let (started, ended) = command(id, run);
        let reply = format!("run-{chat}");
        if !broker.lock().runs.contains_key(&reply) {
            broker.run_started(&reply, chat);
        }
        broker.tool(&reply, &started);
        ended
    }
    /// `chat` asks the gate to start `run` as its call `id`, for which its agent waits or not.
    fn asks(broker: &Broker, chat: &str, run: &str, id: &str, awaited: bool) -> Option<Refusal> {
        broker.start(&Start {
            asker: chat.into(),
            command: run,
            folders: &[Path::new(GAME)],
            call: Some(&format!("claude:{id}")),
            wait: "pc_wait",
            awaited,
        })
    }
    /// The same of a call its CLI reported first, as Claude Code does, and that ends at once where it
    /// may start.
    fn tries(broker: &Broker, chat: &str, run: &str, id: &str, awaited: bool) -> Option<Refusal> {
        let ended = runs(broker, chat, id, run);
        let refusal = asks(broker, chat, run, id, awaited);
        broker.tool(&format!("run-{chat}"), &ended);
        refusal
    }
    /// The bench chat reserves, for which a long job of `ui` keeps its window closed: that job's end.
    fn held_by_a_long_job(broker: &Arc<Broker>) -> ToolActivity {
        let fuzzed = runs(broker, "ui", "fuzz", "node fuzz.mjs");
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker.run_started("run-art", "art");
        assert_eq!(phase(broker), "draining");
        fuzzed
    }
    fn phase(broker: &Broker) -> &'static str {
        broker.snapshot().reservations[0].phase
    }
    fn lets_in(broker: &Broker) -> bool {
        broker.lock().queue[0].waits_for_older_work()
    }
    fn took(broker: &Broker, times: &[(&str, &[u64])]) {
        let mut state = broker.lock();
        for (kind, minutes) in times {
            let took = minutes.iter().map(|m| m * MINUTE).collect();
            state.times.insert(format!("{kind} in /home/me/game"), took);
        }
    }

    #[test]
    fn what_its_kinds_took_and_whether_its_agent_waits_tell_what_ends_soon() {
        let broker = broker(None);
        took(
            &broker,
            &[
                ("cargo test", &[1, 5]),
                ("cargo clippy", &[6]),
                ("cargo build", &[1, 30, 1, 5, 1]),
                ("cargo check", &[1, 30, 1, 6, 1]),
                ("run-tests -filter", &[2, 1, 2, 1, 2]),
                ("run-tests -nullrhi", &[1, 1, 1, 1]),
                ("run-tests", &[12]),
                ("run-editor", &[0, 0, 0, 0, 0]),
                ("run-game", &[1, 1, 1, 1, 1]),
                ("ninja, run-tests -filter", &[7]),
                ("cmake, run-tests -filter", &[1]),
                ("cargo clippy, cargo test", &[1]),
                ("make, cargo test", &[1, 1, 1, 1, 1]),
                ("cargo run", &[1]),
                ("cargo run --release", &[1, 1, 1, 1, 1]),
            ],
        );
        for (command, awaited, soon) in [
            ("cargo test", true, true),
            ("cargo test", false, true),
            ("cargo clippy", true, false),
            ("cargo build", true, true),
            ("cargo check", true, false),
            // Nobody timed these.
            ("make", true, true),
            ("make", false, false),
            ("Tools/Build.ps1 -Check", true, true),
            ("Tools/Run-Tests.ps1 -Changed", true, false),
            ("Tools/Run-Tests.ps1 -Filter Water", true, true),
            ("Tools/Run-Tests.ps1 -Filter Water", false, true),
            ("Tools/Run-Tests.ps1", true, false),
            // Four times that an engine's tests ended soon do not tell.
            ("Tools/Run-Tests.ps1 -NullRHI", true, false),
            // The program stays as the command returns.
            ("Tools/Run-Editor.ps1", true, false),
            ("Tools/Run-Game.ps1", true, false),
            // Several at once, which nobody timed together, go by each.
            ("make && Tools/Run-Tests.ps1 -Filter a", true, true),
            ("make && Tools/Run-Tests.ps1 -Filter a", false, false),
            ("make && Tools/Run-Tests.ps1", true, false),
            ("make && Tools/Run-Tests.ps1 -Changed", true, false),
            ("cargo test && cargo build", true, false),
            // The first of these had failed as they were timed, behind a pipe.
            ("cargo clippy && cargo test", true, false),
            ("make && cargo test", false, true),
            // Nothing tells what it starts but how long that took, often.
            ("dotnet run", true, false),
            ("cargo run", true, false),
            ("cargo run --release", true, true),
            ("make && Tools/Run-Tests.ps1 -NullRHI", true, false),
            // Together they were timed once, which tells only that they take long.
            ("ninja && Tools/Run-Tests.ps1 -Filter a", true, false),
            (
                "cmake --build . && Tools/Run-Tests.ps1 -Filter a",
                true,
                true,
            ),
            // What neither builds nor runs.
            ("node soak.mjs", true, true),
            ("npx playwright test", true, true),
            ("node soak.mjs", false, false),
            // A server, whatever builds it first.
            ("npm run dev", true, false),
            ("cargo test && npm run dev", true, false),
        ] {
            let expected = if soon { Load::Soon } else { Load::Heavy };
            let timed = Timed::of(command, &[Path::new(GAME)]);
            let found = broker.load(command, timed.as_ref(), awaited);
            assert_eq!(found, expected, "{command}, waited for: {awaited}");
        }
    }

    #[test]
    fn a_kind_is_shared_by_a_repository_s_checkouts_and_told_by_its_folder_where_none_is_read() {
        let root = tempfile::tempdir().unwrap();
        for clone in ["one", "two"] {
            let git = root.path().join(clone).join(".git");
            std::fs::create_dir_all(&git).unwrap();
            let remote = "[remote \"origin\"]\n\turl = git@github.com:me/Game.git\n";
            std::fs::write(git.join("config"), remote).unwrap();
        }
        let (one, two) = (root.path().join("one"), root.path().join("two"));
        let gone = Path::new(GAME);
        let kind =
            |command: &str, folders: &[&Path]| Timed::of(command, folders).and_then(|t| t.kind());
        for folders in [vec![one.as_path()], vec![gone, two.as_path()]] {
            let found = kind("Tools/Build.ps1", &folders);
            assert_eq!(found.as_deref(), Some("build in github.com/me/game"));
        }
        let wsl = kind("cargo clippy && cargo test", &[gone]);
        assert_eq!(
            wsl.as_deref(),
            Some("cargo clippy, cargo test in /home/me/game")
        );
        assert_eq!(kind("cargo test", &[]), None);
        assert_eq!(kind("node a.mjs", &[gone]), None);
    }

    /// The case of 2026-12-25: every build and test of nineteen chats waited out another's long run.
    #[tokio::test]
    async fn what_ends_soon_starts_beside_a_long_job_and_nothing_does_once_that_ended() {
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        took(&broker, &[("cargo build --release", &[6])]);
        for (id, run) in ["cargo test", "node soak.mjs", "npx playwright test"]
            .into_iter()
            .enumerate()
        {
            let refusal = tries(&broker, "art", run, &id.to_string(), true);
            assert!(refusal.is_none(), "{run}: {refusal:?}");
        }
        for (id, run, awaited) in [
            // Of a kind nobody timed, as the first of these is by now.
            ("4", "cargo doc", false),
            ("5", "cargo build --release", true),
            ("6", "pwsh -File Tools/Run-Tests.ps1", true),
            ("7", "node soak.mjs", false),
            ("8", "npm run dev", true),
        ] {
            let refusal =
                tries(&broker, "art", run, id, awaited).unwrap_or_else(|| panic!("{run}"));
            assert!(refusal.place.is_none(), "{run} waits for the measurement");
        }
        let mcp = broker.gate_call("art", "unreal-mcp", "execute_python", None, "pc_wait");
        assert!(mcp.is_some());
        // One that runs as the long job ends keeps the window closed, and no other begins.
        let checked = runs(&broker, "art", "check", "cargo check");
        assert!(asks(&broker, "art", "cargo check", "check", true).is_none());
        broker.tool("run-ui", &fuzzed);
        assert_eq!(phase(&broker), "draining");
        for (id, run) in [("9", "cargo test"), ("10", "node patch.mjs")] {
            let refusal = tries(&broker, "x", run, id, true).unwrap();
            let all = "other chats' commands and MCP tool calls wait until it ends";
            assert!(refusal.reason.contains(all), "{}", refusal.reason);
        }
        broker.tool("run-art", &checked);
        assert_eq!(phase(&broker), "open");
        assert!(tries(&broker, "x", "cargo test", "11", true).is_some());
    }

    /// Whether work is idle is told of its chat. A server that was idle as the hold began woke with
    /// each build its chat was let in, counted as older work, and let in the next one, long after the
    /// work the window waited for had ended.
    #[tokio::test]
    async fn a_server_its_own_chat_s_builds_wake_lets_nothing_in() {
        // It worked in the wait for a lull, or still did as the hold began.
        for busy_until in [2, 182] {
            let listing: Arc<Mutex<Vec<BackgroundWork>>> = Arc::default();
            let list = listing.clone();
            let broker = Broker::new(
                Box::new(|_| {}),
                Box::new(|_| None),
                Box::new(move || list.lock().unwrap().clone()),
                None,
            );
            broker
                .set_settings(Settings {
                    lull_minutes: 3.0,
                    ..Default::default()
                })
                .unwrap();
            for chat in ["bench", "ui", "api"] {
                broker.run_started(&format!("run-{chat}"), chat);
            }
            let (serve, _) = left("serve", "Serve the page", SERVE);
            broker.tool("run-ui", &serve);
            *listing.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
            let (long, ended) = command("long", "node fuzz.mjs");
            broker.tool("run-api", &long);
            broker.reserve("run-bench", "bench", "Frame times", None);
            let t0 = Instant::now();
            let goes = |seconds: std::ops::RangeInclusive<u64>, busy: &dyn Fn(u64) -> bool| {
                for second in seconds.step_by(2) {
                    let now = t0 + Duration::from_secs(second);
                    reads(&broker, "ui", if busy(second) { 1.0 } else { 0.0 }, now);
                    look(&broker, now);
                }
            };
            goes(2..=200, &|second| second <= busy_until);
            assert_eq!(phase(&broker), "draining");
            assert!(lets_in(&broker), "beside the long job");
            // Its chat is let in with a build, which its server wakes with.
            let _built = runs(&broker, "ui", "tests", "cargo test");
            goes(202..=230, &|_| true);
            broker.tool("run-api", &ended);
            goes(232..=234, &|_| true);
            assert!(!lets_in(&broker), "busy until {busy_until}");
            assert_eq!(phase(&broker), "draining", "that build runs on");
        }
    }

    /// Reads every two seconds of `seconds` that the work of `ui` is busy where `busy` says, and looks at
    /// each reading twice, as when some command begins or ends meanwhile: when the others were let in
    /// again, or no more.
    fn turns(
        broker: &Broker,
        t0: Instant,
        seconds: RangeInclusive<u64>,
        busy: impl Fn(u64) -> bool,
    ) -> Vec<(u64, bool)> {
        let mut was = lets_in(broker);
        let mut turns = vec![];
        for second in seconds.step_by(2) {
            let now = t0 + Duration::from_secs(second);
            reads(broker, "ui", if busy(second) { 1.0 } else { 0.0 }, now);
            look(broker, now);
            look(broker, now + Duration::from_secs(1));
            let is = lets_in(broker);
            if is != was {
                turns.push((second, is));
            }
            was = is;
        }
        turns
    }

    /// A long job that waited for something counts on as it goes on, or once it has worked again for as
    /// long as it paused. Work nothing says ends counted until its first pause alone, with every other
    /// chat waiting for the rest of it.
    #[tokio::test]
    async fn older_work_counts_while_it_works_most_of_the_time() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        // This one keeps the window closed whatever the other does.
        let _built = runs(&broker, "art", "build", "node a.mjs");
        let t0 = Instant::now();
        // A window opens beside what has been idle for ten seconds, so nothing is let in meanwhile.
        let pauses = |second: u64| (102..=120).contains(&second) || (202..=300).contains(&second);
        let works = |second: u64| !pauses(second);
        assert_eq!(
            turns(&broker, t0, 2..=310, works),
            [(110, false), (122, true), (210, false)]
        );
        let _late = runs(&broker, "x", "late", "node b.mjs");
        assert_eq!(turns(&broker, t0, 312..=500, works), [(332, true)]);
        // It kept the window closed all along since it went on, in the same place.
        let state = broker.lock();
        let open = |span: &&Span| span.until.is_none();
        let open: Vec<&Span> = state.queue[0].blockers.iter().filter(open).collect();
        let labels: Vec<&str> = open.iter().map(|span| span.label.as_str()).collect();
        assert_eq!(labels, ["`node a.mjs`", "`node fuzz.mjs`", "`node b.mjs`"]);
        let since = |span: &Span| state.queue[0].since(span).duration_since(t0).as_secs();
        assert_eq!(
            (open[1].from.duration_since(t0).as_secs(), since(open[1])),
            (332, 302)
        );
    }

    /// What asked for the computer while the long job paused waited for the measurement to end, though
    /// others had begun to start the like again.
    #[tokio::test]
    async fn a_chat_turned_away_in_a_pause_hears_as_the_long_job_goes_on() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let _built = runs(&broker, "art", "build", "node a.mjs");
        broker.lock().began.clear();
        let t0 = Instant::now().checked_sub(Duration::from_secs(20)).unwrap();
        let works = |second: u64| !(6..=20).contains(&second);
        assert_eq!(turns(&broker, t0, 2..=20, works), [(14, false)]);
        assert!(asks(&broker, "x", "node b.mjs", "1", true).is_some());
        assert!(asks(&broker, "y", "npm run dev", "2", true).is_some());
        assert!(asks(&broker, "z", "node b.mjs", "3", true).is_some());
        // What a sub-agent of it wants is that one's to wait for.
        let sub_agent = Asker {
            chat: "x",
            agent: Some("task"),
        };
        let mcp = broker.gate_call(sub_agent, "unreal-mcp", "execute_python", None, "pc_wait");
        assert!(mcp.is_some());
        let status = |chat: &str| broker.wait_status(chat.into(), false);
        let reserved =
            "The computer is still reserved: call pc_wait again before running what waits for it.";
        assert_eq!([status("x"), status("y")], [reserved, reserved]);
        let cancel = CancellationToken::new();
        let moment = Duration::from_millis(100);
        let goes_on = async {
            tokio::time::sleep(moment).await;
            assert_eq!(turns(&broker, t0, 22..=24, works), [(22, true)]);
            assert!(status("x").starts_with("Your command may run now"));
            assert_eq!(status("y"), reserved);
            broker.version.send_modify(|version| *version += 1);
        };
        let (heard, longer, ()) = tokio::join!(
            tokio::time::timeout(moment * 30, broker.wait("x", &cancel, &quiet)),
            tokio::time::timeout(moment * 5, broker.wait("y", &cancel, &quiet)),
            goes_on
        );
        let heard = heard.expect("what it wants ends soon").unwrap();
        let says = "Your command may run now, though the computer is still reserved: run it. What may take other chats more than five minutes waits until the measurement ends.";
        assert_eq!(heard, says);
        assert!(longer.is_err(), "what this one wants may go on for good");
        // One that asks to wait only now hears the same.
        assert_eq!(broker.wait("z", &cancel, &quiet).await.unwrap(), says);
        // Once that started, the agent waits for whatever it wants next.
        assert!(asks(&broker, "x", "node b.mjs", "1", true).is_none());
        let waits = tokio::time::timeout(moment, broker.wait("x", &cancel, &quiet));
        assert!(waits.await.is_err());
    }

    /// A window opens in the first pause of a watcher, and would open in none of them if each time it
    /// looked let in what runs through the next.
    #[tokio::test]
    async fn a_watcher_soon_lets_nothing_in() {
        // Every how many seconds each works, for how many, and until when it lets others in.
        let watches: [(u64, u64, Option<u64>); 3] = [
            (30, 4, Some(44)),
            // It pauses for ten seconds each time, and no longer.
            (12, 2, Some(58)),
            // One that never does keeps the window closed by itself.
            (8, 2, None),
        ];
        for (every, works, until) in watches {
            let broker = broker(None);
            let _fuzzed = held_by_a_long_job(&broker);
            let _built = runs(&broker, "art", "build", "node a.mjs");
            let busy = |second: u64| (second - 2) % every < works;
            let turns = turns(&broker, Instant::now(), 2..=1200, busy);
            let until = until.map(|second| (second, false));
            assert_eq!(
                turns.last().copied(),
                until,
                "{works} of {every}: {turns:?}"
            );
        }
    }

    /// One that works every few seconds keeps the window closed by itself, also after it paused once: a
    /// download, or a build of small steps. The others waited for the rest of it.
    #[tokio::test]
    async fn work_that_never_idles_long_counts_again_a_minute_after_a_pause() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let _built = runs(&broker, "art", "build", "node a.mjs");
        let busy = |second: u64| match second {
            0..=40 => second <= 2,
            _ => (second - 2) % 8 < 2,
        };
        let turns = turns(&broker, Instant::now(), 2..=600, busy);
        assert_eq!(turns.last(), Some(&(100, true)), "{turns:?}");
    }

    /// Beside something newer of its chat no reading tells of older work alone, which counts for five
    /// minutes more: that chat's builds would wake its idle server for good.
    #[tokio::test]
    async fn older_work_counts_for_five_minutes_beside_what_its_chat_started_since() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let t0 = Instant::now();
        assert!(turns(&broker, t0, 2..=100, |_| true).is_empty());
        let built = runs(&broker, "ui", "build", "node a.mjs");
        assert_eq!(turns(&broker, t0, 102..=600, |_| true), [(400, false)]);
        // Alone again, it is found at work.
        broker.tool("run-ui", &built);
        look(&broker, t0 + Duration::from_secs(600));
        assert_eq!(turns(&broker, t0, 602..=700, |_| true), [(606, true)]);
    }

    /// The window counts from when something first kept it closed, whatever it counted as.
    #[tokio::test]
    async fn the_window_says_since_when_work_has_kept_it_closed() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let since = || broker.snapshot().reservations[0].waiting_for[0].since;
        let ago = |seconds: u64| {
            Instant::now()
                .checked_sub(Duration::from_secs(seconds))
                .unwrap()
        };
        let began = since();
        {
            let mut state = broker.lock();
            let blockers = &mut state.queue[0].blockers;
            blockers[0].from = ago(100);
            let goes_on = Span {
                from: ago(40),
                older: false,
                ..blockers[0].clone()
            };
            blockers[0].until = Some(goes_on.from);
            blockers.push(goes_on);
        }
        let before = began - since();
        assert!((99_000..110_000).contains(&before), "{before} ms");
    }

    /// A reading inside WSL takes its time, and tells of the time before it: one of a build its chat was
    /// let in with says nothing of the server that build woke.
    #[tokio::test]
    async fn a_reading_inside_wsl_tells_of_its_own_time() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        broker.lock().in_wsl.insert("ui".into());
        let t0 = Instant::now();
        let at = |second: u64| t0 + Duration::from_secs(second);
        // What it reads each two seconds here, and inside WSL where that is read then.
        let goes = |seconds: RangeInclusive<u64>, here: f64, inside: Option<f64>| {
            for second in seconds.step_by(2) {
                if let Some(cores) = inside {
                    let (work, read) = (HashMap::from([("ui".into(), cores)]), ["ui".into()]);
                    let mut state = broker.lock();
                    heard_work(&mut state, true, read, &work, at(second - 2), at(second));
                }
                reads(&broker, "ui", here, at(second));
                look(&broker, at(second));
            }
            lets_in(&broker)
        };
        let built = runs(&broker, "ui", "build", "node a.mjs");
        // This one keeps the window closed whatever the other does.
        let _other = runs(&broker, "x", "other", "node b.mjs");
        assert!(!goes(2..=600, 0.0, Some(1.0)));
        broker.tool("run-ui", &built);
        assert!(
            !goes(602..=612, 0.0, None),
            "the last reading is that build's"
        );
        assert!(
            goes(614..=700, 0.0, Some(1.0)),
            "it works by itself in there"
        );
        assert!(goes(702..=800, 1.0, Some(0.0)), "or here");
        // One that found it idle for two seconds is no pause, however long none follows it.
        assert!(goes(802..=802, 0.0, Some(0.0)));
        assert!(goes(804..=820, 0.0, None));
    }

    /// Where nothing reads a chat's work, as on macOS, all of it keeps a window closed until it ends.
    #[tokio::test]
    async fn older_work_nothing_reads_counts_until_it_ended() {
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        let _built = runs(&broker, "ui", "build", "node a.mjs");
        for minutes in 1..=60 {
            look(&broker, Instant::now() + Duration::from_secs(minutes * 60));
            assert!(lets_in(&broker), "after {minutes} minutes");
        }
        broker.tool("run-ui", &fuzzed);
        assert!(!lets_in(&broker));
    }

    /// What was read before older work began says nothing of it: a chat that had been thinking for
    /// minutes began the long run a moment before the hold.
    #[tokio::test]
    async fn older_work_counts_from_its_start_whatever_its_chat_did_before() {
        let (broker, _) = super::super::behind::tests::broker(3.0);
        for chat in ["bench", "ui", "art"] {
            broker.run_started(&format!("run-{chat}"), chat);
        }
        let first = runs(&broker, "art", "first", "node a.mjs");
        broker.reserve("run-bench", "bench", "Frame times", None);
        let t0 = Instant::now();
        assert!(turns(&broker, t0, 2..=170, |_| false).is_empty());
        let _fuzzed = runs(&broker, "ui", "fuzz", "node fuzz.mjs");
        broker.tool("run-art", &first);
        assert_eq!(turns(&broker, t0, 172..=300, |_| true), [(180, true)]);
    }

    /// What a chat left running keeps no window closed until it replies again, which wakes it: it
    /// counted as older work then, long after that had ended, and let the others in once more.
    #[tokio::test]
    async fn a_reply_that_begins_in_the_hold_brings_no_older_work() {
        let (broker, listing) = super::super::behind::tests::broker(0.0);
        let (serve, _) = left("serve", "Serve the page", SERVE);
        *listing.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        for chat in ["bench", "api"] {
            broker.run_started(&format!("run-{chat}"), chat);
        }
        let long = runs(&broker, "api", "long", "node fuzz.mjs");
        broker.reserve("run-bench", "bench", "Frame times", None);
        let _built = runs(&broker, "art", "build", "node a.mjs");
        assert!(lets_in(&broker));
        broker.tool("run-api", &long);
        assert!(!lets_in(&broker));
        broker.run_started("run-ui", "ui");
        assert!(turns(&broker, Instant::now(), 0..=120, |_| true).is_empty());
        assert!(!lets_in(&broker));
        // Nor was it let in.
        let report = broker.release("bench").unwrap();
        assert_eq!(report.record["meanwhile"]["commands"], 1);
        let blockers = report.record["blockers"].to_string();
        assert!(blockers.contains("Serve the page"), "{blockers}");
    }

    /// Nothing tells whether a chat's server works, or the build it was let in beside it: the chat
    /// heard that the window waited for its server alone, which it should stop.
    #[tokio::test]
    async fn a_server_beside_a_build_of_its_chat_tells_nobody() {
        let (broker, listing) = super::super::behind::tests::broker(0.0);
        for chat in ["bench", "ui", "api"] {
            broker.run_started(&format!("run-{chat}"), chat);
        }
        let (long, ended) = command("long", "node fuzz.mjs");
        broker.tool("run-api", &long);
        broker.reserve("run-bench", "bench", "Frame times", None);
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *listing.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        let built = runs(&broker, "ui", "tests", "cargo test");
        broker.tool("run-api", &ended);
        let t0 = Instant::now();
        let says = |seconds: std::ops::RangeInclusive<u64>| {
            let mut said = false;
            for second in seconds.step_by(2) {
                let now = t0 + Duration::from_secs(second);
                reads(&broker, "ui", 1.0, now);
                said |= look(&broker, now);
            }
            said
        };
        assert!(!says(2..=60));
        // Once the build ended, the server alone works, and its chat hears so.
        broker.tool("run-ui", &built);
        assert!(says(62..=90));
    }

    /// Codex reports a command a moment after its hook answered: a window opened beside what the gate had
    /// let in.
    #[tokio::test]
    async fn what_the_gate_lets_in_counts_from_its_answer_on() {
        let call = |broker: &Broker| {
            let state = broker.lock();
            let mut calls = state.runs["run-art"].calls.values();
            let call = calls.next().expect("it counts");
            assert!(calls.next().is_none(), "once");
            (call.begun, call.unreported)
        };
        for run in ["cargo test", "node soak.mjs"] {
            let broker = broker(None);
            let fuzzed = held_by_a_long_job(&broker);
            assert!(asks(&broker, "art", run, "late", true).is_none());
            broker.tool("run-ui", &fuzzed);
            assert_eq!(phase(&broker), "draining", "{run}");
            let (begun, unreported) = call(&broker);
            assert!(unreported);
            // Its CLI's report takes over, of a call that began as the gate answered.
            let ended = runs(&broker, "art", "late", run);
            assert_eq!(call(&broker), (begun, false));
            broker.tool("run-art", &ended);
            assert_eq!(phase(&broker), "open", "{run}");
        }
        // Claude Code reports a call before it asks, and what it said of it stands.
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let _ended = runs(&broker, "art", "early", "node soak.mjs");
        assert!(asks(&broker, "art", "node soak.mjs", "early", true).is_none());
        assert!(!call(&broker).1);
    }

    /// Of one that is never reported nothing tells when it ends: it counts until its chat's work has
    /// been idle for ten seconds, and no longer than what ends soon takes at most.
    #[tokio::test]
    async fn what_is_never_reported_counts_while_its_chat_works() {
        for (run, busy, opens) in [
            ("cargo test", 10, 20..=24),
            ("node soak.mjs", 10, 20..=24),
            ("cargo test", 999, 298..=304),
            ("node soak.mjs", 999, 298..=304),
        ] {
            let broker = broker(None);
            let fuzzed = held_by_a_long_job(&broker);
            assert!(asks(&broker, "art", run, "never", true).is_none());
            broker.tool("run-ui", &fuzzed);
            let t0 = Instant::now();
            let opened = (2..=400).step_by(2).find(|second| {
                let now = t0 + Duration::from_secs(*second);
                let cores = if *second <= busy { 1.0 } else { 0.0 };
                reads(&broker, "art", cores, now);
                let _ = broker.settled(&mut broker.lock(), now);
                phase(&broker) == "open"
            });
            assert!(opens.contains(&opened.unwrap()), "{run}: {opened:?}");
        }
        // Beside no measurement nothing counts that no CLI reported, nor once one ended.
        let broker = broker(None);
        let counted = |id: &str, run: &str| {
            assert!(asks(&broker, "art", run, id, true).is_none());
            broker.lock().runs["run-art"].calls.len()
        };
        broker.run_started("run-art", "art");
        for (id, run) in [("1", "cargo test"), ("2", "node soak.mjs")] {
            assert_eq!(counted(id, run), 0, "{run}");
        }
        let _fuzzed = held_by_a_long_job(&broker);
        assert_eq!(counted("3", "node soak.mjs"), 1);
        broker.release("bench").unwrap();
        assert!(broker.lock().runs["run-art"].calls.is_empty());
    }

    /// Nothing tells the end of a build no CLI reported, whose compilers take its slot.
    #[tokio::test]
    async fn what_is_never_reported_takes_no_build_slot() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let seen = || {
            let builds = running_builds(&broker.lock(), None, None).len();
            (builds, broker.snapshot().works.len())
        };
        assert!(asks(&broker, "art", "cargo test", "never", true).is_none());
        assert_eq!(seen(), (0, 0));
        let _ended = runs(&broker, "art", "never", "cargo test");
        assert_eq!(seen(), (1, 1));
    }

    /// The lines of a chat whose sub-agent runs `run`: as it launches it and that call begins, as the
    /// call ends, and as somebody stops the sub-agent in it.
    fn sub_agent_lines(run: &str) -> ([Value; 4], Value, Value) {
        let begins = [
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"agent","name":"Agent","input":{"description":"Checks","run_in_background":true}}]}}),
            json!({"type":"system","subtype":"task_started","task_id":"task","tool_use_id":"agent","task_type":"local_agent"}),
            json!({"type":"user","parent_tool_use_id":null,"message":{"content":[{"type":"tool_result","tool_use_id":"agent","content":"Launched"}]},"tool_use_result":{"isAsync":true}}),
            json!({"type":"assistant","parent_tool_use_id":"agent","message":{"content":[{"type":"tool_use","id":"check","name":"Bash","input":{"command":run}}]}}),
        ];
        let ended = json!({"type":"user","parent_tool_use_id":"agent","message":{"content":[{"type":"tool_result","tool_use_id":"check","content":"done"}]}});
        let stopped = json!({"type":"system","subtype":"task_notification","task_id":"task","status":"killed","summary":"Stopped"});
        (begins, ended, stopped)
    }

    /// A message takes over a reply whose sub-agents work on, and nothing told the broker of what they
    /// ran from then on: a window opened beside it. Stopped in it, one reports no end of its command.
    #[tokio::test]
    async fn what_a_sub_agent_runs_counts_until_it_ends_whichever_reply_follows_it() {
        let (begins, ended, stopped) = sub_agent_lines("cargo test");
        for (taken_over, last) in [
            (false, &ended),
            (false, &stopped),
            (true, &ended),
            (true, &stopped),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let app = crate::App::headless(folder.path());
            let broker = broker(None);
            app.manage(broker.clone());
            let mut decoder = ToolDecoder::default();
            broker.run_started("first", "art");
            for tool in begins
                .iter()
                .flat_map(|line| decoder.decode("claude", line))
            {
                broker.tool("first", &tool);
            }
            broker.run_started("run-bench", "bench");
            broker.reserve("run-bench", "bench", "Frame timing", None);
            assert_eq!(phase(&broker), "draining");
            if taken_over {
                let watch = watch(&app, "art", "session");
                watch.adopt("first", (decoder, WorkflowDecoder::default()), None, None);
                broker.run_started("next", "art");
                broker.run_ended("first");
                assert_eq!(phase(&broker), "draining", "it runs on");
                assert!(lets_in(&broker), "as the older work it is");
                assert_eq!(running_builds(&broker.lock(), None, None).len(), 1);
                assert!(watch.route(last));
            } else {
                for tool in decoder.decode("claude", last) {
                    broker.tool("first", &tool);
                }
            }
            assert_eq!(phase(&broker), "open", "taken over: {taken_over}, {last}");
        }
    }

    /// What a sub-agent left in the background goes on after it, and what another runs does.
    #[tokio::test]
    async fn what_a_sub_agent_left_in_the_background_counts_after_it_ended() {
        let (begins, _, stopped) = sub_agent_lines("node fuzz.mjs");
        let broker = broker(None);
        let mut decoder = ToolDecoder::default();
        broker.run_started("first", "art");
        broker.run_started("run-bench", "bench");
        let mut hears = |lines: &[Value]| {
            for tool in lines.iter().flat_map(|l| decoder.decode("claude", l)) {
                broker.tool("first", &tool);
            }
            broker.reserve("run-bench", "bench", "Frame timing", None);
            phase(&broker)
        };
        assert_eq!(hears(&begins), "draining");
        let another = [
            json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"tool_use","id":"another","name":"Agent","input":{"description":"Reads","run_in_background":true}}]}}),
            json!({"type":"system","subtype":"task_started","task_id":"reads","tool_use_id":"another","task_type":"local_agent"}),
            json!({"type":"system","subtype":"task_notification","task_id":"reads","status":"completed","summary":"Read"}),
        ];
        assert_eq!(hears(&another), "draining");
        let moved = json!({"type":"system","subtype":"task_started","task_id":"shell","tool_use_id":"check","task_type":"local_bash","is_backgrounded":true});
        assert_eq!(hears(&[moved, stopped]), "draining");
        let ended = json!({"type":"system","subtype":"task_notification","task_id":"shell","tool_use_id":"check","status":"completed"});
        assert_eq!(hears(&[ended]), "open");
    }

    /// The gate holds a sub-agent's build while a message takes over its reply: it begins in the next.
    #[tokio::test]
    async fn a_sub_agent_s_build_held_through_a_takeover_counts_as_it_begins() {
        let (begins, _, _) = sub_agent_lines("cargo test");
        let broker = broker(None);
        broker.read_with(room_for_one);
        let built = runs(&broker, "x", "build", "cargo build --release");
        let mut decoder = ToolDecoder::default();
        broker.run_started("first", "art");
        for tool in begins.iter().flat_map(|l| decoder.decode("claude", l)) {
            broker.tool("first", &tool);
        }
        let asks = || {
            broker.start(&Start {
                asker: Asker {
                    chat: "art",
                    agent: Some("task"),
                },
                command: "cargo test",
                folders: &[Path::new(GAME)],
                call: Some("claude:check"),
                wait: "pc_wait",
                awaited: true,
            })
        };
        assert!(asks().unwrap().place.is_some());
        broker.run_started("next", "art");
        broker.run_ended("first");
        broker.tool("run-x", &built);
        Broker::grant_slots(
            &mut broker.lock(),
            &mut Room::new(0, None, None, 8),
            Instant::now(),
        );
        assert!(asks().is_none());
        assert_eq!(running_builds(&broker.lock(), None, None).len(), 1);
    }

    /// The reply that gives way may still be known as the one that follows hears of the end, and other
    /// chats reply beside them.
    #[tokio::test]
    async fn a_sub_agent_s_call_ends_in_the_reply_that_holds_it() {
        let (begins, ended, _) = sub_agent_lines("cargo test");
        let again = json!({"type":"assistant","parent_tool_use_id":"agent","message":{"content":[{"type":"tool_use","id":"again","name":"Bash","input":{"command":"cargo test"}}]}});
        for _ in 0..20 {
            let broker = broker(None);
            let mut decoder = ToolDecoder::default();
            broker.run_started("run-ui", "ui");
            broker.run_started("first", "art");
            for tool in begins
                .iter()
                .flat_map(|line| decoder.decode("claude", line))
            {
                broker.tool("first", &tool);
            }
            broker.run_started("next", "art");
            for tool in decoder.decode("claude", &ended) {
                broker.routed("art", &tool);
            }
            broker.run_ended("first");
            assert!(broker.lock().runs["next"].calls.is_empty());
            for tool in decoder.decode("claude", &again) {
                broker.routed("art", &tool);
            }
            assert!(broker.lock().runs["next"]
                .calls
                .contains_key("claude:again"));
        }
    }

    /// A build waits for Cargo's lock, idle, while another in the same checkout holds it, and compiled
    /// beside the measurement as that one ended: one let in beside older work, or begun before the hold.
    #[tokio::test]
    async fn an_idle_build_keeps_the_window_closed_for_as_long_as_it_may_take() {
        for (run, before, opens) in [
            ("cargo test", false, 298..=304),
            ("cargo test", true, 298..=304),
            // These only wait, for a pull request and for their player.
            ("gh pr checks 12 --watch", false, 10..=14),
            ("Tools/Run-Game.ps1", true, 10..=14),
        ] {
            let broker = broker(None);
            let begins = || runs(&broker, "x", "waits", run);
            let _ended = before.then(begins);
            let fuzzed = held_by_a_long_job(&broker);
            let _ended = (!before).then(begins);
            broker.tool("run-ui", &fuzzed);
            assert_eq!(phase(&broker), "draining");
            let t0 = Instant::now();
            let opened = (2..=400).step_by(2).find(|second| {
                let now = t0 + Duration::from_secs(*second);
                reads(&broker, "x", 0.0, now);
                look(&broker, now);
                phase(&broker) == "open"
            });
            assert!(opens.contains(&opened.unwrap()), "{run}: {opened:?}");
        }
        // What agents read of it says so as well.
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        let _ended = runs(&broker, "art", "waits", "cargo test");
        broker.tool("run-ui", &fuzzed);
        let mut now = Instant::now();
        for _ in 0..10 {
            now += Duration::from_secs(2);
            reads(&broker, "art", 0.0, now);
            look(&broker, now);
        }
        let state = broker.lock();
        let reserved = broker.standing(&state, "bench", &items(&state, &[], now));
        let waits = "Still running in other chats (the window waits for these):\n- another chat: `cargo test`";
        assert!(reserved.contains(waits), "{reserved}");
    }

    #[tokio::test]
    async fn a_short_build_takes_its_slot_beside_a_long_job_and_none_once_that_ended() {
        let broker = broker(None);
        broker.read_with(room_for_one);
        let built = runs(&broker, "x", "build", "cargo build --release");
        let fuzzed = held_by_a_long_job(&broker);
        let check = || asks(&broker, "art", "cargo check", "check", true);
        let refusal = check().unwrap();
        let place = refusal.place.expect("it waits for the one slot alone");
        assert!(refusal
            .reason
            .contains("a build beside them needs 10.0 GB of free memory"));
        // Its agent's pc_wait, or the gate holding it, hears of that slot, not of the measurement.
        let cancel = CancellationToken::new();
        let waits = broker.wait("art", &cancel, &quiet);
        let comes = async {
            tokio::time::sleep(Duration::from_millis(50)).await;
            broker.tool("run-x", &built);
        };
        let (heard, ()) =
            tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(waits, comes) })
                .await
                .expect("its slot came");
        assert!(heard.unwrap().starts_with("A build slot is free for you"));
        assert!(broker.room(place, Duration::ZERO).await);
        assert!(broker.snapshot().slots[0].granted);
        // The long job ends before it began: the slot goes back, and it waits for the measurement.
        broker.tool("run-ui", &fuzzed);
        Broker::grant_slots(
            &mut broker.lock(),
            &mut Room::new(0, None, None, 8),
            Instant::now(),
        );
        assert!(!broker.snapshot().slots[0].granted);
        assert!(check().unwrap().place.is_none());
    }

    /// The gate holds a build that waits for a slot without a word, until a measurement holds it.
    #[tokio::test]
    async fn the_gate_lets_go_of_a_build_in_line_as_the_long_job_ends() {
        let broker = broker(None);
        broker.read_with(room_for_one);
        // Two builds run where one may, so that the end of one brings no slot.
        let _other = runs(&broker, "y", "other", "cargo build");
        let built = runs(&broker, "x", "build", "cargo build --release");
        let fuzzed = held_by_a_long_job(&broker);
        let check = asks(&broker, "art", "cargo check", "check", true);
        let place = check.unwrap().place.unwrap();
        let soon = Duration::from_millis(100);
        let holds = tokio::time::timeout(soon, broker.room(place, Duration::from_secs(9)));
        assert!(holds.await.is_err(), "beside the long job it waits on");
        broker.tool("run-ui", &fuzzed);
        broker.tool("run-x", &built);
        assert!(
            lets_in(&broker),
            "another build began before the hold as well"
        );
        broker.tool("run-y", &_other);
        let holds = tokio::time::timeout(soon * 20, broker.room(place, Duration::from_secs(9)));
        assert!(holds.await.expect("the measurement holds it now"));
        assert!(!broker.snapshot().slots[0].granted);
    }

    /// The chat that measures next waited for its own build behind the short ones of others, and might
    /// have built inside its own window.
    #[tokio::test]
    async fn the_chat_that_measures_builds_before_those_its_window_waits_for() {
        let broker = broker(None);
        broker.read_with(room_for_one);
        let _built = runs(&broker, "x", "build", "cargo build --release");
        let _fuzzed = held_by_a_long_job(&broker);
        for (chat, id) in [("art", "1"), ("y", "2")] {
            broker.run_started(&format!("run-{chat}"), chat);
            assert!(asks(&broker, chat, "cargo check", id, true).is_some());
        }
        let refusal = asks(&broker, "bench", "cargo test", "3", true).unwrap();
        assert!(!refusal.reason.contains("before it"), "{}", refusal.reason);
        Broker::grant_slots(
            &mut broker.lock(),
            &mut Room::new(0, None, None, 8),
            Instant::now(),
        );
        let slots = broker.snapshot().slots;
        let granted: Vec<_> = slots.iter().filter(|slot| slot.granted).collect();
        assert_eq!(granted.len(), 1);
        assert_eq!(granted[0].conversation_id, "bench");
    }

    /// An agent's builds wait in one place, which is as short as the one it asked for last.
    #[tokio::test]
    async fn a_place_in_line_goes_by_the_build_asked_for_last() {
        let broker = broker(None);
        broker.read_with(room_for_one);
        let _built = runs(&broker, "x", "build", "cargo build --release");
        broker.run_started("run-art", "art");
        let load = |id: &str, awaited: bool| {
            assert!(asks(&broker, "art", "cargo test", id, awaited).is_some());
            let state = broker.lock();
            assert_eq!(state.slots.len(), 1);
            state.slots[0].load
        };
        assert_eq!(load("1", false), Load::Heavy);
        assert_eq!(load("2", true), Load::Soon);
    }

    #[tokio::test]
    async fn a_chat_that_handed_over_starts_nothing_beside_older_work() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        broker
            .message("bench", "art", "Close your editor.", true)
            .unwrap();
        assert!(broker.hand_over("art").await.unwrap().is_ok());
        for (id, run) in [("1", "cargo check"), ("2", "node patch.mjs")] {
            let refusal = tries(&broker, "art", run, id, true).unwrap_or_else(|| panic!("{run}"));
            let all = "other chats' commands and MCP tool calls wait until it ends";
            assert!(refusal.reason.contains(all), "{}", refusal.reason);
            assert!(tries(&broker, "x", run, id, true).is_none(), "{run}");
        }
        assert!(tries(&broker, "art", "git status", "3", true).is_none());
    }

    #[tokio::test]
    async fn how_long_a_kind_takes_is_kept_as_its_work_ends() {
        let folder = tempfile::tempdir().unwrap();
        let history = folder.path().join("reservations").join("history.jsonl");
        let first = broker(Some(history.clone()));
        let took = |id: &str, minutes: u64, status: &str| {
            assert!(asks(&first, "art", "cargo test", id, true).is_none());
            let mut ended = runs(&first, "art", id, "cargo test");
            {
                let mut state = first.lock();
                let grant = state.grants.last_mut().unwrap();
                assert_eq!(grant.call.as_deref(), Some(ended.id.as_str()));
                let ago = Duration::from_secs(minutes * 60);
                grant.at = grant
                    .at
                    .checked_sub(ago)
                    .expect("a computer on for that long");
            }
            ended.status = status.into();
            first.tool("run-art", &ended);
        };
        let minutes = |broker: &Broker| -> Vec<u64> {
            let state = broker.lock();
            let times = state.times.get("cargo test in /home/me/game");
            times.into_iter().flatten().map(|ms| ms / MINUTE).collect()
        };
        // A compiler's error, or its user's Stop, tells nothing of how long its kind takes.
        took("breaks", 1, "error");
        assert!(minutes(&first).is_empty() && first.lock().times.is_empty());
        took("passes", 2, "complete");
        took("breaks again", 1, "error");
        took("stopped", 3, "cancelled");
        assert_eq!(minutes(&first), [2]);
        // Tests that failed after longer than that do.
        took("fails", 3, "error");
        assert_eq!(minutes(&first), [2, 3]);
        for nth in 0..TIMES_KEPT {
            took(&nth.to_string(), 4, "complete");
        }
        assert_eq!(minutes(&first), [4; TIMES_KEPT]);
        // A broker started later reads them back.
        assert_eq!(minutes(&broker(Some(history))), [4; TIMES_KEPT]);
    }

    /// Dozens of short commands may come and go beside one long job, which alone keeps the window
    /// closed and the others waiting.
    #[tokio::test]
    async fn what_came_and_went_beside_the_long_job_kept_no_window_closed() {
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        let pause = || tokio::time::sleep(Duration::from_millis(60));
        let cancel = CancellationToken::new();
        let (told, opened) = {
            let waits = broker.wait("y", &cancel, &quiet);
            let goes = async {
                let went = runs(&broker, "art", "went", "node a.mjs");
                pause().await;
                broker.tool("run-art", &went);
                let late = runs(&broker, "x", "late", "node b.mjs");
                pause().await;
                broker.tool("run-ui", &fuzzed);
                pause().await;
                broker.tool("run-x", &late);
                assert_eq!(phase(&broker), "open");
                let opened = broker.opened_text(&broker.lock().queue[0], Duration::ZERO);
                (broker.release("bench").unwrap(), opened)
            };
            let (_, report) = tokio::join!(waits, goes);
            report
        };
        let record = &told.record;
        let labels = |of: &Value| -> Vec<String> {
            let mut all: Vec<String> = of
                .as_array()
                .unwrap()
                .iter()
                .map(|one| {
                    assert!(one["ms"].as_u64().unwrap() < 5_000);
                    one["label"].as_str().unwrap().to_string()
                })
                .collect();
            all.sort();
            all
        };
        let kept = ["`node b.mjs`", "`node fuzz.mjs`"];
        assert_eq!(labels(&record["blockers"]), kept, "{record:#}");
        assert_eq!(labels(&record["held"]["causes"]), kept, "{record:#}");
        for text in [&told.text, &opened] {
            assert!(text.contains(kept[0]) && text.contains(kept[1]), "{text}");
            assert!(!text.contains("node a.mjs"), "{text}");
        }
        // The one that ran on counts from the long job's end.
        let of = |label: &str| {
            let all = record["blockers"].as_array().unwrap();
            let one = all.iter().find(|b| b["label"] == label).unwrap();
            one["ms"].as_u64().unwrap()
        };
        assert!(of(kept[0]) < of(kept[1]), "{record:#}");
        let meanwhile = &record["meanwhile"];
        assert_eq!(
            (meanwhile["commands"].as_u64(), meanwhile["chats"].as_u64()),
            (Some(2), Some(2))
        );
        let later = meanwhile["laterMs"].as_u64().unwrap();
        assert!((40..5_000).contains(&later), "{later}");
    }

    /// A long job that paused left the window to a build let in, for almost five minutes that neither
    /// the report nor the history told of.
    #[tokio::test]
    async fn what_was_let_in_counts_while_the_long_job_paused() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let span = |label: &str, from: u64, until: u64, older: bool, let_in: bool| Span {
            key: label.into(),
            conversation: label.into(),
            label: label.into(),
            background: false,
            idle: false,
            woke: false,
            from: at(from),
            until: Some(at(until)),
            older,
            let_in,
        };
        let mut state = broker.lock();
        let first = &mut state.queue[0];
        first.opened = Some(at(430));
        first.blockers = vec![
            span("long", 0, 100, true, false),
            span("build", 90, 390, false, true),
            span("went", 10, 20, false, true),
            span("long", 400, 420, true, false),
            span("check", 380, 395, false, true),
            // Its chat was asked to hand over, and works until it does, beside something let in.
            span("ask:art", 420, 430, false, false),
            span("goes on", 420, 428, false, false),
            span("late", 422, 430, false, true),
        ];
        let mut kept: Vec<(String, u64, u64)> = first
            .kept_closed(at(500))
            .into_iter()
            .map(|span| {
                let second = |at: Instant| at.duration_since(t0).as_secs();
                (span.label, second(span.from), second(span.until.unwrap()))
            })
            .collect();
        kept.sort_by_key(|(_, from, until)| (*from, *until));
        let kept: Vec<(&str, u64, u64)> = kept
            .iter()
            .map(|(label, from, until)| (label.as_str(), *from, *until))
            .collect();
        assert_eq!(
            kept,
            [
                ("long", 0, 100),
                ("build", 100, 390),
                ("check", 380, 395),
                ("long", 400, 420),
                ("goes on", 420, 428),
                ("ask:art", 420, 430),
                ("late", 422, 430),
            ]
        );
        let meanwhile = first.meanwhile(at(500)).unwrap();
        assert_eq!(
            meanwhile,
            Meanwhile {
                commands: 4,
                chats: 4,
                later: Duration::from_secs(295),
            }
        );
    }

    /// A window that opened at once let nothing in meanwhile.
    #[tokio::test]
    async fn a_window_nothing_older_kept_closed_let_nothing_in() {
        let broker = broker(None);
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        assert_eq!(phase(&broker), "open");
        // Closed again for a chat asked to hand over, it waits for what that chat runs.
        broker.run_started("run-art", "art");
        broker
            .message("bench", "art", "Close your editor.", true)
            .unwrap();
        let ended = runs(&broker, "art", "late", "node a.mjs");
        assert!(tries(&broker, "x", "node b.mjs", "1", true).is_some());
        broker.tool("run-art", &ended);
        assert!(broker.hand_over("art").await.unwrap().is_ok());
        let report = broker.release("bench").unwrap();
        assert!(report.record["meanwhile"].is_null());
        let blockers = report.record["blockers"].to_string();
        assert!(blockers.contains("node a.mjs"), "{blockers}");
    }

    /// A window that opened closes again only for a chat asked to hand over. What had run as the hold
    /// began, and paused, let others in once more as that chat finished.
    #[tokio::test]
    async fn a_window_that_opened_once_lets_nothing_in_again() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let t0 = Instant::now();
        assert_eq!(turns(&broker, t0, 2..=12, |_| false), [(10, false)]);
        assert_eq!(phase(&broker), "open");
        broker
            .message("bench", "art", "Close your editor.", true)
            .unwrap();
        assert!(turns(&broker, t0, 14..=200, |_| true).is_empty());
        assert_eq!(phase(&broker), "draining");
        assert!(tries(&broker, "x", "node b.mjs", "1", true).is_some());
        // The chat it asked goes on with what it needs, which was not let in.
        assert!(tries(&broker, "art", "node c.mjs", "2", true).is_none());
        let report = broker.release("bench").unwrap();
        assert!(report.record["meanwhile"].is_null(), "{:#}", report.record);
    }

    /// Each text says what waits at that moment, and for a measurement of what.
    #[tokio::test]
    async fn what_agents_read_is_true_at_that_moment() {
        for scope in [Scope::Computer, Scope::Gpu] {
            let broker = broker(None);
            // It draws, so it keeps the window of either closed.
            let played = runs(&broker, "ui", "play", "npx playwright test");
            broker.run_started("run-bench", "bench");
            let reserve = || broker.reserve_scoped("run-bench", "bench", "Frames", None, scope);
            let (starts, then) = match scope {
                Scope::Computer => ("only what usually ends within five minutes, and nothing but light commands such as git status", "other chats start nothing but light commands such as git status now"),
                Scope::Gpu => ("no game, no editor, no MCP tool call of a program here and only short browser tests, and no browser tests either", "other chats' games, editors, browser tests and MCP tool calls of programs here wait now"),
            };
            let begins = format!(
                "Reserved: from now on other chats start {starts} once the work below has ended."
            );
            let reserved = reserve();
            assert!(reserved.starts_with(&begins), "{reserved}");
            broker.run_started("run-art", "art");
            broker.run_started("run-next", "next");
            let (older, later) = match scope {
                Scope::Computer => (
                    "hat may take other chats more than five minutes waits until it ends",
                    "ther chats' commands and MCP tool calls wait until it ends",
                ),
                Scope::Gpu => (
                    "ther chats' games, editors, longer browser tests and MCP tool calls of programs here wait until it ends",
                    "ther chats' games, editors, browser tests and MCP tool calls of programs here wait until it ends",
                ),
            };
            let reads = |says: &str, not: &str| {
                let game = tries(&broker, "art", "Tools/Run-Game.ps1", "game", true).unwrap();
                let in_line = broker.reserve("run-next", "next", "Ticks", None);
                broker.release("next").unwrap();
                for text in [game.reason, broker.status("art", None), in_line] {
                    assert!(text.contains(says) && !text.contains(not), "{text}");
                }
            };
            reads(older, later);
            let late = runs(&broker, "x", "late", "npx playwright test");
            broker.tool("run-ui", &played);
            assert_eq!(phase(&broker), "draining");
            reads(later, older);
            let reserved = reserve();
            assert!(
                reserved.starts_with(&format!("Reserved: {then}")),
                "{reserved}"
            );
            broker.tool("run-x", &late);
            assert_eq!(phase(&broker), "open");
        }
    }
}
