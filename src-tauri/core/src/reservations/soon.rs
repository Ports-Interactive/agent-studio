//! What other chats still start while a measurement holds them and older work, begun before that,
//! keeps its window closed: whatever usually ends soon (requested 2026-12-25, hours after another
//! chat's test run of half an hour had kept a window closed with nineteen chats waiting, who could
//! have built and tested all that time).
//!
//! It delays that window by what still runs as the older work ends, and spares the others the wait
//! for all of it. docs/RESERVATIONS.md has what a month of real measurements says of both (Until the
//! window opens), and what was tried instead.
//!
//! Once the older work has ended everything waits, as ever, and the window opens as the last of what
//! was let in ends. So the older work must end for certain. It is what ran as the hold began
//! (`Reservation::begin_to_hold`), until it ended if it ends by itself, and otherwise, as a server or a
//! watcher between its polls, until its first pause: whether work is idle is told of a chat, not of its
//! commands, so that a build let in would wake its chat's idle server, which let in the next one.
use super::*;

/// How long what usually ends soon takes at most. The texts agents read say five minutes.
pub(super) const SOON: Duration = Duration::from_secs(5 * 60);
/// How many of a kind's last times are kept.
const TIMES_KEPT: usize = 10;
/// The file beside the history that keeps how long each kind of build and run took.
pub(super) const TIMES: &str = "times.json";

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

    /// Whether it usually ends within `SOON`, by how long each kind `usual`ly takes at most, in
    /// milliseconds: `Broker::load`.
    fn ends_soon(&self, usual: impl Fn(&str) -> Option<u64>, awaited: bool) -> bool {
        if self.parts.iter().any(|part| part.stays) {
            return false;
        }
        let usual = |kind: Option<String>| usual(&kind?);
        if let Some(most) = usual(self.kind()) {
            return most <= ms(SOON);
        }
        let mut most = 0;
        for part in &self.parts {
            match usual(self.placed(&part.kind)) {
                Some(took) => most += took,
                None if part.run => return false,
                None => {}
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
    /// of their kind did in a month, but no run whose kind is, which may be an engine's whole suite. A
    /// game or an editor never does, since its program may stay as its command returns.
    ///
    /// What neither builds nor runs ends soon where its agent waits for it, however much time that
    /// gave it: of 89,000 such commands 1% took longer than `SOON`. Of those left in the background 44%
    /// did, and what their scripts took before does not tell which. A server never does
    /// (`builds::lasts`), whatever builds it first.
    pub(super) fn load(&self, command: &str, timed: Option<&Timed>, awaited: bool) -> Load {
        let soon = match timed {
            None => awaited,
            Some(timed) => {
                let state = self.lock();
                let usual = |kind: &str| builds::usual_most(state.times.get(kind)?);
                timed.ends_soon(usual, awaited)
            }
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

impl Item {
    /// Whether it ends by itself: its command says so (`builds::lasts`), or its agent waits for it. A
    /// Monitor watches on, and nothing tells of other work in the background.
    fn ends(&self) -> bool {
        let ends = self.lasts.map(|goes_on| !goes_on);
        !self.monitor && ends.unwrap_or(!self.background)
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

    /// Begins to hold the others at `now`, as `work` runs. What of it ends by itself is older work until
    /// it has ended, whatever pauses it makes; what else keeps the window closed now is until its first
    /// (`Span::older`).
    pub(super) fn begin_to_hold(&mut self, work: &[&Item], now: Instant) {
        self.holding = Some(now);
        let ran = work.iter().map(|item| {
            let ends = item.in_progress && item.ends();
            (item.key.clone(), ends)
        });
        self.older = ran.collect();
    }

    /// Whether it holds other chats' work with its window still closed by older work. Once that has
    /// ended every new command waits, so the window opens as the last of those let in ends.
    pub(super) fn waits_for_older_work(&self) -> bool {
        let mut open = self.blockers.iter().filter(|span| span.until.is_none());
        self.opened.is_none() && self.holding.is_some() && open.any(|span| span.older)
    }

    /// Whether `item` is a command begun since it holds the others, let in beside older work.
    pub(super) fn let_in(&self, item: &Item) -> bool {
        self.holding.is_some() && item.begun.is_some() && !self.older.contains_key(&item.key)
    }

    /// Whether `item` keeps the window closed at `now` though its chat's work is idle: a build or a run
    /// let in may wait for a lock that older work holds, and goes on as that ends. It does for as long
    /// as such work takes at most.
    pub(super) fn may_go_on(&self, item: &Item, now: Instant) -> bool {
        let lately = |begun| now.saturating_duration_since(begun) < SOON;
        item.weighs && self.let_in(item) && item.begun.is_some_and(lately)
    }

    /// What of other chats' work kept its window closed until it opened, or until `now`: the older
    /// work, and what they started since, for the time no older work ran. What came and went beside
    /// that kept nothing closed, and only counts (`meanwhile`).
    pub(super) fn kept_closed(&self, now: Instant) -> Vec<Span> {
        let end = self.opened.unwrap_or(now);
        let (older, since) = self.by_age();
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

    /// What other chats started while it held them, until its window opened, or until `now`, and how
    /// long that alone kept it closed. None when nothing did.
    pub(super) fn meanwhile(&self, now: Instant) -> Option<Meanwhile> {
        let end = self.opened.unwrap_or(now);
        let (older, mut since) = self.by_age();
        since.retain(|span| !span.key.starts_with(ASK));
        if older.is_empty() || since.is_empty() {
            return None;
        }
        let covered = Stretches::of(&older, end);
        let alone = Stretches::of(&since, end).0.into_iter();
        let later = alone.flat_map(|(from, until)| covered.outside(from, until));
        let distinct = |of: fn(&Span) -> &str| {
            let each: HashSet<&str> = since.iter().map(of).collect();
            each.len()
        };
        Some(Meanwhile {
            commands: distinct(|span| &span.key),
            chats: distinct(|span| &span.conversation),
            later: later.map(|(from, until)| until - from).sum(),
        })
    }

    /// The older work that kept its window closed, all of it where it never held anyone, and what began
    /// since. A command the gate refused never ran, though Claude Code reported it as started.
    fn by_age(&self) -> (Vec<Span>, Vec<Span>) {
        let ran = self.blockers.iter();
        ran.filter(|span| !self.refused_calls.contains(&span.key))
            .cloned()
            .partition(|span| span.older)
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
            read: (0, 0),
        }
    }
}

/// Counts the call `id` of `chat`, which the gate lets start while a window is still closed, as running
/// from now on: Codex reports a command a moment after its hook answered, in which a window could open
/// beside it, and of the calls of a sub-agent whose reply a message took over nothing is reported. As
/// it is reported, what its CLI says takes over (`Broker::tool`); until then it counts for as long as
/// its chat's work goes on (`forget_unreported`).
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
    use super::super::tests::{command, eight_cores, quiet};
    use super::*;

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
        broker.set_settings(Settings { lull_minutes: 0.0 }).unwrap();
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
                ("run-tests -filter", &[2]),
                ("run-tests", &[12]),
                ("run-editor", &[0]),
                ("run-game", &[1]),
                ("ninja, run-tests -filter", &[7]),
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
            // The program stays as the command returns.
            ("Tools/Run-Editor.ps1", true, false),
            ("Tools/Run-Game.ps1", true, false),
            // Several at once, which nobody timed together, go by each.
            ("make && Tools/Run-Tests.ps1 -Filter a", true, true),
            ("make && Tools/Run-Tests.ps1 -Filter a", false, false),
            ("make && Tools/Run-Tests.ps1", true, false),
            ("make && Tools/Run-Tests.ps1 -Changed", true, false),
            ("cargo test && cargo build", true, false),
            ("ninja && Tools/Run-Tests.ps1 -Filter a", true, false),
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
            broker.set_settings(Settings { lull_minutes: 3.0 }).unwrap();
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

    /// Codex reports a command a moment after its hook answered, and nothing is reported of the calls
    /// of a sub-agent whose reply a message took over: a window opened beside what the gate had let in.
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

    /// A build let in beside another in the same checkout waits for Cargo's lock, idle, and compiled
    /// beside the measurement as the other ended.
    #[tokio::test]
    async fn an_idle_build_keeps_the_window_closed_for_as_long_as_it_may_take() {
        for (run, opens) in [
            ("cargo test", 298..=304),
            // This only waits, for a pull request.
            ("gh pr checks 12 --watch", 10..=14),
        ] {
            let broker = broker(None);
            let fuzzed = held_by_a_long_job(&broker);
            let _ended = runs(&broker, "art", "waits", run);
            broker.tool("run-ui", &fuzzed);
            let t0 = Instant::now();
            let opened = (2..=400).step_by(2).find(|second| {
                let now = t0 + Duration::from_secs(*second);
                reads(&broker, "art", 0.0, now);
                look(&broker, now);
                phase(&broker) == "open"
            });
            assert!(opens.contains(&opened.unwrap()), "{run}: {opened:?}");
        }
    }

    #[tokio::test]
    async fn a_short_build_takes_its_slot_beside_a_long_job_and_none_once_that_ended() {
        let broker = broker(None);
        broker.read_with(eight_cores);
        let built = runs(&broker, "x", "build", "cargo build --release");
        let fuzzed = held_by_a_long_job(&broker);
        let check = || asks(&broker, "art", "cargo check", "check", true);
        let refusal = check().unwrap();
        let place = refusal.place.expect("it waits for the one slot alone");
        assert!(refusal
            .reason
            .contains("this computer runs 1 build at once"));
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
        Broker::grant_slots(&mut broker.lock(), 0, None, 8, Instant::now());
        assert!(!broker.snapshot().slots[0].granted);
        assert!(check().unwrap().place.is_none());
    }

    /// The gate holds a build that waits for a slot without a word, until a measurement holds it.
    #[tokio::test]
    async fn the_gate_lets_go_of_a_build_in_line_as_the_long_job_ends() {
        let broker = broker(None);
        broker.read_with(eight_cores);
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
        broker.read_with(eight_cores);
        let _built = runs(&broker, "x", "build", "cargo build --release");
        let _fuzzed = held_by_a_long_job(&broker);
        for (chat, id) in [("art", "1"), ("y", "2")] {
            broker.run_started(&format!("run-{chat}"), chat);
            assert!(asks(&broker, chat, "cargo check", id, true).is_some());
        }
        let refusal = asks(&broker, "bench", "cargo test", "3", true).unwrap();
        assert!(!refusal.reason.contains("before it"), "{}", refusal.reason);
        Broker::grant_slots(&mut broker.lock(), 0, None, 8, Instant::now());
        let slots = broker.snapshot().slots;
        let granted: Vec<_> = slots.iter().filter(|slot| slot.granted).collect();
        assert_eq!(granted.len(), 1);
        assert_eq!(granted[0].conversation_id, "bench");
    }

    /// An agent's builds wait in one place, which is as short as the one it asked for last.
    #[tokio::test]
    async fn a_place_in_line_goes_by_the_build_asked_for_last() {
        let broker = broker(None);
        broker.read_with(eight_cores);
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
        let span = |label: &str, from: u64, until: u64, older: bool| Span {
            key: label.into(),
            conversation: label.into(),
            label: label.into(),
            background: false,
            idle: false,
            woke: false,
            from: at(from),
            until: Some(at(until)),
            older,
        };
        let mut state = broker.lock();
        let first = &mut state.queue[0];
        first.opened = Some(at(430));
        first.blockers = vec![
            span("long", 0, 100, true),
            span("build", 90, 390, false),
            span("went", 10, 20, false),
            span("long", 400, 420, true),
            span("check", 380, 395, false),
            span("ask:art", 420, 430, false),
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
                ("ask:art", 420, 430),
            ]
        );
        let meanwhile = first.meanwhile(at(500)).unwrap();
        assert_eq!(
            meanwhile,
            Meanwhile {
                commands: 3,
                chats: 3,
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

    /// Each text says what waits at that moment, and for a measurement of what.
    #[tokio::test]
    async fn what_agents_read_is_true_at_that_moment() {
        for scope in [Scope::Computer, Scope::Gpu] {
            let broker = broker(None);
            // It draws, so it keeps the window of either closed.
            let played = runs(&broker, "ui", "play", "npx playwright test");
            broker.run_started("run-bench", "bench");
            let reserve = || broker.reserve_scoped("run-bench", "bench", "Frames", None, scope);
            let reserved = reserve();
            assert!(reserved.contains("start only what usually ends within five minutes"));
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
            assert!(reserve().starts_with("Reserved: other chats start nothing but light commands"));
            broker.tool("run-x", &late);
            assert_eq!(phase(&broker), "open");
        }
    }
}
