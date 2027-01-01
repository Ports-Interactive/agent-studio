//! One ceiling for all the heavy work chats run at once, whatever starts it (requested 2026-12-30, after a
//! benchmark of up to 21 chats beside 17 of the owner's kept this computer full for a day: "what can be
//! done to prevent overloading the computer to the point is completelly unusable").
//!
//! Heavy work takes one of so many places (`Bounds::most`), and none while less memory is free than stays
//! for the user (`Bounds::keep`), not even the first. A command whose words say that it builds, tests or
//! checks takes its place at the gate, before it starts and its own time limit runs (`Broker::slot`), and
//! keeps it until it ends. Most heavy work hides in scripts their agents just wrote, though (`bash all.sh`,
//! `node run.mjs`), whose commands say nothing of it. So programs count as well: each chat's job tells of
//! every process as it begins (`jobs`), and one known by its name (`names`) runs in the place its command
//! has, or else takes one of its own. While there is none it waits, held at its birth before it does
//! anything (`hold`). All a heavy program starts belongs to it.
//!
//! What no name tells is never held the first time: it counts once a reading finds that it keeps a core
//! busy, a script by itself, and the rest of what its chat runs together. A script is held like a build from then on, since its
//! last run says what the next does. What does nothing for a while gives its place to the next, as a server
//! that `cargo run` started, so nothing keeps another waiting for good. What gets no processor from the user's
//! own programs is not at rest: with each of those that gave up its place, one more would wait for it. It goes on without one once it works
//! again, for nothing is stopped that runs: for as long as that lasts, more run than may start.
//!
//! All that waits stands in one line, at the gate or held (`line`): what the chat runs that measures, then a
//! landing, then the user's own chats, then what workflows run, and among those of one kind the chat with the
//! fewest places.
//!
//! Only Windows tells of processes as they begin. What runs inside WSL, on a Mac or on Linux takes its place
//! at the gate alone, where a project's own scripts then count by their names too.
//!
//! docs/decisions/one-ceiling-for-heavy-work.md has why the number is what it is, replayed on two days of
//! recorded commands.
use super::*;

mod names;
#[cfg(windows)]
pub(super) use names::may_weigh;
pub(super) use names::{alike, says, starts, weighs};

/// What work is taken to need until a reading saw it use as much: half of all builds held less.
const TAKES: u64 = 1536 << 20;
/// How long after its start that counts.
const GROWS_FOR: Duration = Duration::from_secs(20);
/// How long something keeps a core busy before it counts as heavy though no name says so.
const HARD_AFTER: Duration = Duration::from_secs(5);
/// How long a program waits before its chat's agent hears of it, whose command says nothing meanwhile.
const TOLD_AFTER: Duration = Duration::from_secs(60);

/// Why heavy work waits for a place (`SlotView::why`): as many run as may, it would leave less memory free
/// than stays for the user, others go before it, or another chat measures.
pub(super) const BUSY: &str = "busy";
pub(super) const FREE: &str = "free";
pub(super) const TURN: &str = "turn";
pub(super) const COMPUTER: &str = "computer";
/// The first three: it may start as soon as it has a place.
fn wants_a_place(why: &str) -> bool {
    matches!(why, BUSY | FREE | TURN)
}
/// What heavy work that is no build and no run is called where those say their own
/// (`builds::Weight::name`).
pub(super) const WEIGHT: &str = "heavy";

/// How much chats may take of this computer, from its settings (`Settings`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Bounds {
    /// How many heavy programs run at once; 0 for any number.
    pub most: usize,
    /// The memory that stays free for the user, below which nothing heavy starts.
    pub keep: u64,
}
impl Bounds {
    /// What suits a computer of so many processor threads and so much memory: one place for each four
    /// threads, 8 of 32, and an eighth of the memory in whole gigabytes, 8 of 64.
    pub fn usual(threads: u32, memory: u64) -> Self {
        Self {
            most: (threads as usize / 4).max(2),
            keep: memory.div_ceil(8).div_ceil(1 << 30) << 30,
        }
    }
    /// What suits this computer.
    pub fn here() -> Self {
        Self::usual(cores(), machine::memory().map_or(0, |(_, memory)| memory))
    }
    /// What the settings say, and `usual` where they leave it open.
    pub fn of(settings: &Settings, usual: Self) -> Self {
        let keep = |gb: f64| (gb * (1u64 << 30) as f64) as u64;
        Self {
            most: settings.heavy.map_or(usual.most, |most| most as usize),
            keep: settings.free_gb.map_or(usual.keep, keep),
        }
    }
}

/// A program the ceiling follows, with all it starts.
#[derive(Debug)]
pub(super) struct Program {
    pub conversation: String,
    pub pid: u32,
    pub began: u64,
    /// The program file it runs.
    pub file: String,
    /// What started it, nearest first (`jobs::Birth::above`).
    above: Vec<(u32, u64)>,
    /// The shell of its command, with the line that was started with; none for a helper its CLI started for
    /// itself (`jobs::Birth::shell`).
    shell: Option<(u32, u64)>,
    shell_line: Option<String>,
    /// It is part of what its CLI runs now (`jobs::Birth::in_progress`).
    in_progress: bool,
    /// The name its last run is remembered by, of a script: only what it does tells whether it is heavy.
    script: Option<String>,
    /// What the window and other chats' agents call it: its name, and nothing it was given.
    pub label: String,
    /// It draws on the GPU (`builds::renders`), so a measurement of GPU work alone holds it too.
    renders: bool,
    /// Since when it runs, or waits.
    pub at: Instant,
    pub at_ms: u64,
    /// What the last reading found it and all it started to use.
    used: Option<Used>,
    /// Since when readings found it at rest, and since when keeping a core busy.
    rests: Option<Instant>,
    works: Option<Instant>,
    /// The last reading found it ready to run without a processor (`machine::Wants`).
    starves: bool,
    /// It kept a core busy for `HARD_AFTER` at some time, and starved at some time.
    worked: bool,
    starved: bool,
    /// Its own process ended, and what it started works on.
    outlived: bool,
    /// It waited for its place long enough that its user saw it wait.
    waited: bool,
}
#[derive(Clone, Copy, Debug)]
struct Used {
    at: Instant,
    memory: u64,
}
/// How many cores the work of each chat keeps busy.
type Cores = HashMap<String, f64>;
/// What a reading found of a program since the one before.
#[derive(Clone, Copy, Debug, Default)]
struct Found {
    cpu_ms: u64,
    memory: u64,
    processes: usize,
    /// One of its processes began or ended: it did something.
    changed: bool,
    /// One of its threads was ready to run and had no processor (`machine::Wants`).
    starves: bool,
}
impl Program {
    /// The program that began with `birth`, where the ceiling follows it.
    pub fn of(birth: &jobs::Birth, now: Instant) -> Option<Self> {
        let (what, label) = names::what(&birth.name, birth.command.as_deref())?;
        Some(Self {
            conversation: birth.conversation.clone(),
            pid: birth.pid,
            began: birth.began,
            file: birth.name.clone(),
            above: birth.above.clone(),
            shell: birth.shell,
            shell_line: birth.shell_line.clone(),
            in_progress: birth.in_progress,
            renders: builds::renders(birth.command.as_deref().unwrap_or(&birth.name)),
            label,
            script: match what {
                names::What::Heavy => None,
                names::What::Script(name) => Some(name),
            },
            at: now,
            at_ms: epoch_ms(),
            used: None,
            rests: None,
            works: None,
            starves: false,
            worked: false,
            starved: false,
            outlived: false,
            waited: false,
        })
    }
    fn id(&self) -> (u32, u64) {
        (self.pid, self.began)
    }
    fn is_below(&self, other: &Program) -> bool {
        self.above.contains(&other.id())
    }
    /// Whether it is the process `of` or below it.
    fn is_in(&self, of: (u32, u64)) -> bool {
        self.id() == of || self.above.contains(&of)
    }
    /// The last readings found that it did next to nothing for `IDLE_FOR`.
    fn at_rest(&self) -> bool {
        let read = self.used.zip(self.rests);
        read.is_some_and(|(used, since)| used.at.saturating_duration_since(since) >= IDLE_FOR)
    }
    /// The last readings found that it kept a core busy for `HARD_AFTER`.
    fn works_hard(&self) -> bool {
        let read = self.used.zip(self.works);
        read.is_some_and(|(used, since)| used.at.saturating_duration_since(since) >= HARD_AFTER)
    }
    /// Whether it needs a place: what its name calls heavy, until it is at rest, and a script while it works
    /// hard, or, where its last run did (`hard`), from its start on and for as long as it works or would.
    fn counts(&self, hard: &HashSet<String>, now: Instant) -> bool {
        match &self.script {
            None => !self.at_rest(),
            Some(name) => {
                let young = now.saturating_duration_since(self.at) < IDLE_FOR;
                let goes_on = young || self.starves || self.works.is_some();
                self.works_hard() || (goes_on && hard.contains(name))
            }
        }
    }
    /// Takes what a reading `at` found of it, `since` the one before.
    fn reads(&mut self, found: Found, since: Option<Instant>, at: Instant) {
        let used = Used {
            at,
            memory: found.memory,
        };
        (self.starves, self.starved) = (found.starves, self.starved || found.starves);
        let lately = |since: &Instant| at.saturating_duration_since(*since) <= STALE;
        let since = since.filter(lately).map(|since| since.max(self.at));
        let Some(since) = since.or(Some(self.at).filter(lately)) else {
            // Nobody looked for a while: what it did meanwhile nothing tells, so it counts as at work.
            (self.works, self.rests) = (None, None);
            self.used = Some(used);
            return;
        };
        let ms = at.saturating_duration_since(since).as_millis().max(1) as f64;
        let cores = found.cpu_ms as f64 / ms;
        let begins = |before: Option<Instant>, holds: bool| holds.then(|| before.unwrap_or(since));
        let little = cores < machine::IDLE_CORE && !found.changed && !found.starves;
        self.rests = begins(self.rests, little);
        // It may slow down for a moment, or be slowed down.
        let on = self.works.is_some() && (cores >= 0.5 || found.starves);
        self.works = begins(self.works, cores >= 1.0 || on);
        self.used = Some(used);
        self.worked |= self.works_hard();
    }
    /// The memory it may still take while it is young: what a program needs less what it uses.
    fn wants(&self, now: Instant) -> u64 {
        match now.saturating_duration_since(self.at) < GROWS_FOR {
            true => TAKES.saturating_sub(self.used.map_or(0, |used| used.memory)),
            false => 0,
        }
    }
}

/// A heavy program held at its birth until there is a place for it.
#[derive(Debug)]
pub(super) struct Waiting {
    pub id: u64,
    pub program: Program,
    /// The command it is part of as its agent calls it, where that is one alone: for its user and its own
    /// agent.
    pub says: Option<String>,
    /// Suspended until this is dropped.
    pub held: Option<hold::Held>,
    /// Why it waits, as the last look found: `BUSY`, `FREE`, `TURN` or `COMPUTER`.
    pub why: &'static str,
    /// Its chat's agent heard of it.
    told: bool,
}

/// Since when work keeps a core busy, also in milliseconds since 1970, and whether for `HARD_AFTER`.
#[derive(Clone, Copy, Debug)]
struct Busy {
    since: Instant,
    since_ms: u64,
    long: bool,
}

/// A process of a followed program, as the last reading found it.
#[derive(Clone, Copy, Debug)]
struct Seen {
    cpu_ms: u64,
    program: (u32, u64),
    /// How much of a core it kept busy since the reading before, and whether it was ready for more and had none.
    cores: f64,
    starves: bool,
}

/// The programs of all chats that the ceiling follows.
#[derive(Default)]
pub(super) struct Ceiling {
    /// Those that run, scripts among them that nothing says are heavy.
    running: Vec<Program>,
    /// Those that wait, in the order they began.
    pub held: Vec<Waiting>,
    /// The scripts whose last run kept a core busy.
    hard: HashSet<String>,
    /// The chats whose work as a whole keeps a core busy, and those that do with what is part of nothing that
    /// has a place (`machine::work_beside`).
    busy: HashMap<String, Busy>,
    beside: HashMap<String, Busy>,
    /// When some work of each chat was ready to run and had no processor, of the last `IDLE_FOR`.
    starves: HashMap<String, Instant>,
    /// The last reading, with what it found of each process of a followed program.
    read_at: Option<Instant>,
    seen: HashMap<(u32, u64), Seen>,
    /// Whether each chat whose work asked for a place is a workflow's (`Broker::knows_whose`).
    aside: HashMap<String, bool>,
    /// How long each workflow's job has had a program held, and since when it has one now.
    pub stood: HashMap<String, (Duration, Option<Instant>)>,
    /// The memory that is free, where a test says so.
    #[cfg(test)]
    pub free: Option<u64>,
}
impl Ceiling {
    /// Whether it follows anything whose work readings tell: something waits, or something runs that is not at
    /// rest.
    pub fn at_work(&self) -> bool {
        !self.held.is_empty()
            || !self.busy.is_empty()
            || !self.beside.is_empty()
            || self.running.iter().any(|program| !program.at_rest())
    }

    /// Whether `program` is heavy as it begins: by its name, or as a script by its last run, but only where a
    /// command started that. What a CLI starts for itself, as the servers of its tools, it waits for a moment
    /// alone.
    fn is_heavy(&self, program: &Program) -> bool {
        let hard = |name: &String| program.shell.is_some() && self.hard.contains(name);
        program.script.as_ref().is_none_or(hard)
    }

    /// Whether `program` is part of another that its name calls heavy, which has its place with all it starts.
    fn covers(&self, program: &Program) -> bool {
        let held = self.held.iter().map(|w| &w.program);
        let mut all = self.running.iter().chain(held);
        all.any(|one| one.script.is_none() && program.is_below(one))
    }

    /// The programs that need a place now, with `more`, which begins now, among them. A script shares its own
    /// with every script below it, and has none while all it does is wait for programs below it that their
    /// names call heavy. So a program that begins never takes more than one.
    fn counted<'a>(&'a self, more: Option<&'a Program>, now: Instant) -> Vec<&'a Program> {
        let own = self.running.iter();
        let own = own.filter(|one| one.counts(&self.hard, now)).chain(more);
        let (mut scripts, mut counted): (Vec<_>, Vec<_>) =
            own.partition(|one| one.script.is_some());
        let above = |all: &[&'a Program]| -> HashSet<(u32, u64)> {
            all.iter()
                .flat_map(|one| one.above.iter().copied())
                .collect()
        };
        let waits = above(&counted);
        let works = scripts.iter().filter(|one| !waits.contains(&one.id()));
        let works: Vec<&Program> = works.copied().collect();
        let shares = above(&works);
        scripts.retain(|one| !waits.contains(&one.id()) || shares.contains(&one.id()));
        let places: HashSet<(u32, u64)> = scripts.iter().map(|one| one.id()).collect();
        scripts.retain(|one| !one.above.iter().any(|above| places.contains(above)));
        counted.append(&mut scripts);
        counted
    }

    /// Whether work of `chat` does little for no fault of its own: a program of it is held here, or gets no
    /// processor.
    pub fn keeps_back(&self, chat: &str) -> bool {
        let mut held = self.held.iter().map(|w| &w.program.conversation);
        held.any(|one| one == chat) || self.starves.contains_key(chat)
    }

    /// The program that runs as the process `pid`.
    fn runs_as(&self, pid: u32) -> Option<&Program> {
        let mut running = self.running.iter();
        running.find(|program| program.pid == pid && !program.outlived)
    }

    /// The process `pid` ended, and those `below` it run on. Whether a program followed here ended with it,
    /// and the wait it ended. One that has a place keeps it while what it started works on, which the last
    /// reading says.
    fn ended(&mut self, pid: u32, below: &[(u32, u64)]) -> (bool, Option<Waiting>) {
        let seen = || below.iter().filter_map(|id| self.seen.get(id));
        let cores: f64 = seen().map(|seen| seen.cores).sum();
        let works = cores >= machine::IDLE_CORE || seen().any(|seen| seen.starves);
        let mut running = self.running.iter();
        let own = running.position(|program| program.pid == pid && !program.outlived);
        let own = match own {
            Some(at) if works => {
                self.running[at].outlived = true;
                None
            }
            own => own.map(|at| self.running.remove(at)),
        };
        if let Some(program) = &own {
            self.learns(program);
            // It was what kept its chat's core busy: the last reading says nothing of now.
            self.busy.remove(&program.conversation);
        }
        let held = self.held.iter().position(|w| w.program.pid == pid);
        let held = held.map(|at| self.held.remove(at));
        if let Some(waited) = &held {
            self.stands(&waited.program.conversation, Instant::now());
        }
        (own.is_some(), held)
    }

    /// Notes whether a program of the workflow's job `id` is held from now on (`Broker::stood`).
    fn stands(&mut self, id: &str, now: Instant) {
        if !is_job(id) {
            return;
        }
        let held = self.held.iter().any(|w| w.program.conversation == id);
        let (stood, since) = self.stood.entry(id.into()).or_default();
        match held {
            true => _ = since.get_or_insert(now),
            false => *stood += since.take().map_or(Duration::ZERO, |since| now - since),
        }
    }
    /// What the run of a script that ended says of its next: nothing, where it got too little to tell.
    fn learns(&mut self, program: &Program) {
        match &program.script {
            Some(name) if program.worked => _ = self.hard.insert(name.clone()),
            Some(name) if !program.starved => _ = self.hard.remove(name),
            _ => {}
        }
    }

    /// Takes a reading of the computer: what each program and all it started did since the one before. A
    /// program that is gone though nothing told of its end goes.
    pub fn read(&mut self, reading: &machine::Reading, members: &jobs::Members) {
        let own = self.running.iter().enumerate();
        let own: HashMap<(u32, u64), usize> = own.map(|(at, one)| (one.id(), at)).collect();
        let since = self.read_at.replace(reading.at);
        let apart = since.map_or(Duration::ZERO, |since| {
            reading.at.saturating_duration_since(since)
        });
        let apart = apart.as_millis() as f64;
        let mut found = vec![Found::default(); self.running.len()];
        let mut seen = HashMap::new();
        let lately = |at: &Instant| reading.at.saturating_duration_since(*at) < IDLE_FOR;
        self.starves.retain(|_, at| lately(at));
        for process in &reading.processes {
            let starves = process.wants.is_some_and(|wants| wants.waiting > 0);
            let chat = members.chats.get(&process.pid);
            let cli =
                |pid: &u32| members.roots.contains_key(pid) && !members.commands.contains(pid);
            let chat = chat.filter(|_| !cli(&process.pid));
            if let Some(chat) = chat.filter(|_| starves) {
                self.starves.insert(chat.clone(), reading.at);
            }
            let id = (process.pid, process.began);
            let above = members.above.get(&process.pid).into_iter().flatten();
            let line = std::iter::once(id).chain(above.map(|one| (one.pid, one.began)));
            let mut line = line.filter_map(|one| own.get(&one).copied());
            let Some(nearest) = line.next() else {
                continue;
            };
            let before = self.seen.remove(&id).map(|before| before.cpu_ms);
            let used = process.cpu_ms.saturating_sub(before.unwrap_or(0));
            // What a script does is the work of those that started it too, what its name calls heavy its own.
            let script = self.running[nearest].script.is_some();
            for at in std::iter::once(nearest).chain(line.filter(|_| script)) {
                let found = &mut found[at];
                found.cpu_ms += used;
                found.memory += process.memory;
                found.processes += 1;
                found.changed |= before.is_none();
                found.starves |= starves;
            }
            let one = Seen {
                cpu_ms: process.cpu_ms,
                program: self.running[nearest].id(),
                cores: if apart > 0.0 {
                    used as f64 / apart
                } else {
                    0.0
                },
                starves,
            };
            seen.insert(id, one);
        }
        // What is left of the reading before has ended.
        for before in self.seen.values() {
            if let Some(at) = own.get(&before.program) {
                found[*at].changed = true;
            }
        }
        self.seen = seen;
        let mut gone = vec![];
        for (at, found) in found.into_iter().enumerate() {
            let program = &mut self.running[at];
            // One that began since is not in the reading yet.
            if program.at >= reading.at {
                continue;
            }
            let runs = |one: &machine::Process| (one.pid, one.began) == program.id();
            match found.processes {
                0 => gone.push(program.id()),
                _ if !program.outlived && !reading.processes.iter().any(runs) => {
                    program.outlived = true;
                    program.reads(found, since, reading.at);
                }
                _ => program.reads(found, since, reading.at),
            }
        }
        for id in gone {
            if let Some(at) = self.running.iter().position(|program| program.id() == id) {
                let program = self.running.remove(at);
                self.learns(&program);
                self.busy.remove(&program.conversation);
            }
        }
    }

    /// Hears what the reading `at` found all the work of each chat to use, and what of it is part of nothing
    /// that has a place (`known`). One of those that still run something (`runs`) may be starved of more.
    pub fn hears(&mut self, at: Instant, all: &Cores, beside: &Cores, runs: &HashSet<String>) {
        let starves = |chat: &String| self.starves.contains_key(chat) && runs.contains(chat);
        for (busy, cores) in [(&mut self.busy, all), (&mut self.beside, beside)] {
            busy.retain(|chat, _| {
                cores.get(chat).is_some_and(|cores| *cores >= 0.5) || starves(chat)
            });
            for (chat, _) in cores.iter().filter(|(_, cores)| **cores >= 1.0) {
                busy.entry(chat.clone()).or_insert_with(|| Busy {
                    since: at,
                    since_ms: epoch_ms(),
                    long: false,
                });
            }
            for one in busy.values_mut() {
                one.long |= at.saturating_duration_since(one.since) >= HARD_AFTER;
            }
        }
    }

    /// Nobody looks at the computer any more: what readings found goes with them.
    pub fn unread(&mut self) {
        self.read_at = None;
        self.seen.clear();
        self.busy.clear();
        self.beside.clear();
        self.starves.clear();
    }
}

/// The processes that something with a place runs as, as far as they are known: programs, and the commands
/// that the gate let start.
pub(super) fn known(state: &State, now: Instant) -> HashSet<(u32, u64)> {
    let programs = state.ceiling.counted(None, now).into_iter();
    let commands = state.grants.iter().filter(|grant| !grant.ended);
    let commands = commands.filter_map(|grant| grant.top);
    programs.map(Program::id).chain(commands).collect()
}

/// The places each chat has now.
#[derive(Default)]
pub(super) struct Places<'a> {
    of: HashMap<&'a str, usize>,
    /// The chats with a command of which no program is known yet, and since when: what else began to work there
    /// after that may be its own.
    open: HashMap<&'a str, Instant>,
}
impl<'a> Places<'a> {
    pub fn now(state: &'a State, now: Instant) -> Self {
        let mut places = Self::of_commands(state, None, now);
        for (chat, _) in nameless(state, &places) {
            *places.of.entry(chat).or_default() += 1;
        }
        places
    }
    /// Those of what the gate let start and of the programs known to be heavy, with `more` among these.
    fn of_commands(state: &'a State, more: Option<&'a Program>, now: Instant) -> Self {
        let mut places = Self::default();
        // How many programs each command has that the gate let start, by its grant.
        let mut commands: HashMap<u64, usize> = HashMap::new();
        for program in state.ceiling.counted(more, now) {
            match command_of(state, program) {
                Some(grant) => *commands.entry(grant.id).or_default() += 1,
                None => *places.of.entry(&program.conversation).or_default() += 1,
            }
        }
        // Such a command has its place until it ends, whatever of it runs, but while it stands still; and so has
        // what a slot is kept for, and a merge train as long as it runs.
        for grant in state.grants.iter().filter(|grant| !grant.ended) {
            let programs = commands.get(&grant.id).copied().unwrap_or(0);
            let own = usize::from(!stands_still(state, grant, now));
            if programs < own && grant.top.is_none() {
                let since = places.open.entry(&grant.conversation).or_insert(grant.at);
                *since = grant.at.min(*since);
            }
            *places.of.entry(&grant.conversation).or_default() += programs.max(own);
        }
        for wait in state.slots.iter().filter(|wait| wait.granted.is_some()) {
            *places.of.entry(&wait.conversation).or_default() += 1;
        }
        for (train, _) in state
            .lines
            .iter()
            .filter(|(_, line)| line.running.is_some())
        {
            let own = places.of.entry(train).or_default();
            *own = (*own).max(1);
        }
        places
    }
    fn of(&self, chat: &str) -> usize {
        self.of.get(chat).copied().unwrap_or(0)
    }
    pub fn taken(&self) -> usize {
        self.of.values().sum()
    }
}

/// The chats that keep a core busy with what no name tells, beyond the `places` they have: with processes that
/// are part of nothing `known`, or, with what begins and ends between two readings, only where nothing else of
/// theirs has a place.
fn nameless<'a>(state: &'a State, places: &Places) -> Vec<(&'a str, Busy)> {
    let long = |all: &'a HashMap<String, Busy>| {
        let all = all.iter().map(|(chat, busy)| (chat.as_str(), *busy));
        all.filter(|(_, busy)| busy.long)
    };
    let beside: HashMap<&str, Busy> = long(&state.ceiling.beside).collect();
    let all = long(&state.ceiling.busy);
    let all = all.filter(|(chat, _)| !beside.contains_key(chat) && places.of(chat) == 0);
    let its = |chat: &str, busy: &Busy| places.open.get(chat).is_some_and(|at| *at <= busy.since);
    let own = beside.iter().map(|(chat, busy)| (*chat, *busy));
    let own = own.filter(|(chat, busy)| !its(chat, busy));
    own.chain(all).collect()
}

/// The command the gate let start that `program` is part of.
fn command_of<'a>(state: &'a State, program: &Program) -> Option<&'a Grant> {
    state.grants.iter().find(|grant| {
        let of_it = grant.top.is_some_and(|top| program.is_in(top));
        of_it && !grant.ended && grant.conversation == program.conversation
    })
}

/// Whether the command that took `grant` has done nothing for a while, though it had a processor: its chat's
/// work, which says nothing of a command that began later, and of one that goes into WSL only with all that
/// runs there.
fn stands_still(state: &State, grant: &Grant, now: Instant) -> bool {
    let inside = !grant.in_wsl || state.wsl_machine.is_some_and(|streak| streak.idle(now));
    let began = now.saturating_duration_since(grant.at);
    let starves = state.ceiling.starves.contains_key(&grant.conversation);
    began >= IDLE_FOR && inside && !starves && idle_now(state, &grant.conversation, now)
}

/// Whether as much memory is free as stays for the user, beside what those that began a moment ago, and those
/// a slot is kept for, have yet to take; but for the one kept as `own`, which asks.
pub(super) fn leaves_enough(state: &State, own: Option<u64>, now: Instant) -> bool {
    let ceiling = &state.ceiling;
    let programs = ceiling.counted(None, now).into_iter();
    let programs = programs.map(|program| program.wants(now));
    let begins = |grant: &&Grant| {
        let runs = |program: &Program| grant.top.is_some_and(|top| program.is_in(top));
        let young = now.saturating_duration_since(grant.at) < GROWS_FOR;
        !grant.ended && young && !ceiling.running.iter().any(runs)
    };
    let commands = state.grants.iter().filter(begins).map(|_| TAKES);
    let kept = state.slots.iter();
    let kept = kept.filter(|wait| wait.granted.is_some() && Some(wait.id) != own);
    let wanted: u64 = programs.chain(commands).chain(kept.map(|_| TAKES)).sum();
    memory_free(state).is_none_or(|free| free.saturating_sub(wanted) >= state.bounds.keep)
}

/// Why heavy work finds no place now; None when the next may start. The same for a chat that measures, which goes
/// first in line (`turn`): the owner agreed to one limit for all of it.
pub(super) fn crowded(state: &State, now: Instant) -> Option<&'static str> {
    let most = state.bounds.most;
    if most > 0 && Places::now(state, now).taken() >= most {
        return Some(BUSY);
    }
    (!leaves_enough(state, None, now)).then_some(FREE)
}
/// The memory that is free now. None where it cannot be read.
pub(super) fn memory_free(state: &State) -> Option<u64> {
    #[cfg(test)]
    if state.ceiling.free.is_some() {
        return state.ceiling.free;
    }
    let _ = state;
    machine::memory_free()
}

/// Whose turn it is where work waits, the lowest first: the chat whose measurement waits for the others,
/// then by `rank_of`, then the chat with the fewest places, then what came first.
pub(super) type Turn = (bool, u8, usize, u64);
fn turn_among(state: &State, places: &Places, chat: &str, id: u64) -> Turn {
    let measures = |first: &Reservation| first.goes_first(chat);
    let measures = state.queue.first().is_some_and(measures);
    let rank = rank_of(state, chat).unwrap_or(LAST);
    (!measures, rank, places.of(chat), id)
}
/// The turn of work of `chat` that came as `id`, or asks only now.
pub(super) fn turn(state: &State, chat: &str, id: Option<u64>, now: Instant) -> Turn {
    let places = Places::now(state, now);
    turn_among(state, &places, chat, id.unwrap_or(u64::MAX))
}

/// What waits, by where it stands: held at its birth (`Ceiling::held`), or at the gate (`State::slots`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum InLine {
    Held(usize),
    Slot(usize),
}
/// All that waits, in the order it goes.
pub(super) fn all_in_line(state: &State, now: Instant) -> Vec<(Turn, InLine)> {
    let places = Places::now(state, now);
    let turn = |chat: &str, id| turn_among(state, &places, chat, id);
    let slots = state.slots.iter().enumerate();
    let slots = slots.map(|(at, w)| (turn(&w.conversation, w.id), InLine::Slot(at)));
    let held = state.ceiling.held.iter().enumerate();
    let held = held.map(|(at, w)| (turn(&w.program.conversation, w.id), InLine::Held(at)));
    let mut all: Vec<_> = slots.chain(held).collect();
    all.sort_by_key(|(turn, _)| *turn);
    all
}
/// What waits at the gate (`State::slots`), each with its place in the line of all that waits, in that order. One a
/// place is kept for already stands before the first.
pub(super) fn in_line(state: &State, now: Instant) -> Vec<(usize, usize)> {
    let mut place = 0;
    let line = all_in_line(state, now).into_iter();
    line.filter_map(|(_, one)| {
        let slot = match one {
            InLine::Slot(at) => Some(at),
            InLine::Held(_) => None,
        };
        let kept = slot.is_some_and(|at| state.slots[at].granted.is_some());
        place += usize::from(!kept);
        slot.map(|at| (at, place))
    })
    .collect()
}
/// Those that wait for a place alone: whatever else keeps one from starting keeps no place from the next.
fn line(state: &State, now: Instant) -> Vec<(Turn, InLine)> {
    let first = state.queue.first();
    let mut line = all_in_line(state, now);
    line.retain(|(_, one)| match one {
        InLine::Held(at) => !kept_by_window(state, &state.ceiling.held[*at].program),
        InLine::Slot(at) => {
            let wait = &state.slots[*at];
            let measured = first.is_some_and(|r| r.holds_place(wait));
            wait.granted.is_none() && wants_a_place(wait.why) && !measured
        }
    });
    line
}
/// Why work with this `turn` waits for a place; None when it may take one.
pub(super) fn waits(state: &State, turn: Turn, now: Instant) -> Option<&'static str> {
    let before = |(other, _): &(Turn, InLine)| *other < turn;
    let others = || turn.1 == LAST && !unknown(state).is_empty();
    crowded(state, now)
        .or_else(|| (others() || line(state, now).iter().any(before)).then_some(TURN))
}
/// The chats with a program that waits for a place of which it is not known yet whose they are: until then
/// nothing of a workflow's goes, since they may be the user's own.
fn unknown(state: &State) -> Vec<String> {
    let held = state.ceiling.held.iter().map(|w| &w.program);
    let held = held.filter(|program| !kept_by_window(state, program));
    let chats = held.map(|program| &program.conversation);
    let unknown = chats.filter(|chat| rank_of(state, chat).is_none());
    unknown.cloned().collect()
}
/// Whether more has places than may have, as when its user has just let fewer.
pub(super) fn too_many(state: &State, now: Instant) -> bool {
    let most = state.bounds.most;
    most > 0 && Places::now(state, now).taken() > most
}

/// Who goes first where heavy work waits, the lowest first: a repository's merge train or a chat that lands,
/// which others wait for, then the user's own chats, then what workflows run. None until it is known whose
/// `chat` is (`Broker::knows_whose`), which takes no place before that.
fn rank_of(state: &State, chat: &str) -> Option<u8> {
    if chat.starts_with(train::PREFIX) || landing_in(&state.turns, chat) {
        return Some(0);
    }
    let aside = is_job(chat).then_some(true);
    let aside = aside.or_else(|| state.ceiling.aside.get(chat).copied())?;
    Some(if aside { LAST } else { 1 })
}
const LAST: u8 = 2;

/// Whether the open window of another chat's measurement keeps `program` from starting.
fn kept_by_window(state: &State, program: &Program) -> bool {
    let chat = &program.conversation;
    state.queue.first().is_some_and(|first| {
        let works_on = |ask: &Ask| ask.conversation == *chat && ask.ended.is_none();
        first.opened.is_some()
            && first.conversation != *chat
            && (first.scope == Scope::Computer || program.renders)
            && !first.asks.iter().any(works_on)
    })
}

/// Whether anything waits for a place, at its birth or at the gate.
pub(super) fn waits_for_a_place(state: &State) -> bool {
    let place = |wait: &SlotWait| wait.granted.is_none() && wants_a_place(wait.why);
    !state.ceiling.held.is_empty() || state.slots.iter().any(place)
}

/// Heavy work that has a place.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Works {
    pub chat: String,
    /// As its agent calls it, for its user.
    pub label: String,
    /// Its programs by their names, for other chats' agents: a password may stand in a command.
    pub names: String,
    /// When it began, in milliseconds since 1970.
    pub since: u64,
    /// It waited for its place before.
    pub waited: bool,
}

/// The heavy work that has the places, earliest first: a command as its agent calls it, and what runs beyond
/// that by its programs.
pub(super) fn with_places(state: &State, now: Instant) -> Vec<Works> {
    let mut commands: HashMap<u64, Vec<&Program>> = HashMap::new();
    let by_name = |program: &Program| Works {
        chat: program.conversation.clone(),
        label: program.label.clone(),
        names: program.label.clone(),
        since: program.at_ms,
        waited: program.waited,
    };
    let mut works = vec![];
    for program in state.ceiling.counted(None, now) {
        match command_of(state, program) {
            Some(grant) => commands.entry(grant.id).or_default().push(program),
            None => works.push(by_name(program)),
        }
    }
    for grant in state.grants.iter().filter(|grant| !grant.ended) {
        let programs = commands.remove(&grant.id).unwrap_or_default();
        if programs.len() > 1 {
            works.extend(programs.into_iter().map(by_name));
        } else if !programs.is_empty() || !stands_still(state, grant, now) {
            works.push(Works {
                chat: grant.conversation.clone(),
                label: grant.label.clone().unwrap_or_default(),
                names: called(grant),
                since: grant.at_ms,
                waited: grant.stood >= SHOWN_AFTER,
            });
        }
    }
    for (chat, busy) in nameless(state, &Places::of_commands(state, None, now)) {
        works.push(Works {
            chat: chat.into(),
            label: only(unasked(state, chat))
                .map_or("What keeps the processor busy".into(), |call| {
                    call.label.clone()
                }),
            names: "what keeps a core busy".into(),
            since: busy.since_ms,
            waited: false,
        });
    }
    works.sort_by(|a, b| (a.since, &a.chat).cmp(&(b.since, &b.chat)));
    works
}
/// What other chats' agents hear of the command that took `grant`: the programs it starts by their names, or
/// else what kind of work it is.
fn called(grant: &Grant) -> String {
    named(grant.names.as_deref(), grant.weight)
}
fn named(names: Option<&[String]>, weight: builds::Weight) -> String {
    match names {
        Some(names) if !names.is_empty() => {
            let names: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
            names.join(", ")
        }
        _ => format!("a {}", weight.what()),
    }
}

/// Whether `chat`'s own agent waits for what it runs now: a command of its own that it did not leave in
/// the background.
fn waits_itself(state: &State, chat: &str) -> bool {
    let runs = state.runs.values().filter(|run| run.conversation == chat);
    let mut calls = runs.flat_map(|run| run.calls.values());
    calls.any(|call| !call.light && !call.background && call.agent.is_none())
}

/// Whether anything runs whose work only readings tell: a command that no light one is.
pub(super) fn unknown_runs(state: &State) -> bool {
    let mut calls = state.runs.values().flat_map(|run| run.calls.values());
    calls.any(|call| !call.light && !call.monitor)
}

/// What a look at the line changed (`Broker::let_in`).
#[derive(Default)]
pub(super) struct Went {
    /// The chats whose programs go on.
    pub chats: Vec<String>,
    /// A place is free that something at the gate comes first for, which goes by a reading
    /// (`Broker::regrant`).
    pub gate: bool,
    /// The chats a free place waits for until it is known whose they are (`rank_of`).
    pub unknown: Vec<String>,
    /// The window has something new to show.
    pub changed: bool,
}

impl Broker {
    /// Finds out whether `conversation` is a workflow's, whose work waits behind that of the user's own
    /// chats (`rank_of`).
    pub(super) fn knows_whose(&self, conversation: &str) {
        // A workflow's job is one by its name (`rank_of`).
        if is_job(conversation) {
            return;
        }
        let aside = (self.aside.get()).is_some_and(|aside| aside(conversation));
        let mut state = self.lock();
        state.ceiling.aside.insert(conversation.into(), aside);
    }

    /// Whether nothing tells of `conversation`'s programs as they begin: its CLI, or the workflow's job that it
    /// is, runs inside WSL, or this is no Windows computer.
    pub(super) fn unseen(&self, conversation: &str) -> bool {
        let known = |state: &State| {
            state.in_wsl.contains(conversation) || state.jobs_in_wsl.contains(conversation)
        };
        cfg!(not(windows))
            || known(&self.lock())
            || (self.jobs.wsl().iter()).any(|job| job.conversation == conversation)
    }

    /// Tells which chats belong to workflows, whose heavy work waits behind that of the user's own.
    pub fn set_aside(&self, aside: Aside) {
        let _ = self.aside.set(aside);
    }

    /// `program` began in a chat's job, and is `held` where that could be done, until this tells what becomes
    /// of it: heavy work that finds no place waits, and everything else runs on. The next one stands still
    /// meanwhile: only what has to be done at once is done here (`told_of_line`).
    pub(super) fn weighs(&self, program: Program, held: Option<hold::Held>) {
        let now = Instant::now();
        let chat = program.conversation.clone();
        let (heavy, waits) = {
            let mut state = self.lock();
            let state = &mut *state;
            if state.ceiling.covers(&program) {
                return;
            }
            let heavy = state.ceiling.is_heavy(&program);
            if !heavy {
                runs_its_command(state, &program);
            }
            let waits = if !heavy || may_start(state, &program, now) {
                state.ceiling.running.push(program);
                drop(held);
                false
            } else {
                self.holds(state, program, held)
            };
            (heavy, waits)
        };
        match heavy {
            true => self.told_of_line(waits.then_some(chat).into_iter().collect()),
            false => self.look(),
        }
    }

    /// Puts `program`, suspended as `held`, in line for a place. Whether it could: one that ended already, or is
    /// not this user's to hold, runs on.
    fn holds(&self, state: &mut State, program: Program, held: Option<hold::Held>) -> bool {
        let Some(held) = held else {
            state.ceiling.running.push(program);
            return false;
        };
        stands_in_line(state, program, held);
        self.save_frozen(state);
        true
    }

    /// Lets the programs a measurement held go on as its window closes, those that are heavy once there is a
    /// place for them. The chats with some that wait for that.
    pub(super) fn window_closed(&self, state: &mut State, frozen: Vec<Frozen>) -> Vec<String> {
        let mut chats = vec![];
        for Frozen { held, program, .. } in frozen {
            let ceiling = &state.ceiling;
            let heavy = |program: &Program| ceiling.is_heavy(program) && !ceiling.covers(program);
            // Dropped, the others run again.
            if let (Some(program), Some(held)) = (program.filter(heavy), held) {
                chats.push(program.conversation.clone());
                stands_in_line(state, program, held);
            }
        }
        chats
    }

    /// The process `pid` ended in a chat's job: a place it held goes to the next in line at once.
    pub(super) fn gone(&self, pid: u32) {
        let now = Instant::now();
        let chats: Vec<String> = {
            let mut state = self.lock();
            let state = &mut *state;
            let ceiling = &state.ceiling;
            let own = ceiling.runs_as(pid);
            // One that has no place any more may show all the same, as the window was last told.
            let shows = own.is_some_and(|own| self.shows(&own.conversation));
            let own = own.filter(|program| program.counts(&ceiling.hard, now));
            let below = own.map(|own| self.jobs.below(&own.conversation, own.id()));
            let (ran, waited) = state
                .ceiling
                .ended(pid, below.as_deref().unwrap_or_default());
            if waited.is_none() && !(ran && (shows || below.is_some())) {
                return;
            }
            if let Some(waited) = &waited {
                heavy_wait_ended(state, waited, "stopped");
                self.save_frozen(state);
            }
            let went = self.let_in(state, now);
            let waited = waited.map(|waited| waited.program.conversation);
            let chats = went.chats.into_iter().chain(went.unknown);
            chats.chain(waited).collect()
        };
        self.told_of_line(chats);
    }

    /// Whether the window was last told that something of `chat` has a place.
    fn shows(&self, chat: &str) -> bool {
        let shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        shown
            .iter()
            .any(|one| one.conversation_id.as_deref() == Some(chat))
    }
    /// Whether what has the places is something else than the window was last told: some of it changes with
    /// time alone.
    pub(super) fn shows_old(&self, state: &State, now: Instant) -> bool {
        let shown = self.shown.lock().unwrap_or_else(|e| e.into_inner());
        let runs = with_places(state, now).into_iter().map(RunningView::from);
        !runs.eq(shown.iter().cloned())
    }

    /// How long the workflow's job `id` has stood still with a program held at its birth: no part of the time
    /// it may take.
    pub fn stood(&self, id: &str) -> Duration {
        let state = self.lock();
        let stood = state.ceiling.stood.get(id);
        stood.map_or(Duration::ZERO, |(stood, since)| {
            *stood + since.map_or(Duration::ZERO, |since| since.elapsed())
        })
    }

    /// Lets the programs in line go on that find a place now, and notes why the others wait.
    pub(super) fn let_in(&self, state: &mut State, now: Instant) -> Went {
        let mut went = Went::default();
        loop {
            // One whose command has a place that nothing of it runs in any more takes that.
            let own = state.ceiling.held.iter().position(|w| {
                !kept_by_window(state, &w.program) && fits_its_own(state, &w.program, now)
            });
            if let Some(at) = own {
                went.chats.push(self.goes_on(state, at, now));
                continue;
            }
            let Some((turn, first)) = line(state, now).first().copied() else {
                break;
            };
            if crowded(state, now).is_some() {
                break;
            }
            // Until it is known whose they are, a workflow's could go before the user's own.
            if turn.1 == LAST {
                went.unknown = unknown(state);
                if !went.unknown.is_empty() {
                    break;
                }
            }
            match first {
                InLine::Held(at) => went.chats.push(self.goes_on(state, at, now)),
                InLine::Slot(_) => {
                    went.gate = true;
                    break;
                }
            }
        }
        if !went.chats.is_empty() {
            went.changed = true;
            self.save_frozen(state);
        }
        if !state.ceiling.held.is_empty() {
            let why = crowded(state, now).unwrap_or(TURN);
            let measured = |w: &Waiting| kept_by_window(state, &w.program);
            let measured: Vec<bool> = state.ceiling.held.iter().map(measured).collect();
            for (waiting, measured) in state.ceiling.held.iter_mut().zip(measured) {
                let why = if measured { COMPUTER } else { why };
                went.changed |= std::mem::replace(&mut waiting.why, why) != why;
            }
        }
        went
    }

    /// The program that waits at `at` goes on, and has a place from now on. Its chat.
    fn goes_on(&self, state: &mut State, at: usize, now: Instant) -> String {
        let mut waiting = state.ceiling.held.remove(at);
        heavy_wait_ended(state, &waiting, "started");
        let conversation = waiting.program.conversation.clone();
        state.ceiling.stands(&conversation, now);
        // Its chat's work was at rest because it was held, and says nothing of what comes.
        state.idle.remove(&conversation);
        let waited = now.saturating_duration_since(waiting.program.at);
        waiting.program.waited = waited >= SHOWN_AFTER;
        waiting.program.at = now;
        waiting.program.at_ms = epoch_ms();
        drop(waiting.held.take());
        state.ceiling.running.push(waiting.program);
        conversation
    }

    /// Lets the program that waits as `id` go on at its user's word, whatever runs.
    pub(super) fn goes_now(&self, id: &str) -> Result<(), String> {
        let chat = {
            let mut state = self.lock();
            let state = &mut *state;
            let mut held = state.ceiling.held.iter();
            let at = held.position(|w| w.id.to_string() == id);
            let at = at.ok_or("It no longer waits.")?;
            if kept_by_window(state, &state.ceiling.held[at].program) {
                return Err("The computer is reserved for a measurement now.".into());
            }
            let chat = self.goes_on(state, at, Instant::now());
            self.save_frozen(state);
            chat
        };
        self.told_of_line(vec![chat]);
        Ok(())
    }

    /// What has the places changed, or the line did for a program of each of `chats`: what follows, away from
    /// what tells of births and ends. Whose a chat is takes reading what is saved of it, a second at worst,
    /// while the next program of a script ran on (seen in review, 2026-12-30). Those that come before it was
    /// done are told together.
    pub(super) fn told_of_line(&self, chats: Vec<String>) {
        let Some(broker) = self.me.upgrade() else {
            return;
        };
        {
            let mut news = self.line_news.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(waiting) = news.as_mut() {
                waiting.extend(chats);
                return;
            }
            *news = Some(chats);
        }
        crate::runtime::spawn(async move {
            let told = crate::panics::spawn_blocking(move || {
                let mut news = broker.line_news.lock().unwrap_or_else(|e| e.into_inner());
                let mut chats = news.take().unwrap_or_default();
                drop(news);
                chats.sort();
                chats.dedup();
                for chat in &chats {
                    broker.knows_whose(chat);
                }
                let went = broker.let_in(&mut broker.lock(), Instant::now());
                for chat in chats.iter().chain(&went.chats) {
                    broker.holds_reply(chat);
                }
                broker.flush();
                broker.publish(broker.snapshot());
                broker.look();
                if went.gate {
                    broker.regrant();
                }
                // Some came meanwhile.
                if !went.unknown.is_empty() {
                    broker.told_of_line(went.unknown);
                }
            });
            let _ = told.await;
        });
    }

    /// Tells the replies of `chat` whether its own agent waits for a place: the gate holds a call of it, or one
    /// of its programs waits. One at a time, so that the last to tell has what stands now.
    pub(super) fn holds_reply(&self, chat: &str) {
        let _one = self.telling.lock().unwrap_or_else(|e| e.into_inner());
        let waits = {
            let state = self.lock();
            let mut held = state.ceiling.held.iter();
            let program = held.any(|w| w.program.conversation == chat);
            state.calls_held.contains_key(chat) || (program && waits_itself(&state, chat))
        };
        self.on_hold(chat, waits.then_some("slot"));
    }

    /// What agents hear of the heavy work here (`pc_status`), of what waits at the gate by `line` (`in_line`). Empty
    /// while none runs or waits.
    pub(super) fn heavy_text(&self, state: &State, line: &[(usize, usize)]) -> String {
        let now = Instant::now();
        let taken = Places::now(state, now).taken();
        let held = &state.ceiling.held;
        // Builds, games and test runs of an engine stand among the builds.
        let commands = line.iter().map(|(at, place)| (&state.slots[*at], *place));
        let commands = commands.filter(|(wait, _)| wait.weight == builds::Weight::Heavy);
        let commands: Vec<(&SlotWait, usize)> = commands.collect();
        if taken == 0 && held.is_empty() && commands.is_empty() {
            return String::new();
        }
        let one = |chat: &str, names: &str| format!("{}: {names}", self.chat(chat));
        let mut text = format!(
            "\nHeavy work of chats (builds, test runs, checkers) takes {} now",
            match state.bounds.most {
                0 => plural(taken, "place", "places"),
                most => format!("{taken} of the {most} places this computer has for it"),
            }
        );
        let running = with_places(state, now).into_iter();
        let running: Vec<String> = running.map(|work| one(&work.chat, &work.names)).collect();
        if !running.is_empty() {
            text.push_str(&format!(" ({})", running.join("; ")));
        }
        text.push('.');
        let held = |measured: bool| {
            let held = held.iter().filter(|w| (w.why == COMPUTER) == measured);
            let held = held.map(|w| one(&w.program.conversation, &w.program.label));
            held.collect::<Vec<_>>().join("; ")
        };
        for (held, until) in [
            (held(true), "the measurement ends"),
            (
                held(false),
                "there is a place, which they then take by themselves",
            ),
        ] {
            if !held.is_empty() {
                text.push_str(&format!(" Held until {until}: {held}."));
            }
        }
        for (wait, place) in commands {
            let names = named(starts(&wait.command).as_deref(), wait.weight);
            let how = match wait.granted {
                Some(_) => "a place is kept for it".into(),
                None => waits_for(wait, place),
            };
            let chat = self.named(&wait.conversation);
            text.push_str(&format!("\n- {}: {names} {how}", capitalized(&chat)));
        }
        text
    }
}

/// What `wait`, at this `place` in line, waits for and how long it has, for `pc_status`.
pub(super) fn waits_for(wait: &SlotWait, place: usize) -> String {
    let waited = duration(wait.since.elapsed());
    let what = match wait.why {
        COMPUTER => return format!("waits for the measurement to end, for {waited}"),
        FREE => "until more memory is free",
        _ if wait.weight == builds::Weight::Heavy => "for a place",
        _ => "for a slot",
    };
    format!("waits {what} ({place} in line, for {waited})")
}

/// Whether `program`, heavy work that begins now, finds a place: that of its command, or one that nobody waits
/// for before it.
fn may_start(state: &mut State, program: &Program, now: Instant) -> bool {
    if state.quits {
        return true;
    }
    runs_its_command(state, program);
    if kept_by_window(state, program) {
        return false;
    }
    let turn = turn(state, &program.conversation, None, now);
    fits_its_own(state, program, now) || waits(state, turn, now).is_none()
}

/// Has the command `program` is part of go by the process its chat's CLI started for it: its shell or, without
/// one, the first on the way to the program that began since the gate let the command start, for a CLI may run
/// below a launcher of its own. Which command that is the shell's line says (`names::given`), the longest of
/// those in it, since one may be part of another. Where it says of none, as what Claude Code starts PowerShell
/// with, it is, among those no program is known of yet, one that said it starts such a program, else one that
/// does not say what it starts, else, where nothing else could have started it, any, for it starts more than it
/// said, as a script before its tests; and of several the last to start. What a command that is over left
/// running is no other's.
fn runs_its_command(state: &mut State, program: &Program) {
    if command_of(state, program).is_some() {
        return;
    }
    let process = |grant: &Grant| {
        let since = |(_, began): &(u32, u64)| began_at(*began) + 1 >= grant.at_ms;
        let way = program.above.iter().rev().copied().chain([program.id()]);
        match program.shell {
            Some(shell) => Some(shell).filter(since),
            None => way.into_iter().find(since),
        }
    };
    let chat = program.conversation.as_str();
    let grants = state.grants.iter().enumerate();
    let grants = grants.filter(|(_, grant)| grant.conversation == chat && !grant.ended);
    let grants = grants.filter_map(|(at, grant)| Some((at, grant, process(grant)?)));
    let grants: Vec<(usize, &Grant, (u32, u64))> = grants.collect();
    // Light ones as well: a hook of Git's may run tests.
    let others: Vec<&Call> = never_asked(state, chat).collect();

    let line = names::words(program.shell_line.as_deref().unwrap_or_default());
    let own = grants.iter().filter(|(_, grant, _)| !grant.sure);
    let own = own.filter_map(|(at, grant, top)| {
        let words = names::given(&line, &grant.command)?;
        Some((words, *at, *top))
    });
    let other = others.iter();
    let other = other.filter_map(|call| names::given(&line, &call.command));
    let (own, other) = (own.max(), other.max());
    let sure = own.is_some() || other.is_some();
    let found = match own {
        Some((words, at, top)) => (Some(words) >= other).then_some((at, top)),
        None if sure || !program.in_progress => None,
        None => {
            let name = program.label.trim_matches('`');
            let alone = !others.iter().any(|call| may_start_it(call, &line));
            // Nothing says of a script that is not known what else may have started it.
            let heavy = state.ceiling.is_heavy(program);
            let fits = |grant: &Grant| match &grant.names {
                Some(names) if heavy && names.iter().any(|one| one == name) => Some(3),
                None if heavy => Some(2),
                _ => alone.then_some(1),
            };
            let open = grants.iter().filter(|(_, grant, _)| grant.top.is_none());
            let open = open.filter_map(|(at, grant, top)| Some((fits(grant)?, *at, *top)));
            open.max().map(|(_, at, top)| (at, top))
        }
    };
    if let Some((at, top)) = found {
        let grant = &mut state.grants[at];
        (grant.top, grant.sure) = (Some(top), sure);
    }
}

/// Whether `call` may be what runs in a shell whose `line` holds no command that is known: one that could be
/// read would hold it, but for what a CLI hands over another way.
fn may_start_it(call: &Call, line: &[std::borrow::Cow<str>]) -> bool {
    !call.light && (call.silent || line.is_empty())
}

/// What `chat` runs that never asked for a place: scripts whose words say nothing, and what is light.
fn never_asked<'a>(state: &'a State, chat: &'a str) -> impl Iterator<Item = &'a Call> {
    let asked = |id: &str| {
        let mut asked = state
            .grants
            .iter()
            .flat_map(|grant| [&grant.call, &grant.asked]);
        asked.any(|one| one.as_deref() == Some(id))
    };
    let runs = state
        .runs
        .values()
        .filter(move |run| run.conversation == chat);
    let calls = runs.flat_map(|run| &run.calls);
    calls
        .filter(move |(id, _)| !asked(id))
        .map(|(_, call)| call)
}

/// Whether `program` would run in a place its chat has already: that of its command, of the script it is
/// part of, or of its merge train.
fn fits_its_own(state: &State, program: &Program, now: Instant) -> bool {
    let places = |more| Places::of_commands(state, more, now).of(&program.conversation);
    places(Some(program)) <= places(None)
}

/// Puts `program`, suspended as `held`, in line for a place.
fn stands_in_line(state: &mut State, program: Program, held: hold::Held) {
    state.next += 1;
    let chat = program.conversation.clone();
    state.ceiling.held.push(Waiting {
        id: state.next,
        says: its_command(state, &program),
        program,
        held: Some(held),
        why: BUSY,
        told: false,
    });
    state.ceiling.stands(&chat, Instant::now());
}

/// What the agent of `chat` hears, with whatever it does next, of its programs that have waited for a while,
/// once of each: its command seems to hang, and one it stopped and started again would wait anew.
pub(super) fn held_news(state: &mut State, chat: &str) -> Vec<String> {
    let Bounds { most, keep } = state.bounds;
    let mut news = vec![];
    for waits in &mut state.ceiling.held {
        let program = &waits.program;
        if program.conversation != chat || waits.told || program.at.elapsed() < TOLD_AFTER {
            continue;
        }
        waits.told = true;
        let why = match waits.why {
            BUSY => format!("no more than {most} builds, tests and checks of chats run at once"),
            FREE => format!(
                "less than {} of memory would stay free for the user",
                machine::bytes(keep)
            ),
            COMPUTER => "another chat measures this computer".into(),
            _ => "others go before it".into(),
        };
        news.push(format!(
            "What you run ({}) waits for its turn on this computer, held before it did anything: {why}. It goes on by itself, so leave that command running and do not start it again. Meanwhile work on what does not need it.",
            waits.says.as_ref().unwrap_or(&program.label)
        ));
    }
    news
}

/// The command `program` is part of, as its agent calls it, where that is known: the one its shell's line
/// holds, or else the only one that may have started it.
fn its_command(state: &State, program: &Program) -> Option<String> {
    if let Some(grant) = command_of(state, program) {
        return grant.label.clone();
    }
    let chat = program.conversation.as_str();
    let line = names::words(program.shell_line.as_deref().unwrap_or_default());
    let said = unasked(state, chat);
    let said = said.filter_map(|call| Some((names::given(&line, &call.command)?, call)));
    let said = said.max_by_key(|(words, _)| *words).map(|(_, call)| call);
    let mut open = state.grants.iter().filter(|grant| !grant.ended);
    let open = open.any(|grant| grant.conversation == chat && grant.top.is_none());
    let others = unasked(state, chat).filter(|call| !open && may_start_it(call, &line));
    said.or(only(others)).map(|call| call.label.clone())
}

/// What `chat` runs that never asked for a place and may be heavy.
fn unasked<'a>(state: &'a State, chat: &'a str) -> impl Iterator<Item = &'a Call> {
    never_asked(state, chat).filter(|call| !call.light && !call.monitor)
}
/// The one there is, where there are no more.
fn only<T>(mut all: impl Iterator<Item = T>) -> Option<T> {
    let one = all.next()?;
    all.next().is_none().then_some(one)
}

/// Records for the history that a heavy program's wait ended, as a build's does (`slot_wait_ended`).
fn heavy_wait_ended(state: &mut State, waiting: &Waiting, by: &str) {
    let waited = waiting.program.at.elapsed();
    let started = by == "started";
    state.pending.push(json!({
        "kind": "wait",
        "conversationId": waiting.program.conversation,
        "weight": WEIGHT,
        "label": waiting.says.as_ref().unwrap_or(&waiting.program.label),
        "why": waiting.why,
        "askedAt": waiting.program.at_ms,
        "grantedAt": started.then(epoch_ms),
        "endedAt": epoch_ms(),
        "endedBy": by,
        "waitedMs": ms(waited),
    }));
}

#[cfg(test)]
mod days;
#[cfg(test)]
mod tests;
