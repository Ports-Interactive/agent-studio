use super::super::tests::{broker_with, command, sub};
use super::*;

const GB: u64 = 1 << 30;

fn at_most(most: u32) -> Settings {
    Settings {
        lull_minutes: 0.0,
        heavy: Some(most),
        free_gb: Some(0.0),
    }
}
pub(super) fn limited(most: u32) -> Arc<Broker> {
    let broker = broker_with(vec![], None);
    broker.set_settings(at_most(most)).unwrap();
    broker
}

/// Windows' time of now, as a process that begins now has it.
pub(super) fn filetime() -> u64 {
    (epoch_ms() + 11_644_473_600_000) * 10_000
}
/// A program of `chat` that begins now, started by what stands `above` it, as a job tells of it.
pub(super) fn birth(chat: &str, pid: u32, line: &str, above: &[(u32, u64)]) -> jobs::Birth {
    let began = filetime() + u64::from(pid);
    jobs::Birth {
        conversation: chat.into(),
        pid,
        began,
        name: format!("{}.exe", line.split(' ').next().unwrap()),
        in_progress: true,
        since: None,
        above: above.to_vec(),
        // Of a command that began just now, where nothing says of which.
        shell: above.first().copied().or(Some((pid + 100_000, began))),
        shell_line: None,
        command: Some(line.into()),
    }
}
pub(super) fn program(birth: &jobs::Birth, at: Instant) -> Program {
    Program::of(birth, at).unwrap()
}
/// A program that began `ago` seconds before now runs.
fn runs(state: &mut State, birth: &jobs::Birth, ago: u64) {
    let at = Instant::now() - Duration::from_secs(ago);
    state.ceiling.running.push(program(birth, at));
}
/// A program waits at its birth, without one that is, of a chat it is known whose it is.
fn holds(state: &mut State, birth: &jobs::Birth) {
    state.next += 1;
    let known = &mut state.ceiling.aside;
    known.entry(birth.conversation.clone()).or_insert(false);
    state.ceiling.held.push(Waiting {
        id: state.next,
        says: None,
        program: program(birth, Instant::now()),
        held: None,
        why: BUSY,
        told: false,
    });
}
fn taken(state: &State) -> usize {
    Places::now(state, Instant::now()).taken()
}
/// Whether `birth` starts now.
fn starts(state: &mut State, birth: &jobs::Birth) -> bool {
    let now = Instant::now();
    let program = program(birth, now);
    !state.ceiling.is_heavy(&program) || may_start(state, &program, now)
}
/// `birth` began, and nothing holds it.
fn begins(broker: &Broker, birth: &jobs::Birth) {
    broker.weighs(program(birth, Instant::now()), None);
}
/// The program `birth` ended, and nothing it started runs on.
fn ends(state: &mut State, pid: u32) {
    state.ceiling.ended(pid, &[]);
}
/// Whether `birth` is part of what is followed already.
fn covered(state: &State, birth: &jobs::Birth) -> bool {
    state.ceiling.covers(&program(birth, Instant::now()))
}
/// Readings found the work of `chats` idle for half a minute until now.
fn thought(state: &mut State, chats: &[&str]) {
    let now = Instant::now();
    let since = now.checked_sub(Duration::from_secs(30));
    for chat in chats {
        let idle = state.idle.entry(chat.to_string()).or_default();
        idle.here = Some(rest(since, now));
    }
}
fn rest(since: Option<Instant>, now: Instant) -> Streak {
    Streak {
        since,
        read: now,
        from: now,
        busy: None,
    }
}
fn running(state: &State) -> Vec<&str> {
    let all = state.ceiling.running.iter();
    all.map(|one| one.conversation.as_str()).collect()
}
/// The chats that wait, as the window shows them, each with why.
fn waits(broker: &Broker) -> Vec<(String, &'static str)> {
    let slots = broker.snapshot().slots.into_iter();
    slots.map(|slot| (slot.conversation_id, slot.why)).collect()
}

#[test]
fn what_suits_a_computer_follows_its_threads_and_memory() {
    let usual = |threads, memory| {
        let bounds = Bounds::usual(threads, memory);
        (bounds.most, bounds.keep / GB)
    };
    // The owner's: 32 threads and 61.4 GB. Then a laptop and a small server.
    assert_eq!(usual(32, 65_900_000_000), (8, 8));
    assert_eq!(usual(12, 16 * GB), (3, 2));
    assert_eq!(usual(2, 4 * GB), (2, 1));
    let of = |heavy, free_gb| {
        let settings = Settings {
            heavy,
            free_gb,
            ..Default::default()
        };
        let bounds = Bounds::of(&settings, Bounds::usual(32, 64 * GB));
        (bounds.most, bounds.keep / GB)
    };
    assert_eq!(of(Some(4), Some(12.0)), (4, 12));
    // Any number, and nothing kept, not even a little.
    assert_eq!(of(Some(0), Some(0.0)), (0, 0));
}

/// The owner's words: "nothing heavy starts with less than 8 GB free".
#[test]
fn nothing_heavy_starts_while_less_memory_is_free_than_stays_for_the_user() {
    let now = Instant::now();
    let mut state = State {
        bounds: Bounds {
            most: 3,
            keep: 8 * GB,
        },
        ..State::default()
    };
    let short = |state: &mut State, free: Option<u64>| {
        state.ceiling.free = free;
        crowded(state, now)
    };
    // Not even where nothing else runs.
    assert_eq!(short(&mut state, Some(8 * GB - 1)), Some(FREE));
    assert_eq!(short(&mut state, Some(8 * GB)), None);
    // One that began just now has not taken its memory yet, and one that did leaves what it left.
    runs(&mut state, &birth("a", 1, "ninja", &[]), 0);
    assert_eq!(short(&mut state, Some(9 * GB)), Some(FREE));
    assert_eq!(short(&mut state, Some(10 * GB)), None);
    state.ceiling.running.clear();
    runs(&mut state, &birth("a", 1, "ninja", &[]), 30);
    assert_eq!(short(&mut state, Some(8 * GB)), None);
    for pid in [2, 3] {
        runs(&mut state, &birth("b", pid, "ninja", &[]), 30);
    }
    assert_eq!(short(&mut state, Some(40 * GB)), Some(BUSY));
    state.bounds.most = 0;
    assert_eq!(short(&mut state, Some(40 * GB)), None);
}

/// A command the gate let start has a place until it ends, and what it runs one after another runs there.
#[test]
fn a_command_keeps_its_place_and_what_it_starts_beside_that_takes_its_own() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let both = "cargo clippy && cargo test";
    let (test, tested) = command("t", both);
    broker.tool("run-a", &test);
    assert!(broker.gate("a", both, Some(&test.id), "pc_wait").is_none());
    let mut state = broker.lock();
    assert_eq!(taken(&state), 1);
    let shell = (10, filetime() + 1);
    let clippy = birth("a", 11, "cargo clippy", &[shell]);
    // All places are taken, one of them by its own command.
    assert!(starts(&mut state, &clippy));
    runs(&mut state, &clippy, 0);
    assert_eq!(taken(&state), 1);
    // Two at once of one command are two.
    let next = birth("a", 12, "cargo test", &[shell]);
    assert!(!starts(&mut state, &next));
    // The next once the first is done.
    ends(&mut state, 11);
    assert_eq!(taken(&state), 1);
    assert!(starts(&mut state, &next));
    // Another chat's hidden in a script has none.
    let other = birth("b", 21, "cargo test", &[(20, 20)]);
    assert!(!starts(&mut state, &other));
    drop(state);
    // Its end gives the place back, whatever told of it.
    broker.tool("run-a", &tested);
    let mut state = broker.lock();
    assert_eq!(taken(&state), 0);
    assert!(starts(&mut state, &other));
}

/// A command that began before the gate let one start is not that one.
#[test]
fn a_script_that_runs_already_does_not_take_the_place_of_a_command() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let script = (10, filetime() - 60 * 10_000_000);
    assert!(broker
        .gate("a", "cargo test", Some("t"), "pc_wait")
        .is_none());
    let mut state = broker.lock();
    let hidden = birth("a", 11, "npx", &[script]);
    let hidden = jobs::Birth {
        name: "ninja.exe".into(),
        ..hidden
    };
    assert!(!starts(&mut state, &hidden));
    let own = birth("a", 12, "cargo test", &[(20, filetime() + 1)]);
    assert!(starts(&mut state, &own));
}

#[test]
fn all_that_waits_stands_in_one_line() {
    let broker = limited(2);
    broker.set_aside(Box::new(|chat| chat == "flow"));
    for chat in ["mine", "wsl", "flow"] {
        broker.run_started(&format!("run-{chat}"), chat);
        broker.knows_whose(chat);
    }
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    runs(&mut broker.lock(), &birth("mine", 9, "ninja", &[]), 0);
    // A workflow's program came first, then the user's own: a second of the chat that has a place, a build
    // at the gate, and a program of a chat that has none.
    holds(&mut broker.lock(), &birth("flow", 2, "ninja", &[]));
    holds(&mut broker.lock(), &birth("mine", 3, "ninja", &[]));
    let build = |chat: &str| broker.gate(chat, "cargo build", Some(chat), "pc_wait");
    assert!(build("wsl")
        .unwrap()
        .contains("as many heavy commands of chats run as may at once (2)"));
    holds(&mut broker.lock(), &birth("other", 4, "ninja", &[]));
    let order = |broker: &Broker| {
        let waits = waits(broker).into_iter();
        waits.map(|(chat, _)| chat).collect::<Vec<_>>()
    };
    assert_eq!(order(&broker), ["wsl", "other", "mine", "flow"]);
    // The place comes free: whoever comes first takes it, though a program is quicker to let go on.
    let now = Instant::now();
    let mut state = broker.lock();
    ends(&mut state, 1);
    let went = broker.let_in(&mut state, now);
    assert!(went.gate && went.chats.is_empty());
    broker.grant(&mut state, None, None, now);
    assert!(state.slots[0].granted.is_some());
    assert_eq!(broker.let_in(&mut state, now).chats, Vec::<String>::new());
    drop(state);
    assert!(build("wsl").is_none());
    // Then the others, each in its turn, while the first of the chat with two goes on.
    let mut went = vec![];
    for _ in 0..3 {
        let mut state = broker.lock();
        state.grants.clear();
        state.ceiling.running.retain(|one| one.pid == 9);
        went.extend(broker.let_in(&mut state, now).chats);
    }
    assert_eq!(went, ["other", "mine", "flow"]);
    assert!(broker.snapshot().slots.is_empty());
}

/// Two places, one of them free: a command and two programs that wait took each other for the first in line,
/// each by an order of its own, and none went on (seen in review, 2026-12-30).
#[test]
fn a_free_place_never_stays_empty_while_something_waits_for_it() {
    let now = Instant::now();
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for order in orders {
        for short_of_memory in [false, true] {
            let broker = limited(2);
            runs(&mut broker.lock(), &birth("a", 1, "ninja", &[]), 0);
            runs(&mut broker.lock(), &birth("x", 2, "ninja", &[]), 0);
            for one in order {
                match one {
                    0 => holds(&mut broker.lock(), &birth("a", 3, "ninja", &[])),
                    1 => assert!(broker
                        .gate("wsl", "npx vitest run", None, "pc_wait")
                        .is_some()),
                    _ => holds(&mut broker.lock(), &birth("b", 4, "ninja", &[])),
                }
            }
            let mut state = broker.lock();
            // What waits for something else than a place keeps none from the others.
            if short_of_memory {
                state.slots[0].why = "room";
                state.slots[0].weight = builds::Weight::Run;
                state.slots[0].need = 64 * GB;
            }
            ends(&mut state, 2);
            broker.let_in(&mut state, now);
            let mut room = Room::new(1, Some(4 * GB), Some(4 * GB), 32);
            room.beside(&Usual::default());
            Broker::grant_slots(&mut state, &mut room, now);
            broker.let_in(&mut state, now);
            let granted = state.slots.iter().filter(|w| w.granted.is_some()).count();
            assert!(granted == 0 || !short_of_memory);
            assert_eq!(
                taken(&state),
                2,
                "{order:?}, short of memory: {short_of_memory}"
            );
        }
    }
}

/// Inside WSL nobody tells of programs, nor of what a workflow's job starts there: their commands take
/// places at the gate, and so does what a chat on Windows starts there.
#[cfg(windows)]
#[tokio::test]
async fn what_runs_inside_wsl_takes_its_place_at_the_gate() {
    let broker = limited(1);
    broker.run_started("run-one", "one");
    let gate = |chat: &str, command: &str| broker.gate(chat, command, Some(chat), "pc_wait");
    assert!(gate("one", "wsl.exe -d Ubuntu --exec npx vitest run").is_none());
    // Reading never waits, and neither does what no name calls heavy.
    assert!(gate("two", "git status").is_none());
    assert!(gate("two", "node scripts/patch.mjs").is_none());
    let job = "workflow:run:job";
    for (chat, command) in [
        ("two", "npx playwright test"),
        ("three", "wsl -- bash -lc 'pnpm run test:unit'"),
        ("four", "wsl.exe -d Ubuntu --exec cargo test"),
        (job, "npx playwright test"),
    ] {
        let told = gate(chat, command).unwrap();
        assert!(
            told.contains("as many heavy commands of chats run as may at once (1)"),
            "{told}"
        );
    }
    // A project's own script goes by its name alone where nothing tells of its programs.
    assert!(gate("five", "pnpm run test:unit").is_none());
    broker.lock().in_wsl.insert("six".into());
    assert!(gate("six", "pnpm run test:unit").is_some());
    let slots = broker.snapshot().slots;
    assert_eq!(slots[0].conversation_id, "two");
    assert_eq!(
        (slots[0].weight, slots[0].why, slots[0].need),
        ("heavy", BUSY, None)
    );
    assert_eq!(slots.last().unwrap().conversation_id, job);
    // Each hears when its place is free.
    broker.lock().grants.clear();
    let mut state = broker.lock();
    broker.grant(&mut state, None, None, Instant::now());
    drop(state);
    assert!(gate(job, "npx playwright test").is_some());
    assert!(gate("two", "npx playwright test").is_none());
    assert!(broker
        .status("two", None)
        .contains("takes 1 of the 1 places"));
}

/// Codex reports a command once its gate has let it start: it has the place it was given until it ends, and
/// no longer.
#[test]
fn a_command_reported_after_the_gate_holds_its_place_until_it_ends() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let (test, tested) = command("t", "npx vitest run");
    assert!(broker
        .gate("a", "npx vitest run", Some(&test.id), "pc_wait")
        .is_none());
    broker.tool("run-a", &test);
    let settles = |after: u64| {
        let mut state = broker.lock();
        let later = Instant::now() + Duration::from_secs(after);
        broker.settle_grants(&mut state, None, None, later);
        state.grants.len()
    };
    assert_eq!(settles(10 * 60), 1);
    broker.tool("run-a", &tested);
    assert_eq!(taken(&broker.lock()), 0);
    assert_eq!(settles(0), 0);
}

/// The memory a build waits for and what the window shows of its wait are two things: once one stood for the
/// other, a run of 12 GB started on what 10 GB leave (seen in review, 2026-12-30).
#[test]
fn what_a_run_needs_stays_what_it_needs_while_less_is_free_than_stays_for_the_user() {
    let broker = limited(0);
    let settings = Settings {
        free_gb: Some(8.0),
        ..at_most(0)
    };
    broker.set_settings(settings).unwrap();
    let run = "UnrealEditor-Cmd.exe demo.uproject -game";
    let kind = builds::signature(run).unwrap();
    broker.lock().peaks.insert(kind, vec![12 * GB]);
    broker.lock().ceiling.free = Some(7 * GB);
    assert!(broker.gate("a", run, Some("t"), "pc_wait").is_some());
    let need = 15 * GB + GB / 2;
    assert_eq!(broker.lock().slots[0].need, need);
    let slot = &broker.snapshot().slots[0];
    assert_eq!((slot.why, slot.need), (FREE, Some(8 * GB)));
    // Enough stays for the user, and what it needs is not free: it waits for that.
    broker.lock().ceiling.free = Some(9 * GB);
    let state = &mut *broker.lock();
    let mut room = Room::new(1, Some(10 * GB), Some(9 * GB), 32);
    room.beside(&Usual::default());
    Broker::grant_slots(state, &mut room, Instant::now());
    assert!(state.slots[0].granted.is_none());
    let mut room = Room::new(1, Some(need), Some(9 * GB), 32);
    room.beside(&Usual::default());
    Broker::grant_slots(state, &mut room, Instant::now());
    assert!(state.slots[0].granted.is_some());
}

/// Four chats thought for a while and then ran their tests together, and none of these took a place: what
/// their work had done until then said that they rested (seen in review, 2026-12-31).
#[test]
fn a_chat_that_was_thinking_takes_a_place_with_its_next_command() {
    let broker = limited(1);
    let chats = ["a", "b", "c", "d"];
    for chat in chats {
        broker.run_started(&format!("run-{chat}"), chat);
    }
    thought(&mut broker.lock(), &chats);
    let tests = |chat: &str| broker.gate(chat, "npx vitest run", Some(chat), "pc_wait");
    assert!(tests("a").is_none());
    assert_eq!(taken(&broker.lock()), 1);
    assert!(["b", "c", "d"].iter().all(|chat| tests(chat).is_some()));
    // Once it did nothing for a while itself, it gives its place to the next.
    let mut state = broker.lock();
    let earlier = Instant::now().checked_sub(IDLE_FOR);
    state.grants[0].at = earlier.unwrap();
    assert_eq!(taken(&state), 0);
}

/// What was free when a place was kept may be gone as its command comes back: it waits on, unless its user
/// said that it starts whatever is free.
#[test]
fn a_place_that_was_kept_leaves_the_user_as_much_memory_as_any() {
    let broker = limited(1);
    broker
        .set_settings(Settings {
            free_gb: Some(8.0),
            ..at_most(4)
        })
        .unwrap();
    broker.run_started("run-a", "a");
    let tests = || broker.gate("a", "npx vitest run", Some("t"), "pc_wait");
    let grants = |free: u64| {
        let mut state = broker.lock();
        state.ceiling.free = Some(free);
        broker.grant(&mut state, None, None, Instant::now());
        state.slots[0].granted.is_some()
    };
    broker.lock().ceiling.free = Some(7 * GB);
    assert!(tests().is_some());
    assert!(grants(12 * GB));
    broker.lock().ceiling.free = Some(GB);
    assert!(tests()
        .unwrap()
        .contains("1.0 GB of RAM is free, and 8.0 GB stays free for the user"));
    let slot = &broker.snapshot().slots[0];
    assert_eq!((slot.granted, slot.why), (false, FREE));
    // Its place is its own: one kept for it does not count against it.
    assert!(grants(8 * GB));
    assert!(tests().is_none());
    // At its user's word.
    broker.lock().ceiling.free = Some(GB);
    assert!(broker.gate("a", "npx jest", Some("u"), "pc_wait").is_some());
    let id = broker.snapshot().slots[0].id.clone();
    broker.run_now(&id).unwrap();
    assert!(broker.gate("a", "npx jest", Some("u"), "pc_wait").is_none());
}

/// A call the gate holds is not turned back because memory came free for a moment alone.
#[tokio::test]
async fn a_call_waits_on_where_what_was_kept_for_it_is_gone_again() {
    let broker = limited(4);
    let kept = Settings {
        free_gb: Some(8.0),
        ..at_most(4)
    };
    broker.set_settings(kept).unwrap();
    broker.run_started("run-a", "a");
    broker.lock().ceiling.free = Some(7 * GB);
    let shell = tools::Shell {
        chat: "a".into(),
        agent: None,
        command: "npx vitest run".into(),
        folders: vec![],
        call: Some("t".into()),
        wait: "pc_wait",
        awaited: true,
    };
    let refusal = shell.ask(&broker).unwrap();
    broker.at_gate(refusal.place.unwrap(), true);
    let waits = {
        let broker = broker.clone();
        let most = Duration::from_secs(60);
        tokio::spawn(async move { shell.held(&broker, refusal, most).await.is_none() })
    };
    // A slot is kept for it, and what is free then.
    let kept = |then: u64| {
        let mut state = broker.lock();
        state.ceiling.free = Some(12 * GB);
        broker.grant(&mut state, None, None, Instant::now());
        assert!(state.slots[0].granted.is_some());
        state.ceiling.free = Some(then);
        drop(state);
        broker.publish(broker.snapshot());
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    kept(GB);
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if !broker.snapshot().slots[0].granted {
            break;
        }
    }
    let slot = &broker.snapshot().slots[0];
    assert!(!slot.granted && slot.why == FREE && !waits.is_finished());
    kept(12 * GB);
    let started = tokio::time::timeout(Duration::from_secs(20), waits).await;
    assert!(started.unwrap().unwrap());
}

/// Memory for one came free, and four that waited for it all started.
#[test]
fn those_let_start_together_leave_what_each_will_take() {
    let broker = limited(1);
    broker
        .set_settings(Settings {
            free_gb: Some(8.0),
            ..at_most(6)
        })
        .unwrap();
    broker.lock().ceiling.free = Some(7 * GB);
    for chat in ["a", "b", "c", "d"] {
        broker.run_started(&format!("run-{chat}"), chat);
        assert!(broker
            .gate(chat, "npx vitest run", Some(chat), "pc_wait")
            .is_some());
    }
    let mut state = broker.lock();
    let mut granted = |free: u64| {
        state.ceiling.free = Some(free);
        broker.grant(&mut state, None, None, Instant::now());
        state.slots.iter().filter(|w| w.granted.is_some()).count()
    };
    assert_eq!(granted(9 * GB), 1);
    // Half a gigabyte more than the next needs beside the first.
    assert_eq!(granted(10 * GB), 2);
}

/// A build that would leave too little for the user waits for that. What needs less goes on beside it.
#[test]
fn a_build_that_takes_more_than_is_free_holds_nobody_else() {
    fn twelve_free() -> Option<machine::Reading> {
        Some(machine::Reading {
            memory_available: 12 * GB,
            commit_available: Some(200 * GB),
            ..reading(Instant::now(), vec![])
        })
    }
    let broker = limited(1);
    broker
        .set_settings(Settings {
            free_gb: Some(8.0),
            ..at_most(3)
        })
        .unwrap();
    broker.read_with(twelve_free);
    let folder = tempfile::tempdir().unwrap();
    let here = [folder.path()];
    let kind = build_kind("cargo check", &here).unwrap();
    {
        let mut state = broker.lock();
        state.ceiling.free = Some(12 * GB);
        state.peaks.insert(kind.clone(), vec![7 * GB; 5]);
        state.means.insert(kind, vec![7 * GB; 5]);
    }
    let asks = |chat: &str, command: &str| {
        broker.run_started(&format!("run-{chat}"), chat);
        broker.gate_in(chat, command, &here, Some(chat), "pc_wait")
    };
    assert!(asks("a", "cargo test").is_none());
    let told = asks("b", "cargo check").unwrap();
    assert!(
        told.contains("builds like it usually hold 7.0 GB"),
        "{told}"
    );
    let slot = broker.snapshot().slots.remove(0);
    assert_eq!((slot.why, slot.need), ("kept", Some(8 * GB)));
    // Both other places are free, at the gate and for what hides in a script.
    let mut state = broker.lock();
    assert!(starts(&mut state, &birth("d", 9, "ninja", &[])));
    drop(state);
    assert!(asks("c", "npx vitest run").is_none());
    // A run that waited for a place, and now for memory of its own, keeps none either.
    let mut state = broker.lock();
    state.slots[0].weight = builds::Weight::Run;
    state.slots[0].usual = None;
    (state.slots[0].need, state.slots[0].why) = (64 * GB, BUSY);
    let mut room = Room::new(1, Some(4 * GB), Some(12 * GB), 32);
    room.beside(&Usual::default());
    Broker::grant_slots(&mut state, &mut room, Instant::now());
    assert_eq!(state.slots[0].why, "room");
}

/// A command from Windows into WSL works while its chat on Windows seems to rest: only the whole of WSL at
/// rest says that it does.
#[cfg(windows)]
#[test]
fn what_goes_into_wsl_keeps_its_place_until_nothing_works_there() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let run = "WSL.EXE -d Ubuntu --exec npm run test";
    assert!(broker.gate("a", run, Some("t"), "pc_wait").is_none());
    let mut state = broker.lock();
    let now = Instant::now();
    state.grants[0].at = now.checked_sub(Duration::from_secs(60)).unwrap();
    thought(&mut state, &["a"]);
    assert_eq!(taken(&state), 1);
    state.wsl_machine = Some(rest(now.checked_sub(IDLE_FOR), now));
    assert_eq!(taken(&state), 0);
    drop(state);
    // A workflow's job says at the gate that it runs there, before any program does.
    let broker = limited(1);
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    let job = broker.ticket("workflow:run:job");
    let asks = || broker.gate("workflow:run:job", "pnpm run test:unit", None, "pc_wait");
    assert!(asks().is_none());
    job.inside_wsl();
    assert!(asks().is_some());
}

/// A CLI may run below a launcher that began before all its commands, and two commands of a chat may begin
/// together: each has the place it was given, and no other.
#[test]
fn a_place_goes_to_the_programs_of_the_command_it_was_given_to() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let minute = filetime() - 60 * 10_000_000;
    let (cli, launcher) = ((1, minute), (2, minute + 7));
    let (test, _) = command("t", "npx vitest run");
    let (script, _) = command("s", "bash all.sh");
    for call in [&test, &script] {
        broker.tool("run-a", call);
    }
    assert!(broker
        .gate("a", "npx vitest run", Some(&test.id), "pc_wait")
        .is_none());
    let mut state = broker.lock();
    // A build that a script of the same chat starts is not the tests.
    let hidden = birth("a", 30, "ninja", &[(20, filetime() + 1), launcher, cli]);
    assert!(!starts(&mut state, &hidden));
    let node = "node node_modules/vitest/vitest.mjs run";
    let shell = (10, filetime() + 1);
    assert!(starts(
        &mut state,
        &birth("a", 11, node, &[shell, launcher, cli])
    ));
    assert_eq!(state.grants[0].top, Some(shell));
    // Started by the launcher itself, it is its own first process.
    state.grants[0].top = None;
    let alone = jobs::Birth {
        shell: None,
        ..birth("a", 12, node, &[launcher, cli])
    };
    assert!(starts(&mut state, &alone));
    assert_eq!(state.grants[0].top, Some((12, alone.began)));
}

/// What a command starts beside what it said runs in its place as well, where nothing else of its chat could
/// have started it: a script before its tests waited for a second word of its user, and the tests for that.
#[test]
fn what_a_command_did_not_say_it_starts_runs_in_its_place() {
    for both in [
        "node prep.mjs && cargo test",
        "node prep.mjs; docker build .",
    ] {
        let broker = limited(1);
        runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
        broker.run_started("run-a", "a");
        let (test, _) = command("t", both);
        broker.tool("run-a", &test);
        let asks = || broker.gate("a", both, Some(&test.id), "pc_wait");
        assert!(asks().is_some());
        broker.run_now(&broker.snapshot().slots[0].id).unwrap();
        assert!(asks().is_none());
        // One of a sub-agent's beside it, whose shell would say so.
        broker.tool("run-a", &command("s", "bash sync.sh").0);
        let mut state = broker.lock();
        let shell = (10, filetime() + 1);
        let hidden = jobs::Birth {
            shell: Some(shell),
            shell_line: Some("powershell.exe -Command \"Invoke-Expression $script\"".into()),
            ..birth("a", 12, "ninja", &[(11, shell.1 + 5), shell])
        };
        // What another command left running as it ended is not its.
        let left = jobs::Birth {
            in_progress: false,
            ..hidden.clone()
        };
        assert!(!starts(&mut state, &left), "{both}");
        assert!(starts(&mut state, &hidden), "{both}");
        assert_eq!(state.grants[0].top, Some(shell));
    }
}

/// The line of a command's shell as Claude Code writes it for Git Bash.
pub(super) fn line_of(command: &str) -> Option<String> {
    let quoted = command.replace('"', "\\\"").replace('\'', "'\\\"'\\\"'");
    Some(format!(
        "\"C:\\Program Files\\Git\\bin\\bash.exe\" -c \"source /c/snapshot.sh 2>/dev/null || true && _cc_keep=/c/x && {{ eval '{quoted}' < /dev/null; }} && pwd -P >| /tmp/cwd\""
    ))
}

/// Two commands that begin at once and start the same programs are told apart by what their shells were given,
/// where that says it, and else by what began last.
#[test]
fn a_shell_s_line_says_which_command_it_runs() {
    const TEST: &str = "node node_modules/vitest/vitest.mjs run";
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let piped = "FOO='it is \"x\"' npx vitest run 2>&1 | tail -5";
    let calls = [("s", "bash all.sh"), ("g", "git status"), ("t", piped)];
    let calls = calls.map(|(id, run)| command(id, run));
    for (call, _) in &calls {
        broker.tool("run-a", call);
    }
    let asks = |run: &str, id: &str| broker.gate("a", run, Some(id), "pc_wait");
    assert!(asks(piped, &calls[2].0.id).is_none());
    let of = |pid: u32, shell: (u32, u64), line: Option<String>| jobs::Birth {
        shell_line: line,
        ..birth("a", pid, TEST, &[shell])
    };
    let began = filetime() + 1;
    // The script's tests begin first, or those of a hook of Git's, or of a script that is given the command
    // itself, and by their name they could be the command's.
    let longer = format!("bash twice.sh {piped}");
    broker.tool("run-a", &command("l", &longer).0);
    let mut state = broker.lock();
    for other in ["bash all.sh", "git status", &longer] {
        let other = of(11, (10, began), line_of(other));
        assert!(!starts(&mut state, &other));
        assert_eq!(state.grants[0].top, None);
    }
    assert!(starts(&mut state, &of(21, (20, began), line_of(piped))));
    assert_eq!(state.grants[0].top, Some((20, began)));
    assert!(state.grants[0].sure);
    // What a shell says goes before what was taken for it without that, and nothing after it.
    for (sure, top) in [(false, (20, began)), (true, (10, began))] {
        (state.grants[0].top, state.grants[0].sure) = (Some((10, began)), sure);
        let mut own = of(22, (20, began), line_of(piped));
        own.command = Some("node node_modules/jest/bin/jest.js".into());
        assert_eq!(starts(&mut state, &own), !sure);
        assert_eq!(state.grants[0].top, Some(top));
    }
    // The program of a command whose heavy work runs elsewhere is known all the same.
    (state.grants[0].top, state.grants[0].sure) = (None, false);
    state.grants[0].command = "wsl.exe --exec npx vitest run; ninja".into();
    state.grants[0].names = Some(vec![]);
    let beside = of(
        31,
        (30, began),
        line_of("wsl.exe --exec npx vitest run; ninja"),
    );
    assert!(starts(&mut state, &beside));
    drop(state);

    // Neither shell says anything, and the program of the one that began last comes first.
    let broker = limited(2);
    broker.run_started("run-a", "a");
    for id in ["first", "last"] {
        assert!(broker
            .gate("a", "npx vitest run", Some(id), "pc_wait")
            .is_none());
    }
    let mut state = broker.lock();
    state.grants[0].at_ms -= 10_000;
    let (first, last) = ((10, began - 9 * 10_000_000), (20, filetime() + 1));
    assert!(starts(
        &mut state,
        &of(21, last, Some("powershell.exe -Command \"x\"".into()))
    ));
    assert!(starts(&mut state, &of(11, first, None)));
    let tops = state.grants.iter().map(|grant| (grant.top, grant.sure));
    let tops: Vec<_> = tops.collect();
    assert_eq!(tops, [(Some(first), false), (Some(last), false)]);
}

/// Nobody knows of the first script that it is heavy, but its shell says whose it is: it took a second place
/// once it worked hard, beside the one of its command.
#[test]
fn an_unknown_script_works_in_the_place_of_its_command() {
    let broker = limited(2);
    broker.run_started("run-a", "a");
    let run = "node prep.mjs && npx jest";
    assert!(broker.gate("a", run, Some("t"), "pc_wait").is_none());
    for (pid, line, places) in [(11, line_of(run), 1), (21, line_of("bash other.sh"), 2)] {
        let script = jobs::Birth {
            shell_line: line,
            ..birth("a", pid, "node prep.mjs", &[(pid - 1, filetime() + 1)])
        };
        begins(&broker, &script);
        let mut state = broker.lock();
        let own = state.ceiling.running.last_mut().unwrap();
        let since = own.at;
        let now = since + HARD_AFTER;
        own.works = Some(since);
        own.used = Some(Used { at: now, memory: 0 });
        assert_eq!(Places::now(&state, now).taken(), places);
    }
    // Where the line says nothing, it is so if nothing else could have started it.
    for alone in [true, false] {
        let broker = limited(2);
        broker.run_started("run-a", "a");
        if !alone {
            broker.tool("run-a", &command("s", "node other.mjs").0);
            let mut state = broker.lock();
            let mut calls = state.runs.get_mut("run-a").unwrap().calls.values_mut();
            calls.next().unwrap().silent = true;
        }
        let build = "pwsh Tools/Build.ps1";
        assert!(broker.gate("a", build, Some("t"), "pc_wait").is_none());
        let script = jobs::Birth {
            shell_line: Some("powershell.exe -Command \"Invoke-Expression $script\"".into()),
            ..birth("a", 31, "node prep.mjs", &[(30, filetime() + 1)])
        };
        begins(&broker, &script);
        assert_eq!(broker.lock().grants[0].top.is_some(), alone);
    }
}

/// What nothing tells of here never comes: a build that a script started a while ago took the place of tests in
/// WSL, and of an image that Docker builds.
#[test]
fn a_place_of_what_runs_elsewhere_is_no_program_s_here() {
    for run in ["WSL.EXE -d Ubuntu --exec npm run test", "docker build ."] {
        let broker = limited(1);
        broker.run_started("run-a", "a");
        broker.tool("run-a", &command("s", "bash all.sh").0);
        assert!(
            broker.gate("a", run, Some("t"), "pc_wait").is_none(),
            "{run}"
        );
        let mut state = broker.lock();
        for shell in [filetime() - 60 * 10_000_000, filetime() + 1] {
            assert!(
                !starts(&mut state, &birth("a", 12, "ninja", &[(10, shell)])),
                "{run}"
            );
        }
    }
}

/// Two calls of one agent at once took one place, where its user let one start and the other ran.
#[test]
fn two_calls_at_once_wait_in_a_place_each() {
    let broker = limited(1);
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    broker.run_started("run-a", "a");
    let asks = |command: &str, call: &str| {
        let place = super::super::tests::asks(&broker, "a".into(), command, call);
        place.map(|refusal| refusal.place.unwrap())
    };
    let (play, lint) = ("npx playwright test", "npx eslint .");
    let first = asks(play, "1").unwrap();
    broker.at_gate(first, true);
    let second = asks(lint, "2").unwrap();
    broker.at_gate(second, true);
    assert_ne!(first, second);
    let slots = broker.snapshot().slots;
    let labels: Vec<&str> = slots.iter().map(|slot| slot.label.as_str()).collect();
    assert_eq!(labels, ["`npx playwright test`", "`npx eslint .`"]);
    broker.run_now(&slots[1].id).unwrap();
    assert_eq!(asks(play, "1"), Some(first));
    assert_eq!(asks(lint, "2"), None);
    // One the gate turned back comes again as another call, to its own place.
    assert_eq!(asks(play, "3"), Some(first));
    assert_eq!(broker.snapshot().slots.len(), 1);
    // What its user let start is that and no other command, however the same is written.
    broker.run_now(&broker.snapshot().slots[0].id).unwrap();
    let other = asks("npx jest", "4").unwrap();
    assert_ne!(other, first);
    assert_eq!(asks("npx playwright test --headed", "5"), None);
}

/// Its user let fewer run while a place was kept: that is one too many now.
#[test]
fn a_place_that_was_kept_goes_where_fewer_may_run() {
    let broker = limited(2);
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    runs(&mut broker.lock(), &birth("y", 2, "ninja", &[]), 0);
    broker.run_started("run-a", "a");
    let tests = || broker.gate("a", "npx vitest run", Some("t"), "pc_wait");
    assert!(tests().is_some());
    let mut state = broker.lock();
    ends(&mut state, 1);
    broker.grant(&mut state, None, None, Instant::now());
    assert!(state.slots[0].granted.is_some());
    drop(state);
    broker.set_settings(at_most(1)).unwrap();
    assert!(tests().is_some());
    assert_eq!(taken(&broker.lock()), 1);
}

/// Nor does a workflow's command at the gate go before a program whose chat may be the user's own.
#[test]
fn nothing_of_a_workflow_s_goes_until_it_is_known_whose_the_others_are() {
    let broker = limited(1);
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    let job = "workflow:run:job";
    assert!(broker
        .gate(job, "npx vitest run", Some(job), "pc_wait")
        .is_some());
    let mut state = broker.lock();
    holds(&mut state, &birth("own", 2, "ninja", &[]));
    state.ceiling.aside.remove("own");
    ends(&mut state, 1);
    let now = Instant::now();
    assert_eq!(broker.let_in(&mut state, now).unknown, ["own"]);
    broker.grant(&mut state, None, None, now);
    assert!(state.slots[0].granted.is_none());
    state.ceiling.aside.insert("own".into(), false);
    assert_eq!(broker.let_in(&mut state, now).chats, ["own"]);
}

/// What waited for a place at the gate, and now for the end of a measurement, says so: nobody is offered to
/// run it now.
#[test]
fn what_a_measurement_holds_at_the_gate_says_so() {
    let broker = limited(1);
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    broker.run_started("run-ui", "ui");
    let play = "npx playwright test";
    assert!(broker.gate("ui", play, Some("t"), "pc_wait").is_some());
    let look = || {
        broker.grant(&mut broker.lock(), None, None, Instant::now());
        waits(&broker)
    };
    assert_eq!(look(), [("ui".to_string(), BUSY)]);
    broker.run_started("run-bench", "bench");
    broker.reserve_scoped("run-bench", "bench", "Pass times", None, Scope::Gpu);
    assert_eq!(look(), [("ui".to_string(), COMPUTER)]);
    broker.release("bench").unwrap();
    assert_eq!(look(), [("ui".to_string(), BUSY)]);
}

/// Its end alone was reported of a command, whose place stayed taken for as long as its chat replied.
#[test]
fn a_command_s_end_frees_its_place_though_nothing_said_that_it_ran() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let (test, ended) = command("t", "npx vitest run");
    let asks = || broker.gate("a", "npx vitest run", Some(&test.id), "pc_wait");
    assert!(asks().is_none());
    assert_eq!(taken(&broker.lock()), 1);
    broker.tool("run-a", &ended);
    assert_eq!(taken(&broker.lock()), 0);
}

/// Its user's word is for the command they read, not for another of its agent's of which nothing here tells either.
#[test]
fn what_its_user_started_is_no_other_command() {
    let broker = limited(1);
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    broker.run_started("run-a", "a");
    let asks = |run: &str, id: &str| broker.gate("a", run, Some(id), "pc_wait");
    let tests = "wsl.exe -d Ubuntu --exec npx vitest run";
    assert!(asks(tests, "t").is_some());
    broker.run_now(&broker.snapshot().slots[0].id).unwrap();
    assert!(asks("docker build .", "d").is_some());
    assert!(asks("npx vitest run", "here").is_some());
    assert!(asks(tests, "again").is_none());

    let broker = limited(1);
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    broker.run_started("run-a", "a");
    let asks = |run: &str, id: &str| broker.gate("a", run, Some(id), "pc_wait");
    assert!(asks("npx eslint src", "t").is_some());
    broker.run_now(&broker.snapshot().slots[0].id).unwrap();
    assert!(asks("docker build .; npx eslint src", "d").is_some());
    assert!(asks("npx eslint src --quiet", "again").is_none());
}

/// "Run it now" is one press, wherever the work waited, and holds for a place that is kept already as well: that
/// may go again before its command starts.
#[test]
fn what_its_user_started_at_the_gate_waits_nowhere_else() {
    let broker = limited(1);
    runs(&mut broker.lock(), &birth("other", 1, "ninja", &[]), 0);
    broker.run_started("run-a", "a");
    assert!(broker
        .gate("a", "ninja -j6", Some("t"), "pc_wait")
        .is_some());
    let id = broker.snapshot().slots[0].id.clone();
    broker.run_now(&id).unwrap();
    assert!(broker
        .gate("a", "ninja -j6", Some("t"), "pc_wait")
        .is_none());
    let mut state = broker.lock();
    let own = birth("a", 11, "ninja -j6", &[(10, filetime() + 1)]);
    assert!(starts(&mut state, &own));
    assert_eq!(taken(&state), 2);
    drop(state);

    broker.run_started("run-b", "b");
    let asks = || broker.gate("b", "ninja -j7", Some("u"), "pc_wait");
    assert!(asks().is_some());
    let id = broker.snapshot().slots[0].id.clone();
    broker.lock().slots[0].granted = Some(Instant::now());
    broker.run_now(&id).unwrap();
    assert!(asks().is_none());
}

/// A command whose program waits says nothing: its agent hears why, once, and never of a short wait.
#[test]
fn an_agent_hears_of_a_program_of_its_own_that_waits_long() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let mut state = broker.lock();
    runs(&mut state, &birth("b", 1, "ninja", &[]), 0);
    holds(
        &mut state,
        &birth("a", 2, "cargo test --secret EXAMPLE42", &[]),
    );
    broker.let_in(&mut state, Instant::now());
    drop(state);
    assert!(broker.deliver("a").is_none());
    let mut state = broker.lock();
    let program = &mut state.ceiling.held[0].program;
    program.at = program.at.checked_sub(TOLD_AFTER).unwrap();
    drop(state);
    assert!(broker.deliver("b").is_none() && broker.deliver(sub("a", "one")).is_none());
    let told = broker.deliver("a").unwrap();
    assert!(
        told.contains("What you run (`cargo test`) waits for its turn on this computer")
            && told.contains("no more than 1 builds, tests and checks of chats run at once"),
        "{told}"
    );
    assert!(broker.deliver("a").is_none());
    // Any number may run, and something at the gate goes before it.
    let state = &mut *broker.lock();
    state.bounds.most = 0;
    (state.ceiling.held[0].told, state.ceiling.held[0].why) = (false, TURN);
    let told = held_news(state, "a").remove(0);
    assert!(told.contains("others go before it"), "{told}");
}

/// The page hears that a script counts no more, though only time passed, and what works without a name.
#[tokio::test]
async fn the_window_hears_of_what_only_time_changes() {
    let broker = limited(4);
    broker.read_with(|| Some(reading(Instant::now(), vec![])));
    let rows = || broker.shown.lock().unwrap().len();
    broker.lock().ceiling.hard.insert("node qa.mjs".into());
    let script = birth("a", 5, "node qa.mjs", &[]);
    runs(&mut broker.lock(), &script, 9);
    broker.publish(broker.snapshot());
    assert_eq!(rows(), 1);
    // It did little this time: after ten seconds it needs no place, and its end tells of nothing.
    broker.lock().ceiling.running[0].at -= Duration::from_secs(2);
    assert!(broker.shows_old(&broker.lock(), Instant::now()));
    broker.lock().ceiling.running.clear();
    broker.lock().ticking = true;
    assert!(!broker.tick().await);
    assert_eq!(rows(), 0);
    // It ends before anybody looked again, while the window still shows it.
    runs(&mut broker.lock(), &script, 9);
    broker.publish(broker.snapshot());
    assert_eq!(rows(), 1);
    broker.lock().ceiling.running[0].at -= Duration::from_secs(2);
    broker.lock().ticking = true;
    broker.gone(5);
    for _ in 0..500 {
        if rows() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(rows(), 0);
    // Work that no name tells has a place, and shows as what its chat runs.
    broker.run_started("run-b", "b");
    let (inline, _) = command("i", "node -e 'for (;;) {}'");
    broker.tool("run-b", &inline);
    let busy = Busy {
        since: Instant::now() - Duration::from_secs(20),
        since_ms: epoch_ms() - 20_000,
        long: true,
    };
    broker.lock().ceiling.busy.insert("b".into(), busy);
    assert_eq!(taken(&broker.lock()), 1);
    let heavy = broker.snapshot().heavy.unwrap();
    assert_eq!(heavy.running.len(), 1);
    assert!(heavy.running[0].label.contains("node -e"), "{heavy:?}");
}

/// What waits is called by its own command, whatever else its chat runs.
#[test]
fn what_waits_is_called_by_the_command_it_is_part_of() {
    let broker = limited(3);
    broker.run_started("run-a", "a");
    let runs = ["bash all.sh", "bash more.sh", "npx vitest run & npx jest"];
    for (id, run) in ["s", "m", "t"].iter().zip(runs) {
        broker.tool("run-a", &command(id, run).0);
    }
    assert!(broker.gate("a", runs[2], Some("t"), "pc_wait").is_none());
    let mut state = broker.lock();
    let called = |state: &mut State, pid: u32, line: Option<String>| {
        let birth = jobs::Birth {
            shell_line: line,
            ..birth("a", pid, "ninja", &[(pid - 1, filetime() + 1)])
        };
        let program = program(&birth, Instant::now());
        runs_its_command(state, &program);
        its_command(state, &program)
    };
    for (at, run) in runs.iter().enumerate() {
        let label = called(&mut state, 10 * (at as u32 + 1), line_of(run));
        assert!(label.is_some_and(|label| label.contains(run)), "{run}");
    }
    // Three could have started it, and of those whose shells say nothing one alone.
    assert_eq!(called(&mut state, 40, None), None);
    drop(state);
    let powershell = json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"p",
        "name":"PowerShell","input":{"command":"Invoke-Build"}}]}});
    let mut decoder = crate::protocol::activity::ToolDecoder::default();
    for silent in decoder.decode("claude", &powershell) {
        broker.tool("run-a", &silent);
    }
    let line = || Some("powershell.exe -Command \"Invoke-Expression $script\"".to_string());
    let label = called(&mut broker.lock(), 50, line());
    assert!(label.is_some_and(|label| label.contains("Invoke-Build")));
    // Or a command with a place of which no program is known yet.
    let refused = broker.gate("a", "npx eslint src", Some("e"), "pc_wait");
    assert!(refused.is_none());
    assert_eq!(called(&mut broker.lock(), 60, line()), None);
}

/// A build shows once: by its program where the ceiling follows that, and by its compilers where nothing does.
#[test]
fn a_build_that_is_followed_is_marked_among_the_builds() {
    let named = |pid: u32, parent: u32, name: &str| machine::Process {
        parent,
        name: name.into(),
        ..process((pid, pid.into()), 0)
    };
    let own = [
        named(10, 1, "claude.exe"),
        named(12, 10, "ninja.exe"),
        named(13, 12, "cl.exe"),
        named(14, 10, "cmd.exe"),
        named(15, 14, "cl.exe"),
    ];
    let cli = (10, 10);
    let mut members = family(&[
        (12, &[cli]),
        (13, &[(12, 12), cli]),
        (14, &[cli]),
        (15, &[(14, 14), cli]),
    ]);
    members.chats = (10..16).map(|pid| (pid, "a".to_string())).collect();
    members.roots.insert(10, "a".into());
    let reading = reading(Instant::now(), own.into());
    let owners = machine::Owners::new(&reading, &members, 1);
    let mut state = State::default();
    let followed = jobs::Birth {
        began: 12,
        ..birth("a", 12, "ninja", &[cli])
    };
    runs(&mut state, &followed, 0);
    let builds = running_builds(&state, Some((&reading, &owners)), None);
    note_builds(&mut state, &builds, None);
    let shown = state.building.unwrap().running.into_iter();
    let shown: Vec<_> = shown.map(|one| (one.label, one.in_heavy)).collect();
    let (ninja, own) = ("ninja.exe with 1 compiler", "cmd.exe with 1 compiler");
    assert_eq!(shown, [(ninja.into(), true), (own.into(), false)]);
    // Nor is one by a script that has no place yet, and so no line of its own.
    let mut state = State::default();
    let script = jobs::Birth {
        began: 12,
        ..birth("a", 12, "node compile.mjs", &[cli])
    };
    runs(&mut state, &script, 0);
    let marked = |state: &State| {
        let builds = running_builds(state, Some((&reading, &owners)), None);
        builds.iter().map(|one| one.known).collect::<Vec<_>>()
    };
    assert_eq!(marked(&state), [false, false]);
    state.ceiling.hard.insert("node compile.mjs".into());
    assert_eq!(marked(&state), [true, false]);
}

/// The page shows what runs, whether or not anything waits for it, and other chats' agents read what it is, not
/// what it was given.
#[test]
fn what_runs_shows_by_its_command_to_its_user_and_by_its_name_to_others() {
    let broker = limited(4);
    broker.run_started("run-a", "a");
    let secret = "npx cypress run --env fixture=EXAMPLE42";
    assert!(broker.gate("a", secret, Some("t"), "pc_wait").is_none());
    let heavy = broker.snapshot().heavy.unwrap();
    assert_eq!(heavy.running.len(), 1);
    assert!(heavy.running[0].label.contains("EXAMPLE42") && heavy.running[0].since.is_some());
    let mut state = broker.lock();
    holds(
        &mut state,
        &birth("b", 5, "cargo test --token EXAMPLE42", &[]),
    );
    let text = broker.heavy_text(&state, &in_line(&state, Instant::now()));
    assert!(
        text.contains("`cypress run`") && text.contains("`cargo test`"),
        "{text}"
    );
    assert!(!text.contains("EXAMPLE42"), "{text}");
}

/// A checker that waits is no build, and is not said to wait for a build slot.
#[test]
fn what_waits_for_a_place_is_told_apart_from_the_builds() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let gate = |chat: &str, command: &str| broker.gate(chat, command, Some(chat), "pc_wait");
    assert!(gate("a", "npx vitest run").is_none());
    broker.run_started("run-b", "b");
    assert!(gate("b", "npx eslint . --token EXAMPLE42").is_some());
    let told = broker.status("c", None);
    assert!(!told.contains("Builds of chats now"), "{told}");
    assert!(told.contains("waits for a place (1 in line"), "{told}");
    broker.run_started("run-d", "d");
    assert!(gate("d", "cargo build").is_some());
    let told = broker.status("c", None);
    let (places, builds) = told.split_once("Builds of chats now").unwrap();
    assert!(
        places.contains("(1 in line") && builds.contains("(2 in line"),
        "{told}"
    );
    // By its program: a password may stand in a command.
    assert!(
        places.contains("`eslint`") && !builds.contains("eslint"),
        "{told}"
    );
    assert!(!told.contains("EXAMPLE42"), "{told}");
    assert!(
        builds.contains("waits for a slot") && builds.contains("cargo build"),
        "{told}"
    );
    // What a measurement holds waits as well, though nothing runs, and each says so.
    broker.run_ended("run-a");
    broker.lock().grants.clear();
    holds(&mut broker.lock(), &birth("e", 9, "ninja", &[]));
    broker.run_started("run-bench", "bench");
    broker.reserve("run-bench", "bench", "Pass times", None);
    broker.grant(&mut broker.lock(), None, None, Instant::now());
    assert_eq!(broker.lock().slots[0].why, COMPUTER);
    broker.let_in(&mut broker.lock(), Instant::now());
    let told = broker.status("c", None);
    assert!(
        told.contains("`eslint` waits for the measurement to end"),
        "{told}"
    );
    assert!(
        told.contains("(id d) waits for the measurement to end"),
        "{told}"
    );
    assert!(
        told.contains("Held until the measurement ends: another chat: `ninja`"),
        "{told}"
    );
    assert!(
        !told.contains("waits for a slot") && !told.contains("until there is a place"),
        "{told}"
    );
    // And what waits for memory names that.
    broker.release("bench").unwrap();
    let mut state = broker.lock();
    (state.bounds.keep, state.ceiling.free) = (8 * GB, Some(GB));
    // The one held at its birth has the place by now, and ends.
    state.ceiling.running.clear();
    broker.grant(&mut state, None, None, Instant::now());
    drop(state);
    let told = broker.status("c", None);
    assert_eq!(
        told.matches("waits until more memory is free").count(),
        2,
        "{told}"
    );
}

/// A checker takes no memory: a game that waits behind one starts with it, as soon as there is a place for each.
#[test]
fn a_checker_that_starts_leaves_the_memory_to_what_starts_with_it() {
    let broker = limited(2);
    for pid in [1, 2] {
        runs(&mut broker.lock(), &birth("x", pid, "ninja", &[]), 60);
    }
    let game = "UnrealEditor.exe Game.uproject -game";
    for (chat, command) in [("a", "npx eslint ."), ("b", game)] {
        broker.run_started(&format!("run-{chat}"), chat);
        assert!(broker.gate(chat, command, Some(chat), "pc_wait").is_some());
    }
    let mut state = broker.lock();
    ends(&mut state, 1);
    ends(&mut state, 2);
    let now = Instant::now();
    let found = machine::Reading {
        commit_available: Some(6 * GB),
        ..reading(now, vec![])
    };
    let members = jobs::Members::default();
    let owners = machine::Owners::new(&found, &members, 1);
    broker.grant(&mut state, Some(&found), Some(&owners), now);
    assert!(state.slots.iter().all(|wait| wait.granted.is_some()));
}

/// Of two commands one agent waits with, it hears which may run and which still waits: it ran the other, and was
/// turned back again.
#[tokio::test]
async fn an_agent_hears_which_of_its_commands_has_a_place() {
    let broker = limited(1);
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    broker.run_started("run-a", "a");
    // The gate holds both at once, and then turns both back. They begin alike.
    let both = [("cd app\nnpx eslint .", "1"), ("cd app\nnpx jest", "2")];
    let places = both.map(|(command, call)| {
        let refused = super::super::tests::asks(&broker, "a".into(), command, call);
        let place = refused.unwrap().place.unwrap();
        broker.at_gate(place, true);
        place
    });
    for place in places {
        broker.at_gate(place, false);
    }
    let mut state = broker.lock();
    ends(&mut state, 1);
    broker.grant(&mut state, None, None, Instant::now());
    let granted: Vec<bool> = state.slots.iter().map(|w| w.granted.is_some()).collect();
    assert_eq!(granted, [true, false]);
    drop(state);
    let told = broker.deliver("a").unwrap();
    assert!(
        told.contains("There is a place for your command (`npx eslint .`)"),
        "{told}"
    );
    let still = broker.wait_status("a".into(), false);
    assert!(
        still.contains("Your command (`npx jest`) still waits for a place"),
        "{still}"
    );
}

/// A program that waited shows as running at once, where its wait stood: what begins at once shows only after
/// a moment, so its row was gone for that long.
#[test]
fn what_waited_is_told_as_that_once_it_runs() {
    let broker = limited(1);
    broker.run_started("run-a", "a");
    runs(&mut broker.lock(), &birth("x", 1, "ninja", &[]), 0);
    holds(&mut broker.lock(), &birth("y", 2, "ninja", &[]));
    assert!(broker
        .gate("a", "npx vitest run", Some("t"), "pc_wait")
        .is_some());
    // One that waited a moment alone never showed.
    let since = Instant::now().checked_sub(SHOWN_AFTER).unwrap();
    broker.lock().ceiling.held[0].program.at = since;
    broker.lock().slots[0].since = since;
    let waited = || {
        let running = broker.snapshot().heavy.unwrap().running.into_iter();
        let running = running.map(|one| (one.conversation_id.unwrap(), one.waited));
        running.collect::<Vec<_>>()
    };
    assert_eq!(waited(), [("x".to_string(), false)]);
    let next = |pid: u32| {
        let mut state = broker.lock();
        ends(&mut state, pid);
        broker.let_in(&mut state, Instant::now());
        broker.grant(&mut state, None, None, Instant::now());
    };
    next(1);
    assert_eq!(waited(), [("y".to_string(), true)]);
    next(2);
    // It stood there until its agent came for the place, however early that was kept for it.
    broker.lock().slots[0].granted = Some(since);
    assert!(broker
        .gate("a", "npx vitest run", Some("t"), "pc_wait")
        .is_none());
    assert_eq!(waited(), [("a".to_string(), true)]);
}

/// A workflow's step has a time limit of its own, of which waiting for a place is no part.
#[test]
fn how_long_a_workflow_s_job_stood_still_is_told() {
    let broker = limited(1);
    let job = "workflow:run:job";
    let mut state = broker.lock();
    holds(&mut state, &birth(job, 5, "ninja", &[]));
    holds(&mut state, &birth(job, 6, "ninja", &[]));
    let begun = Instant::now().checked_sub(Duration::from_secs(40)).unwrap();
    state.ceiling.stands(job, begun);
    drop(state);
    let about = |seconds: u64| {
        let stood = broker.stood(job).as_secs();
        assert!((seconds..seconds + 5).contains(&stood), "{stood}");
    };
    about(40);
    // Two at once are one wait, and it ends with the last of them.
    broker.run_now(&broker.snapshot().slots[0].id).unwrap();
    broker.lock().ceiling.stood.get_mut(job).unwrap().1 = Some(begun);
    about(40);
    broker.run_now(&broker.snapshot().slots[0].id).unwrap();
    let after = broker.stood(job);
    assert!(after.as_secs() >= 40);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(broker.stood(job), after);
    assert_eq!(broker.stood("another"), Duration::ZERO);
}

/// What draws waits for the end of a measurement of the GPU, though its place is free.
#[test]
fn a_measurement_holds_what_waits_and_its_own_chat_goes_first() {
    let broker = limited(1);
    broker.run_started("run-bench", "bench");
    broker.reserve_scoped("run-bench", "bench", "Pass times", None, Scope::Gpu);
    assert!(broker.lock().queue[0].opened.is_some());
    runs(&mut broker.lock(), &birth("other", 1, "ninja", &[]), 0);
    let node = "node node_modules/playwright/cli.js test";
    holds(&mut broker.lock(), &birth("ui", 2, node, &[]));
    holds(&mut broker.lock(), &birth("api", 3, "ninja", &[]));
    let mut state = broker.lock();
    ends(&mut state, 1);
    broker.let_in(&mut state, Instant::now());
    assert_eq!(running(&state), ["api"]);
    ends(&mut state, 3);
    broker.let_in(&mut state, Instant::now());
    assert!(running(&state).is_empty());
    assert_eq!(state.ceiling.held[0].why, COMPUTER);
    let id = format!("{HEAVY}{}", state.ceiling.held[0].id);
    assert!(!starts(&mut state, &birth("ui", 4, node, &[])));
    drop(state);
    assert!(broker
        .run_now(&id)
        .unwrap_err()
        .contains("reserved for a measurement"));
    // Its own work waits like any other's, but first in line, before its window opens too.
    let mut state = broker.lock();
    runs(&mut state, &birth("other", 5, "ninja", &[]), 0);
    assert!(!starts(&mut state, &birth("bench", 7, "ninja", &[])));
    state.queue[0].opened = None;
    state.queue[0].holding = Some(Instant::now());
    assert!(!starts(&mut state, &birth("bench", 7, "ninja", &[])));
    holds(&mut state, &birth("bench", 6, "ninja", &[]));
    ends(&mut state, 5);
    broker.let_in(&mut state, Instant::now());
    assert_eq!(running(&state), ["bench"]);
}

/// The owner agreed to one limit for all heavy work: what a chat measures is bound by both, by its programs as by
/// its commands, also where others build beside a measurement of the GPU. It goes first in line.
#[test]
fn what_a_chat_measures_is_bound_as_all_heavy_work() {
    let broker = limited(2);
    runs(&mut broker.lock(), &birth("other", 1, "ninja", &[]), 60);
    broker.run_started("run-bench", "bench");
    broker.reserve_scoped("run-bench", "bench", "Pass times", None, Scope::Gpu);
    assert!(broker.lock().queue[0].opened.is_some());
    let gate = |command: &str| broker.gate("bench", command, Some(command), "pc_wait");
    assert!(gate("npx tsc").is_none());
    assert!(gate("npx vitest run")
        .unwrap()
        .contains("as may at once (2)"));
    let mut state = broker.lock();
    assert!(!starts(&mut state, &birth("bench", 2, "ninja", &[])));
    // Before one that came earlier.
    state.slots.clear();
    holds(&mut state, &birth("ui", 3, "ninja", &[]));
    holds(&mut state, &birth("bench", 4, "ninja", &[]));
    ends(&mut state, 1);
    broker.let_in(&mut state, Instant::now());
    assert_eq!(running(&state), ["bench"]);
    // Nor does it go into the memory that stays for the user.
    state.ceiling.held.clear();
    state.bounds = Bounds {
        most: 9,
        keep: 8 * GB,
    };
    state.ceiling.free = Some(7 * GB);
    assert!(!starts(&mut state, &birth("bench", 5, "ninja", &[])));
    drop(state);
    assert!(gate("npx eslint .")
        .unwrap()
        .contains("stays free for the user"));
}

/// A workflow's job is one by its name: nobody has to look for whose it is, nor keep that.
#[test]
fn whose_a_workflow_s_job_is_its_name_says() {
    let broker = limited(1);
    let asked = Arc::new(Mutex::new(vec![]));
    let heard = asked.clone();
    broker.set_aside(Box::new(move |chat| {
        heard.lock().unwrap().push(chat.to_string());
        false
    }));
    let job = "workflow:run:job";
    for chat in [job, "own"] {
        assert!(
            broker
                .gate(chat, "npx vitest run", Some(chat), "pc_wait")
                .is_some()
                == (chat == "own")
        );
    }
    assert_eq!(*asked.lock().unwrap(), ["own"]);
    assert_eq!(rank_of(&broker.lock(), job), Some(LAST));
}

fn process(id: (u32, u64), cpu_ms: u64) -> machine::Process {
    machine::Process {
        pid: id.0,
        parent: 0,
        name: "x.exe".into(),
        cpu_ms,
        memory: GB,
        private: 0,
        began: id.1,
        system: false,
        wants: None,
    }
}
fn reading(at: Instant, processes: Vec<machine::Process>) -> machine::Reading {
    machine::Reading {
        at,
        busy_ms: 0,
        total_ms: 0,
        memory_total: 64 * GB,
        memory_available: 32 * GB,
        commit_available: None,
        cores: 32,
        processes,
    }
}
/// `child` was started by what stands `above` it, as a chat's job tells.
fn family(pairs: &[(u32, &[(u32, u64)])]) -> jobs::Members {
    let mut members = jobs::Members::default();
    for (child, above) in pairs {
        let above = above.iter().map(|(pid, began)| jobs::Ancestor {
            pid: *pid,
            began: *began,
            msys: false,
        });
        members.above.insert(*child, above.collect());
    }
    members
}

#[test]
fn a_program_that_does_nothing_gives_its_place_and_takes_it_back_as_it_works() {
    let start = Instant::now();
    let at = |seconds: u64| start + Duration::from_secs(seconds);
    let own = birth("a", 1, "ninja", &[]);
    let (id, child) = ((1, own.began), (2, own.began + 1));
    let members = family(&[(2, &[id])]);
    let mut state = State::default();
    state.ceiling.running.push(program(&own, start));
    let look = |state: &mut State, seconds: u64, used: u64| {
        let processes = vec![process(id, 50), process(child, used)];
        let reading = reading(at(seconds), processes);
        state.ceiling.read(&reading, &members);
        Places::now(state, at(seconds)).taken()
    };
    // What it started counts as its own: its child works, then nothing does.
    assert_eq!(look(&mut state, 2, 1000), 1);
    assert_eq!(look(&mut state, 4, 3000), 1);
    assert_eq!(look(&mut state, 6, 3010), 1);
    assert_eq!(look(&mut state, 12, 3020), 1);
    assert_eq!(look(&mut state, 16, 3030), 0);
    assert_eq!(look(&mut state, 18, 5000), 1);
    // Readings that found it at rest for two seconds say nothing of the minute after them.
    assert_eq!(look(&mut state, 20, 5000), 1);
    assert_eq!(Places::now(&state, at(80)).taken(), 1);
    // Nor do they say what it did while nobody looked.
    assert_eq!(look(&mut state, 80, 57_000), 1);
    assert_eq!(look(&mut state, 82, 59_000), 1);
    // It ended, and its child works on: that keeps the place until it is done as well.
    let (ended, waited) = state.ceiling.ended(1, &[child]);
    assert!(!ended && waited.is_none());
    assert_eq!(Places::now(&state, at(83)).taken(), 1);
    let below = |seconds: u64, used: u64| reading(at(seconds), vec![process(child, used)]);
    state.ceiling.read(&below(84, 61_000), &members);
    assert_eq!(Places::now(&state, at(84)).taken(), 1);
    state.ceiling.read(&reading(at(86), vec![]), &members);
    assert!(state.ceiling.running.is_empty() && !state.ceiling.at_work());
}

/// On a computer full of its user's own programs what chats run gets next to no processor, and is not at rest
/// for that: each would have given its place to the next, and all of them waited for the processor together.
#[test]
fn what_gets_no_processor_keeps_its_place() {
    let start = Instant::now();
    let at = |seconds: u64| start + Duration::from_secs(seconds);
    let own = birth("a", 1, "ninja", &[]);
    let mut members = jobs::Members::default();
    members.chats.insert(1, "a".into());
    let mut state = State::default();
    state.ceiling.running.push(program(&own, start));
    let look = |state: &mut State, seconds: u64, waiting: u32| {
        let own = machine::Process {
            wants: Some(machine::Wants { all: 1, waiting }),
            ..process((1, own.began), 50)
        };
        state
            .ceiling
            .read(&reading(at(seconds), vec![own]), &members);
        Places::now(state, at(seconds)).taken()
    };
    for seconds in [2, 4, 8, 12, 16, 20, 24] {
        assert_eq!(look(&mut state, seconds, 1), 1, "{seconds}");
    }
    assert!(state.ceiling.starves.contains_key("a"));
    // With a processor to itself it does nothing.
    assert_eq!(
        [26, 30, 34].map(|seconds| look(&mut state, seconds, 0)),
        [1, 1, 0]
    );
    assert!(state.ceiling.starves.is_empty());

    let script_of = |line: &str| birth("a", 1, line, &[]);
    // Nor does a script that is known, with all it starts, though it is young no more.
    let all = birth("a", 1, "node all.mjs", &[]);
    let above = [(1, all.began)];
    let parts = [2, 3].map(|pid| birth("a", pid, "node part.mjs", &above));
    let hard = ["node all.mjs", "node part.mjs"].map(String::from);
    state.ceiling.hard.extend(hard);
    state.ceiling.running = vec![program(&all, at(40))];
    state
        .ceiling
        .running
        .extend(parts.iter().map(|part| program(part, at(46))));
    let family = family(&[(2, &above), (3, &above)]);
    let look = |state: &mut State, seconds: u64, waiting: u32, used: u64| {
        let own = [&all]
            .into_iter()
            .chain(&parts)
            .map(|one| machine::Process {
                wants: Some(machine::Wants { all: 1, waiting }),
                ..process((one.pid, one.began), used)
            });
        state
            .ceiling
            .read(&reading(at(seconds), own.collect()), &family);
        Places::now(state, at(seconds)).taken()
    };
    for seconds in [48, 50, 52, 56, 60, 70, 80] {
        assert_eq!(look(&mut state, seconds, 1, 50), 1, "{seconds}");
    }
    // It has its place on as it gets the processor again, and none once it does nothing with it.
    assert_eq!(look(&mut state, 82, 0, 4000), 1);
    assert_eq!(look(&mut state, 84, 0, 4000), 0);

    // Nor does one that nobody knew, once it had worked hard.
    state.ceiling = Ceiling::default();
    state.ceiling.running = vec![program(&script_of("node new.mjs"), at(100))];
    let look = |state: &mut State, seconds: u64, waiting: u32, used: u64| {
        let own = state.ceiling.running[0].id();
        let own = machine::Process {
            wants: Some(machine::Wants { all: 1, waiting }),
            ..process(own, used)
        };
        state
            .ceiling
            .read(&reading(at(seconds), vec![own]), &members);
        Places::now(state, at(seconds)).taken()
    };
    let works = [(102, 0, 3000), (104, 0, 6000), (106, 0, 9000)];
    let works = works.map(|(at, waiting, used)| look(&mut state, at, waiting, used));
    assert_eq!(works, [0, 0, 1]);
    let starves = [108, 112, 118, 124].map(|at| look(&mut state, at, 1, 9000));
    assert_eq!((starves, look(&mut state, 126, 0, 9000)), ([1; 4], 0));

    // Nor does it say that a script does little.
    let script = script_of("node qa.mjs");
    for waiting in [1, 0] {
        state.ceiling.running = vec![program(&script, at(40))];
        state.ceiling.hard = HashSet::from(["node qa.mjs".to_string()]);
        let run = machine::Process {
            wants: Some(machine::Wants { all: 1, waiting }),
            ..process((1, script.began), 50)
        };
        state.ceiling.read(&reading(at(42), vec![run]), &members);
        ends(&mut state, 1);
        assert_eq!(state.ceiling.hard.len(), waiting as usize);
    }

    // What it started works on without it, though that gets nothing.
    let child = (2, own.began + 1);
    let mut members = self::family(&[(2, &[(1, own.began)])]);
    members.chats.extend([(1, "a".into()), (2, "a".into())]);
    // A workflow's command is work itself, which a chat's CLI is not.
    members.roots.insert(1, "a".into());
    for (waiting, stays) in [(1, true), (0, false)] {
        state.ceiling = Ceiling::default();
        state.ceiling.running = vec![program(&own, at(90))];
        let starved = machine::Process {
            wants: Some(machine::Wants { all: 1, waiting }),
            ..process(child, 50)
        };
        let both = vec![process((1, own.began), 50), starved];
        state.ceiling.read(&reading(at(92), both), &members);
        let (gone, _) = state.ceiling.ended(1, &[child]);
        assert_eq!(!gone, stays);
    }
    for command in [false, true] {
        members.commands = HashSet::from_iter(command.then_some(1));
        state.ceiling = Ceiling::default();
        let shell = machine::Process {
            wants: Some(machine::Wants { all: 1, waiting: 1 }),
            ..process((1, own.began), 50)
        };
        state.ceiling.read(&reading(at(94), vec![shell]), &members);
        assert_eq!(state.ceiling.starves.contains_key("a"), command);
    }

    // So does the place of a command, by the work of its chat.
    let broker = limited(1);
    broker.run_started("run-a", "a");
    let asks = |id: &str| broker.gate("a", "npx vitest run", Some(id), "pc_wait");
    assert!(asks("t").is_none());
    let mut state = broker.lock();
    state.grants[0].at -= Duration::from_secs(40);
    thought(&mut state, &["a"]);
    state.ceiling.starves.insert("a".into(), Instant::now());
    assert_eq!(taken(&state), 1);
    state.ceiling.starves.clear();
    assert_eq!(taken(&state), 0);
}

/// A chat that lands has not stalled where its work is held here or gets no processor: its turn would have gone
/// to the next, which waits for the same.
#[tokio::test]
async fn what_is_kept_back_here_has_not_stalled() {
    let broker = limited(1);
    let key = named::key("landing:somewhere");
    for chat in ["lands", "next"] {
        let run = format!("run-{chat}");
        broker.run_started(&run, chat);
        broker.take_turn(&run, chat, &key, "the landing of somewhere", true, "Push");
    }
    broker.tool("run-lands", &command("t", "cargo test").0);
    let quiet = HashMap::from([("lands".to_string(), 0.02)]);
    let start = Instant::now();
    let stalls = |hour: u64| {
        let from = start + Duration::from_secs(hour * 3600);
        broker.watch_at(Some(&quiet), &[], from);
        broker.watch_at(Some(&quiet), &[], from + STALL_WARN);
        broker.snapshot().turns[0].stalled_at.is_some()
    };
    holds(&mut broker.lock(), &birth("lands", 5, "ninja", &[]));
    assert!(!stalls(1));
    broker.lock().ceiling.held.clear();
    broker.lock().ceiling.starves.insert("lands".into(), start);
    assert!(!stalls(2));
    broker.lock().ceiling.starves.clear();
    assert!(stalls(3));
    if cfg!(windows) {
        // Nor does anything here tell what a command does inside WSL.
        let run = "wsl.exe -d Ubuntu --exec cargo test";
        assert!(broker.gate("lands", run, Some("w"), "pc_wait").is_none());
        assert!(!stalls(4));
    }
    assert_eq!(broker.snapshot().turns[0].conversation_id, "lands");
}

/// Most of what overloads the computer hides in scripts: each counts once it keeps a core busy, and waits for
/// a place from its next run on.
#[test]
fn a_script_is_known_by_what_its_last_run_did() {
    let start = Instant::now();
    let mut state = State::default();
    state.bounds.most = 1;
    // Runs it for eight seconds, each time a minute later, with a browser that uses so much of a core each
    // second. How many places it had taken after each reading.
    let runs_it = |state: &mut State, pid: u32, line: &str, a_second: u64| {
        let start = start + Duration::from_secs(6 * u64::from(pid));
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let own = birth("a", pid, line, &[]);
        let (id, browser) = ((pid, own.began), (pid + 1, own.began + 1));
        let members = family(&[(pid + 1, &[id])]);
        state.ceiling.running.push(program(&own, start));
        let taken = [2, 4, 6, 8].map(|seconds| {
            let used = process(browser, a_second * seconds);
            let reading = reading(at(seconds), vec![process(id, 20), used]);
            state.ceiling.read(&reading, &members);
            Places::now(state, at(seconds)).taken()
        });
        ends(state, pid);
        taken
    };
    let next = |state: &State, line: &str| {
        let hard = &state.ceiling.hard;
        hard.contains(
            program(&birth("b", 9, line, &[]), start)
                .script
                .as_ref()
                .unwrap(),
        )
    };
    assert_eq!(runs_it(&mut state, 10, "node qa.mjs", 200), [0; 4]);
    assert!(!next(&state, "node qa.mjs"));
    // Four and a half cores.
    assert_eq!(runs_it(&mut state, 20, "node qa.mjs", 4500), [0, 0, 1, 1]);
    assert!(next(&state, "node qa.mjs") && !next(&state, "node qa.mjs status"));
    // It takes its place from the start, and gives it up where it does little this time.
    assert_eq!(runs_it(&mut state, 30, "node qa.mjs", 200), [1; 4]);
    assert!(!next(&state, "node qa.mjs"));

    // Two of one chat are two, and one waits where it is a command's, not where its CLI starts it for itself.
    state.ceiling.hard.insert("node qa.mjs".into());
    let broker = limited(1);
    std::mem::swap(&mut *broker.lock(), &mut state);
    broker.lock().bounds.most = 1;
    begins(&broker, &birth("a", 40, "node qa.mjs", &[]));
    begins(&broker, &birth("a", 50, "node qa.mjs", &[]));
    // Neither is a process of this computer, so none could be held.
    assert_eq!(taken(&broker.lock()), 2);
    let own = jobs::Birth {
        shell: None,
        ..birth("c", 60, "node qa.mjs", &[])
    };
    let state = &mut *broker.lock();
    assert!(starts(state, &own));
    assert!(!starts(state, &birth("c", 61, "node qa.mjs", &[])));
    // Another script that only starts it hides it from nobody, unless that has a place itself.
    state.ceiling.running.clear();
    runs(state, &birth("x", 69, "ninja", &[]), 0);
    let launch = birth("c", 70, "node launch.mjs", &[]);
    runs(state, &launch, 0);
    let above = [(70, launch.began)];
    let known = birth("c", 71, "node qa.mjs", &above);
    assert!(!starts(state, &known));
    state.ceiling.hard.insert("node launch.mjs".into());
    assert!(starts(state, &known));
    runs(state, &known, 0);
    assert_eq!(taken(state), 2);
    // A build it starts needs one of its own, but for one that only the script waits for, whichever of the
    // scripts and the build began first.
    let more = birth("c", 72, "node qa.mjs", &above);
    assert!(starts(state, &more));
    runs(state, &more, 0);
    let build = birth("c", 73, "ninja", &above);
    assert!(!starts(state, &build));
    runs(state, &build, 0);
    assert_eq!(taken(state), 3);
    ends(state, 71);
    ends(state, 72);
    assert_eq!(taken(state), 2);
    state.ceiling.hard.insert("node qa.mjs".into());
    assert!(!starts(state, &known));
}

/// What a script starts works for it: many that each do little are heavy together, and its last run says so.
#[test]
fn a_script_s_work_is_that_of_the_scripts_it_starts() {
    let start = Instant::now();
    let mut state = State::default();
    let all = birth("a", 1, "node all.mjs", &[]);
    let above = [(1, all.began)];
    let parts = [2, 3, 4].map(|pid| birth("a", pid, "node part.mjs", &above));
    for birth in [&all].into_iter().chain(&parts) {
        state.ceiling.running.push(program(birth, start));
    }
    let members = family(&[(2, &above), (3, &above), (4, &above)]);
    for seconds in [2, 4, 6, 8] {
        let own = [&all].into_iter().chain(&parts);
        let used = |pid: u32| if pid == 1 { 20 } else { 600 * seconds };
        let processes = own.map(|one| process((one.pid, one.began), used(one.pid)));
        let reading = reading(start + Duration::from_secs(seconds), processes.collect());
        state.ceiling.read(&reading, &members);
    }
    assert_eq!(
        Places::now(&state, start + Duration::from_secs(8)).taken(),
        1
    );
    for one in parts.iter().chain([&all]) {
        ends(&mut state, one.pid);
    }
    let hard: Vec<&str> = state.ceiling.hard.iter().map(String::as_str).collect();
    assert_eq!(hard, ["node all.mjs"]);
}

/// What a script starts that is heavy by its name counts by itself, and the script not meanwhile: it waits
/// for that.
#[test]
fn what_a_script_starts_runs_in_its_place() {
    let mut state = State::default();
    state.bounds.most = 1;
    state.ceiling.hard.insert("node all.mjs".into());
    let script = birth("a", 1, "node all.mjs", &[]);
    assert!(starts(&mut state, &script));
    runs(&mut state, &script, 0);
    let above = [(1, script.began)];
    let first = birth("a", 2, "ninja", &above);
    assert!(starts(&mut state, &first));
    runs(&mut state, &first, 0);
    assert_eq!(taken(&state), 1);
    // The second at once takes another.
    let second = birth("a", 3, "ninja", &above);
    assert!(!starts(&mut state, &second));
    // What a heavy program starts is part of it, and another script that a script starts waits for nothing.
    let part = birth("a", 4, "ninja", &[(2, first.began), (1, script.began)]);
    assert!(covered(&state, &part));
    let helper = birth("a", 5, "node part.mjs", &above);
    assert!(starts(&mut state, &helper));
    assert!(!covered(&state, &second));
    // Another process that took its id later is not it.
    let other = birth("a", 6, "ninja", &[(2, first.began + 7)]);
    assert!(!covered(&state, &other));
    // A server it left running does nothing: the script counts for itself again.
    let now = Instant::now();
    let rested = Used { at: now, memory: 0 };
    let server = &mut state.ceiling.running[1];
    (server.used, server.rests) = (Some(rested), now.checked_sub(IDLE_FOR));
    assert_eq!(running(&state).len(), 2);
    assert_eq!(taken(&state), 1);
    let counted = state.ceiling.counted(None, now);
    assert!(counted.iter().all(|one| one.script.is_some()));
}

/// As the gate tells of a command: an engine that shows no picture leaves a measurement of the GPU alone.
#[test]
fn what_draws_is_told_by_all_it_was_given() {
    let editor = r#""D:\UE\Engine\Binaries\Win64\UnrealEditor-Cmd.exe" game.uproject"#;
    let draws = |line: &str, name: &str| {
        let birth = jobs::Birth {
            name: name.into(),
            command: Some(line.into()),
            ..birth("a", 1, "x", &[])
        };
        program(&birth, Instant::now()).renders
    };
    assert!(draws(editor, "UnrealEditor-Cmd.exe"));
    assert!(!draws(
        &format!("{editor} -nullrhi"),
        "UnrealEditor-Cmd.exe"
    ));
    let node = r#""C:\Program Files\nodejs\node.exe" "C:\a\node_modules"#;
    assert!(draws(
        &format!(r#"{node}\@playwright\test\cli.js" test"#),
        "node.exe"
    ));
    assert!(!draws(
        &format!(r#"{node}\vitest\vitest.mjs" run"#),
        "node.exe"
    ));
}

#[test]
fn work_no_name_tells_counts_once_it_keeps_a_core_busy() {
    let start = Instant::now();
    let at = |seconds: u64| start + Duration::from_secs(seconds);
    let mut state = State::default();
    let look = |state: &mut State, seconds: u64, cores: f64| {
        let work = HashMap::from([("a".to_string(), cores)]);
        let reading = reading(at(seconds), vec![]);
        let none = jobs::Members::default();
        state.ceiling.read(&reading, &none);
        state
            .ceiling
            .hears(reading.at, &work, &HashMap::new(), &HashSet::new());
        Places::now(state, at(seconds)).taken()
    };
    assert_eq!(look(&mut state, 0, 4.0), 0);
    assert_eq!(look(&mut state, 6, 4.0), 1);
    // For as long as it keeps at least half of one.
    assert_eq!(look(&mut state, 8, 0.6), 1);
    assert!(state.ceiling.at_work());
    assert_eq!(look(&mut state, 10, 0.1), 0);
    assert_eq!(look(&mut state, 12, 4.0), 0);
    assert_eq!(look(&mut state, 18, 4.0), 1);
    // A build that ends was what kept it busy: the next one starts at once, not with the next reading.
    runs(&mut state, &birth("a", 5, "ninja", &[]), 0);
    assert_eq!(taken(&state), 1);
    ends(&mut state, 5);
    assert_eq!(taken(&state), 0);
    // It ran on below that: it counts again as soon as readings tell.
    assert_eq!(look(&mut state, 20, 1.5), 0);
    assert_eq!(look(&mut state, 26, 1.5), 1);
}

/// It counts beside what a name tells of as well: a computation had its place and gave it away as its chat
/// began to test, while it worked on. What a command that has a place does later is that command's.
#[test]
fn work_no_name_tells_counts_beside_a_command() {
    let broker = limited(3);
    broker.run_started("run-a", "a");
    broker.tool("run-a", &command("i", "node -e 'for (;;) {}'").0);
    let start = Instant::now();
    let look = |seconds: u64, cores: f64| {
        let at = start + Duration::from_secs(seconds);
        let work = HashMap::from([("a".to_string(), cores)]);
        let (reading, none) = (reading(at, vec![]), jobs::Members::default());
        let mut state = broker.lock();
        state.ceiling.read(&reading, &none);
        state.ceiling.hears(at, &work, &work, &HashSet::new());
        let rows = with_places(&state, at);
        assert_eq!(rows.len(), Places::now(&state, at).taken());
        // Nothing changed, so the window hears nothing.
        std::thread::sleep(Duration::from_millis(3));
        assert_eq!(rows, with_places(&state, at));
        rows.into_iter().map(|row| row.label).collect::<Vec<_>>()
    };
    let named = |rows: &[String], one: &str| rows.iter().filter(|row| row.contains(one)).count();
    look(0, 2.7);
    let alone = look(6, 2.7);
    assert_eq!((alone.len(), named(&alone, "node -e")), (1, 1), "{alone:?}");
    let asks = |run: &str, id: &str| broker.gate("a", run, Some(id), "pc_wait");
    assert!(asks("npx vitest run", "t").is_none());
    let both = look(8, 2.7);
    assert_eq!((both.len(), named(&both, "node -e")), (2, 1), "{both:?}");
    // It keeps it while it gets no processor and still runs.
    {
        let mut state = broker.lock();
        state.ceiling.starves.insert("a".into(), start);
        for (runs, kept) in [("a", 1), ("b", 0)] {
            let runs = HashSet::from([runs.to_string()]);
            let none = HashMap::new();
            state
                .ceiling
                .hears(start + Duration::from_secs(9), &none, &none, &runs);
            assert_eq!(state.ceiling.beside.len(), kept);
        }
        state.ceiling.starves.clear();
    }
    // Nothing worked as this command began: what does now may be its own, until its process is known.
    look(10, 0.1);
    look(12, 2.7);
    assert_eq!(look(18, 2.7).len(), 1);
    let test = "node node_modules/vitest/vitest.mjs run";
    let shell = (10, filetime() + 1);
    let test = birth("a", 11, test, &[shell]);
    let its = |shell| known(&broker.lock(), start).contains(&shell);
    assert!(!its(shell));
    assert!(starts(&mut broker.lock(), &test));
    assert!(its(shell));
    assert_eq!(look(20, 2.7).len(), 2);
    // Another chat has the third.
    runs(&mut broker.lock(), &birth("b", 12, "ninja", &[]), 0);
    assert!(!starts(&mut broker.lock(), &birth("c", 13, "ninja", &[])));
}

/// Scripts that each do little are heavy together, and stay so as their chat begins to test.
#[test]
fn small_scripts_count_together_beside_a_command() {
    let broker = limited(3);
    let start = Instant::now();
    broker.run_started("run-a", "a");
    let own = [1, 2].map(|pid| birth("a", pid, "node part.mjs", &[]));
    for one in &own {
        broker.lock().ceiling.running.push(program(one, start));
    }
    let look = |seconds: u64| {
        let at = start + Duration::from_secs(seconds);
        let used = |one: &jobs::Birth| process((one.pid, one.began), 700 * seconds);
        let reading = reading(at, own.iter().map(used).collect());
        let mut state = broker.lock();
        state.ceiling.read(&reading, &jobs::Members::default());
        let known = known(&state, at);
        // Neither has a place, so that both are part of what is told together.
        assert!(own.iter().all(|one| !known.contains(&(one.pid, one.began))));
        let work = HashMap::from([("a".to_string(), 1.4)]);
        state.ceiling.hears(at, &work, &work, &HashSet::new());
        Places::now(&state, at).taken()
    };
    assert_eq!([2, 8].map(look), [0, 1]);
    let asks = |run: &str, id: &str| broker.gate("a", run, Some(id), "pc_wait");
    assert!(asks("npx vitest run", "t").is_none());
    broker.lock().grants[0].at = start + Duration::from_secs(9);
    assert_eq!(look(10), 2);
}

/// Only readings tell what a script does, so the computer is read for as long as a chat runs one.
#[tokio::test]
async fn the_computer_is_read_while_a_chat_runs_what_no_name_tells() {
    let broker = limited(2);
    broker.read_with(|| Some(reading(Instant::now(), vec![])));
    broker.run_started("run-a", "a");
    let (light, lit) = command("l", "git status");
    broker.tool("run-a", &light);
    assert!(!broker.tick().await);
    broker.tool("run-a", &lit);
    let (script, scripted) = command("s", "node scripts/qa.mjs");
    broker.tool("run-a", &script);
    assert!(broker.lock().ticking);
    assert!(broker.tick().await);
    assert!(broker.lock().last.is_some());
    broker.tool("run-a", &scripted);
    assert!(!broker.tick().await);
}

#[cfg(windows)]
mod real {
    use super::*;
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetPriorityClass, OpenProcess, SetPriorityClass, TerminateProcess,
        BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SET_INFORMATION, PROCESS_TERMINATE,
    };

    /// Chats that run real programs, which end with this, held ones too, whatever becomes of the test.
    struct Chats {
        broker: Arc<Broker>,
        folder: tempfile::TempDir,
        /// What the CLI of each reads, and so its shell.
        inputs: Mutex<HashMap<String, std::io::PipeWriter>>,
    }
    impl Chats {
        /// Their programs only wait, each Windows' ping by another name, but for a shell.
        fn new(most: u32) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let system = Path::new(&std::env::var("SystemRoot").unwrap()).join("System32");
            for (own, name) in [
                ("PING.EXE", "ninja"),
                ("PING.EXE", "node"),
                ("cmd.exe", "sh"),
            ] {
                let copy = folder.path().join(format!("{name}.exe"));
                std::fs::copy(system.join(own), copy).unwrap();
            }
            let history = folder.path().join("reservations").join("history.jsonl");
            let broker = broker_with(vec![], Some(history));
            broker.set_settings(at_most(most)).unwrap();
            Self {
                broker,
                folder,
                inputs: Mutex::default(),
            }
        }
        /// The program `name` by its whole path: some have cmd.exe look for none in the folder it runs in.
        fn own(&self, name: &str) -> String {
            let program = self.folder.path().join(format!("{name}.exe"));
            format!("\"{}\"", program.display())
        }
        /// `command` as its shell is given it.
        fn written(&self, command: &str) -> String {
            let command = command.replace("ninja", &self.own("ninja"));
            command.replace("node", &self.own("node"))
        }
        /// The CLI of `chat` has its shell run `command`, says in a file once that is done, then waits.
        fn run(&self, chat: &str, command: &str) {
            let run = self.written(command);
            let (reads, input) = std::io::pipe().unwrap();
            self.inputs.lock().unwrap().insert(chat.into(), input);
            let mut cli = std::process::Command::new("cmd.exe");
            cli.raw_arg(format!(
                "/S /C \"{} /S /C \"{run}\" >NUL & echo done>\"{}\" & ping -n 900 127.0.0.1 >NUL\"",
                self.own("sh"),
                self.done(chat).display()
            ))
            .current_dir(self.folder.path())
            .stdin(reads)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x08000000);
            let cli = tokio::process::Command::from(cli).spawn().unwrap();
            self.broker.jobs.adopt(chat, &cli, None);
        }
        /// Has what `chat` runs go on that waits for a line: `set /p go=`.
        fn goes_on(&self, chat: &str) {
            use std::io::Write;
            let mut inputs = self.inputs.lock().unwrap();
            inputs.get_mut(chat).unwrap().write_all(b"go\r\n").unwrap();
        }
        fn done(&self, chat: &str) -> PathBuf {
            self.folder.path().join(format!("{chat}.done"))
        }
        fn is_done(&self, chat: &str) -> bool {
            self.done(chat).exists()
        }
        fn frozen(&self) -> String {
            let file = self.folder.path().join("reservations").join(FROZEN);
            std::fs::read_to_string(file).unwrap_or_default()
        }
        fn pids(&self, chat: Option<&str>) -> Vec<u32> {
            let members = self.broker.jobs.members().chats.into_iter();
            let own = members.filter(|(_, whose)| chat.is_none_or(|chat| whose == chat));
            own.map(|(pid, _)| pid).collect()
        }
        /// Ends all that `chat` runs, or every chat, and nothing else: while a process is held open no other
        /// gets its id, and what is still the chat's then is what was opened.
        fn end(&self, chat: Option<&str>) {
            // What began between two looks as well.
            for _ in 0..500 {
                let open = |pid: u32| (pid, unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) });
                let held: Vec<_> = self.pids(chat).into_iter().map(open).collect();
                if held.is_empty() {
                    break;
                }
                let own = self.pids(chat);
                for (pid, process) in held.into_iter().filter(|(_, one)| !one.is_null()) {
                    if own.contains(&pid) {
                        unsafe { TerminateProcess(process, 1) };
                    }
                    unsafe { CloseHandle(process) };
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        fn taken(&self) -> usize {
            taken(&self.broker.lock())
        }
        fn waits(&self) -> Vec<(String, &'static str)> {
            waits(&self.broker)
        }
    }
    impl Drop for Chats {
        fn drop(&mut self) {
            self.end(None);
        }
    }
    /// However long a full computer gives these programs nothing, as it did for a minute once.
    async fn until(what: &str, mut holds: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(5 * 60);
        while !holds() {
            assert!(Instant::now() < end, "{what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    /// Outlives every test, with which it ends.
    const LONG: &str = "ninja -n 900 127.0.0.1";
    const MOMENT: &str = "ninja -n 1 127.0.0.1";

    /// One place, and three chats that build: the second waits at its birth until the first is done,
    /// before the workflow's, which came earlier.
    #[tokio::test]
    async fn a_heavy_program_waits_at_its_birth_until_there_is_a_place() {
        let chats = Chats::new(1);
        let broker = &chats.broker;
        broker.set_aside(Box::new(|chat| chat == "flow"));
        chats.run("first", LONG);
        until("the first runs", || chats.taken() == 1).await;
        chats.run("flow", MOMENT);
        until("the workflow's waits", || chats.waits().len() == 1).await;
        chats.run("second", MOMENT);
        // The user's own chat stands first, and the window hears who has the place.
        let both = [("second".to_string(), BUSY), ("flow".to_string(), BUSY)];
        until("both wait", || chats.waits() == both).await;
        let told = broker.snapshot();
        assert_eq!(
            (told.slots[0].weight, told.slots[0].label.as_str()),
            ("heavy", "`ninja`")
        );
        let running = told.heavy.unwrap();
        assert_eq!((running.most, running.running.len()), (1, 1));
        let told = broker.status("first", None);
        assert!(told.contains("Held until there is a place"), "{told}");
        // A start after a crash would let them go on.
        assert_eq!(chats.frozen().matches('[').count(), 3, "{}", chats.frozen());
        // Held, it does nothing: a ping of a moment is not done while the first runs.
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(!["second", "flow"].iter().any(|chat| chats.is_done(chat)));
        chats.end(Some("first"));
        until("the second is done", || chats.is_done("second")).await;
        until("the workflow's is done", || chats.is_done("flow")).await;
        until("nothing waits", || chats.waits().is_empty()).await;
        assert_eq!(chats.frozen(), "");
        let history = chats
            .folder
            .path()
            .join("reservations")
            .join("history.jsonl");
        let kept = || std::fs::read_to_string(&history).unwrap_or_default();
        let started = || kept().matches(r#""endedBy":"started""#).count();
        until("both waits are kept", || started() == 2).await;
        assert_eq!(kept().matches(r#""weight":"heavy""#).count(), 2);
    }

    /// Whose chat it is takes long to find out: what begins meanwhile is held all the same, each in the file
    /// that a start after a crash reads.
    #[tokio::test]
    async fn many_that_begin_at_once_are_all_held() {
        let chats = Chats::new(1);
        let looks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let looked = looks.clone();
        chats.broker.set_aside(Box::new(move |_| {
            looked.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(8));
            false
        }));
        chats.run("first", LONG);
        until("the first runs", || chats.taken() == 1).await;
        for chat in ["b", "c", "d", "e"] {
            chats.run(chat, MOMENT);
        }
        until("all four wait", || {
            chats.broker.lock().ceiling.held.len() == 4
        })
        .await;
        // Each as it began, in a millisecond on a computer with room, though the first look has yet to end.
        assert!(looks.load(Ordering::Relaxed) >= 1);
        for waits in &chats.broker.lock().ceiling.held {
            let program = &waits.program;
            let late = program.at_ms.saturating_sub(began_at(program.began));
            assert!(late < 2000, "{late} ms after its birth");
        }
        assert_eq!(chats.frozen().matches('[').count(), 5, "{}", chats.frozen());
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!["b", "c", "d", "e"].iter().any(|chat| chats.is_done(chat)));
    }

    /// Whatever has the state at that moment, a program does nothing before it is known whether it may, nor
    /// does one that waits as the app quits.
    #[tokio::test]
    async fn a_program_that_begins_while_the_broker_is_busy_is_held_from_its_birth() {
        let chats = Chats::new(1);
        chats.run("first", LONG);
        until("the first runs", || chats.taken() == 1).await;
        let state = chats.broker.lock();
        chats.run("b", MOMENT);
        std::thread::sleep(Duration::from_secs(3));
        assert!(!chats.is_done("b"));
        drop(state);
        until("it waits", || chats.waits().len() == 1).await;
        // One that may start goes on as soon as that is known.
        chats.broker.set_settings(at_most(0)).unwrap();
        let state = chats.broker.lock();
        chats.run("c", MOMENT);
        std::thread::sleep(Duration::from_secs(1));
        drop(state);
        until("both are done", || chats.is_done("b") && chats.is_done("c")).await;
        assert_eq!(chats.frozen(), "");
        // Nothing is held any more once the app quits, neither what waits nor what begins.
        chats.broker.set_settings(at_most(1)).unwrap();
        chats.run("d", MOMENT);
        until("it waits", || chats.waits().len() == 1).await;
        chats.broker.thaw_all();
        chats.run("e", MOMENT);
        until("these are done", || {
            chats.is_done("d") && chats.is_done("e")
        })
        .await;
    }

    /// Whose chat it is takes a moment to find out: a place that comes free meanwhile waits for that, so that
    /// a workflow's program does not take it before one of the user's own.
    #[tokio::test]
    async fn a_free_place_waits_until_it_is_known_whose_the_chats_are() {
        let chats = Chats::new(1);
        chats.run("first", LONG);
        until("the first runs", || chats.taken() == 1).await;
        chats.broker.set_aside(Box::new(|chat| {
            std::thread::sleep(Duration::from_secs(2));
            chat == "flow"
        }));
        chats.run("flow", MOMENT);
        until("the workflow's waits", || {
            chats.broker.lock().ceiling.held.len() == 1
        })
        .await;
        chats.run("own", MOMENT);
        until("both wait", || chats.broker.lock().ceiling.held.len() == 2).await;
        chats.end(Some("first"));
        until("both are done", || {
            chats.is_done("own") && chats.is_done("flow")
        })
        .await;
        let history = chats
            .folder
            .path()
            .join("reservations")
            .join("history.jsonl");
        let started = || {
            let text = std::fs::read_to_string(&history).unwrap_or_default();
            let lines = text
                .lines()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok());
            let lines = lines.filter(|one| one["endedBy"] == "started");
            let chats = lines.map(|one| one["conversationId"].as_str().unwrap().to_string());
            chats.collect::<Vec<_>>()
        };
        until("both waits are kept", || started().len() == 2).await;
        assert_eq!(started(), ["own", "flow"]);
    }

    /// Its user has one start at once, and one that is stopped while it waits leaves the line.
    #[tokio::test]
    async fn one_in_line_starts_at_its_user_s_word_or_leaves_as_it_is_stopped() {
        let chats = Chats::new(1);
        let broker = &chats.broker;
        chats.run("first", LONG);
        until("the first runs", || chats.taken() == 1).await;
        chats.run("second", LONG);
        until("the second waits", || chats.waits().len() == 1).await;
        let id = broker.snapshot().slots[0].id.clone();
        broker.run_now(&id).unwrap();
        assert!(broker.run_now(&id).is_err());
        assert_eq!(chats.taken(), 2);
        chats.run("third", LONG);
        until("the third waits", || chats.waits().len() == 1).await;
        chats.end(Some("third"));
        until("the third is gone", || chats.waits().is_empty()).await;
        // Without a limit all that wait go on at once.
        chats.run("fourth", LONG);
        until("the fourth waits", || chats.waits().len() == 1).await;
        broker.set_settings(at_most(0)).unwrap();
        assert!(chats.waits().is_empty());
    }

    /// The gate gave a command its place: what it runs waits for none, though all are taken, and what a
    /// script of another chat starts does.
    #[tokio::test]
    async fn what_a_command_runs_that_the_gate_let_start_does_not_wait_again() {
        let chats = Chats::new(1);
        let broker = &chats.broker;
        broker.run_started("run-a", "a");
        let (build, built) = command("t", "ninja -C out");
        broker.tool("run-a", &build);
        assert!(broker
            .gate("a", "ninja -C out", Some(&build.id), "pc_wait")
            .is_none());
        chats.run("a", "ninja -n 2 127.0.0.1 & ninja -n 2 127.0.0.1");
        chats.run("b", MOMENT);
        until("the other waits", || chats.waits().len() == 1).await;
        until("its own are done", || chats.is_done("a")).await;
        // Its command has the place until it ends.
        assert_eq!(chats.waits(), [("b".to_string(), BUSY)]);
        broker.tool("run-a", &built);
        until("the other is done", || chats.is_done("b")).await;
    }

    /// The place is for the command it was given to: a script beside that in its chat starts the same program
    /// first, which waits, as its shell's line says whose it is.
    #[tokio::test]
    async fn what_a_script_starts_leaves_the_place_to_the_command_beside_it() {
        let chats = Chats::new(1);
        let broker = &chats.broker;
        broker.run_started("run-a", "a");
        let (script, build) = ("ninja -n 900 127.0.0.2", "ninja -n 2 127.0.0.1");
        let written = [script, build].map(|run| chats.written(run));
        for (id, run) in ["s", "t"].iter().zip(&written) {
            broker.tool("run-a", &command(id, run).0);
        }
        // Nothing of it said that it builds.
        let refused = broker.gate("a", &written[1], Some("t"), "pc_wait");
        assert!(refused.is_none());
        chats.run("a", script);
        until("the script's waits", || chats.waits().len() == 1).await;
        chats.run("a", build);
        until("the command is done", || chats.is_done("a")).await;
        assert_eq!(chats.waits(), [("a".to_string(), BUSY)]);
    }

    /// What a measurement held goes on as its window closes, heavy work once there is a place for it.
    #[tokio::test]
    async fn what_a_measurement_held_waits_for_a_place_once_that_ends() {
        let chats = Chats::new(1);
        let broker = &chats.broker;
        // Left running by chats that do not reply: one builds, and two will once it is said.
        chats.run("first", LONG);
        until("the first runs", || chats.taken() == 1).await;
        for chat in ["b", "c"] {
            chats.run(chat, &format!("set /p go= & {MOMENT}"));
            // Beside its CLI and that one's console: a shell begun once the window is open runs on.
            until("its shell runs", || chats.pids(Some(chat)).len() >= 3).await;
        }
        // Nor in the very millisecond in which it opens.
        tokio::time::sleep(Duration::from_millis(2)).await;
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame times", None);
        assert!(broker.lock().queue[0].opened.is_some());
        chats.goes_on("b");
        chats.goes_on("c");
        until("both are held", || broker.lock().queue[0].frozen.len() == 2).await;
        broker.release("bench").unwrap();
        until("both wait", || chats.waits().len() == 2).await;
        assert_eq!(chats.taken(), 1);
        chats.end(Some("first"));
        until("they are done", || chats.is_done("b") && chats.is_done("c")).await;
    }

    /// The first run of a script is only watched. The next waits at its birth.
    #[tokio::test]
    async fn a_script_that_kept_a_core_busy_is_held_the_next_time() {
        let chats = Chats::new(1);
        chats.run("first", LONG);
        until("the first runs", || chats.taken() == 1).await;
        let script = "node -n 1 127.0.0.1";
        chats.run("a", script);
        until("it is done", || chats.is_done("a")).await;
        // As a run would have told that kept a core busy.
        chats.broker.lock().ceiling.hard.insert("node 1".into());
        chats.run("b", script);
        until("it waits", || chats.waits() == [("b".to_string(), BUSY)]).await;
        assert_eq!(chats.broker.snapshot().slots[0].label, "`node 1`");
    }

    fn class(pid: u32) -> u32 {
        unsafe { GetPriorityClass(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)) }
    }
    /// How high a program is raised here: as high as this test's own. Run by a chat of an app that has this limit,
    /// that is no higher than what it lowers to, since a job within another goes by the lower of the two.
    fn raised_class() -> u32 {
        class(std::process::id())
    }

    /// What a chat runs gives way to the user's own programs and cannot raise itself, but for the chat that
    /// measures and the program whose window is in front, with what that starts.
    #[tokio::test]
    async fn what_chats_run_gives_way_to_the_user_s_own_programs() {
        let chats = Chats::new(0);
        let jobs = &chats.broker.jobs;
        chats.run("a", LONG);
        chats.run("b", LONG);
        until("both run", || chats.taken() == 2).await;
        let (a, b) = (chats.pids(Some("a")), chats.pids(Some("b")));
        let all = |pids: &[u32], wanted: u32| pids.iter().all(|pid| class(*pid) == wanted);
        assert!(all(&a, BELOW_NORMAL_PRIORITY_CLASS) && all(&b, BELOW_NORMAL_PRIORITY_CLASS));
        unsafe {
            let access = PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
            SetPriorityClass(OpenProcess(access, 0, a[0]), HIGH_PRIORITY_CLASS);
        }
        assert!(all(&a, BELOW_NORMAL_PRIORITY_CLASS));
        // The shell of one has its window in front: that and what it started, not its CLI or the other chat.
        let members = jobs.members();
        let builds = |state: &State| {
            let mut running = state.ceiling.running.iter();
            let build = running.find(|p| p.conversation == "a").unwrap();
            // Nearest first: the shell that runs it, then the CLI.
            (build.pid, build.above[0].0)
        };
        let (build, shell) = builds(&chats.broker.lock());
        jobs.in_front(Some(("a", shell)), &members);
        let (front, rest): (Vec<u32>, Vec<u32>) = a
            .iter()
            .copied()
            .partition(|pid| [build, shell].contains(pid));
        let raised = || all(&front, raised_class()) && all(&rest, BELOW_NORMAL_PRIORITY_CLASS);
        assert!(front.len() == 2 && !rest.is_empty() && raised());
        assert!(all(&b, BELOW_NORMAL_PRIORITY_CLASS));
        // Another of its chat raises itself meanwhile, as a browser's graphics process does: the next look
        // lowers it.
        unsafe {
            let access = PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
            SetPriorityClass(OpenProcess(access, 0, rest[0]), HIGH_PRIORITY_CLASS);
        }
        jobs.in_front(Some(("a", shell)), &members);
        assert!(raised());
        // A measurement raises all of its chat, and its end leaves what is in front.
        jobs.measures(Some("a"));
        assert!(all(&a, raised_class()));
        jobs.measures(None);
        assert!(raised());
        jobs.in_front(None, &members);
        assert!(all(&a, BELOW_NORMAL_PRIORITY_CLASS));
    }

    /// Nobody sees another window come to the front once nobody looks at the computer.
    #[tokio::test]
    async fn no_program_stays_raised_once_nobody_looks() {
        let chats = Chats::new(0);
        chats.run("a", "ping -n 900 127.0.0.1");
        until("it runs", || chats.pids(Some("a")).len() >= 3).await;
        let pids = chats.pids(Some("a"));
        let all = |wanted: u32| pids.iter().all(|pid| class(*pid) == wanted);
        let jobs = &chats.broker.jobs;
        jobs.in_front(Some(("a", pids[0])), &jobs.members());
        assert_eq!(class(pids[0]), raised_class());
        chats.broker.lock().ticking = true;
        assert!(!chats.broker.tick().await);
        assert!(all(BELOW_NORMAL_PRIORITY_CLASS));
    }
}
