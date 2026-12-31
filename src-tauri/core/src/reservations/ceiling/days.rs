//! Random days: chats of the user's and of workflows that build and test at once, by commands that say so and
//! by scripts that do not, one after another and side by side, while memory comes and goes, their user starts
//! some by hand and allows more or fewer, agents come back late for a place, and replies end with work under
//! way. After every step what is promised is checked against what runs, counted here by itself. Three reviews
//! had each found faults in the counting that no case written by hand had shown.
use super::tests::{birth, filetime, limited, line_of, program};
use super::*;
use crate::protocol::activity::ToolActivity;
use crate::reservations::tests::{asks, command};

const GB: u64 = 1 << 30;
const KEEP: u64 = 8 * GB;

struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

/// What a command runs, one group after another, and those of a group side by side: a program, or a script
/// known to be heavy, which starts others and waits for them.
type Runs = &'static [&'static [(&'static str, &'static [&'static str])]];
const NINJA: &str = "ninja";
const CARGO: &str = "cargo test";
const VITEST: &str = "node node_modules/vitest/vitest.mjs run";
const JEST: &str = "node node_modules/jest/bin/jest.js";
const TSC: &str = "node node_modules/typescript/bin/tsc";
const HARD: &str = "node hard.mjs";
const HARDER: &str = "node harder.mjs";
/// Commands as agents write them, whether they ask for a place at the gate, and the programs they start.
const COMMANDS: &[(&str, bool, Runs)] = &[
    ("npx vitest run", true, &[&[(VITEST, &[])]]),
    (
        "npx vitest run && npx jest",
        true,
        &[&[(VITEST, &[])], &[(JEST, &[])]],
    ),
    (
        "node prep.mjs && npx jest",
        true,
        &[&[(NINJA, &[])], &[(JEST, &[])]],
    ),
    (
        "npx vitest run & npx tsc",
        true,
        &[&[(VITEST, &[]), (TSC, &[])]],
    ),
    (
        "node hard.mjs && npx tsc",
        true,
        &[&[(HARD, &[NINJA, CARGO])], &[(TSC, &[])]],
    ),
    ("npx eslint src", true, &[]),
    ("wsl.exe -d Ubuntu --exec npx vitest run", true, &[]),
    ("bash all.sh", false, &[&[(NINJA, &[])], &[(VITEST, &[])]]),
    (
        "bash wide.sh",
        false,
        &[&[(NINJA, &[]), (VITEST, &[]), (JEST, &[]), (CARGO, &[])]],
    ),
    (
        "bash deep.sh",
        false,
        &[&[(HARD, &[NINJA, VITEST])], &[(HARD, &[])]],
    ),
    (
        "bash deeper.sh",
        false,
        &[&[(HARD, &[HARDER, NINJA])], &[(HARD, &[NINJA, HARDER])]],
    ),
    // Two that say the same programs: for one like it a command may take the place that is kept for another.
    (
        "npx jest && npx jest --watch=false",
        true,
        &[&[(JEST, &[])], &[(JEST, &[])]],
    ),
    ("node prep.mjs; docker build .", true, &[&[(NINJA, &[])]]),
    ("node small.mjs", false, &[]),
];

/// A program of a command that was started and has not ended, held or not.
struct Alive {
    pid: u32,
    began: u64,
    line: &'static str,
    /// The script that started it.
    script: Option<u32>,
    /// What it has yet to start.
    starts: &'static [&'static str],
}
struct Work {
    chat: usize,
    call: (ToolActivity, ToolActivity),
    text: &'static str,
    gated: bool,
    rest: Vec<&'static [(&'static str, &'static [&'static str])]>,
    /// Its agent does something else while it waits, and asks again later.
    late: bool,
    /// Its user said that it starts now.
    by_user: bool,
    /// The gate let it start, or it never asked.
    began: bool,
    shell: (u32, u64),
    alive: Vec<Alive>,
}
impl Work {
    fn id(&self) -> &str {
        &self.call.0.id
    }
    /// How many places its programs take while those of `running` run: one each, and one for a script with all
    /// scripts it starts, but for one that only waits for what its name calls heavy.
    fn runs(&self, running: &HashSet<u32>) -> usize {
        let own = || self.alive.iter().filter(|one| running.contains(&one.pid));
        let script = |one: &&Alive| [HARD, HARDER].contains(&one.line);
        let below = |pid: u32| own().filter(move |one| one.script == Some(pid));
        let waits =
            |one: &Alive| below(one.pid).count() > 0 && !below(one.pid).any(|one| script(&one));
        let first = |one: &&Alive| script(one) && one.script.is_none() && !waits(one);
        own().filter(|one| !script(one)).count() + own().filter(first).count()
    }
}

struct Day {
    broker: Arc<Broker>,
    dice: Dice,
    most: usize,
    works: Vec<Work>,
    /// Which reply each chat is at.
    replies: Vec<u32>,
    next: u32,
    log: Vec<String>,
}
const CHATS: &[&str] = &["own1", "own2", "own3", "flow1", "flow2"];
fn is_flow(chat: &str) -> bool {
    chat.starts_with("flow")
}
/// The chat whose shells say nothing of their commands, as Claude Code's PowerShell: it runs one at a time.
const SILENT: &str = "own3";

impl Day {
    fn new(seed: u64) -> Self {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..8 {
            dice.roll(2);
        }
        let most = 1 + dice.roll(4);
        let broker = limited(most as u32);
        broker.set_aside(Box::new(is_flow));
        let hard = |line| program(&birth("own1", 1, line, &[]), Instant::now()).script;
        {
            let mut state = broker.lock();
            state.bounds.keep = KEEP;
            state.ceiling.free = Some(100 * GB);
            state
                .ceiling
                .hard
                .extend([HARD, HARDER].into_iter().filter_map(hard));
        }
        let day = Self {
            broker,
            dice,
            most,
            works: vec![],
            replies: vec![0; CHATS.len()],
            next: 100,
            log: vec![format!("seed {seed}, at most {most}")],
        };
        for (chat, id) in CHATS.iter().enumerate() {
            day.broker.run_started(&day.run_of(chat), id);
        }
        day
    }
    fn run_of(&self, chat: usize) -> String {
        format!("run-{}-{}", CHATS[chat], self.replies[chat])
    }

    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    /// The programs that run, by the broker's own list, which stands for the computer's.
    fn running(&self) -> HashSet<u32> {
        let state = self.broker.lock();
        state.ceiling.running.iter().map(|one| one.pid).collect()
    }
    /// How many places are taken in truth: a command that asked has one while it lasts, and one for each of
    /// its programs beyond the first; what a script starts has one each; and what a slot is kept for.
    fn taken(&self) -> usize {
        let running = self.running();
        let works = self.works.iter().filter(|work| work.began);
        let works = works.map(|work| work.runs(&running).max(usize::from(work.gated)));
        let state = self.broker.lock();
        let kept = state.slots.iter().filter(|w| w.granted.is_some()).count();
        works.sum::<usize>() + kept
    }
    /// Who waits, by its chat: programs held, and commands at the gate without a place.
    fn waiting(&self) -> Vec<&'static str> {
        let running = self.running();
        let held = |work: &Work| work.alive.iter().any(|one| !running.contains(&one.pid));
        let state = self.broker.lock();
        let in_line = |work: &Work| {
            let own = |w: &&SlotWait| w.held.as_ref().is_some_and(|h| h.id == work.id());
            let own = state.slots.iter().find(own);
            own.is_some_and(|w| w.granted.is_none())
        };
        let waits = |work: &&Work| held(work) || in_line(work);
        let waits = self.works.iter().filter(waits);
        waits.map(|work| CHATS[work.chat]).collect()
    }

    fn says(&mut self, text: String) {
        self.log.push(text);
    }
    fn fails(&self, what: &str) -> ! {
        let state = self.broker.lock();
        let held = state.ceiling.held.iter();
        let held = held.map(|w| (&w.program.conversation, w.program.pid, w.why));
        let slots = state.slots.iter();
        let slots = slots.map(|w| (&w.conversation, &w.command, w.why, w.granted.is_some()));
        let places = state.grants.iter().filter(|grant| !grant.ended);
        let places = places.map(|grant| (&grant.conversation, &grant.command, grant.top));
        let (held, slots): (Vec<_>, Vec<_>) = (held.collect(), slots.collect());
        let (places, log): (Vec<_>, _) = (places.collect(), self.log.join("\n"));
        panic!("{what}\n{log}\nheld {held:?}\nat the gate {slots:?}\nwith places {places:?}");
    }

    /// A chat's agent asks to run something.
    fn asks_for_more(&mut self) {
        let chat = self.dice.roll(CHATS.len());
        let (text, gated, runs) = COMMANDS[self.dice.roll(COMMANDS.len())];
        let mut own = self.works.iter().filter(|work| work.chat == chat);
        // Of two commands of the same words nothing tells which shell is whose.
        let most = if CHATS[chat] == SILENT { 1 } else { 2 };
        if own.clone().count() >= most || own.any(|work| work.text == text) {
            return;
        }
        let id = self.id();
        let call = command(&format!("c{id}"), text);
        let late = self.dice.roll(3) == 0;
        self.broker.tool(&self.run_of(chat), &call.0);
        self.says(format!("{} asks for `{text}` as {id}", CHATS[chat]));
        self.works.push(Work {
            chat,
            call,
            text,
            gated,
            rest: runs.iter().rev().copied().collect(),
            late,
            by_user: false,
            began: false,
            shell: (0, 0),
            alive: vec![],
        });
        let at = self.works.len() - 1;
        match gated {
            true => self.at_the_gate(at),
            false => self.begins(at),
        }
    }
    /// The call of a command asks the gate, for the first time or once a place is kept for it.
    fn at_the_gate(&mut self, at: usize) {
        let work = &self.works[at];
        let (chat, id) = (CHATS[work.chat], work.id().to_string());
        match asks(&self.broker, chat.into(), work.text, &id) {
            Some(refusal) => {
                self.broker.at_gate(refusal.place.unwrap(), !work.late);
                if work.late {
                    self.broker.tool(&self.run_of(work.chat), &work.call.1);
                }
            }
            None => self.begins(at),
        }
    }
    /// An agent that did something else runs its command again.
    fn comes_back(&mut self) {
        let away = |at: &usize| self.works[*at].late && !self.works[*at].began;
        let away: Vec<usize> = (0..self.works.len()).filter(away).collect();
        if !away.is_empty() {
            let at = away[self.dice.roll(away.len())];
            let id = self.id();
            let work = &mut self.works[at];
            let before = std::mem::replace(&mut work.call, command(&format!("c{id}"), work.text));
            let (chat, text) = (work.chat, work.text);
            self.broker.tool(&self.run_of(chat), &self.works[at].call.0);
            self.says(format!(
                "{} asks again for `{text}` ({}) as {id}",
                CHATS[chat], before.0.id
            ));
            self.at_the_gate(at);
            if self.works[at].by_user && !self.works[at].began {
                self.fails("one waits though its user said that it starts");
            }
        }
    }
    fn stands_in_line(&self, work: &Work) -> bool {
        let state = self.broker.lock();
        let mut held = state.slots.iter().filter_map(|wait| wait.held.as_ref());
        held.any(|held| held.id == work.id())
    }
    /// The reply of a chat ends, and what it runs goes on in the background: no command has a place any more.
    fn reply_ends(&mut self) {
        let chat = self.dice.roll(CHATS.len());
        self.says(format!("a reply of {} ends", CHATS[chat]));
        self.broker.run_ended(&self.run_of(chat));
        self.works.retain(|work| work.chat != chat || work.began);
        for work in self.works.iter_mut().filter(|work| work.chat == chat) {
            work.gated = false;
            // The next one begins a minute later.
            work.shell.1 -= 60 * 10_000_000;
        }
        self.replies[chat] += 1;
        self.broker.run_started(&self.run_of(chat), CHATS[chat]);
    }
    fn begins(&mut self, at: usize) {
        let shell = self.id();
        let own = &self.works[at];
        // One like another takes the word that its user gave for that, with its place.
        let word = |one: &Work| {
            let like = one.chat == own.chat && names::alike(one.text, own.text);
            one.by_user && !one.began && like && !self.stands_in_line(one)
        };
        if let Some(other) = self.works.iter().position(word) {
            self.works[other].by_user = false;
            self.works[at].by_user = true;
        }
        self.works[at].began = true;
        self.works[at].shell = (shell, filetime() + 1);
        self.says(format!("`{}` begins as {shell}", self.works[at].text));
    }

    /// A command that began goes on: with what a script of it starts, its next programs, or its end.
    fn goes_on(&mut self) {
        let running = self.running();
        let starts = |one: &Alive| running.contains(&one.pid) && !one.starts.is_empty();
        let ready =
            |work: &Work| work.began && (work.alive.is_empty() || work.alive.iter().any(starts));
        let ready: Vec<usize> = (0..self.works.len())
            .filter(|at| ready(&self.works[*at]))
            .collect();
        if ready.is_empty() {
            return;
        }
        let at = ready[self.dice.roll(ready.len())];
        let work = &mut self.works[at];
        if let Some(script) = work.alive.iter_mut().find(|one| starts(one)) {
            let (pid, began) = (script.pid, script.began);
            for line in std::mem::take(&mut script.starts) {
                self.one_begins(at, line, &[], Some((pid, began)));
            }
            return;
        }
        let Some(group) = work.rest.pop() else {
            let work = self.works.remove(at);
            self.says(format!("`{}` of {} ended", work.text, CHATS[work.chat]));
            self.broker.tool(&self.run_of(work.chat), &work.call.1);
            return;
        };
        for (line, starts) in group {
            self.one_begins(at, line, starts, None);
        }
    }
    /// A program of the command `at` begins, below a `script` where one starts it.
    fn one_begins(
        &mut self,
        at: usize,
        line: &'static str,
        starts: &'static [&'static str],
        script: Option<(u32, u64)>,
    ) {
        let pid = self.id();
        let work = &mut self.works[at];
        let above: Vec<(u32, u64)> = script.into_iter().chain([work.shell]).collect();
        let birth = jobs::Birth {
            shell: Some(work.shell),
            shell_line: line_of(work.text).filter(|_| CHATS[work.chat] != SILENT),
            ..birth(CHATS[work.chat], pid, line, &above)
        };
        work.alive.push(Alive {
            pid,
            began: birth.began,
            line,
            script: script.map(|(pid, _)| pid),
            starts,
        });
        let now = Instant::now();
        let program = program(&birth, now);
        let mut state = self.broker.lock();
        assert!(state.ceiling.is_heavy(&program) && !state.ceiling.covers(&program));
        let runs = may_start(&mut state, &program, now);
        match runs {
            true => state.ceiling.running.push(program),
            false => {
                state.next += 1;
                let id = state.next;
                state.ceiling.held.push(Waiting {
                    id,
                    program,
                    says: None,
                    held: None,
                    why: BUSY,
                    told: false,
                });
            }
        }
        drop(state);
        let what = if runs { "runs" } else { "waits" };
        self.says(format!("{pid} of {} {what}: {line}", birth.conversation));
    }

    /// A program that runs ends, a script once all it started has.
    fn one_ends(&mut self) {
        let running = self.running();
        let all = || self.works.iter().flat_map(|work| &work.alive);
        let below = |script: u32| all().any(|one| one.script == Some(script));
        let ready = all().filter(|one| running.contains(&one.pid) && !below(one.pid));
        let ready: Vec<u32> = ready.map(|one| one.pid).collect();
        if ready.is_empty() {
            return;
        }
        let pid = ready[self.dice.roll(ready.len())];
        self.says(format!("{pid} ends"));
        let mut state = self.broker.lock();
        // What a script starts keeps a core busy.
        for one in &mut state.ceiling.running {
            one.worked |= one.pid == pid;
        }
        state.ceiling.ended(pid, &[]);
        drop(state);
        for work in &mut self.works {
            work.alive.retain(|one| one.pid != pid);
        }
    }

    /// What the broker does by itself after each change, and what follows at the gate.
    fn settles(&mut self) {
        for _ in 0..50 {
            let before = (self.running(), self.taken());
            let mut state = self.broker.lock();
            let now = Instant::now();
            let mut unknown = self.broker.let_in(&mut state, now).unknown;
            self.broker.grant(&mut state, None, None, now);
            unknown.extend(self.broker.let_in(&mut state, now).unknown);
            let kept = state.slots.iter().filter(|w| w.granted.is_some());
            let kept: Vec<String> = kept
                .filter_map(|w| Some(w.held.as_ref()?.id.clone()))
                .collect();
            drop(state);
            for chat in &unknown {
                self.broker.knows_whose(chat);
            }
            for id in kept {
                let at = self.works.iter().position(|work| work.id() == id);
                let at = at.expect("a place without a command");
                if !self.works[at].late {
                    self.at_the_gate(at);
                }
            }
            if unknown.is_empty() && before == (self.running(), self.taken()) {
                return;
            }
        }
        self.fails("it never comes to rest");
    }

    fn step(&mut self) {
        let (had, waited) = (self.running(), self.waiting());
        let began = self.works.iter().filter(|work| work.began);
        let began: HashSet<String> = began.map(|work| work.id().to_string()).collect();
        // A place that was kept for an agent is its own, whatever it runs next.
        let kept: HashSet<String> = {
            let state = self.broker.lock();
            let kept = state.slots.iter().filter(|wait| wait.granted.is_some());
            kept.map(|wait| wait.conversation.clone()).collect()
        };
        match self.dice.roll(20) {
            0..=4 => self.asks_for_more(),
            5..=8 => self.goes_on(),
            9..=12 => self.one_ends(),
            13 => {
                let free = [4, 9, 30, 100][self.dice.roll(4)] * GB;
                self.broker.lock().ceiling.free = Some(free);
                self.says(format!("{} GB are free", free / GB));
            }
            14 if self.dice.roll(3) == 0 => {
                self.most = 1 + self.dice.roll(4);
                self.broker.lock().bounds.most = self.most;
                self.says(format!("from now on at most {}", self.most));
            }
            15..=17 => self.comes_back(),
            18 if self.dice.roll(3) == 0 => self.reply_ends(),
            _ => {
                self.user_starts_one();
                return self.holds_none_back();
            }
        }
        self.settles();
        // What started by itself in this step and took a place of its own: commands that asked, and programs that
        // their command or their script had no place for.
        let running = self.running();
        let new = |one: &&Alive| running.contains(&one.pid) && !had.contains(&one.pid);
        let mut started: Vec<&str> = vec![];
        let mut goes_first: Vec<&str> = vec![];
        for work in &self.works {
            let chat = CHATS[work.chat];
            if work.gated && work.began && !work.by_user && !began.contains(work.id()) {
                started.push(chat);
                goes_first.extend(Some(chat).filter(|chat| !kept.contains(*chat)));
            }
            let own: Vec<&Alive> = work.alive.iter().filter(new).collect();
            let before: HashSet<u32> = running
                .iter()
                .filter(|pid| own.iter().all(|one| one.pid != **pid))
                .copied()
                .collect();
            let least = usize::from(work.gated);
            let more = work.runs(&running).max(least) > work.runs(&before).max(least);
            let own = own.iter().filter(|_| more).map(|_| chat);
            started.extend(own.clone());
            goes_first.extend(own);
        }
        if !started.is_empty() {
            if self.taken() > self.most {
                self.fails("more run than may");
            }
            if self.broker.lock().ceiling.free.unwrap() < KEEP {
                self.fails("one started on what stays for the user");
            }
            let owns = |chats: &[&str]| chats.iter().any(|chat| !is_flow(chat));
            let flows = goes_first.iter().any(|chat| is_flow(chat));
            if flows && owns(&waited) && owns(&self.waiting()) {
                self.fails("a workflow's went before the user's own");
            }
        }
        self.holds_none_back();
    }

    /// Nothing waits where a place is free and memory with it, nor in a place that its command has.
    fn holds_none_back(&self) {
        let running = self.running();
        let runs = |work: &Work| work.runs(&running) > 0;
        let mut works = self.works.iter().filter(|work| work.gated && work.began);
        if works.any(|work| !work.alive.is_empty() && !runs(work)) {
            self.fails("one waits though its command has a place");
        }
        let enough = leaves_enough(&self.broker.lock(), None, Instant::now());
        if enough && self.taken() < self.most && !self.waiting().is_empty() {
            self.fails("one waits though its place is free");
        }
    }

    fn user_starts_one(&mut self) {
        let slots = self.broker.snapshot().slots;
        if slots.is_empty() {
            return;
        }
        let slot = &slots[self.dice.roll(slots.len())];
        let (id, label, chat) = (&slot.id, &slot.label, &slot.conversation_id);
        self.says(format!("its user starts {label} of {chat}"));
        self.broker.run_now(id).unwrap();
        let kept = {
            let state = self.broker.lock();
            let own = state
                .slots
                .iter()
                .find(|wait| format!("slot-{}", wait.id) == *id);
            own.and_then(|wait| Some(wait.held.as_ref()?.id.clone()))
        };
        for work in &mut self.works {
            work.by_user |= kept.as_deref() == Some(&work.call.0.id);
        }
        if self
            .broker
            .snapshot()
            .slots
            .iter()
            .any(|one| one.id == *id && !one.granted)
        {
            self.fails("one waits on at its user's word");
        }
        self.settles();
    }

    /// No new work comes, and all there is ends.
    fn ends(mut self) {
        self.broker.lock().ceiling.free = Some(1000 * GB);
        self.says("evening".into());
        for _ in 0..2000 {
            self.settles();
            if self.works.is_empty() {
                let state = self.broker.lock();
                assert!(state.ceiling.held.is_empty() && state.slots.is_empty());
                assert!(state.ceiling.running.is_empty());
                assert!(state.grants.iter().all(|grant| grant.ended));
                return;
            }
            self.goes_on();
            self.settles();
            self.one_ends();
            self.settles();
            self.comes_back();
        }
        self.fails("something never ran");
    }
}

/// So many days as `AGENT_STUDIO_DAYS` says, or those from one to another, as `2345-2345`.
#[test]
fn random_days_keep_what_is_promised() {
    let days = std::env::var("AGENT_STUDIO_DAYS").unwrap_or("150".into());
    let (first, last) = days.split_once('-').unwrap_or(("1", &days));
    for seed in first.parse().unwrap()..=last.parse().unwrap() {
        let mut day = Day::new(seed);
        for _ in 0..120 {
            day.step();
        }
        day.ends();
    }
}
