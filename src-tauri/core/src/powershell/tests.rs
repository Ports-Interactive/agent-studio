//! PowerShells that stand still, on a computer of the tests' own.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

const OWN: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
const NEW: &str = r"C:\Program Files\PowerShell\7\pwsh.exe";

/// How a process of the tests' computer lives.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Life {
    /// It never got going, and never does anything again.
    Stands,
    /// It sleeps in its command.
    Sleeps,
    /// It works on.
    Works,
    /// It waits for a program it started.
    Waits,
}

#[derive(Default)]
struct Fake {
    lives: Mutex<HashMap<Process, (Life, u64)>>,
    /// The programs that do not start: the app's own of any other ends at once.
    stuck: Mutex<HashSet<String>>,
    /// Nothing can be started at all.
    refuses: AtomicBool,
    /// What it is told to end lives on.
    survives: AtomicBool,
    /// It does not tell what a process started.
    silent: AtomicBool,
    /// What gets going as another is ended, which can take seconds.
    meanwhile: Mutex<Option<Process>>,
    asked: Mutex<Vec<Process>>,
    ended: Mutex<Vec<Process>>,
}

impl Fake {
    fn begins(&self, process: Process, life: Life) {
        self.lives.lock().unwrap().insert(process, (life, 0));
    }
    fn goes(&self, process: Process) {
        self.lives.lock().unwrap().remove(&process);
    }
    fn stuck(&self, programs: &[&str]) {
        *self.stuck.lock().unwrap() = programs.iter().map(|own| own.to_string()).collect();
    }
    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
    fn ended(&self) -> Vec<Process> {
        std::mem::take(&mut self.ended.lock().unwrap())
    }
}

impl Computer for Fake {
    fn did(&self, process: Process) -> Option<Did> {
        let mut lives = self.lives.lock().unwrap();
        let (life, looks) = lives.get_mut(&process)?;
        *looks += 1;
        // As measured on 2026-12-29: one that stands, and one that got to its command.
        let faults = match life {
            Life::Stands => 15_400 + u64::from(process.0) % 440,
            _ => 19_200,
        };
        let cpu_ms = match life {
            Life::Works => 280 + *looks * 40,
            _ => 280,
        };
        Some(Did {
            cpu_ms,
            io: 90,
            faults,
        })
    }
    fn started(&self, processes: &[Process]) -> Option<HashSet<Process>> {
        if self.silent.load(Ordering::SeqCst) {
            return None;
        }
        let lives = self.lives.lock().unwrap();
        let waits = processes.iter().filter(|process| {
            lives
                .get(process)
                .is_some_and(|(life, _)| *life == Life::Waits)
        });
        Some(waits.copied().collect())
    }
    fn ask(&self, program: &str) -> Option<Process> {
        if self.refuses.load(Ordering::SeqCst) {
            return None;
        }
        let mut asked = self.asked.lock().unwrap();
        let process = (1_000 + asked.len() as u32, 1_000 + asked.len() as u64);
        asked.push(process);
        if self.stuck.lock().unwrap().contains(program) {
            self.begins(process, Life::Stands);
        }
        Some(process)
    }
    fn end(&self, process: Process) -> bool {
        if self.survives.load(Ordering::SeqCst) {
            return false;
        }
        self.goes(process);
        self.ended.lock().unwrap().push(process);
        if let Some(other) = self.meanwhile.lock().unwrap().take() {
            self.begins(other, Life::Works);
        }
        true
    }
}

/// The chats' PowerShells and the time as a test has it pass.
struct Scene {
    shells: Shells,
    computer: Fake,
    began: Instant,
    /// When the reply that every chat runs took up a turn its CLI had begun, by the time as it passes here.
    took_up: Option<Duration>,
    now: Duration,
    again: Vec<String>,
    on: bool,
    /// The reply every chat runs, but while none does.
    run: &'static str,
    idle: bool,
}

impl Scene {
    /// Where PowerShell does not start.
    fn new() -> Self {
        let computer = Fake::default();
        computer.stuck(&[OWN, NEW]);
        Self {
            shells: Shells::default(),
            computer,
            began: Instant::now(),
            took_up: None,
            now: Duration::ZERO,
            again: vec![],
            on: true,
            run: "run",
            idle: false,
        }
    }
    /// A chat starts one of Windows' own.
    fn born(&self, pid: u32, chat: &str, life: Life) -> Process {
        self.starts(pid, chat, OWN, life)
    }
    fn starts(&self, pid: u32, chat: &str, program: &str, life: Life) -> Process {
        let process = (pid, u64::from(pid));
        self.computer.begins(process, life);
        self.shells.begins(Theirs {
            chat: chat.into(),
            run: Some(self.run.into()),
            program: program.into(),
            born: self.began + self.now,
            young: Young::new(process, self.began + self.now),
            waits: false,
        });
        process
    }
    fn passes(&mut self, seconds: u64) {
        for _ in 0..seconds / 2 {
            self.now += LOOK;
            let took_up = self.took_up.map(|at| self.began + at);
            let run = (!self.idle).then(|| (self.run.to_owned(), took_up));
            let run_of = |_: &str| run.clone();
            let now = self.began + self.now;
            let found = self.shells.look(&self.computer, now, &run_of);
            self.again.extend(found.again);
            self.on = found.on;
        }
    }
    /// The chats a command of which waits.
    fn waiting(&self) -> Vec<String> {
        let waits = self.shells.waits();
        let chats: std::collections::BTreeSet<String> =
            waits.into_iter().map(|own| own.chat).collect();
        chats.into_iter().collect()
    }
    fn waits_of(&self, chat: &str) -> Vec<Wait> {
        let mut waits = self.shells.waits();
        waits.retain(|own| own.chat == chat);
        waits
    }
    /// The commands of a chat that wait.
    fn commands(&self, chat: &str) -> Vec<Process> {
        let waits = self.waits_of(chat).into_iter();
        waits.map(|own| own.process).collect()
    }
    /// The user has the commands of a chat stopped that wait. Returns those that are gone with it.
    fn stops(&self, chat: &str) -> Vec<Process> {
        self.computer.ended();
        let run = Some(self.run.to_owned());
        let waits = self.waits_of(chat);
        let mut told = false;
        let tells = || told = true;
        let end = self.shells.stop(chat, run, &waits, &self.computer, tells);
        let ended = self.computer.ended();
        assert_eq!(end == End::Ended, !ended.is_empty());
        // Its agent hears so where one was to go with it, and of nothing else.
        assert_eq!(told, end != End::Went);
        ended
    }
}

#[test]
fn one_that_never_begins_is_told_by_another_that_does_not_either() {
    let mut scene = Scene::new();
    scene.born(1, "a", Life::Stands);
    // A command that takes its time is none.
    scene.born(2, "b", Life::Works);
    scene.passes(18);
    assert_eq!(scene.computer.asked(), 0);
    scene.passes(4);
    assert_eq!(scene.computer.asked(), 1);
    // The app's own may be slow as well.
    scene.passes(16);
    assert!(!scene.shells.hangs() && scene.waiting().is_empty());
    assert_eq!(scene.shells.since(), None);
    scene.passes(6);
    assert!(scene.shells.hangs());
    assert_eq!(scene.waiting(), ["a"]);
    // It is named by when that was found, for as long as it lasts.
    let since = scene.shells.since();
    assert!(since.is_some());
    // The next of another chat is told of sooner, and nothing is asked for it.
    scene.born(3, "c", Life::Stands);
    scene.passes(8);
    assert_eq!(scene.waiting(), ["a", "c"]);
    assert_eq!(scene.shells.since(), since);
    assert_eq!(scene.computer.asked(), 1);
    assert!(scene.computer.ended().is_empty());
}

#[test]
fn one_that_sleeps_or_runs_a_program_waits_for_nothing() {
    let mut scene = Scene::new();
    scene.computer.stuck(&[]);
    scene.born(1, "a", Life::Sleeps);
    scene.born(2, "a", Life::Waits);
    scene.passes(24);
    // The app's own ended at once, so the first only sleeps, and nobody looks at the second.
    assert_eq!(scene.computer.asked(), 1);
    assert!(!scene.on && !scene.shells.hangs() && scene.waiting().is_empty());
    // Nor is it asked about again.
    scene.passes(120);
    assert_eq!(scene.computer.asked(), 1);
    // One that runs a program is never asked about at all.
    let mut scene = Scene::new();
    scene.born(1, "a", Life::Waits);
    scene.passes(120);
    assert_eq!(scene.computer.asked(), 0);
    assert!(!scene.on);
}

#[test]
fn a_command_that_sleeps_as_the_trouble_begins_is_never_taken_for_one_that_waits() {
    let mut scene = Scene::new();
    // It got to its command before anything was wrong, and starts no program.
    let sleeps = scene.born(1, "a", Life::Sleeps);
    // One that would read as standing still, but began before another that got going.
    let quiet = scene.born(2, "a", Life::Stands);
    let went = scene.born(3, "a", Life::Works);
    scene.passes(2);
    scene.computer.goes(went);
    scene.passes(2);
    let hangs = scene.born(4, "a", Life::Stands);
    scene.passes(60);
    assert!(scene.shells.hangs());
    assert_eq!(scene.commands("a"), [hangs]);
    // Its user stops the one that waits, and nothing else goes, however long they sleep.
    assert_eq!(scene.stops("a"), [hangs]);
    scene.passes(120);
    let lives = scene.computer.lives.lock().unwrap();
    assert!(lives.contains_key(&sleeps) && lives.contains_key(&quiet));
}

#[test]
fn windows_own_and_the_newer_one_are_told_apart() {
    let mut scene = Scene::new();
    scene.computer.stuck(&[OWN]);
    scene.starts(1, "a", OWN, Life::Stands);
    scene.starts(2, "b", NEW, Life::Sleeps);
    // It stands still as well, for a reason of its own: its program starts.
    scene.starts(3, "c", NEW, Life::Stands);
    scene.passes(60);
    assert_eq!(scene.waiting(), ["a"]);
    // Each was asked, one of them again and again.
    assert!(scene.computer.asked() >= 2);
    // The newer one starting is no sign that Windows' own does.
    scene.passes(120);
    assert!(scene.shells.hangs());
    assert_eq!(scene.waiting(), ["a"]);
    scene.computer.stuck(&[]);
    scene.passes(62);
    assert!(!scene.shells.hangs());
}

#[test]
fn it_ends_once_one_starts_again() {
    let mut scene = Scene::new();
    let left = scene.born(1, "a", Life::Stands);
    scene.born(2, "b", Life::Stands);
    scene.passes(46);
    assert!(scene.shells.hangs());
    assert_eq!(scene.stops("b").len(), 1);
    // Another is asked now and then, in place of the one before it.
    scene.passes(60);
    assert_eq!(scene.computer.asked(), 2);
    assert_eq!(scene.computer.ended(), [(1_000, 1_000)]);
    assert!(scene.shells.hangs());
    scene.computer.stuck(&[]);
    scene.passes(62);
    assert!(!scene.shells.hangs() && scene.shells.since().is_none());
    // The chat whose command was stopped may use it again, and the one left behind waits on.
    assert_eq!(scene.again, ["b"]);
    assert_eq!(scene.waiting(), ["a"]);
    assert!(scene.on);
    scene.computer.goes(left);
    scene.passes(2);
    assert!(scene.waiting().is_empty() && !scene.on);
}

#[test]
fn it_is_asked_again_where_nothing_could_be_started() {
    let mut scene = Scene::new();
    scene.born(1, "a", Life::Stands);
    scene.passes(46);
    assert_eq!(scene.stops("a").len(), 1);
    // No command is left that waits, and the next one that is asked cannot even begin.
    scene.computer.refuses.store(true, Ordering::SeqCst);
    scene.passes(200);
    assert!(scene.shells.hangs() && scene.on);
    scene.computer.stuck(&[]);
    scene.computer.refuses.store(false, Ordering::SeqCst);
    scene.passes(4);
    assert!(!scene.shells.hangs());
    assert_eq!(scene.again, ["a"]);
}

#[test]
fn one_that_goes_on_after_all_waits_no_more() {
    let mut scene = Scene::new();
    let slow = scene.born(1, "a", Life::Stands);
    scene.passes(46);
    assert_eq!(scene.waiting(), ["a"]);
    scene.computer.begins(slow, Life::Works);
    scene.passes(4);
    assert!(scene.waiting().is_empty());
}

#[test]
fn one_that_got_going_since_the_last_look_is_never_ended() {
    for life in [Life::Sleeps, Life::Works, Life::Waits] {
        let mut scene = Scene::new();
        let slow = scene.born(1, "a", Life::Stands);
        scene.passes(46);
        let waits = scene.waits_of("a");
        assert_eq!(waits.len(), 1);
        // It runs its command by now, and its chat still shows the card: Stop comes too late.
        scene.computer.begins(slow, life);
        let run = Some("run".to_owned());
        let nobody = || panic!("its agent was told of a stop");
        let end = scene.shells.stop("a", run, &waits, &scene.computer, nobody);
        assert_eq!(end, End::Went, "{life:?}");
        assert!(scene.computer.ended().is_empty());
        assert!(scene.computer.did(slow).is_some());
        assert!(scene.waiting().is_empty());
        // Nothing was stopped, so nobody was told why, and nothing else goes for it.
        assert!(locked(&scene.shells.known).told.is_empty());
        scene.passes(4);
        assert!(scene.waiting().is_empty());
        // The same of one that ended by itself.
        scene.computer.goes(slow);
        let end = scene
            .shells
            .stop("a", None, &waits, &scene.computer, nobody);
        assert_eq!(end, End::Went);
    }
}

#[test]
fn none_is_judged_or_ended_while_the_system_does_not_tell_what_it_started() {
    let mut scene = Scene::new();
    let waits = scene.born(1, "a", Life::Stands);
    let silent = |scene: &Scene, is| scene.computer.silent.store(is, Ordering::SeqCst);
    silent(&scene, true);
    scene.passes(60);
    assert!(scene.shells.hangs() && scene.waiting().is_empty());
    silent(&scene, false);
    scene.passes(2);
    assert_eq!(scene.waiting(), ["a"]);
    // Nor does its user end it so.
    silent(&scene, true);
    let all = scene.waits_of("a");
    let nobody = || panic!("its agent was told of a stop");
    let end = scene.shells.stop("a", None, &all, &scene.computer, nobody);
    assert_eq!(end, End::Failed);
    assert!(scene.computer.did(waits).is_some());
    assert_eq!(scene.waiting(), ["a"]);
}

#[test]
fn one_that_gets_going_as_another_is_ended_by_itself_stays() {
    let mut scene = Scene::new();
    scene.born(1, "a", Life::Stands);
    scene.passes(46);
    assert_eq!(scene.stops("a").len(), 1);
    // The same reply starts two more, of which the second begins its work while the first is being ended.
    let first = scene.born(2, "a", Life::Stands);
    let second = scene.born(3, "a", Life::Stands);
    *scene.computer.meanwhile.lock().unwrap() = Some(second);
    scene.passes(8);
    assert_eq!(scene.computer.ended(), [first]);
    assert!(scene.computer.did(second).is_some());
    assert!(scene.waiting().is_empty());
}

#[test]
fn a_turn_that_is_yet_to_be_a_reply_has_its_commands_shown_too() {
    let mut scene = Scene::new();
    let process = scene.born(1, "a", Life::Stands);
    locked(&scene.shells.known).born[0].run = None;
    scene.took_up = Some(Duration::from_secs(1));
    scene.passes(46);
    assert_eq!(scene.commands("a"), [process]);
    assert_eq!(scene.waits_of("a")[0].run.as_deref(), Some("run"));
    // One its CLI started while the chat rested, as a Monitor does, is no later reply's.
    let mut scene = Scene::new();
    scene.idle = true;
    scene.born(1, "a", Life::Stands);
    locked(&scene.shells.known).born[0].run = None;
    scene.passes(2);
    // Its user writes a moment later, or its CLI begins a turn long after.
    scene.idle = false;
    scene.passes(20);
    scene.took_up = Some(scene.now);
    scene.passes(46);
    assert_eq!(scene.waits_of("a")[0].run, None);
    // However late it is looked at, as after a measurement, it is that of the turn it was started in.
    let mut scene = Scene::new();
    scene.born(1, "a", Life::Stands);
    locked(&scene.shells.known).born[0].run = None;
    scene.took_up = Some(Duration::from_secs(2));
    scene.now = Duration::from_secs(600);
    scene.passes(60);
    assert_eq!(scene.waits_of("a")[0].run.as_deref(), Some("run"));
}

#[test]
fn what_a_reply_starts_after_its_command_was_stopped_is_ended_too() {
    let mut scene = Scene::new();
    let first = scene.born(1, "a", Life::Stands);
    let other = scene.born(2, "b", Life::Stands);
    scene.passes(46);
    assert_eq!(scene.stops("a"), [first]);
    // The hook of a Codex chat, then its command.
    let next = scene.born(3, "a", Life::Stands);
    scene.passes(8);
    assert_eq!(scene.computer.ended(), [next]);
    assert_eq!(scene.waiting(), ["b"]);
    // One that gets to its command is none of these.
    let sleeps = scene.born(4, "a", Life::Sleeps);
    scene.passes(8);
    assert!(scene.computer.ended().is_empty());
    assert!(scene.computer.did(sleeps).is_some());
    assert_eq!(scene.commands("b"), [other]);
    // One that cannot be ended waits as any does, which its chat shows.
    scene.computer.survives.store(true, Ordering::SeqCst);
    let stays = scene.born(5, "a", Life::Stands);
    scene.passes(8);
    assert_eq!(scene.commands("a"), [stays]);
    scene.computer.survives.store(false, Ordering::SeqCst);
    assert_eq!(scene.stops("a"), [stays]);
    // In its next reply it says so again, and its user decides anew.
    scene.run = "next";
    let again = scene.born(6, "a", Life::Stands);
    scene.passes(8);
    assert!(scene.computer.ended().is_empty());
    assert_eq!(scene.commands("a"), [again]);
}

#[test]
fn what_an_earlier_reply_left_behind_is_not_ended_for_what_a_later_one_was_told() {
    let mut scene = Scene::new();
    let first = scene.born(1, "a", Life::Stands);
    scene.passes(46);
    // Its reply is over, and the next one's command waits as well, whose user has that stopped.
    scene.run = "next";
    let next = scene.born(2, "a", Life::Stands);
    scene.passes(8);
    let mut waits = scene.waits_of("a");
    waits.retain(|own| own.run.as_deref() == Some("next"));
    let end = scene
        .shells
        .stop("a", Some("next".into()), &waits, &scene.computer, || {});
    assert_eq!(end, End::Ended);
    assert_eq!(scene.computer.ended(), [next]);
    // One the earlier reply began, found late, is none the user decided about.
    let late = scene.born(3, "a", Life::Stands);
    let mut known = locked(&scene.shells.known);
    known.born[0].run = Some("run".into());
    drop(known);
    scene.passes(8);
    assert!(scene.computer.ended().is_empty());
    assert_eq!(scene.commands("a"), [first, late]);
}

#[test]
fn the_app_s_own_that_cannot_be_ended_is_joined_by_no_other() {
    let mut scene = Scene::new();
    scene.born(1, "a", Life::Stands);
    scene.passes(46);
    assert_eq!(scene.computer.asked(), 1);
    scene.computer.survives.store(true, Ordering::SeqCst);
    scene.passes(300);
    assert_eq!(scene.computer.asked(), 1);
    assert!(scene.shells.hangs());
    // It tells by itself that PowerShell starts, once it goes on after all.
    scene.computer.goes((1_000, 1_000));
    scene.passes(2);
    assert!(!scene.shells.hangs());
}

#[test]
fn a_command_that_could_not_be_stopped_waits_on() {
    let mut scene = Scene::new();
    scene.born(1, "a", Life::Stands);
    scene.passes(46);
    scene.computer.survives.store(true, Ordering::SeqCst);
    assert!(scene.stops("a").is_empty());
    scene.passes(8);
    assert_eq!(scene.waiting(), ["a"]);
    // Nothing was stopped, so what the chat starts next is its user's to stop.
    scene.computer.survives.store(false, Ordering::SeqCst);
    let next = scene.born(2, "a", Life::Stands);
    scene.passes(8);
    assert!(scene.computer.ended().is_empty());
    assert_eq!(scene.commands("a").len(), 2);
    assert!(scene.stops("a").contains(&next));
}

#[test]
fn one_that_was_stopped_while_it_was_looked_at_is_not_told_of_again() {
    let mut scene = Scene::new();
    let first = scene.born(1, "a", Life::Stands);
    scene.passes(46);
    assert_eq!(scene.stops("a"), [first]);
    // Its process outlives the call that ended it for a moment, in which a look finds it.
    scene.computer.begins(first, Life::Stands);
    scene.passes(2);
    assert!(scene.waiting().is_empty());
}

#[tokio::test]
async fn an_agent_hears_why_its_command_was_stopped_and_only_then() {
    let folder = tempfile::tempdir().unwrap();
    let app = App::headless(folder.path());
    let broker = Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    app.manage(broker.clone());
    broker.run_started("run", "a");
    broker.attach("run", "a", None);
    let standing = |process: Process| {
        let computer = Fake::default();
        computer.begins(process, Life::Stands);
        computer
    };
    assert_eq!(
        stop_on(&app, "a", standing((1, 1))).await.unwrap_err(),
        NO_LONGER
    );
    hangs_in(&broker, "a", 1);
    let survives = standing((1, 1));
    survives.survives.store(true, Ordering::SeqCst);
    let failed = stop_on(&app, "a", survives).await.unwrap_err();
    assert_eq!(failed, "The command could not be stopped.");
    assert_eq!(broker.deliver("a"), None);
    assert_eq!(shown(&app).chats.len(), 1);
    assert!(locked(&broker.shells.known).told.is_empty());
    stop_on(&app, "a", standing((1, 1))).await.unwrap();
    let told = broker.deliver("a").unwrap();
    assert!(
        told.contains("only a restart of the computer helps"),
        "{told}"
    );
    assert!(shown(&app).chats.is_empty() && shown(&app).hangs);
    // Its sub-agents, which its command may have been, hear so as well, each once.
    let helper = crate::reservations::Asker {
        chat: "a",
        agent: Some("helper"),
    };
    assert_eq!(broker.deliver(helper), Some(told));
    assert_eq!(broker.deliver(helper), None);
    // One it left behind, whose program starts again, while another one does not.
    left_in(&broker, "a", (2, 2));
    let now = shown(&app);
    assert!(now.hangs && now.left == ["a"]);
    stop_on(&app, "a", standing((2, 2))).await.unwrap();
    assert!(broker.deliver("a").unwrap().contains("does again"));
    // One that got going before Stop reached it: nobody hears of a stop.
    hangs_in(&broker, "a", 1);
    let works = Fake::default();
    works.begins((1, 1), Life::Works);
    let went = stop_on(&app, "a", works).await.unwrap_err();
    assert_eq!(went, NO_LONGER);
    assert_eq!(broker.deliver("a"), None);
    assert!(shown(&app).chats.is_empty());
}

/// A command of a chat waits on whose program starts again.
fn left_in(broker: &Broker, chat: &str, process: Process) {
    let run = broker.run_of(chat);
    locked(&broker.shells.known).waits.push(Wait {
        chat: chat.into(),
        run,
        process,
        did: STANDS,
        hangs: false,
    });
}

#[test]
fn a_later_reply_shows_none_of_what_an_earlier_one_left_behind() {
    let folder = tempfile::tempdir().unwrap();
    let app = App::headless(folder.path());
    let broker = Broker::new(
        Box::new(|_| {}),
        Box::new(|_| None),
        Box::new(Vec::new),
        None,
    );
    app.manage(broker.clone());
    broker.run_started("first", "a");
    hangs_in(&broker, "a", 1);
    let shows = || shown(&app).chats.contains_key("a");
    assert!(shows());
    // A message takes the reply over, twice: the work goes on, and so does what it waits for.
    broker.run_started("second", "a");
    broker.run_ended("first");
    assert!(shows());
    broker.run_started("third", "a");
    broker.run_ended("second");
    assert!(shows());
    // Once that ended nothing of it is left to show, in a reply that begins after it neither.
    broker.run_ended("third");
    assert!(!shows());
    broker.run_started("next", "a");
    assert!(!shows());
}

fn birth(chat: &str, name: &str, (pid, began): Process) -> Birth {
    Birth {
        conversation: chat.into(),
        pid,
        began,
        name: name.into(),
        in_progress: true,
        since: None,
        above: vec![],
        shell: None,
        command: None,
        shell_line: None,
    }
}

/// This process, which stands for one a chat started.
#[cfg(windows)]
fn this_process() -> Process {
    let pid = std::process::id();
    let reading = crate::reservations::machine::read().unwrap();
    let mut own = reading.processes.iter();
    let own = own.find(|process| process.pid == pid).unwrap();
    (pid, own.began)
}

#[cfg(windows)]
#[test]
fn only_a_chat_s_own_powershell_is_looked_at() {
    let shells = Shells::default();
    let this = this_process();
    let run_of = |chat: &str| Some(format!("run of {chat}"));
    let born = |shells: &Shells| locked(&shells.known).born.len();
    shells.born(&birth("chat", "bash.exe", this), run_of);
    shells.born(&birth("workflow:run:job", "powershell.exe", this), run_of);
    // A server its agent left running starts one now and then.
    let mut left = birth("chat", "powershell.exe", this);
    left.in_progress = false;
    shells.born(&left, run_of);
    // It ended before anybody could look.
    let gone = (this.0, this.1 + 1);
    shells.born(&birth("chat", "powershell.exe", gone), run_of);
    assert_eq!(born(&shells), 0);
    shells.born(&birth("chat", "PWSH.EXE", this), run_of);
    assert_eq!(born(&shells), 1);
    let known = locked(&shells.known);
    assert_eq!(known.born[0].run.as_deref(), Some("run of chat"));
    let program = std::env::current_exe().unwrap();
    let same = |a: &str, b: &std::path::Path| a.eq_ignore_ascii_case(&b.to_string_lossy());
    assert!(
        same(&known.born[0].program, &program),
        "{}",
        known.born[0].program
    );
}

#[cfg(windows)]
#[test]
fn the_tool_of_claude_is_refused_by_the_one_it_runs() {
    let shells = Shells::default();
    let hangs = |program: &str| {
        let mut known = locked(&shells.known);
        known.hangs = BTreeMap::from([(program.to_owned(), 1)]);
    };
    assert!(!shells.hangs_for_the_tool());
    // Elsewhere there is none of Windows' own.
    #[cfg(windows)]
    let own = crate::console::window::system_directory();
    #[cfg(not(windows))]
    let own: Option<std::path::PathBuf> = None;
    if platform::has_newer() {
        hangs(NEW);
    } else if let Some(folder) = own {
        hangs(&folder.join("powershell.exe").to_string_lossy());
    } else {
        return;
    }
    assert!(shells.hangs_for_the_tool());
    // One a project brings along says nothing of it.
    hangs(r"D:\tools\powershell.exe");
    assert!(!shells.hangs_for_the_tool());
}

/// The processes of this computer: one that cannot begin does nothing, which a PowerShell suspended
/// before its first step stands for, and one with nothing to do ends by itself.
#[cfg(windows)]
#[test]
fn a_powershell_of_this_computer_ends_and_one_that_cannot_begin_stands_still() {
    use std::os::windows::process::CommandExt;
    let program = crate::console::window::system_directory()
        .unwrap()
        .join("WindowsPowerShell\\v1.0\\powershell.exe");
    let suspended = spawned(
        std::process::Command::new(&program)
            .args(["-NoProfile", "-Command", "exit"])
            // CREATE_NO_WINDOW and CREATE_SUSPENDED
            .creation_flags(0x0800_0004),
    )
    .unwrap();
    let real = platform::Real;
    let before = real.did(suspended).unwrap();
    assert_eq!(real.started(&[suspended]), Some(HashSet::new()));
    let own = this_process();
    let started = real.started(&[own, suspended]);
    assert_eq!(started, Some(HashSet::from([own])));
    let named = platform::program(suspended).expect("it runs");
    assert!(platform::is_windows_own(&named), "{named}");
    assert!(!is_newer(&named) && is_newer(NEW));
    let asked = real.ask(&named).expect("the same program starts");
    let until = Instant::now() + Duration::from_secs(60);
    while real.did(asked).is_some() {
        assert!(Instant::now() < until, "PowerShell does not start here");
        std::thread::sleep(Duration::from_millis(50));
    }
    let after = real.did(suspended).unwrap();
    assert!(!after.moved(&before), "{before:?} {after:?}");
    assert!(real.end(suspended));
    assert_eq!(real.did(suspended), None);
    assert_eq!(platform::program(suspended), None);
}
