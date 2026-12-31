//! Which builds start beside those that run (requested 2026-12-26: "can't this be fully dynamic (it
//! decides when it can fit more based on previous runs, always adaptive)?"). No number says how many: a
//! build starts once what builds of its kind usually take is free beside what the work under way
//! usually still takes, and always while no other build runs.
//!
//! Until then as many ran as this computer has eight cores, each holding a quarter more than the most
//! its kind took until it ended. In two days 629 builds waited 31 hours for that, 25 of them behind a
//! build that waited itself, while on another day half of the builds, which did not ask, ran the
//! computer out of memory fifteen times.
//!
//! What builds take together is not the sum of their peaks: four at once came to 63% of it in the
//! median and to 86% in 98 of 100 readings, since each peaks at a moment of its own. So a kind is known
//! by what its last builds held on average while they ran, which adds up, and by how far one goes above
//! that, which partly evens out: the squares add up, and `CARE` times the root stays free. A long test
//! run after a short build so holds little, and a kind whose builds differ much keeps more free.
//!
//! What was tried and left out, on 4,028 recorded builds
//! (docs/decisions/builds-start-by-what-they-took.md): a margin that grows as memory runs short and
//! shrinks while it does not made builds wait up to nine times longer, as other programs take most of
//! that memory, one that goes by how much those grow gained nothing, and builds that waited for idle
//! threads waited up to eight times longer on a computer whose processor is often full.

use super::*;

/// How much stays free above what builds usually hold, in their common spread. With memory to spare any
/// between 1 and 3 served those builds alike; with little, 2 cost the least time in all, waits and builds
/// that ran out of memory together.
const CARE: f64 = 2.0;
/// What stays free besides, for the rest of the computer.
const KEEP: u64 = 512 << 20;
/// For each 1000 threads the computer has, how many builds may usually want together: no more than one
/// build for each eight cores with a compiler on each could. A bound at its own number tripled the waits,
/// since a build rarely gets all it wants, and with none a computer of much memory and few cores would
/// start them all.
const THREADS_WANTED: u64 = 3000;
/// What a build holds on average, as a share of its peak, where none of its kind was measured so.
const MEAN_OF_PEAK: f64 = 0.55;
/// How far the peaks of a kind differ, as a share of them: the median of 73 kinds. It counts as much as
/// `SEEN` builds, so that a kind measured once or twice is not taken for a steady one.
const PEAKS_DIFFER: f64 = 0.6;
const SEEN: f64 = 3.0;
/// The threads a build wants, in thousandths, where none of its kind was measured so.
const THREADS: u64 = 6000;

/// The files beside the history that keep what each kind of build (`build_kind`) held on average while
/// it ran, and how many thousandths of a processor thread it wanted, its last `builds::PEAKS_KEPT` times,
/// as `PEAKS` keeps what it took at its most.
pub(super) const MEANS: &str = "means.json";
pub(super) const WANTED: &str = "threads.json";

/// What builds of a kind usually take of the computer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Usual {
    /// The memory one holds on average while it runs.
    pub bytes: u64,
    /// How far above that one may go: to its peak, and as far as the peaks of its kind differ.
    pub spread: u64,
    /// The threads one wants on average, in thousandths: those that run or are ready to, however few of
    /// them get the processor.
    pub threads: u64,
    /// Builds of its kind were measured. What a script, a game or a test run is granted is what it may
    /// take in all, which no RAM is set aside for before it takes it.
    pub measured: bool,
}
impl Usual {
    /// By the last builds of a kind: what each took at its most and held on average, and the threads it
    /// wanted. None before any was measured.
    pub fn of(peaks: &[u64], means: &[u64], threads: &[u64]) -> Option<Self> {
        let peak = average(peaks)?;
        let held = average(means).unwrap_or(peak * MEAN_OF_PEAK).min(peak);
        let count = peaks.len() as f64;
        let apart: f64 = peaks.iter().map(|p| (*p as f64 - peak).powi(2)).sum();
        let usual = SEEN * (PEAKS_DIFFER * peak).powi(2);
        // The next one differs from their average as each did, and that average may be off.
        let next = (usual + apart) / (SEEN + count - 1.0) * (1.0 + 1.0 / count);
        Some(Self {
            bytes: held as u64,
            spread: ((peak - held).powi(2) + next).sqrt() as u64,
            threads: average(threads).map_or(THREADS, |threads| threads as u64),
            measured: true,
        })
    }

    /// What work of `weight` granted `bytes` is taken to use: a build of a measured kind what its kind
    /// usually does (`measured`), one whose script or tools go by its grant that, with a thread for each
    /// compiler, and a game or a test run what it needs.
    pub fn granted(weight: builds::Weight, bytes: u64, measured: Option<Self>) -> Self {
        let threads = match weight {
            builds::Weight::Run | builds::Weight::Heavy => 0,
            _ => bytes / (builds::COMPILER / 1000),
        };
        measured.unwrap_or(Self {
            bytes,
            spread: 0,
            threads,
            measured: false,
        })
    }

    /// The memory that must be free for one beside nothing whose needs are uncertain. Beside others less
    /// does, but never less than is free then (`Room::free`) for a build that must wait.
    pub fn need(&self) -> u64 {
        self.bytes + (CARE * self.spread as f64) as u64 + KEEP
    }
}
fn average(all: &[u64]) -> Option<f64> {
    let sum: f64 = all.iter().map(|one| *one as f64).sum();
    (!all.is_empty()).then(|| sum / all.len() as f64)
}

/// What keeps a build of a measured kind from starting beside others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Short {
    /// What its kind takes is not free beside what the work under way may still take.
    Memory,
    /// It is, but what its kind holds would leave less RAM than stays for the user.
    Kept,
    /// The builds under way usually want `threads` thousandths of a processor thread, too many with those
    /// it wants.
    Processor { threads: u64 },
    /// The computer's memory cannot be read, and as many builds run as it has eight cores.
    Slots,
}

/// What work that asks to start finds on the computer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Room {
    /// The builds that run or have a slot kept.
    pub builds: usize,
    /// Whether work under way holds memory.
    pub holding: bool,
    /// The memory free now, less what the work under way still takes: commit on Windows, which a program
    /// dies without, and RAM, without which everything slows, for what usually takes it (`available`).
    /// None where it cannot be read.
    pub commit: Option<u64>,
    pub ram: Option<u64>,
    /// The RAM that stays for the user (`ceiling::Bounds::keep`), into which no build goes that starts
    /// beside others. Whatever starts finds as much free (`ceiling::crowded`).
    pub keep: u64,
    pub cores: u32,
    /// The squares of its spreads, and the thousandths of threads it usually wants.
    strays: f64,
    threads: u64,
}
impl Room {
    pub fn new(builds: usize, commit: Option<u64>, ram: Option<u64>, cores: u32) -> Self {
        Self {
            builds,
            holding: false,
            commit,
            ram,
            keep: 0,
            cores,
            strays: 0.0,
            threads: 0,
        }
    }

    /// `usual` is under way, whose memory `commit` and `ram` leave out already.
    pub fn beside(&mut self, usual: &Usual) {
        self.holding = true;
        self.strays += (usual.spread as f64).powi(2);
        self.threads += usual.threads;
    }

    /// Work that usually takes `usual` starts, a build or not.
    pub fn takes(&mut self, usual: &Usual, build: bool) {
        self.beside(usual);
        self.builds += usize::from(build);
        self.commit = self.commit.map(|free| free.saturating_sub(usual.bytes));
        let of_ram = if usual.measured { usual.bytes } else { 0 };
        self.ram = self.ram.map(|free| free.saturating_sub(of_ram));
    }

    /// The memory work that may stray `spread` finds free beside the work under way, whatever that may
    /// still take. None where it cannot be read.
    pub fn free(&self, spread: u64) -> Option<u64> {
        let strays = (self.strays + (spread as f64).powi(2)).sqrt();
        let commit = self.commit?;
        Some(commit.saturating_sub((CARE * strays) as u64))
    }

    /// Whether the work under way leaves no RAM. The computer then slows down rather than fail, and idle
    /// programs give theirs up: new builds wait only for that.
    pub fn out_of_ram(&self) -> bool {
        self.ram.is_some_and(|ram| ram < KEEP)
    }

    /// The memory new work may start on, as the window shows it: of the RAM what does not stay for the user.
    pub fn shown(&self) -> Option<u64> {
        let ram = self.ram.map(|ram| ram.saturating_sub(self.keep));
        self.free(0).map(|free| free.min(ram.unwrap_or(u64::MAX)))
    }

    /// What a build that usually takes `usual` waits for; None when it may start.
    pub fn short_of(&self, usual: &Usual) -> Option<Short> {
        if self.builds == 0 {
            return None;
        }
        let Some(free) = self.free(usual.spread) else {
            return (self.builds >= builds::slots(self.cores)).then_some(Short::Slots);
        };
        if free < usual.bytes + KEEP || self.out_of_ram() {
            return Some(Short::Memory);
        }
        let leaves = |ram: u64| ram.saturating_sub(usual.bytes);
        if self.ram.is_some_and(|ram| leaves(ram) < self.keep) {
            return Some(Short::Kept);
        }
        let threads = self.threads;
        let over = threads + usual.threads > u64::from(self.cores) * THREADS_WANTED;
        over.then_some(Short::Processor { threads })
    }

    /// What a build waits for that `short_of` keeps back, or `admits` where no measured kind tells of it:
    /// for the window (`SlotView::why`).
    pub fn why(&self, short: Option<Short>) -> &'static str {
        let few = |free: u64| free < builds::BESIDE_FREE;
        match short {
            Some(Short::Processor { .. }) => "processor",
            Some(Short::Slots) => "slots",
            Some(Short::Memory) => "memory",
            Some(Short::Kept) => "kept",
            None if self.commit.is_none() && self.builds >= builds::slots(self.cores) => "slots",
            None if self.out_of_ram() || self.free(0).is_some_and(few) => "memory",
            None => "ramp",
        }
    }

    /// Whether work of `weight` that no measured kind tells of may start now, the last such build
    /// started `since` ago. A build starts alone always, and beside others with `builds::BESIDE_FREE`
    /// free, once the last had `builds::RAMP` to take its memory. A build of a few files or a run needs
    /// room of its own, `builds::LIGHT_FREE` or what the run needs (`need`), unless no work holds memory.
    pub fn admits(&self, weight: builds::Weight, since: Option<Duration>, need: u64) -> bool {
        let free = |needed: u64| self.free(0).is_none_or(|free| free >= needed);
        match weight {
            builds::Weight::Build => {
                let unread = self.commit.is_none() && self.builds >= builds::slots(self.cores);
                let grown = since.is_none_or(|since| since >= builds::RAMP);
                let room = free(builds::BESIDE_FREE) && !self.out_of_ram();
                self.builds == 0 || (room && grown && !unread)
            }
            builds::Weight::Light => !self.holding || free(builds::LIGHT_FREE),
            builds::Weight::Run => !self.holding || free(need),
            // It waits for a place alone (`ceiling::waits`).
            builds::Weight::Heavy => true,
        }
    }
}

impl Broker {
    /// What builds of `kind` usually take, by the last of them in their repository, or, where none was
    /// measured there, by the same commands in others, or else by the same program's builds, once
    /// `builds::ELSEWHERE_FROM` of those were. None for a kind no build tells of, which is granted
    /// memory as a build that sizes itself is.
    pub(super) fn usual(state: &State, kind: Option<&str>) -> Option<Usual> {
        let kind = kind?;
        let of = |kinds: &HashMap<String, Vec<u64>>, wanted: &dyn Fn(&str) -> bool| -> Vec<u64> {
            let mut all: Vec<_> = kinds.iter().filter(|(kind, _)| wanted(kind)).collect();
            all.sort_unstable();
            all.into_iter()
                .flat_map(|(_, last)| last)
                .copied()
                .collect()
        };
        let by = |wanted: &dyn Fn(&str) -> bool, from: usize| {
            let peaks = of(&state.peaks, wanted);
            let usual = || {
                Usual::of(
                    &peaks,
                    &of(&state.means, wanted),
                    &of(&state.threads, wanted),
                )
            };
            (peaks.len() >= from).then(usual).flatten()
        };
        let command = |kind: &str| Some(kind.split_once(" in ")?.0.to_string());
        let own = command(kind)?;
        let program = |command: &str| command.split(' ').next().map(String::from);
        by(&|one| one == kind, 1)
            .or_else(|| {
                by(
                    &|one| command(one).as_ref() == Some(&own),
                    builds::ELSEWHERE_FROM,
                )
            })
            .or_else(|| {
                by(
                    &|one| command(one).is_some_and(|one| program(&one) == program(&own)),
                    builds::ELSEWHERE_FROM,
                )
            })
    }

    /// What new work finds now, `running` builds running, beside the work under way.
    pub(super) fn finds(
        state: &State,
        reading: Option<&machine::Reading>,
        owners: Option<&machine::Owners>,
        running: usize,
    ) -> Room {
        let free = available(state, reading, owners);
        let cores = reading.map_or_else(cores, |r| r.cores);
        let (commit, ram) = free.unzip();
        // One the gate let start runs from then on, though its CLI may not have reported it yet: a second
        // would else start as if alone, whatever is free. A train has much to do before it builds.
        let begun = |grant: &&Grant| {
            let runs = !grant.ended && (!grant.train || grant.compiled);
            runs && grant.weight == builds::Weight::Build
        };
        let begun = state.grants.iter().filter(begun).count();
        let mut room = Room::new(running.max(begun), commit, ram, cores);
        room.keep = state.bounds.keep;
        for grant in state.grants.iter().filter(|grant| grant.sized()) {
            room.beside(&grant.usual);
        }
        room
    }

    /// Notes how many threads each chat's work wanted over the last `time` (`machine::wanted`), for the
    /// builds that ran alone in their chats. Those it got instead would teach that builds need the less
    /// the fuller the processor is, and so let ever more start: 28 of a full one (2026-12-26) got 3.7 on
    /// average of the 5.5 they wanted, and one got 4 of 21.
    pub(super) fn note_threads(state: &mut State, wanted: &HashMap<String, f64>, time: Duration) {
        for grant in state.grants.iter_mut().filter(|grant| grant.alone) {
            if let Some(threads) = wanted.get(&grant.conversation) {
                grant.used.wants(*threads, time);
            }
        }
    }
}

/// How the memory and the threads a grant's work uses add up while readings follow it, from which its
/// kind learns what it holds on average (`Usual`).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Use {
    /// Bytes times seconds, and when they were last read.
    held: f64,
    seconds: f64,
    read: Option<Instant>,
    /// Threads times seconds.
    wanted: f64,
    watched: f64,
}
impl Use {
    /// Its processes use `bytes` at `now`, as they did since the reading before.
    pub fn reads(&mut self, bytes: u64, now: Instant) {
        if let Some(read) = self.read {
            let seconds = now.saturating_duration_since(read).as_secs_f64();
            self.held += bytes as f64 * seconds;
            self.seconds += seconds;
        }
        self.read = Some(now);
    }
    /// It wanted `threads` for `time`.
    pub fn wants(&mut self, threads: f64, time: Duration) {
        self.wanted += threads * time.as_secs_f64();
        self.watched += time.as_secs_f64();
    }
    pub fn mean(&self) -> Option<u64> {
        (self.seconds > 0.0).then(|| (self.held / self.seconds) as u64)
    }
    pub fn threads(&self) -> Option<u64> {
        (self.watched > 0.0).then(|| (self.wanted / self.watched * 1000.0) as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{asks, broker_with, command, free_room, room_for_one, sub};
    use super::*;

    const GB: u64 = 1 << 30;

    /// What a kind usually takes, in gigabytes and threads.
    fn kind(bytes: f64, spread: f64, threads: u64) -> Usual {
        let bytes_of = |gb: f64| (gb * GB as f64) as u64;
        Usual {
            bytes: bytes_of(bytes),
            spread: bytes_of(spread),
            threads: threads * 1000,
            measured: true,
        }
    }
    /// How many builds of `usual` start one after another in `room`.
    fn starts(mut room: Room, usual: &Usual) -> usize {
        let mut started = 0;
        while started < 1000 && room.short_of(usual).is_none() {
            room.takes(usual, true);
            started += 1;
        }
        started
    }

    #[test]
    fn a_kind_is_known_by_what_its_builds_hold_and_how_far_one_goes_above_that() {
        let gb = |bytes: u64| (bytes as f64 / GB as f64 * 100.0).round() / 100.0;
        assert_eq!(Usual::of(&[], &[], &[]), None);
        let once = Usual::of(&[4 * GB], &[2 * GB], &[5000]).unwrap();
        assert_eq!((once.bytes, once.threads), (2 * GB, 5000));
        // To its peak, two above what it holds, and as far as peaks of a kind usually differ.
        assert_eq!(gb(once.spread), 3.94);
        // The more its builds took the same, the surer the next is.
        let often = Usual::of(&[4 * GB; 10], &[2 * GB; 10], &[]).unwrap();
        assert_eq!((often.bytes, gb(often.spread)), (2 * GB, 2.36));
        // One full build among small ones keeps more free, not ten times as much.
        let mut peaks = vec![2 * GB; 9];
        peaks.push(20 * GB);
        let mixed = Usual::of(&peaks, &[GB; 10], &[]).unwrap();
        assert_eq!((mixed.bytes, gb(mixed.spread)), (GB, 6.0));
        // Without what they held or kept busy, by what builds usually do.
        let peaks_alone = Usual::of(&[4 * GB], &[], &[]).unwrap();
        assert_eq!((gb(peaks_alone.bytes), peaks_alone.threads), (2.2, THREADS));
        // One that held its peak throughout goes no further than those differ.
        assert!(Usual::of(&[GB], &[9 * GB], &[]).unwrap().bytes <= GB);
    }

    #[test]
    fn as_many_builds_start_as_fit_in_what_is_free() {
        // As many small ones as there are threads or memory for, two of a kind that takes much, and one
        // with little free.
        assert_eq!(starts(free_room(45 * GB), &kind(1.5, 1.5, 8)), 12);
        assert_eq!(starts(free_room(45 * GB), &kind(1.5, 1.5, 3)), 20);
        assert_eq!(starts(free_room(45 * GB), &kind(3.0, 3.0, 3)), 8);
        assert_eq!(starts(free_room(45 * GB), &kind(10.0, 6.0, 3)), 2);
        assert_eq!(starts(free_room(5 * GB), &kind(3.0, 3.0, 3)), 1);
        // Always one, whatever it takes.
        assert_eq!(starts(free_room(0), &kind(90.0, 9.0, 64)), 1);
        // What strays evens out between them: eight need less than eight times what one may.
        let usual = kind(3.0, 3.0, 3);
        assert_eq!(8 * usual.need(), 76 * GB);
    }

    #[test]
    fn a_build_waits_for_ram_and_for_the_processor_too() {
        let usual = kind(3.0, 3.0, 3);
        let beside = |commit: u64, ram: u64| {
            let mut room = Room::new(0, Some(commit * GB), Some(ram * GB), 32);
            room.takes(&usual, true);
            room
        };
        assert_eq!(beside(60, 60).short_of(&usual), None);
        // While the other leaves some RAM, even less than it usually holds, it starts.
        assert_eq!(beside(60, 4).short_of(&usual), None);
        assert_eq!(beside(60, 3).short_of(&usual), Some(Short::Memory));
        assert_eq!(beside(60, 3).shown(), Some(0));
        // But for what stays for the user, into which it goes only alone.
        let keeping = |keep: u64, builds: usize| {
            let mut room = beside(60, 14);
            (room.keep, room.builds) = (keep * GB, builds);
            room.short_of(&usual)
        };
        assert_eq!((keeping(8, 1), keeping(9, 1)), (None, Some(Short::Kept)));
        assert_eq!(keeping(9, 0), None);
        assert_eq!(beside(60, 14).why(Some(Short::Kept)), "kept");
        // What new work may start on leaves the user's out of the RAM, not of what Windows can still promise.
        let shown = |commit: u64, ram: u64| {
            let mut room = Room::new(1, Some(commit * GB), Some(ram * GB), 32);
            room.keep = 8 * GB;
            room.shown().unwrap() / GB
        };
        assert_eq!((shown(6, 19), shown(60, 14), shown(60, 7)), (6, 6, 0));
        // Two that want twice the processor each take their turns, and a small one starts beside.
        let whole = kind(3.0, 3.0, 64);
        let mut room = free_room(60 * GB);
        room.takes(&whole, true);
        let busy = Some(Short::Processor { threads: 64_000 });
        assert_eq!(room.short_of(&whole), busy);
        assert_eq!(room.short_of(&kind(3.0, 3.0, 32)), None);
        assert_eq!(room.short_of(&kind(3.0, 3.0, 33)), busy);
    }

    /// What a build script may take in all, granted by the commit there is, left no RAM for any other
    /// build until it ended, though most take less than half of it.
    #[test]
    fn what_a_script_or_a_run_may_take_leaves_ram_only_as_it_takes_it() {
        for weight in [builds::Weight::Build, builds::Weight::Run] {
            let mut room = Room::new(0, Some(40 * GB), Some(18 * GB), 32);
            room.takes(&Usual::granted(weight, 28 * GB, None), true);
            assert_eq!((room.commit, room.ram), (Some(12 * GB), Some(18 * GB)));
            assert_eq!(room.short_of(&kind(2.0, 2.0, 3)), None);
        }
    }

    #[test]
    fn a_build_says_why_it_waits_as_the_gate_does() {
        let any = kind(3.0, 3.0, 3);
        let why = |room: Room, usual: Option<&Usual>| {
            let short = usual.and_then(|usual| room.short_of(usual));
            room.why(short)
        };
        let room = |commit: u64, ram: u64| Room::new(2, Some(commit * GB), Some(ram * GB), 32);
        assert_eq!(why(room(5, 40), Some(&any)), "memory");
        assert_eq!(why(room(40, 0), Some(&any)), "memory");
        assert_eq!(why(room(60, 60), Some(&kind(3.0, 3.0, 200))), "processor");
        // One of no measured kind waits for memory, or for the last to take its own.
        assert_eq!(why(room(5, 40), None), "memory");
        assert_eq!(why(room(40, 0), None), "memory");
        assert_eq!(why(room(40, 40), None), "ramp");
        // Where memory cannot be read, for one of those that may run to end only once they do.
        let unread = |builds: usize| Room::new(builds, None, None, 32);
        assert_eq!(why(unread(4), Some(&any)), "slots");
        assert_eq!(why(unread(4), None), "slots");
        assert_eq!(why(unread(2), None), "ramp");
    }

    #[test]
    fn where_memory_cannot_be_read_one_build_runs_for_each_eight_cores() {
        let unread = |cores: u32| Room::new(0, None, None, cores);
        assert_eq!(starts(unread(32), &kind(9.0, 9.0, 3)), 4);
        assert_eq!(starts(unread(6), &kind(9.0, 9.0, 3)), 1);
        let mut room = unread(8);
        room.takes(&kind(1.0, 1.0, 1), true);
        assert_eq!(room.short_of(&kind(1.0, 1.0, 1)), Some(Short::Slots));
        assert!(!room.admits(builds::Weight::Build, None, builds::BESIDE_FREE));
        assert!(unread(8).admits(builds::Weight::Build, None, builds::BESIDE_FREE));
    }

    /// What its agent and the window say of a build that waits for memory: less is free than it may need.
    #[test]
    fn a_build_that_waits_for_memory_never_reads_that_enough_is_free() {
        let mut seed = 7u64;
        let mut draw = |most: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % most
        };
        let mut refused = 0;
        for _ in 0..20_000 {
            let mut room = Room::new(1, Some(draw(60 * GB)), Some(draw(60 * GB)), 1000);
            for _ in 0..draw(6) {
                room.beside(&Usual {
                    spread: draw(9 * GB),
                    ..Usual::default()
                });
            }
            let asks = Usual {
                bytes: draw(9 * GB),
                spread: draw(9 * GB),
                ..Usual::default()
            };
            if room.short_of(&asks) == Some(Short::Memory) {
                refused += 1;
                assert!(room.shown().unwrap() < asks.need(), "{room:?} {asks:?}");
                // Its agent reads how much commit is free, or that no RAM is.
                let free = room.free(0).unwrap();
                assert!(room.out_of_ram() || free < asks.need(), "{room:?} {asks:?}");
            }
        }
        assert!(refused > 5000, "{refused}");
    }

    #[test]
    fn work_of_a_kind_never_measured_needs_the_room_every_build_did() {
        let build = |builds: usize, free: u64, since: Option<u64>| {
            let room = Room::new(builds, Some(free * GB), Some(free * GB), 32);
            let since = since.map(Duration::from_secs);
            room.admits(builds::Weight::Build, since, builds::BESIDE_FREE)
        };
        // Alone, whatever the memory; beside another with 10 GB, half a minute after the last began.
        assert!(build(0, 1, Some(0)));
        assert!(build(1, 12, Some(40)) && build(6, 12, Some(40)));
        assert!(!build(1, 6, Some(40)));
        assert!(!build(1, 12, Some(5)));
        let no_ram = Room::new(1, Some(40 * GB), Some(0), 32);
        assert!(!no_ram.admits(builds::Weight::Build, None, builds::BESIDE_FREE));
        // A run or a build of a few files needs room of its own beside work that holds memory, and
        // waits for no other to grow.
        let beside = |weight, free: u64, need: u64| {
            let mut room = Room::new(4, Some(free * GB), Some(free * GB), 32);
            let alone = room.admits(weight, Some(Duration::ZERO), need * GB);
            room.beside(&Usual::default());
            (alone, room.admits(weight, Some(Duration::ZERO), need * GB))
        };
        assert_eq!(beside(builds::Weight::Run, 6, 8), (true, false));
        assert_eq!(beside(builds::Weight::Run, 9, 8), (true, true));
        assert_eq!(beside(builds::Weight::Run, 4, 3), (true, true));
        assert_eq!(beside(builds::Weight::Light, 3, 8), (true, false));
        assert_eq!(beside(builds::Weight::Light, 5, 8), (true, true));
        // What strays of the builds beside it stays free for them.
        let mut room = Room::new(1, Some(12 * GB), Some(12 * GB), 32);
        room.beside(&kind(0.0, 2.0, 1));
        assert_eq!(room.free(0), Some(8 * GB));
        assert!(!room.admits(builds::Weight::Build, None, builds::BESIDE_FREE));
    }

    #[test]
    fn a_kind_goes_by_its_own_builds_then_the_same_command_s_then_its_program_s() {
        let broker = broker_with(vec![], None);
        let usual = |kind: &str| Broker::usual(&broker.lock(), Some(kind));
        let keeps = |kind: &str, took: &[u64]| {
            let took: Vec<u64> = took.iter().map(|gb| gb * GB).collect();
            broker.lock().peaks.insert(kind.into(), took.clone());
            Usual::of(&took, &[], &[])
        };
        assert_eq!(usual("cargo test in a"), None);
        let other = keeps("cargo doc in z", &[1, 1, 1, 1]);
        assert_eq!(usual("cargo test in a"), None);
        assert_eq!(usual("cargo doc in z"), other);
        let more = keeps("cargo doc in z", &[1, 1, 1, 1, 1]);
        assert_eq!(usual("cargo test in a"), more);
        // Commands that begin alike are not the same.
        assert_eq!(usual("cargotest in a"), None);
        let same = keeps("cargo test in b", &[7, 7, 7, 7, 7]);
        assert_eq!(usual("cargo test in a"), same);
        let own = keeps("cargo test in a", &[3]);
        assert_eq!(usual("cargo test in a"), own);
        assert_eq!(Broker::usual(&broker.lock(), None), None);
    }

    #[test]
    fn what_a_build_holds_is_its_average_over_the_time_it_ran() {
        let mut used = Use::default();
        assert_eq!((used.mean(), used.threads()), (None, None));
        let began = Instant::now();
        let at = |seconds: u64| began + Duration::from_secs(seconds);
        // Six gigabytes for a minute of compiling, then a quarter of one for nine minutes of tests.
        used.reads(0, at(0));
        used.reads(6 * GB, at(60));
        used.reads(GB / 4, at(600));
        assert_eq!(used.mean(), Some((6 * GB + 9 * GB / 4) / 10));
        used.wants(12.0, Duration::from_secs(60));
        used.wants(2.0, Duration::from_secs(540));
        assert_eq!(used.threads(), Some(3000));
        // Beside such a one much more starts than beside one that holds its peak.
        let tests = Usual::of(&[6 * GB; 10], &[used.mean().unwrap(); 10], &[]).unwrap();
        let steady = Usual::of(&[6 * GB; 10], &[6 * GB; 10], &[]).unwrap();
        assert_eq!(starts(free_room(40 * GB), &steady), 5);
        assert_eq!(starts(free_room(40 * GB), &tests), 8);
    }

    /// Codex reports a command only once its hook let it start: until then a second build began as if it
    /// were alone, whatever memory was left.
    #[tokio::test]
    async fn a_build_the_gate_let_start_runs_before_its_cli_reports_it() {
        let broker = broker_with(vec![], None);
        broker.read_with(room_for_one);
        for (run, chat) in [("run-ui", "ui"), ("run-art", "art")] {
            broker.run_started(run, chat);
        }
        assert!(asks(&broker, "ui".into(), "cargo build", "codex:1").is_none());
        let second = asks(&broker, "art".into(), "cargo build", "codex:2").unwrap();
        assert!(
            second.reason.contains("1 build runs on this computer now"),
            "{}",
            second.reason
        );
        // Once it ended, the next starts.
        broker.lock().grants.clear();
        assert!(asks(&broker, "art".into(), "cargo build", "codex:2").is_none());
    }

    /// A merge train merges its branches first, which may take minutes: until its compilers run, a build
    /// starts beside it as if alone.
    #[tokio::test]
    async fn a_merge_train_counts_as_a_build_once_it_compiles() {
        let broker = broker_with(vec![], None);
        let mut state = broker.lock();
        let granting = Granting {
            weight: builds::Weight::Build,
            names: None,
            in_wsl: false,
            bytes: 28 * GB,
            usual: Usual::granted(builds::Weight::Build, 28 * GB, None),
            waited: Duration::ZERO,
            stood: Duration::ZERO,
            signature: None,
            pace: None,
            base: None,
        };
        let train = format!("{}github.com/me/game", train::PREFIX);
        broker.hold_grant(&mut state, train.as_str().into(), granting, Instant::now());
        let builds = |state: &State| Broker::finds(state, None, None, 0).builds;
        assert_eq!(builds(&state), 0);
        state.grants[0].compiled = true;
        assert_eq!(builds(&state), 1);
        state.grants[0].ended = true;
        assert_eq!(builds(&state), 0);
    }

    /// The window says of each build in line what it waits for now, not what it did as it asked.
    #[tokio::test]
    async fn each_build_in_line_says_what_it_waits_for_as_that_changes() {
        let broker = broker_with(vec![], None);
        broker.read_with(room_for_one);
        broker.run_started("run-ui", "ui");
        let (build, built) = command("build", "cargo build --release");
        broker.tool("run-ui", &build);
        broker.run_started("run-art", "art");
        for (agent, id) in [("one", "claude:1"), ("two", "claude:2")] {
            assert!(asks(&broker, sub("art", agent), "cargo test", id).is_some());
        }
        let whys = || -> Vec<&'static str> {
            let slots = broker.snapshot().slots.into_iter();
            slots.map(|slot| slot.why).collect()
        };
        assert_eq!(whys(), ["memory", "line"]);
        // The first starts, and the other is the first in line.
        broker.tool("run-ui", &built);
        let first = async {
            while asks(&broker, sub("art", "one"), "cargo test", "claude:1").is_some() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        let first = tokio::time::timeout(Duration::from_secs(5), first).await;
        first.expect("its slot came");
        broker.grant(
            &mut broker.lock(),
            room_for_one().as_ref(),
            None,
            Instant::now(),
        );
        assert_eq!(whys(), ["memory"]);
    }
}
