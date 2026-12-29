//! Noticing that PowerShell does not start on this computer any more, and which chats' commands wait
//! for it (asked for on 2026-12-28; docs/standards/diagnostics.md). That evening
//! Windows' Defender crashed, and from then on every new PowerShell stood still before its first line,
//! for good: a Codex chat runs every command in one, and a Claude chat those of its PowerShell tool, so
//! eight chats waited for an hour and nothing said why. Only a restart of the computer helps, which its
//! user decides (restart.rs); until then the chats it hits say so.
//!
//! Each PowerShell a chat starts is looked at until it got going (`Broker::born`): one that stands still
//! for a while, having started nothing of its own, may just as well sleep, so a PowerShell of the app's
//! own tells, which has nothing to do and ends at once where any starts. It hangs when it used no
//! processor, read nothing and touched no new memory for a while, never for the time it takes: builds
//! slow every start. A chat's waits for the same where it got no further than that one, and none that
//! began after it got going: one that began before the trouble sleeps in its command, which nobody may
//! take for hung, since its user can end what waits. Windows' own PowerShell and the newer one are told
//! apart, each by its program file. While one does not start, the app asks it again now and then, so that
//! all this ends by itself once it does. Turning the computer off and on again may not mend it: fast startup
//! keeps the kernel, in which the crashed Defender waits.
use crate::reservations::{jobs::Birth, Broker};
use crate::App;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How often the chats' new PowerShells are looked at, while there are any.
const LOOK: Duration = Duration::from_secs(2);
/// How long one stands still before the app asks whether PowerShell starts at all.
const STILL: Duration = Duration::from_secs(20);
/// The same while it is known that none does. One that ended sooner had got going.
const STILL_HANGING: Duration = Duration::from_secs(5);
/// How long the app's own stands still before none starts, and how old it is at the least.
const ASKED_STILL: Duration = Duration::from_secs(10);
const ASKED_OLD: Duration = Duration::from_secs(20);
/// How long after one began in a turn that the CLI begins by itself a reply of the app's takes that turn up.
const JOINS: Duration = Duration::from_secs(10);
/// How long after one that hangs the app asks another, since what hangs one may have ended while that
/// one never hears of it.
const AGAIN: Duration = Duration::from_secs(60);
/// A PowerShell that used this much of the processor got going long ago.
const WORKED: u64 = 5_000;

/// A process, by its id and when it began, which tells it from a later one that took its id.
type Process = (u32, u64);
/// A reply a chat runs, and when it took up a turn its CLI had begun by itself, where it did.
type Reply = (String, Option<Instant>);

/// What a process did until it was looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Did {
    cpu_ms: u64,
    /// Reads, writes and other calls to devices.
    io: u64,
    /// The memory it touched for the first time, or again after it was taken from it.
    faults: u64,
}
impl Did {
    /// Whether it did something since `before`, beside what a runtime does while it sleeps.
    fn moved(&self, before: &Self) -> bool {
        self.cpu_ms > before.cpu_ms + 30
            || self.io > before.io + 4
            || self.faults > before.faults + 16
    }

    /// Whether it got no further than `asked`, the app's own that does not start. Windows' own touches
    /// some 15,700 pages until it asks Defender about its command, give or take 300, and 19,200 once it
    /// runs one of its own commands (measured on 2026-12-29).
    fn stands_as(&self, asked: &Self) -> bool {
        self.faults <= asked.faults + asked.faults / 10 + 200
    }
}

/// The processes of this computer, as this module needs them; the tests have others.
trait Computer: Send + Sync {
    /// What a process did until now, or none once it is gone.
    fn did(&self, process: Process) -> Option<Did>;
    /// Those of `processes` that started a program of their own, which one that never got going does
    /// not, or none where the system does not tell now. A console does not count.
    fn started(&self, processes: &[Process]) -> Option<HashSet<Process>>;
    /// Starts the PowerShell of this program file with nothing to do.
    fn ask(&self, program: &str) -> Option<Process>;
    /// Ends a process. Returns whether it is gone.
    fn end(&self, process: Process) -> bool;
}

/// A process that is looked at until it gets going.
struct Young {
    process: Process,
    did: Did,
    /// When it last did something, as far as the looks tell.
    moved: Instant,
}
impl Young {
    fn new(process: Process, now: Instant) -> Self {
        Self {
            process,
            did: Did::default(),
            moved: now,
        }
    }
    /// Looks at it: whether it still runs.
    fn look(&mut self, computer: &dyn Computer, now: Instant) -> bool {
        let Some(did) = computer.did(self.process) else {
            return false;
        };
        if did.moved(&self.did) {
            self.did = did;
            self.moved = now;
        }
        true
    }
    fn still(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.moved)
    }
}

/// A PowerShell a chat started.
struct Theirs {
    chat: String,
    /// The reply that ran it.
    run: Option<String>,
    /// Its program file.
    program: String,
    born: Instant,
    young: Young,
    /// It waited as PowerShell was found not to start.
    waits: bool,
}

/// The app's own.
struct Asked {
    young: Young,
    began: Instant,
    /// It does not start.
    hangs: bool,
}

/// One of the programs called PowerShell.
#[derive(Default)]
struct Program {
    asked: Option<Asked>,
    /// What the app's own had done until it stood still, the last that did not start.
    stood: Did,
    /// It does not start, and since when that is known, on the clock.
    hangs: Option<u64>,
    /// When the latest one began that got going, as Windows counts: each before it had started too.
    went: u64,
}
impl Program {
    fn goes(&mut self, process: Process) {
        self.went = self.went.max(process.1);
    }
}

/// What the looks go by, one after the other.
#[derive(Default)]
struct Looks {
    theirs: Vec<Theirs>,
    programs: HashMap<String, Program>,
}

/// A command that waits for PowerShell, as the last look found it.
#[derive(Clone, Debug)]
struct Wait {
    chat: String,
    run: Option<String>,
    process: Process,
    /// What it had done by then: one that did more since got going after all.
    did: Did,
    /// Its program does not start now. Once it does, the command alone is left behind.
    hangs: bool,
}

/// What came of a wait its user had stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Ended,
    /// It got going, or ended by itself, before that.
    Went,
    Failed,
}

impl Theirs {
    fn wait(&self, hangs: bool) -> Wait {
        Wait {
            chat: self.chat.clone(),
            run: self.run.clone(),
            process: self.young.process,
            did: self.young.did,
            hangs,
        }
    }
}

impl Wait {
    /// Why it stays, as it is at this moment, where it no longer waits, or nobody can tell: a command that
    /// got going since the last look is at work, and nobody meant to end that. What it did is read last.
    fn stays(&self, computer: &dyn Computer) -> Option<End> {
        let started = computer.started(&[self.process]);
        match (computer.did(self.process), started) {
            (None, _) => Some(End::Went),
            (Some(did), _) if did.moved(&self.did) => Some(End::Went),
            (_, None) => Some(End::Failed),
            (_, Some(started)) => (!started.is_empty()).then_some(End::Went),
        }
    }

    /// Ends it, unless it stays: `goes` is called right before it goes.
    fn end(&self, computer: &dyn Computer, goes: impl FnOnce()) -> End {
        if let Some(stays) = self.stays(computer) {
            return stays;
        }
        goes();
        match computer.end(self.process) {
            true => End::Ended,
            false => End::Failed,
        }
    }
}

/// What is known, for whoever asks.
#[derive(Default)]
struct Known {
    /// The PowerShells that began since the last look.
    born: Vec<Theirs>,
    /// The commands that wait for one.
    waits: Vec<Wait>,
    /// The programs that do not start, each since when that is known.
    hangs: BTreeMap<String, u64>,
    /// The chats whose user had the command stopped that waited, each with the reply that ran it: its
    /// agent knows why, and what it starts in one all the same is ended.
    told: HashMap<String, String>,
    /// What a user had stopped since the last look, which one under way may still name.
    ended: HashSet<Process>,
}

/// What an interface shows of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    /// PowerShell does not start now. The commands that wait for it may wait on once it does.
    pub hangs: bool,
    /// When that was found, which tells each time from the ones before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// The replying chats a command of which waits for it, each since when.
    pub chats: BTreeMap<String, u64>,
    /// Those of them whose command was left behind: the PowerShell it runs starts again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<String>,
}

/// What a look found.
#[derive(Debug, Default, PartialEq)]
struct Found {
    /// PowerShell starts again, which these chats' agents may know.
    again: Vec<String>,
    /// Something is left to look at.
    on: bool,
}

/// The PowerShells the chats of this computer start (`Broker::born`).
#[derive(Default)]
pub struct Shells {
    /// Nothing waits for Windows while this is held: a computer in this trouble answers slowly, and the
    /// gate, the heartbeat and a restart ask here.
    known: Mutex<Known>,
    looks: Mutex<Looks>,
    born: tokio::sync::Notify,
}

/// Whether a program is PowerShell, Windows' own or the newer one.
pub fn is_powershell(name: &str) -> bool {
    ["powershell.exe", NEWER]
        .iter()
        .any(|shell| name.eq_ignore_ascii_case(shell))
}

/// The newer one's program file.
const NEWER: &str = "pwsh.exe";

/// Whether `program` is the newer one.
fn is_newer(program: &str) -> bool {
    let name = program.rsplit(['\\', '/']).next().unwrap_or_default();
    name.eq_ignore_ascii_case(NEWER)
}

fn locked<T>(own: &Mutex<T>) -> MutexGuard<'_, T> {
    own.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shells {
    /// A process began in a chat's job, whose reply `run_of` tells. What a program that a command left
    /// running starts, as a server does, is none of a reply's.
    pub fn born(&self, birth: &Birth, run_of: impl Fn(&str) -> Option<String>) {
        let is_its = birth.in_progress && !crate::reservations::is_job(&birth.conversation);
        if !is_its || !is_powershell(&birth.name) {
            return;
        }
        let process = (birth.pid, birth.began);
        // One that is gone already ended by itself.
        if let Some(program) = platform::program(process) {
            let chat = birth.conversation.as_str();
            self.begins(Theirs {
                chat: chat.into(),
                run: run_of(chat),
                program,
                born: Instant::now(),
                young: Young::new(process, Instant::now()),
                waits: false,
            });
        }
    }

    fn begins(&self, own: Theirs) {
        locked(&self.known).born.push(own);
        self.born.notify_one();
    }

    /// Whether PowerShell does not start now.
    pub fn hangs(&self) -> bool {
        !locked(&self.known).hangs.is_empty()
    }

    /// Whether the one that runs the commands of Claude's PowerShell tool does not start: the newer one
    /// where it is installed, and else Windows' own.
    fn hangs_for_the_tool(&self) -> bool {
        let hangs: Vec<String> = locked(&self.known).hangs.keys().cloned().collect();
        if hangs.is_empty() {
            return false;
        }
        // It looks into folders, one of which may lie on a computer that does not answer.
        match platform::has_newer() {
            true => hangs.iter().any(|program| is_newer(program)),
            false => hangs
                .iter()
                .any(|program| platform::is_windows_own(program)),
        }
    }

    /// When it was found that PowerShell does not start, while it does not.
    fn since(&self) -> Option<u64> {
        locked(&self.known).hangs.values().min().copied()
    }

    /// The commands that wait for PowerShell.
    fn waits(&self) -> Vec<Wait> {
        locked(&self.known).waits.clone()
    }

    /// Ends these commands of a chat, whose user had them stopped, and `tells` its agent why right before the
    /// first of them goes, which its CLI hands on as a call that failed, and never of one that stays. From
    /// then on what the reply `run` starts in a PowerShell that does not start is ended too.
    fn stop(
        &self,
        chat: &str,
        run: Option<String>,
        waits: &[Wait],
        computer: &dyn Computer,
        tells: impl FnOnce(),
    ) -> End {
        let mut tells = Some(tells);
        let ends = waits.iter().map(|own| {
            own.end(computer, || {
                if let Some(tells) = tells.take() {
                    tells();
                }
            })
        });
        let ends: Vec<End> = ends.collect();
        let over = waits.iter().zip(&ends);
        let over: HashSet<Process> = over
            .filter(|(_, end)| **end != End::Failed)
            .map(|(own, _)| own.process)
            .collect();
        let mut known = locked(&self.known);
        known.waits.retain(|own| !over.contains(&own.process));
        known.ended.extend(over);
        if ends.contains(&End::Ended) {
            if let Some(run) = run.filter(|_| !known.hangs.is_empty()) {
                known.told.insert(chat.into(), run);
            }
            return End::Ended;
        }
        match ends.contains(&End::Failed) {
            true => End::Failed,
            false => End::Went,
        }
    }

    /// Looks once at the PowerShells that have yet to get going. `run_of` tells the reply a chat runs now.
    fn look(
        &self,
        computer: &dyn Computer,
        now: Instant,
        run_of: &dyn Fn(&str) -> Option<Reply>,
    ) -> Found {
        let mut looks = locked(&self.looks);
        let Looks { theirs, programs } = &mut *looks;
        let known_told = {
            let mut known = locked(&self.known);
            theirs.append(&mut known.born);
            known.told.clone()
        };
        // In a later reply it says so again, and its user decides anew.
        let mut told = known_told.clone();
        told.retain(|chat, run| run_of(chat).is_some_and(|(own, _)| own == *run));
        for own in theirs.iter_mut() {
            programs.entry(own.program.clone()).or_default();
            // One of a turn the CLI began by itself, which the app made a reply of a moment later. Any other
            // reply found it there.
            if own.run.is_none() {
                let joins = |at: Instant| at <= own.born + JOINS;
                let run = run_of(&own.chat).filter(|(_, took_up)| took_up.is_some_and(joins));
                own.run = run.map(|(run, _)| run);
            }
        }
        theirs.retain_mut(|own| {
            let program = programs
                .get_mut(&own.program)
                .expect("each has its program");
            let runs = own.young.look(computer, now);
            if own.waits {
                // One that waited and did something since got going after all.
                own.waits = own.young.moved != now;
                return runs;
            }
            let went = match runs {
                true => own.young.did.cpu_ms >= WORKED,
                false => own.young.still(now) < STILL_HANGING,
            };
            if went {
                program.goes(own.young.process);
            }
            runs && !went
        });
        let mut was_hanging = false;
        for program in programs.values_mut() {
            was_hanging |= program.hangs.is_some();
            let Some(asked) = &mut program.asked else {
                continue;
            };
            if !asked.young.look(computer, now) {
                let began = asked.young.process;
                program.goes(began);
                program.asked = None;
                program.hangs = None;
            } else if asked.young.still(now) >= ASKED_STILL
                && now.saturating_duration_since(asked.began) >= ASKED_OLD
            {
                asked.hangs = true;
                program.stood = asked.young.did;
                program.hangs.get_or_insert_with(crate::diagnostics::now_ms);
            }
        }
        // One that began before another got going is in its command, and one that runs a program too.
        theirs.retain(|own| own.waits || own.young.process.1 > programs[&own.program].went);
        let is_idle = |own: &Theirs, programs: &HashMap<String, Program>| {
            let still = match programs[&own.program].hangs {
                Some(_) => STILL_HANGING,
                None => STILL,
            };
            !own.waits && own.young.still(now) >= still
        };
        let idle: Vec<Process> = theirs
            .iter()
            .filter(|own| is_idle(own, programs))
            .map(|own| own.young.process)
            .collect();
        // Where the system does not tell what they started, this look judges none of them.
        let busy = match idle.is_empty() {
            true => Some(HashSet::new()),
            false => computer.started(&idle),
        };
        let tells = busy.is_some();
        let busy = busy.unwrap_or_default();
        theirs.retain(|own| {
            let busy = busy.contains(&own.young.process);
            if busy {
                let program = programs.get_mut(&own.program);
                program
                    .expect("each has its program")
                    .goes(own.young.process);
            }
            !busy
        });
        theirs.retain_mut(|own| {
            if !tells || !is_idle(own, programs) {
                return true;
            }
            let program = programs
                .get_mut(&own.program)
                .expect("each has its program");
            if program.hangs.is_none() {
                return true;
            }
            if !own.young.did.stands_as(&program.stood) {
                program.goes(own.young.process);
                return false;
            }
            // Its user had the last one of this reply stopped already. It is looked at once more, since
            // ending the one before it may have taken seconds. One that cannot be ended waits as any does,
            // which its chat shows.
            let run = own.run.as_ref();
            let is_told = run.is_some_and(|run| told.get(&own.chat) == Some(run));
            let end = is_told.then(|| own.wait(true).end(computer, || {}));
            if end == Some(End::Went) {
                program.goes(own.young.process);
            }
            own.waits = end.is_none_or(|end| end == End::Failed);
            own.waits
        });
        for (path, program) in programs.iter_mut() {
            let due = match &program.asked {
                Some(asked) => asked.hangs && now.saturating_duration_since(asked.began) >= AGAIN,
                None => {
                    let mut own = theirs.iter().filter(|own| own.program == *path);
                    program.hangs.is_some() || own.any(|own| own.young.still(now) >= STILL)
                }
            };
            if !due {
                continue;
            }
            if let Some(before) = &mut program.asked {
                // One that cannot even be ended tells by itself once it goes on, and none joins it.
                if !computer.end(before.young.process) {
                    before.began = now;
                    continue;
                }
            }
            // One that cannot be asked now is asked with the next look.
            program.asked = computer.ask(path).map(|process| Asked {
                young: Young::new(process, now),
                began: now,
                hangs: false,
            });
        }
        let hangs: BTreeMap<String, u64> = programs
            .iter()
            .filter_map(|(path, program)| Some((path.clone(), program.hangs?)))
            .collect();
        let on = !theirs.is_empty()
            || programs.values().any(|own| own.asked.is_some())
            || !hangs.is_empty();
        let mut known = locked(&self.known);
        let ended = std::mem::take(&mut known.ended);
        let waits = theirs.iter().filter(|own| own.waits);
        let waits = waits.filter(|own| !ended.contains(&own.young.process));
        known.waits = waits
            .map(|own| own.wait(hangs.contains_key(&own.program)))
            .collect();
        // One that was told meanwhile stays.
        known
            .told
            .retain(|chat, run| told.contains_key(chat) || known_told.get(chat) != Some(run));
        let mut again = vec![];
        if was_hanging && hangs.is_empty() {
            known.told.clear();
            again = told.into_keys().collect();
            again.sort();
        }
        known.hangs = hangs;
        Found { again, on }
    }
}

// ---- For the app's life ------------------------------------------------------------------------------

fn broker(app: &App) -> Option<Arc<Broker>> {
    let broker = app.try_state::<Arc<Broker>>()?;
    Some(broker.inner().clone())
}

/// The commands that wait of the replies that run now, or whose work one of these took over: what an
/// earlier one of the chat left behind is none of theirs.
fn waits(broker: &Broker) -> Vec<Wait> {
    let mut waits = broker.shells.waits();
    waits.retain(|own| {
        let run = own.run.as_deref();
        run.is_some_and(|run| broker.is_of_reply(&own.chat, run))
    });
    waits
}

/// Whether PowerShell does not start, and the replying chats that wait for it.
pub fn shown(app: &App) -> Shown {
    let Some(broker) = broker(app) else {
        return Shown::default();
    };
    let mut chats: BTreeMap<String, u64> = BTreeMap::new();
    let mut hang = HashSet::new();
    for own in waits(&broker) {
        let since = crate::reservations::began_at(own.process.1);
        let earliest = chats.entry(own.chat.clone()).or_insert(since);
        *earliest = since.min(*earliest);
        if own.hangs {
            hang.insert(own.chat);
        }
    }
    let left = chats.keys().filter(|chat| !hang.contains(*chat));
    Shown {
        hangs: broker.shells.hangs(),
        since: broker.shells.since(),
        left: left.cloned().collect(),
        chats,
    }
}

/// The replying chats whose agents wait for such commands and do nothing else (`Broker::waits_only_for`):
/// they hear of nothing until these end. One that works beside a command it left in the background, or
/// whose sub-agents do, hears as any does.
pub fn held_up(app: &App) -> HashSet<String> {
    let Some(broker) = broker(app) else {
        return HashSet::new();
    };
    let mut began: HashMap<String, Vec<u64>> = HashMap::new();
    for own in waits(&broker) {
        let at = crate::reservations::began_at(own.process.1);
        began.entry(own.chat).or_default().push(at);
    }
    began.retain(|chat, began| broker.waits_only_for(chat, began));
    began.into_keys().collect()
}

/// Looks at the PowerShells chats start, for the app's life, and tells every interface what changed
/// (`computer::tell`).
pub fn keep_watching(app: &App) {
    if cfg!(not(windows)) {
        return;
    }
    let app = app.clone();
    crate::runtime::spawn(async move {
        let mut before = Shown::default();
        loop {
            let Some(broker) = broker(&app) else {
                return;
            };
            broker.shells.born.notified().await;
            let mut on = true;
            while on {
                tokio::time::sleep(LOOK).await;
                // What a measurement holds stands still for it, and nothing may disturb it.
                if broker.measures() {
                    continue;
                }
                let handle = broker.clone();
                let looked = crate::panics::spawn_blocking(move || {
                    let run_of = |chat: &str| handle.reply_of(chat);
                    handle.shells.look(&platform::Real, Instant::now(), &run_of)
                });
                let Ok(found) = looked.await else {
                    break;
                };
                for chat in &found.again {
                    broker.notify(chat, STARTS_AGAIN, None);
                }
                on = found.on;
                let now = shown(&app);
                if now != before {
                    before = now;
                    crate::computer::tell(&app);
                }
            }
        }
    });
}

const STARTS_AGAIN: &str =
    "PowerShell starts again on this computer, so your commands in it run again.";
/// What an agent hears whose command waited for PowerShell, once its user had it stopped.
const STOPPED: &str = "Your user had the command stopped that waited for PowerShell: on this computer no PowerShell starts now. Each new one hangs as it begins, and only a restart of the computer helps, which your user decides. Go on with what needs no PowerShell, such as Git Bash where you have it, and end what waits for one. If nothing is left to do without it, end your reply and say what is.";
/// The same once PowerShell starts again, while the command it left behind waited on.
const STOPPED_LATE: &str = "Your user had the command stopped that waited for PowerShell. That did not start on this computer for a while and does again, so run the command again if you still need it.";

/// Stops what a chat runs that waits for PowerShell, as its user asks, and tells its agent why.
pub async fn stop(app: &App, chat: &str) -> Result<(), String> {
    stop_on(app, chat, platform::Real).await
}

const NO_LONGER: &str = "This command no longer waits for PowerShell.";

async fn stop_on(app: &App, chat: &str, computer: impl Computer + 'static) -> Result<(), String> {
    let broker = broker(app).ok_or("This computer's commands are not followed.")?;
    let mut waits = waits(&broker);
    waits.retain(|own| own.chat == chat);
    let run = broker.run_of(chat);
    if waits.is_empty() {
        return Err(NO_LONGER.into());
    }
    let words = match waits.iter().any(|own| own.hangs) {
        true => STOPPED,
        false => STOPPED_LATE,
    };
    let (handle, own) = (broker.clone(), chat.to_owned());
    let end = crate::panics::spawn_blocking(move || {
        let mut told = None;
        let tells = || told = handle.notify(&own, words, None);
        let end = handle.shells.stop(&own, run, &waits, &computer, tells);
        if let Some(told) = told.filter(|_| end == End::Failed) {
            handle.take_back(&own, told);
        }
        end
    });
    let end = end.await.unwrap_or(End::Failed);
    crate::computer::tell(app);
    match end {
        End::Ended => Ok(()),
        End::Went => Err(NO_LONGER.into()),
        End::Failed => Err("The command could not be stopped.".into()),
    }
}

/// Why a command of a chat's agent is not run: it would wait for PowerShell for good. `tool` is the
/// CLI's name of the tool that runs it. A Codex chat's hook runs in PowerShell itself, so that one is
/// told once its first command hung.
pub fn refuses(broker: &Broker, tool: &str) -> Option<&'static str> {
    (tool == "PowerShell" && broker.shells.hangs_for_the_tool()).then_some(
        "This command was not run: no PowerShell starts on this computer now. Each new one hangs as it begins, and only a restart of the computer helps, which your user decides. Do it with Bash where you can, and go on with what needs no PowerShell; do not try again before you are told that it starts.",
    )
}

/// Has a command of `chat` wait for a PowerShell that was found at `since` not to start.
#[cfg(test)]
pub(crate) fn hangs_in(broker: &Broker, chat: &str, since: u64) {
    let run = broker.run_of(chat);
    let mut known = locked(&broker.shells.known);
    known.hangs.insert("powershell.exe".into(), since);
    known.waits.push(Wait {
        chat: chat.into(),
        run,
        process: (1, 1),
        did: STANDS,
        hangs: true,
    });
}

/// The same of one that began at this moment.
#[cfg(test)]
pub(crate) fn hangs_from_now(broker: &Broker, chat: &str) {
    hangs_in(broker, chat, 1);
    let began = (crate::diagnostics::now_ms() + 11_644_473_600_000) * 10_000;
    let mut known = locked(&broker.shells.known);
    known.waits.last_mut().unwrap().process = (2, began);
}

/// What one had done that stands still.
#[cfg(test)]
const STANDS: Did = Did {
    cpu_ms: 280,
    io: 90,
    faults: 15_800,
};

#[cfg(windows)]
mod platform {
    use super::{Computer, Did, Process};
    use std::{collections::HashSet, os::windows::process::CommandExt, process::Stdio};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_OBJECT_0},
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{
                GetProcessIoCounters, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
                WaitForSingleObject, IO_COUNTERS, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            },
        },
    };

    pub struct Real;

    struct Opened(HANDLE);
    impl Drop for Opened {
        fn drop(&mut self) {
            // SAFETY: the handle is this value's own, closed once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    fn time(value: &FILETIME) -> u64 {
        (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
    }

    /// When a process began and the processor time it used, in milliseconds.
    fn times(process: HANDLE) -> Option<(u64, u64)> {
        let mut all = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut all;
        // SAFETY: each pointer is to a structure of this function's own.
        let read = unsafe { GetProcessTimes(process, created, exited, kernel, user) };
        (read != 0).then(|| (time(created), (time(kernel) + time(user)) / 10_000))
    }

    /// The process, while it runs and is the one meant.
    fn open((pid, began): Process) -> Option<Opened> {
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        // SAFETY: it only opens; the handle is closed with `Opened`.
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let process = Opened(handle);
        // SAFETY: the handle is open and may be waited for.
        let over = unsafe { WaitForSingleObject(process.0, 0) } == WAIT_OBJECT_0;
        (!over && times(process.0)?.0 == began).then_some(process)
    }

    impl Computer for Real {
        fn did(&self, process: Process) -> Option<Did> {
            let process = open(process)?;
            let mut io = IO_COUNTERS::default();
            let mut memory = PROCESS_MEMORY_COUNTERS {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                ..Default::default()
            };
            // SAFETY: each pointer is to a structure of this function's own, of the size given.
            let read = unsafe {
                GetProcessIoCounters(process.0, &mut io) != 0
                    && K32GetProcessMemoryInfo(process.0, &mut memory, memory.cb) != 0
            };
            if !read {
                // Nobody may take one for hung that cannot be read, so it counts as at work.
                return Some(Did {
                    cpu_ms: super::WORKED,
                    ..Did::default()
                });
            }
            Some(Did {
                cpu_ms: times(process.0)?.1,
                io: io.ReadOperationCount + io.WriteOperationCount + io.OtherOperationCount,
                faults: u64::from(memory.PageFaultCount),
            })
        }

        fn started(&self, processes: &[Process]) -> Option<HashSet<Process>> {
            let reading = crate::reservations::machine::read()?;
            let consoles = ["conhost.exe", "openconsole.exe"];
            let children = reading.processes.iter().filter(|child| {
                !consoles
                    .iter()
                    .any(|name| child.name.eq_ignore_ascii_case(name))
            });
            let started = children.filter_map(|child| {
                let mut parents = processes.iter();
                parents.find(|(pid, began)| *pid == child.parent && *began <= child.began)
            });
            Some(started.copied().collect())
        }

        fn ask(&self, program: &str) -> Option<Process> {
            super::spawned(
                std::process::Command::new(program)
                    .args([
                        "-NoLogo",
                        "-NoProfile",
                        "-NonInteractive",
                        "-Command",
                        "exit",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    // CREATE_NO_WINDOW
                    .creation_flags(0x0800_0000),
            )
        }

        fn end(&self, process: Process) -> bool {
            crate::reservations::programs::end(&[process]) && self.did(process).is_none()
        }
    }

    /// The program file a process runs, or none once it is gone.
    pub fn program(process: Process) -> Option<String> {
        let process = open(process)?;
        let mut buffer = vec![0u16; 32 * 1024];
        let mut length = buffer.len() as u32;
        // SAFETY: Windows writes at most `length` characters into the buffer.
        let read = unsafe {
            QueryFullProcessImageNameW(
                process.0,
                PROCESS_NAME_WIN32,
                buffer.as_mut_ptr(),
                &mut length,
            )
        };
        (read != 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
    }

    /// Whether the newer PowerShell is installed, where a CLI looks for it.
    pub fn has_newer() -> bool {
        let folders = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&folders).any(|folder| folder.join(super::NEWER).is_file())
    }

    /// Whether `program` lies in Windows' own folder.
    pub fn is_windows_own(program: &str) -> bool {
        let folder = crate::console::window::system_directory();
        let windows = folder.as_deref().and_then(std::path::Path::parent);
        windows.is_some_and(|windows| {
            let windows = windows.to_string_lossy().to_lowercase();
            program.to_lowercase().starts_with(&windows)
        })
    }

    /// When a process this app started began.
    pub fn began(child: &std::process::Child) -> Option<u64> {
        use std::os::windows::io::AsRawHandle;
        times(child.as_raw_handle()).map(|(began, _)| began)
    }
}

/// Starts a process that ends by itself, or as `Computer::end` ends it.
#[cfg(windows)]
fn spawned(command: &mut std::process::Command) -> Option<Process> {
    let child = command.spawn().ok()?;
    let began = platform::began(&child)?;
    Some((child.id(), began))
}

#[cfg(not(windows))]
mod platform {
    use super::{Computer, Did, Process};
    use std::collections::HashSet;

    pub struct Real;
    impl Computer for Real {
        fn did(&self, _: Process) -> Option<Did> {
            None
        }
        fn started(&self, _: &[Process]) -> Option<HashSet<Process>> {
            None
        }
        fn ask(&self, _: &str) -> Option<Process> {
            None
        }
        fn end(&self, _: Process) -> bool {
            false
        }
    }
    pub fn program(_: Process) -> Option<String> {
        None
    }
    pub fn has_newer() -> bool {
        false
    }
    pub fn is_windows_own(_: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests;
