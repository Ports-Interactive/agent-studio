//! What other chats still start while a measurement holds them and older work, begun before that,
//! keeps its window closed: whatever usually ends soon (requested 2026-12-25, hours after another
//! chat's test run of half an hour had kept a window closed with nineteen chats waiting, who could
//! have built and tested all that time).
//!
//! Once such work has run for half an hour (`LONG`) they start anything but a game or an editor: the
//! window is far away then, and to hold them brings it no nearer. Until 2026-12-30 only what ends soon
//! started, however long the older work was, and behind a merge train of 103 minutes sixteen chats, and then
//! twenty, lost almost thirteen hours in all, most of them with builds of ten minutes. What was let in counts
//! so too once it has run for as long, or one job of 95 minutes would hold everybody for all of them. What
//! was let in beside that alone has to run for twice as long, and so on (`lets_after`): with the same half
//! hour for all of it, jobs of 36 minutes, one begun beside the other, kept a window closed for good.
//!
//! It delays that window by what still runs as the older work ends, and spares the others the wait
//! for all of it. docs/decisions/short-work-goes-on-before-a-measurement.md has what a month of
//! real measurements says of both, and what was tried instead.
//!
//! Once the older work no longer keeps the window closed everything waits, but for what ends soon while
//! something let in usually takes for longer yet, and the window opens as the last of that ends. So older
//! work must count only while it works.
//! Whether work is idle is told of a chat, not of its commands: a build let in would wake its chat's
//! idle server, which let in the next one. What each command does has to be told from that (`Seen`).
use super::*;

/// How long what usually ends soon takes at most. The texts agents read say five minutes.
pub(super) const SOON: Duration = Duration::from_secs(5 * 60);
/// How long work that keeps a window closed has run once it holds nobody but games and editors. Of 436
/// commands of a month that had run for as long half went on for another quarter of an hour or longer, and
/// more of those that had run for 40 to 100 minutes. The texts agents read say half an hour.
pub(super) const LONG: Duration = Duration::from_secs(30 * 60);
/// What work counts as taking where nothing tells: what is left in the background, of which 71% took no
/// longer (2,960 commands of ten days), an engine's tests nobody timed, a call of an MCP server here,
/// which may drive a program for longer than it lasts, a server, which goes on until it is stopped but
/// keeps no window closed while it idles, and a merge train of a repository none was timed in.
const UNKNOWN: Duration = Duration::from_secs(10 * 60);
/// How many of a kind's last times are kept.
const TIMES_KEPT: usize = 10;
/// The file beside the history that keeps how long each kind of build and run took.
pub(super) const TIMES: &str = "times.json";
/// How many times must have said that work ends soon where one does not tell: an engine's tests, what
/// `cargo run` starts, or several things in one command, of which the last may not have run.
const OFTEN: usize = 5;
/// Over about how long readings tell whether work goes on (`Seen::goes_on`).
const LATELY: Duration = Duration::from_secs(60);

/// How much a command or an MCP tool call loads the computer, to a measurement that holds others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Load {
    /// It reads, lists, searches or asks Git (`light`): it runs even beside an open window.
    Light,
    /// It usually takes no longer than this, `SOON` at the least: it runs while what keeps the window
    /// closed lets it (`Lets`).
    Takes(Duration),
    /// A game or an editor, whose program may stay as its command returns: it waits.
    Heavy,
}
impl Load {
    pub(super) const SOON: Self = Self::Takes(SOON);
    pub(super) const UNKNOWN: Self = Self::Takes(UNKNOWN);

    /// Whether it is at least as heavy as `other`. What a kind usually takes changes with each time it
    /// runs, so what takes longer than `SOON` is all alike.
    pub(super) fn as_heavy_as(self, other: Self) -> bool {
        let rank = |load| match load {
            Self::Light => 0,
            Self::Takes(most) if most <= SOON => 1,
            Self::Takes(_) => 2,
            Self::Heavy => 3,
        };
        rank(self) >= rank(other)
    }

    /// How long it usually takes at most, where that says something (`Call::takes`).
    pub(super) fn takes(self) -> Duration {
        match self {
            Self::Takes(most) => most,
            _ => SOON,
        }
    }
}

/// What other chats may start while a measurement holds them with its window still closed, but for light
/// commands, which they always may.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Lets {
    /// Nothing: the window opens soon, or is open.
    #[default]
    Nothing,
    /// What usually ends within `SOON`.
    Short,
    /// Anything but a game or an editor.
    Long,
}

/// For how long other chats' work of `round` (`Reservation::rounds`) runs until it lets long work start beside
/// it: for `LONG`, in the second round for twice as long, in the third for four times, and so on. It lets
/// short work start after half of that, but not before `LONG` either. So jobs that let in one another end with
/// the first that does not run for half of its round's time, whatever they were expected to take: for an hour
/// in the third round, for two in the fourth.
fn lets_after(round: u32) -> Duration {
    LONG * 2_u32.saturating_pow(round.saturating_sub(1))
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

    /// The longest it usually takes, by what `times` says the last ones of each kind took: `Broker::load`.
    /// None for what may stay.
    fn most(&self, times: &HashMap<String, Vec<u64>>, awaited: bool) -> Option<Duration> {
        if self.parts.iter().any(|part| part.stays) {
            return None;
        }
        // What one of a kind usually takes at most, where that was seen often enough to tell: of one that
        // builds alone, `once`. That it did not end soon tells the first time.
        let usual = |kind: Option<String>, once: bool| {
            let times = times.get(&kind?)?;
            let most = builds::usual_most(times)?;
            (once || times.len() >= OFTEN || most > ms(SOON)).then_some(most)
        };
        let builds = matches!(self.parts.as_slice(), [part] if !part.run);
        if let Some(most) = usual(self.kind(), builds) {
            return Some(Duration::from_millis(most));
        }
        let (mut most, mut told) = (0, awaited);
        for part in &self.parts {
            match usual(self.placed(&part.kind), !part.run) {
                Some(took) => most += took,
                None => told &= !part.run,
            }
        }
        let most = Duration::from_millis(most);
        Some(if told { most } else { most.max(UNKNOWN) })
    }
}

impl Broker {
    /// How much `command`, which is not light, loads the computer, by what it builds and runs
    /// (`timed`) and whether its agent waits for it (`Start::awaited`).
    ///
    /// A build or a test run takes what its kind usually does. One nobody timed yet goes by its parts,
    /// where its agent waits for it: a build whose kind is unknown ends soon, as 97.7% of the first ones
    /// of their kind did in a month, but of a run whose kind is, which may be an engine's whole suite,
    /// nothing tells, nor of one timed fewer than `OFTEN` times: where those said it ends soon it took
    /// longer 2 times of 18, and 10 of 698 where more did. A game or an editor may stay.
    ///
    /// What neither builds nor runs ends soon where its agent waits for it, however much time that
    /// gave it: of 89,000 such commands 1% took longer than `SOON`. Of those left in the background 44%
    /// did, and what their scripts took before does not tell which. Nor does anything of a server
    /// (`builds::lasts`), whatever builds it first: one that idles keeps no window closed.
    pub(super) fn load(&self, command: &str, timed: Option<&Timed>, awaited: bool) -> Load {
        let most = match timed {
            None if awaited => Some(SOON),
            None => Some(UNKNOWN),
            Some(timed) => timed.most(&self.lock().times, awaited),
        };
        let lasts = builds::lasts(command) == Some(true);
        let least = if lasts { UNKNOWN } else { SOON };
        most.map_or(Load::Heavy, |most| Load::Takes(most.max(least)))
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

/// What readings tell of one thing that a chat runs. Each reading tells of all the chat runs: that it rests,
/// or that something of it works (`Reservation::says`). Until the first it is taken to work.
pub(super) struct Seen {
    chat: String,
    /// When it was last seen to run.
    ran: Instant,
    /// Until when it was read, or since when it is known.
    read: Instant,
    /// Until when readings proved that it works, or since when it is known.
    proved: Instant,
    /// For how long the last of them found it idle.
    idle: Duration,
    /// How much longer they must find no pause until `LATELY` has passed since its last one, beside
    /// which a window opens.
    paused: Duration,
    /// How much of about `LATELY` they found it idle, the last of them the most.
    rests: f64,
    /// For how long they found its chat at work while it ran, for how long of that nothing else ran there, and
    /// for how long they found the chat idle.
    busy: Duration,
    alone: Duration,
    rested: Duration,
    /// For how many seconds longer it worked than it rested, as far as they prove: `LONG` makes up for any
    /// rest. None until the first that tells of it.
    proven: Option<f64>,
    /// How many of them something else that ran beside it may have worked instead.
    shared: f64,
}
impl Seen {
    fn new(chat: &str, now: Instant) -> Self {
        Self {
            chat: chat.into(),
            ran: now,
            read: now,
            proved: now,
            idle: Duration::ZERO,
            paused: Duration::ZERO,
            rests: 0.0,
            busy: Duration::ZERO,
            alone: Duration::ZERO,
            rested: Duration::ZERO,
            proven: None,
            shared: 0.0,
        }
    }

    /// Keeps what `read` `says` of it.
    fn heard(&mut self, read: &LastRead, says: Says) {
        if self.read >= read.until {
            return;
        }
        let told = read.until.saturating_duration_since(read.from);
        self.read = read.until;
        let seconds = told.as_secs_f64();
        let mut proven = self.proven.unwrap_or(0.0);
        let rests = says == Says::Rests;
        if rests {
            self.idle += told;
            self.rested += told;
            proven = (proven - seconds).max(-LONG.as_secs_f64());
        } else {
            self.idle = Duration::ZERO;
            self.busy += told;
        }
        if matches!(says, Says::Works | Says::Alone) {
            self.proved = read.until;
            proven += seconds;
        }
        match says {
            Says::Alone => self.alone += told,
            Says::Works => self.shared += seconds,
            _ => {}
        }
        self.proven = Some(proven);
        self.paused = match self.idle >= IDLE_FOR {
            true => LATELY,
            false => self.paused.saturating_sub(told),
        };
        let weight = seconds / (told + LATELY).as_secs_f64();
        self.rests += (f64::from(u8::from(rests)) - self.rests) * weight;
    }

    /// Something of its chat ended that may have worked for so long, `busy`: that is no proof of this any more.
    fn beside(&mut self, busy: Duration) {
        let gone = busy.as_secs_f64().min(self.shared);
        self.shared -= gone;
        self.proven = self.proven.map(|proven| proven - gone);
    }

    /// Whether it goes on by all that is known: it does not pause, and lately it made no pause in which a
    /// window would have opened, or worked for half of the time at least, as a long job does that waits for
    /// something once, and a watcher does not.
    fn goes_on(&self) -> bool {
        self.idle < IDLE_FOR && (self.paused.is_zero() || self.rests <= 0.5)
    }
}

/// What a reading of a chat's work says of one thing the chat runs (`Reservation::says`).
#[derive(Clone, Copy, PartialEq)]
enum Says {
    Rests,
    /// It may be at work.
    May,
    /// It is, or what is lets others start no sooner.
    Works,
    /// It is, and nothing else can be.
    Alone,
}

impl Reservation {
    /// Whether it holds `load` of `conversation`, which `renders` or not: work of every chat but its
    /// own, from when it began to, or once that chat handed over, and but of one asked to hand over,
    /// which finishes what it needs first. One of GPU work alone holds only what renders. What it
    /// `lets` start runs, unless its chat handed over, whose commands wait from then on.
    pub(super) fn holds(&self, conversation: &str, renders: bool, load: Load) -> bool {
        let over = self.handed_over(conversation);
        let runs = match load {
            Load::Light => true,
            Load::Takes(most) if most <= SOON => !over && self.lets >= Lets::Short,
            Load::Takes(_) => !over && self.lets == Lets::Long,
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

    /// For how long `item` has been of the older work at `now`, however it goes on (`is_older`): what ran until
    /// it held the others is from then on, and so is what was let in since once it has run for long enough
    /// (`lets_after`). A server never is that began since, or whose chat replied only since: how long it has
    /// run tells nothing of when somebody stops it, and what its chat ran beside it would wake it over and
    /// over.
    fn counts(&self, item: &Item, now: Instant) -> Option<Duration> {
        let round = *self.rounds.get(&item.key)?;
        if round == 0 {
            return Some(now.saturating_duration_since(self.holding.unwrap_or(now)));
        }
        let after = LONG.max(lets_after(round) / 2);
        let ends = item.lasts != Some(true);
        item.ran.checked_sub(after).filter(|_| ends)
    }

    /// Whether older work, `item`, lets long work start beside it (`lets_after`). How long something has run
    /// tells how long it goes on only where it is proved to work for most of that, or once it is for `LONG` since
    /// it rested: not of a watcher that runs its tests now and then, nor of a poll beside a build.
    fn is_long(&self, item: &Item) -> bool {
        let seen = self.seen.get(&item.key);
        let proven = seen.and_then(|seen| seen.proven);
        let works = proven.is_none_or(|proven| proven > 0.0);
        works && item.ran >= lets_after(self.round_of(item)) && item.lasts != Some(true)
    }
    /// In which round `item` began (`rounds`).
    fn round_of(&self, item: &Item) -> u32 {
        self.rounds.get(&item.key).copied().unwrap_or(0)
    }

    /// Notes, while its window waits, what other chats run at `now`, `items`, in which round each of it
    /// began, and what the last reading of each chat found.
    pub(super) fn note_work(
        &mut self,
        items: &[Item],
        reads: Vec<(String, LastRead)>,
        now: Instant,
    ) {
        // What an ended reply left running keeps no window closed, and none of it is older work: once
        // its chat replies again, it would wake.
        let before = self.holding.is_none();
        for item in items.iter().filter(|item| item.in_progress && !item.light) {
            if !self.rounds.contains_key(&item.key) {
                let round = if before { 0 } else { self.round };
                self.rounds.insert(item.key.clone(), round);
            }
        }
        // What ended may be what the last reading found at work, and what earlier ones did.
        let runs = items.iter().filter(|item| item.in_progress);
        let runs: HashSet<&str> = runs.map(|item| item.key.as_str()).collect();
        let ended = self.seen.extract_if(|key, _| !runs.contains(key.as_str()));
        let gone: Vec<Seen> = ended.map(|(_, seen)| seen).collect();
        for gone in gone {
            let last = self.ended.entry(gone.chat.clone()).or_insert(gone.ran);
            *last = gone.ran.max(*last);
            let its = self.seen.values_mut().filter(|seen| seen.chat == gone.chat);
            its.for_each(|seen| seen.beside(gone.busy));
        }
        // A light command may be what works. One that has run for a while follows something, such as a test's
        // log, and hardly does.
        let looks = |item: &&Item| item.light && item.in_progress && item.ran < LATELY;
        for item in items.iter().filter(looks) {
            self.looked.insert(item.conversation.clone(), now);
        }
        for (chat, read) in reads {
            let its = |item: &&Item| item.in_progress && !item.light && item.conversation == chat;
            let its: Vec<&Item> = items.iter().filter(its).collect();
            for item in &its {
                let seen = self.seen.entry(item.key.clone());
                seen.or_insert_with(|| Seen::new(&chat, now)).ran = now;
            }
            let says = self.says(&chat, &its, &read);
            for (item, says) in its.iter().zip(says) {
                if let (Some(seen), Some(says)) = (self.seen.get_mut(&item.key), says) {
                    seen.heard(&read, says);
                }
            }
        }
    }

    /// What the last reading of `chat`, `read`, says of each of `its` commands: where it found the chat idle, that
    /// all of them rest. Where it found it busy, that each may be at work, and of the one begun last that it is:
    /// that one lets others start last, whichever works. What older work lets start would keep it counting for
    /// good otherwise, and so would a poll beside one job after the other.
    ///
    /// But what began as the chat came to work is what works, a server for as long as it may take to start: what
    /// had paused before says nothing. A server is only where nothing else runs, or it would be taken for the
    /// build that wakes it. Where a light command may have been it, this tells only of what was at work alone
    /// for most of its time.
    fn says(&self, chat: &str, its: &[&Item], read: &LastRead) -> Vec<Option<Says>> {
        if !read.busy {
            return vec![Some(Says::Rests); its.len()];
        }
        // Something ran on for up to `TICK` after it was last seen.
        let ran = |seen: &HashMap<String, Instant>| {
            let on = |last: &Instant| read.from.saturating_duration_since(*last) < TICK;
            seen.get(chat).is_some_and(on)
        };
        if ran(&self.ended) {
            return vec![None; its.len()];
        }
        let looked = ran(&self.looked);

        let serves = |item: &Item| item.lasts == Some(true);
        let servers = its.iter().all(|item| serves(item));
        let work = its.iter().filter(|item| !serves(item));
        let last = work.min_by_key(|item| item.ran).map(|item| &item.key);
        let woke = its.iter().min_by_key(|item| item.ran).filter(|item| {
            let starts = !serves(item) || item.ran < SOON;
            starts && self.seen[&item.key].rested.is_zero()
        });
        let says = |item: &&Item| {
            let seen = &self.seen[&item.key];
            let paused = seen.idle >= IDLE_FOR && woke.is_some_and(|woke| woke.key != item.key);
            let mostly = !seen.alone.is_zero() && seen.rested <= seen.alone + IDLE_FOR;
            match looked {
                _ if paused || serves(item) && !servers => None,
                true if !mostly => None,
                false if its.len() == 1 => Some(Says::Alone),
                _ if servers || last == Some(&item.key) => Some(Says::Works),
                _ => Some(Says::May),
            }
        };
        its.iter().map(says).collect()
    }

    /// Whether `item`, which keeps its window closed at `now`, does as older work (`counts`): all of it
    /// until it holds the others, and from then on while it goes on as far as readings tell. Where none proves
    /// that any more, it does for as long as such work is likely to go on, or as it was seen at work alone.
    /// Nothing does once the window had opened, which closes again only for a chat asked to hand over.
    pub(super) fn is_older(&self, item: &Item, now: Instant) -> bool {
        if self.holding.is_none() {
            return true;
        }
        let Some(counted) = self.counts(item, now).filter(|_| !self.had_opened) else {
            return false;
        };
        // What has run for `LONG` is likely to go on for a quarter of an hour, whatever it lets start.
        let long = item.ran >= LONG && item.lasts != Some(true);
        let left = if long { LONG / 2 } else { SOON };
        let works = |seen: &Seen| {
            let unproved = now.saturating_duration_since(seen.proved).min(counted);
            seen.goes_on() && unproved < left.max(seen.alone)
        };
        self.seen.get(&item.key).is_none_or(works)
    }

    /// Whether `item` is a command let in beside older work: one of a running reply, begun since it holds
    /// the others, unless its chat is asked to hand over, whose commands run until it does.
    pub(super) fn let_in(&self, item: &Item) -> bool {
        let asked = |ask: &Ask| ask.ended.is_none() && ask.conversation == item.conversation;
        let command = !item.kept && !item.key.starts_with(ASK);
        let since = self.rounds.get(&item.key).is_some_and(|round| *round > 0);
        since && command && !self.asks.iter().any(asked)
    }

    /// Notes what other chats may start at `now` beside `blocking`, which keeps its window closed
    /// (`lets`), the `round` of that, and the `age` of what has run longest of it, but for servers. Returns
    /// whether the first changed.
    pub(super) fn note_lets(&mut self, blocking: &[&Item], now: Instant) -> bool {
        let of = blocking.iter().copied();
        let older: Vec<&Item> = of.clone().filter(|i| self.is_older(i, now)).collect();
        let has_left =
            |item: &&Item| item.lasts != Some(true) && item.takes.saturating_sub(item.ran) > SOON;
        // The first round of what lets long work start, and of what lets short work.
        let long = older.iter().filter(|item| self.is_long(item));
        let long = long.map(|item| self.round_of(item)).min();
        let short = older.iter().copied().chain(of.filter(has_left));
        let short = short.map(|item| self.round_of(item)).min();
        let (lets, by) = match (long, short) {
            _ if self.had_opened => (Lets::Nothing, None),
            (Some(round), _) => (Lets::Long, Some(round)),
            (None, Some(round)) => (Lets::Short, Some(round)),
            (None, None) => (Lets::Nothing, None),
        };
        self.round = by.map_or(self.round, |round| round + 1);
        let ends = blocking.iter().filter(|item| item.lasts != Some(true));
        self.age = ends.map(|item| item.ran).max();
        std::mem::replace(&mut self.lets, lets) != lets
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

/// The kind the times of the merge trains of `repository` are kept under.
pub(super) fn train_kind(repository: &str) -> String {
    format!("merge train in {}", named::key(repository))
}

/// How much a merge train of `repository` loads the computer: it takes what the last ones there took. One
/// repository's take half a minute, another's an hour, by 307 of them in a month.
pub(super) fn train_load(state: &State, repository: &str) -> Load {
    let times = state.times.get(&train_kind(repository));
    let most = times.and_then(|times| builds::usual_most(times));
    most.map_or(Load::UNKNOWN, |most| {
        Load::Takes(Duration::from_millis(most).max(SOON))
    })
}

impl Item {
    /// How long it has run, in what agents read, once that is a minute.
    pub(super) fn so_far(&self) -> String {
        match self.ran.as_secs() >= 60 {
            true => format!(", for {}", duration(self.ran)),
            false => String::new(),
        }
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
            takes: SOON,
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
        builds && now.saturating_duration_since(self.begun) < self.takes
    }
}

/// Notes how long the call `id`, which the gate lets start with `load`, usually takes (`Call::takes`).
pub(super) fn note_takes(state: &mut State, id: Option<&str>, load: Load) {
    let mut runs = state.runs.values_mut();
    let call = id.and_then(|id| runs.find_map(|run| run.calls.get_mut(id)));
    if let Some(call) = call {
        call.takes = load.takes();
    }
}

/// Counts the call `id` of `asker`, which the gate lets start, as running from now on, whoever has
/// reserved: Codex reports a command a moment after its hook answered, and a workflow's job starts a moment
/// after the gate's answer, in which a window could open beside it. What is reported then takes over
/// (`Broker::tool`, `Broker::job_started`). Until then it counts for as long as its chat's work goes on
/// (`forget_unreported`), and takes a build slot by its compilers alone, since nothing tells its end.
pub(super) fn count(
    state: &mut State,
    asker: Asker,
    id: Option<&str>,
    call: impl FnOnce() -> Call,
) {
    let chat = asker.chat;
    let known = |id: &str| state.runs.values().any(|run| run.calls.contains_key(id));
    let Some(id) = id.filter(|id| !known(id)) else {
        return;
    };
    // A workflow's job is no call of a reply, but one of its own.
    if is_job(chat) {
        let job = || Run::of(chat);
        state.runs.entry(chat.into()).or_insert_with(job);
    }
    if let Some(run) = state.runs.values_mut().find(|r| r.conversation == chat) {
        // Whose it is as well: a sub-agent's goes on with the reply that takes over its chat (`Broker::leave`).
        let call = Call {
            unreported: true,
            agent: asker.agent.map(String::from),
            ..call()
        };
        run.calls.insert(id.into(), call);
        began(state, id);
    }
}

/// Lets go of the calls nothing was reported of (`count`) whose chat's work has gone idle since, or
/// that would have ended by `now` if they took no longer than they usually do.
pub(super) fn forget_unreported(state: &mut State, now: Instant) {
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
            !call.unreported || (ran < call.takes && !(idle && ran >= IDLE_FOR))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::behind::tests::{left, listed, look, reads};
    use super::super::tests::{
        command, quiet, rails, random_days, repository_with_train, room_for_one, roomy,
    };
    use super::*;
    use crate::background_work::watch;
    use crate::protocol::{activity::ToolDecoder, workflow::WorkflowDecoder};
    use std::ops::{Range, RangeInclusive};

    const MINUTE: u64 = 60_000;
    /// A folder this computer does not read, as a chat inside WSL works in.
    const GAME: &str = "/home/me/Game";
    const SERVE: &str = "npm run dev -- --port 1485";
    const LOOKS: &str = "git status";
    const FOLLOWS: &str = "tail -f build.log";

    /// A broker that holds other chats at once, their history kept in `history`. It does not look at the computer
    /// by itself: these tests make up the time, and some take longer than the two seconds until it would.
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
        broker.lock().ticking = true;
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
        let first = &broker.lock().queue[0];
        first.holding.is_some() && first.lets > Lets::Nothing
    }
    fn took(broker: &Broker, times: &[(&str, &[u64])]) {
        let mut state = broker.lock();
        for (kind, minutes) in times {
            let took = minutes.iter().map(|m| m * MINUTE).collect();
            state.times.insert(format!("{kind} in /home/me/game"), took);
        }
    }

    #[test]
    fn what_its_kinds_took_and_whether_its_agent_waits_tell_how_long_it_takes() {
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
        // Whether its agent waits for it, and for how many minutes it counts: five where it ends soon, ten
        // where nothing tells, none where it may stay.
        for (command, awaited, minutes) in [
            ("cargo test", true, Some(5)),
            ("cargo test", false, Some(5)),
            ("cargo clippy", true, Some(6)),
            ("cargo build", true, Some(5)),
            ("cargo check", true, Some(6)),
            // Nobody timed these.
            ("make", true, Some(5)),
            ("make", false, Some(10)),
            ("Tools/Build.ps1 -Check", true, Some(5)),
            ("Tools/Run-Tests.ps1 -Changed", true, Some(10)),
            ("Tools/Run-Tests.ps1 -Filter Water", true, Some(5)),
            ("Tools/Run-Tests.ps1 -Filter Water", false, Some(5)),
            ("Tools/Run-Tests.ps1", true, Some(12)),
            // Four times that an engine's tests ended soon do not tell.
            ("Tools/Run-Tests.ps1 -NullRHI", true, Some(10)),
            // The program stays as the command returns.
            ("Tools/Run-Editor.ps1", true, None),
            ("Tools/Run-Game.ps1", true, None),
            // Several at once, which nobody timed together, go by each.
            ("make && Tools/Run-Tests.ps1 -Filter a", true, Some(5)),
            ("make && Tools/Run-Tests.ps1 -Filter a", false, Some(10)),
            ("make && Tools/Run-Tests.ps1", true, Some(12)),
            ("make && Tools/Run-Tests.ps1 -Changed", true, Some(10)),
            ("cargo test && cargo build", true, Some(10)),
            // The first of these had failed as they were timed, behind a pipe.
            ("cargo clippy && cargo test", true, Some(11)),
            ("make && cargo test", false, Some(5)),
            // Nothing tells what it starts but how long that took, often.
            ("dotnet run", true, Some(10)),
            ("cargo run", true, Some(10)),
            ("cargo run --release", true, Some(5)),
            ("make && Tools/Run-Tests.ps1 -NullRHI", true, Some(10)),
            // Together they were timed once, which tells only that they take long.
            ("ninja && Tools/Run-Tests.ps1 -Filter a", true, Some(7)),
            (
                "cmake --build . && Tools/Run-Tests.ps1 -Filter a",
                true,
                Some(5),
            ),
            // What neither builds nor runs.
            ("node soak.mjs", true, Some(5)),
            ("npx playwright test", true, Some(5)),
            ("node soak.mjs", false, Some(10)),
            // A server, whatever builds it first.
            ("npm run dev", true, Some(10)),
            ("cargo test && npm run dev", true, Some(10)),
        ] {
            let takes = |minutes: u64| Load::Takes(Duration::from_secs(minutes * 60));
            let expected = minutes.map_or(Load::Heavy, takes);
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
            let all = "other chats' commands and MCP tool calls wait for now";
            assert!(refusal.reason.contains(all), "{}", refusal.reason);
        }
        broker.tool("run-art", &checked);
        assert_eq!(phase(&broker), "open");
        assert!(tries(&broker, "x", "cargo test", "11", true).is_some());
    }

    /// The call `id` of `chat` began at `at`, of the time a test goes by.
    fn begins_at(broker: &Broker, chat: &str, id: &str, at: Instant) {
        let mut state = broker.lock();
        let run = state.runs.get_mut(&format!("run-{chat}")).unwrap();
        run.calls.get_mut(&format!("claude:{id}")).unwrap().begun = at;
    }
    fn minutes(minutes: u64) -> Duration {
        Duration::from_secs(minutes * 60)
    }
    fn lets(broker: &Broker) -> Lets {
        broker.lock().queue[0].lets
    }

    /// The case of 2026-12-29: a merge train of 103 minutes kept two windows closed, one after the other, and
    /// up to twenty chats waited for both, with builds of ten minutes that would have ended long before it.
    #[tokio::test]
    async fn work_that_has_run_for_half_an_hour_holds_nobody_but_games_and_editors() {
        let folder = tempfile::tempdir().unwrap();
        let broker = broker(None);
        // A train leaves as the computer is looked at.
        broker.lock().ticking = false;
        broker.read_with(roomy);
        let mut rails = rails(&broker);
        let (_, worktrees) = repository_with_train(folder.path(), &["rivers"]);
        broker.run_started("run-ui", "ui");
        broker.land("ui", &worktrees[0], "Fed rivers").unwrap();
        let _ride = rails.next().await;
        let t0 = Instant::now();
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        broker.run_started("run-art", "art");
        took(&broker, &[("cargo build --release", &[6, 10])]);
        const CALL: &str = "a call of an MCP server here";
        let starts = |after: u64, run: &str, awaited: bool| {
            look(&broker, t0 + minutes(after));
            if run == CALL {
                let call = broker.gate_call("art", "unreal-mcp", "execute_python", None, "pc_wait");
                return call.is_none();
            }
            let id = format!("{after} {run} {awaited}");
            let refusal = asks(&broker, "art", run, &id, awaited);
            let ended = runs(&broker, "art", &id, run);
            broker.tool("run-art", &ended);
            // A build waits for the train's to take its memory, in line for a slot.
            refusal.is_none_or(|refusal| refusal.place.is_some())
        };
        let soon = [("cargo test", true), ("node patch.mjs", true)];
        let long = [
            ("cargo build --release", true),
            ("cargo build --release", false),
            ("node soak.mjs", false),
            ("npm run dev", true),
            ("Tools/Run-Tests.ps1", true),
            (CALL, true),
        ];
        for after in [0, 29, 30, 170] {
            for (run, awaited) in soon {
                assert!(starts(after, run, awaited), "{run} after {after} minutes");
            }
            for (run, awaited) in long {
                let started = starts(after, run, awaited);
                assert_eq!(started, after >= 30, "{run} after {after} minutes");
            }
            // The program of a game or an editor stays, however long the train still goes on.
            assert!(!starts(after, "Tools/Run-Game.ps1", true), "{after}");
        }
        // Its window opens as the train arrives, and nothing starts beside it.
        rails.outcomes.send(Ok(Default::default())).unwrap();
        // At once: until the computer was next looked at, two seconds later, anything could start.
        let runs_on = || {
            let state = broker.lock();
            let mut lines = state.lines.values();
            lines.any(|line| line.running.is_some())
        };
        let arrives = async {
            while runs_on() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        let arrived = tokio::time::timeout(Duration::from_secs(60), arrives).await;
        arrived.expect("it arrives");
        assert_eq!((phase(&broker), lets(&broker)), ("open", Lets::Nothing));
        assert!(!starts(171, "node patch.mjs", true));
    }

    /// As a measurement asks no reading has told of anything yet. Until the first did a job of hours held a real
    /// Claude as one that had just begun (found by its test, 2026-12-31).
    #[tokio::test]
    async fn a_long_job_is_long_before_a_reading_tells_of_it() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let now = Instant::now() + minutes(31);
        reads(&broker, "ui", 1.0, now);
        look(&broker, now);
        assert_eq!(lets(&broker), Lets::Long);
    }

    /// How long a server has run tells nothing of when somebody stops it.
    #[tokio::test]
    async fn a_server_that_has_run_for_long_lets_in_what_ends_soon_alone() {
        let broker = broker(None);
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.run_started("run-ui", "ui");
        broker.tool("run-ui", &serve);
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        let t0 = Instant::now();
        for second in (2..=5_400).step_by(2) {
            let now = t0 + Duration::from_secs(second);
            reads(&broker, "ui", 1.0, now);
            look(&broker, now);
            assert_eq!(lets(&broker), Lets::Short, "after {second} seconds");
        }
        let state = broker.lock();
        let reserved = broker.standing(&state, "bench", &[]);
        assert!(!reserved.contains("may take a while"), "{reserved}");
    }

    /// One let in may go on for long after the work it was let in beside, and all others waited for it.
    #[tokio::test]
    async fn short_work_goes_on_while_something_let_in_usually_takes_longer_yet() {
        // A build whose kind takes twelve minutes, and what nothing tells of, which counts for ten.
        for (run, awaited, ends) in [
            ("cargo build --release", true, 47),
            ("node soak.mjs", false, 45),
        ] {
            let broker = broker(None);
            let fuzzed = held_by_a_long_job(&broker);
            took(&broker, &[("cargo build --release", &[12])]);
            let t0 = Instant::now();
            look(&broker, t0 + minutes(40));
            assert!(asks(&broker, "art", run, "late", awaited).is_none());
            let late = runs(&broker, "art", "late", run);
            begins_at(&broker, "art", "late", t0 + minutes(40));
            broker.tool("run-ui", &fuzzed);
            assert_eq!(phase(&broker), "draining");
            for (after, starts) in [
                (41, Lets::Short),
                (ends - 1, Lets::Short),
                (ends, Lets::Nothing),
                (60, Lets::Nothing),
            ] {
                look(&broker, t0 + minutes(after));
                assert_eq!(lets(&broker), starts, "{run} after {after} minutes");
            }
            broker.tool("run-art", &late);
            assert_eq!(phase(&broker), "open");
        }
    }

    /// Each long job let in the next one, of another chat: with jobs of 36 minutes, one every 31, no window
    /// ever opened, also where their agents waited for them and each was expected to end soon (two reviews,
    /// 2026-12-30).
    #[tokio::test]
    async fn long_jobs_one_beside_the_other_keep_no_window_closed_for_good() {
        // Left in the background the second lets none start in its 36 minutes, else the third.
        for (awaited, ends) in [(false, (3, Some(98))), (true, (4, Some(129)))] {
            let broker = broker(None);
            let fuzzed = held_by_a_long_job(&broker);
            let t0 = Instant::now();
            // Each job's chat and end, with the minute that comes in.
            let mut jobs = vec![("ui".to_string(), fuzzed, 36)];
            let mut last = 0;
            let opened = (1..=600).find(|minute| {
                for (chat, ended, _) in jobs.iter().filter(|(.., until)| until == minute) {
                    broker.tool(&format!("run-{chat}"), ended);
                }
                look(&broker, t0 + minutes(*minute));
                if phase(&broker) == "open" {
                    return true;
                }
                // Each try has an id of its own, as a CLI gives it: nothing more counts of one turned away.
                let (chat, id) = (format!("job-{}", jobs.len()), format!("soak-{minute}"));
                broker.run_started(&format!("run-{chat}"), &chat);
                let starts = || asks(&broker, &chat, "node soak.mjs", &id, awaited).is_none();
                if minute - last >= 31 && starts() {
                    let ended = runs(&broker, &chat, &id, "node soak.mjs");
                    begins_at(&broker, &chat, &id, t0 + minutes(*minute));
                    jobs.push((chat, ended, minute + 36));
                    last = *minute;
                }
                false
            });
            assert_eq!((jobs.len(), opened), ends, "awaited: {awaited}");
        }
    }

    /// Behind a train of 109 minutes a job of 95, let in six before its end, held everybody for all but those
    /// six: it was to run for half of the whole wait first (a review, 2026-12-30). How long a job holds others goes by
    /// its round alone, and not by what they waited for before.
    #[tokio::test]
    async fn what_was_let_in_holds_long_work_for_half_an_hour_and_twice_as_long_each_round() {
        let broker = broker(None);
        let mut runs_on = held_by_a_long_job(&broker);
        let mut chat = "ui".to_string();
        let t0 = Instant::now();
        let at = |minute: u64| {
            look(&broker, t0 + minutes(minute));
            lets(&broker)
        };
        // Each round's job begins beside the one before, which ends six minutes later.
        let mut begins = 103;
        for (round, long) in [(1, 30), (2, 60), (3, 120)] {
            assert_eq!(at(begins), Lets::Long, "round {round}");
            let next = format!("job-{round}");
            broker.run_started(&format!("run-{next}"), &next);
            assert!(asks(&broker, &next, "node soak.mjs", &next, false).is_none());
            let ended = runs(&broker, &next, &next, "node soak.mjs");
            begins_at(&broker, &next, &next, t0 + minutes(begins));
            assert_eq!(at(begins + 5), Lets::Long, "round {round}");
            broker.tool(&format!("run-{chat}"), &runs_on);
            // Nothing starts for half of its round's time, or half an hour, then short work, and long work after
            // all of it. What the agent that measures hears says the same.
            let short = std::cmp::max(long / 2, 30);
            let mut each = vec![6, short - 1, short, long - 1, long];
            each.sort_unstable();
            for ran in each {
                let starts = match ran {
                    _ if ran >= long => Lets::Long,
                    _ if ran >= short => Lets::Short,
                    _ => Lets::Nothing,
                };
                assert_eq!(at(begins + ran), starts, "round {round}, {ran} minutes");
                let says = match starts {
                    Lets::Long => "from now on other chats start no game and no editor",
                    Lets::Short => "from now on other chats start only what usually ends within",
                    Lets::Nothing => "other chats start nothing but light commands",
                };
                let reserved = broker.standing(&broker.lock(), "bench", &[]);
                assert!(reserved.contains(says), "{ran} minutes: {reserved}");
                // It hears that this may take long whatever may start: for hours in a later round nothing did, and
                // nothing said so (a review, 2026-12-30).
                let far = reserved.contains("may take a while");
                assert_eq!(far, ran >= 30, "{ran} minutes: {reserved}");
            }
            (runs_on, chat, begins) = (ended, next, begins + long + 1);
        }
        broker.tool(&format!("run-{chat}"), &runs_on);
        assert_eq!(phase(&broker), "open");
    }

    /// Beside a server that was let in short work started for five minutes, and again after half an hour,
    /// though its age says nothing (a review, 2026-12-30).
    #[tokio::test]
    async fn beside_a_server_that_was_let_in_nothing_starts_whatever_its_age() {
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        let t0 = Instant::now();
        look(&broker, t0 + minutes(31));
        assert!(asks(&broker, "art", SERVE, "serve", false).is_none());
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-art", &serve);
        begins_at(&broker, "art", "serve", t0 + minutes(31));
        broker.tool("run-ui", &fuzzed);
        for second in [60, 450, 1_798, 1_802, 7_200] {
            look(&broker, t0 + minutes(31) + Duration::from_secs(second));
            assert_eq!(lets(&broker), Lets::Nothing, "after {second} seconds");
            assert_eq!(broker.lock().queue[0].age, None);
        }
    }

    /// Days that went wrong once, by what a chat ran beside a long job of its own or of another's (reviews,
    /// 2026-12-30): one thing was taken for what another did, and then everybody waited for hours, or one thing
    /// let in the next for as many.
    #[test]
    fn what_a_chat_runs_side_by_side_is_told_apart() {
        let fuzz = |seconds| (0, Work::of("node fuzz.mjs", true, seconds));
        let soak = |seconds| Work::of("node soak.mjs", false, seconds);
        let idles = |run| Work {
            works: None,
            ..Work::of(run, false, 100_000)
        };
        let poll = || idles("node poll.mjs");
        let watcher = || Work {
            works: Some((60, 1 << 40)),
            ..idles("node watch.mjs")
        };
        let once = |seconds, waits| Work {
            waits,
            ..soak(seconds)
        };
        // One small command after the other, but for some seconds of each minute.
        let small = |run, seconds: Range<u64>, gap: u64, works| {
            let at = seconds.step_by(2).filter(move |second| second % 60 >= gap);
            let work = move || Work {
                works,
                ..Work::of(run, true, 2)
            };
            at.map(move |second| (second, 1, work()))
        };
        // Behind `first` and what `begins` at which second in which chat. Beside that scripts begin: of how many
        // seconds each, one every so many from which second on, by turns in which chats.
        let plays = |first: Vec<(usize, Work)>,
                     begins: Vec<(u64, usize, Work)>,
                     scripts: Option<(u64, u64, u64, Range<u64>)>| {
            let of = |(second, at, work)| ((second, at), work);
            let mut begins: HashMap<(u64, usize), Work> = begins.into_iter().map(of).collect();
            day(first, |at, second, _, _| {
                let script = || {
                    let (seconds, every, from, chats) = scripts.clone()?;
                    let since = second.checked_sub(from)?;
                    let turn = chats.start + since / every % (chats.end - chats.start);
                    (at as u64 == turn && since.is_multiple_of(every)).then(|| soak(seconds))
                };
                begins.remove(&(second, at)).or_else(script)
            })
        };
        // Its window opens within so many minutes, and nobody waits in vain for one.
        let goes_well = |name: &str, within: u64, first, begins, scripts| {
            let went = plays(first, begins, scripts);
            assert!(went.goes_well(within, 60), "{name}: {went:?}");
        };
        // It was newer work for good, and no reading told of the job alone.
        goes_well(
            "a server beside a long job of its chat",
            165,
            vec![fuzz(9_600)],
            vec![(1_860, 0, Work::of(SERVE, false, 7_800))],
            None,
        );
        // What the chat's idle minutes had told before counted for the script.
        goes_well(
            "a script begun beside a server of its chat",
            165,
            vec![fuzz(1_920)],
            vec![(1_860, 1, idles(SERVE)), (1_880, 1, soak(7_700))],
            None,
        );
        // Each was taken for idle for the rest of its hours, and the server for what it did.
        goes_well(
            "a script that waits for longer than it worked, beside a server",
            165,
            vec![fuzz(2_100)],
            vec![(1_860, 1, once(7_700, (40, 70))), (1_966, 1, idles(SERVE))],
            None,
        );
        // It had worked as it started, and was taken for the tests beside it once these had paused: after minutes
        // of work or a few seconds, and where something small ran in that pause.
        let on_and_off = Some((118, 120));
        for (worked, waits, works, small) in [
            (270, 18, Some((1, 1)), false),
            (270, 18, Some((1, 1)), true),
            (6, 24, Some((1, 1)), false),
            (6, 24, on_and_off, false),
        ] {
            let starts = Work {
                works: Some((50, 1 << 40)),
                ..idles(SERVE)
            };
            let asks = Work {
                works: None,
                ..Work::of("curl -fsS http://localhost:1485/health", true, 2)
            };
            goes_well(
                "tests that pause once, beside a server that has just started",
                190,
                vec![fuzz(2_280)],
                vec![
                    (1_860, 1, starts),
                    (
                        1_912,
                        1,
                        Work {
                            works,
                            ..once(9_000, (worked, waits))
                        },
                    ),
                    (if small { 1_912 + worked + 8 } else { 1 }, 1, asks),
                ],
                None,
            );
        }
        // Until it had worked for as long as it waited before it held everybody but with short work. Half an hour
        // of work is enough, as it is for what works from the start.
        let waits = vec![fuzz(4_204), (1, once(10_800, (0, 4_200)))];
        let went = plays(waits, vec![], None);
        assert!(
            went.goes_well(185, 1_800),
            "a job that waits first: {went:?}"
        );
        // It had worked for an hour before it waited for less, and held everybody for as long again.
        goes_well(
            "a job that waits in the middle",
            245,
            vec![fuzz(6_060), (1, once(14_400, (3_600, 2_400)))],
            vec![],
            None,
        );
        // A server that begins in a pause of a job, or for which it waits, is what works until it may have started,
        // and no longer.
        let starts = Work {
            works: Some((20, 1 << 40)),
            ..idles(SERVE)
        };
        for (first, server) in [
            (once(9_600, (1_844, 20)), (1_860, 1, idles(SERVE))),
            (once(9_600, (1_860, 29)), (1_884, 1, starts)),
        ] {
            let went = plays(vec![fuzz(1_920), (1, first)], vec![server], None);
            assert!(went.goes_well(165, 300), "a server in a pause: {went:?}");
        }
        // What began in its pause may have been what worked from then on.
        goes_well(
            "a poll that begins as a job pauses",
            165,
            vec![fuzz(2_520), (1, once(9_600, (2_400, 20)))],
            vec![(2_416, 1, poll())],
            None,
        );
        // Each server woke the poll beside it, which let in the next, also where the chat had worked until shortly
        // before.
        let serves = |second: u64| (second, 1, Work::of(SERVE, false, 180));
        for beside in [None, Some((1, soak(1_844)))] {
            let first = [fuzz(1_920), (1, poll())].into_iter().chain(beside);
            goes_well(
                "a poll beside one server after the other",
                35,
                first.collect(),
                (1_860..9_000).step_by(120).map(serves).collect(),
                None,
            );
        }
        // Each script that became older work woke the poll beside it, which let in the next.
        goes_well(
            "polls beside scripts of two chats by turns",
            130,
            vec![fuzz(3_780)],
            vec![(1_860, 1, poll()), (1_860, 2, poll())],
            Some((1_920, 720, 1_920, 1..3)),
        );
        // What proved the job that worked proved the poll as well, which let in the next as the first of them.
        goes_well(
            "a poll beside one job after the other",
            100,
            vec![(1, poll()), (1, soak(1_920))],
            vec![],
            Some((1_920, 1_860, 1_860, 1..2)),
        );
        // That it had worked once let it count for good.
        for (seconds, every, within) in [(240, 180, 85), (1_920, 1_860, 100)] {
            goes_well(
                "a watcher that read all first, beside scripts",
                within,
                vec![fuzz(3_780)],
                vec![(1_860, 1, watcher())],
                Some((seconds, every, 1_980, 1..2)),
            );
        }
        // It went on by what a script did that began minutes after the tests beside it had ended, and let in a job of
        // an hour.
        for (seconds, before, within) in [(240, 0, 42), (720, 0, 50), (720, 10, 50)] {
            let tests = soak(1_920 + before).begun(before);
            goes_well(
                "a poll whose tests have ended, beside a script",
                within,
                vec![fuzz(2_160), (1, poll()), (1, tests)],
                vec![
                    (2_100, 1, Work::of("node smoke.mjs", true, seconds)),
                    (2_460, 2, soak(3_600)),
                ],
                None,
            );
        }
        // It had run for long, which counted for the script beside it that had just begun.
        for (seconds, begins, within) in [(240, 60, 6), (720, 60, 14), (720, 0, 14)] {
            let smoke = Work::of("node smoke.mjs", true, seconds);
            let mut first = vec![fuzz(190), (1, poll().begun(2_100))];
            let mut later = vec![(240, 2, soak(3_600))];
            match begins {
                0 => first.push((1, smoke)),
                _ => later.push((begins, 1, smoke)),
            }
            goes_well("an old poll beside a script", within, first, later, None);
        }
        // The first tests of a watcher that began beside it proved it to work.
        let first_tests = Work {
            works: Some((240, 1 << 40)),
            ..idles("npx vitest --watch")
        };
        goes_well(
            "an old poll beside a watcher that begins",
            6,
            vec![fuzz(190), (1, poll().begun(2_100))],
            vec![(60, 1, first_tests), (240, 2, soak(3_600))],
            None,
        );
        // It kept what the tests beside it had proved, since another script ran on as they ended.
        goes_well(
            "a poll whose tests end beside a script",
            36,
            vec![(1, soak(1_930).begun(10)), (1, poll())],
            vec![
                (1_860, 1, Work::of("node smoke.mjs", true, 240)),
                (1_980, 2, soak(3_600)),
            ],
            None,
        );
        // It waited, and was taken to go on by what a script did that began meanwhile.
        for (seconds, within) in [(240, 40), (720, 48)] {
            goes_well(
                "a job that waits, beside a script that begins",
                within,
                vec![fuzz(2_160), (1, once(20_000, (1_920, 8_000)))],
                vec![
                    (2_100, 1, Work::of("node smoke.mjs", true, seconds)),
                    (2_190, 2, soak(3_600)),
                ],
                None,
            );
        }
        // Each rest between two of them let it count for longer, and so the next one start.
        let script = |second| (second, 1, Work::of("node patch.mjs", true, 60));
        goes_well(
            "a poll beside one script after the other",
            10,
            vec![(1, poll())],
            (10..12_000).step_by(64).map(script).collect(),
            None,
        );
        // It is hours old, but each time it works for two minutes alone, and let in the next job each time.
        let tests = Work {
            works: Some((120, 1_800)),
            ..idles("node watch.mjs")
        };
        goes_well(
            "a watcher that runs its tests every half hour",
            100,
            vec![fuzz(1_900), (1, tests)],
            vec![],
            Some((1_920, 1_860, 1_860, 2..3)),
        );
        // It was taken for what had worked all along, and counted for good.
        goes_well(
            "a poll beside a script that waits first",
            85,
            vec![fuzz(3_780)],
            vec![(1_860, 1, once(1_980, (0, 90))), (1_920, 1, poll())],
            Some((240, 180, 3_810, 1..2)),
        );
        for (seconds, every, within) in [(240, 180, 85), (1_920, 1_860, 100)] {
            goes_well(
                "a poll beside a server at work",
                within,
                vec![fuzz(3_780)],
                vec![
                    (1_860, 1, Work::of(SERVE, false, 1_980)),
                    (1_920, 1, poll()),
                ],
                Some((seconds, every, 3_810, 1..2)),
            );
        }
        // It may have been what worked as well, and nothing told of the job alone.
        goes_well(
            "a log that is followed beside a long job",
            165,
            vec![fuzz(9_600), (0, idles(FOLLOWS))],
            vec![],
            None,
        );
        // Where one small command follows the other something ends in every reading, and so none told that a job of
        // the chat went on after a pause.
        for (run, until) in [("node patch.mjs", 4_800), (LOOKS, 9_600)] {
            goes_well(
                "small commands beside a job",
                165,
                vec![fuzz(2_460), (1, once(9_600, (2_400, 20)))],
                small(run, 2_410..until, 0, None).collect(),
                None,
            );
        }
        // Each was taken for what these did, and let in the scripts of another chat for good.
        for (name, waits) in [("a poll", poll()), ("a watcher", watcher())] {
            let looks = small(LOOKS, 1_920..9_000, 12, Some((1, 1)));
            goes_well(
                &format!("{name} beside small commands"),
                100,
                vec![fuzz(5_400)],
                [(1_860, 1, waits)].into_iter().chain(looks).collect(),
                Some((240, 180, 1_980, 2..3)),
            );
        }
    }

    /// Whatever chats run, one thing beside another and always more of it, a day goes well. These notice every
    /// part of the rule taken out that any of 120 did. Those asked for (`random_days`) say how each went.
    #[test]
    fn whatever_chats_run_a_window_opens_and_long_work_holds_nobody() {
        let asked = random_days();
        let days = asked.clone().map(Iterator::collect);
        let days: Vec<u64> = days.unwrap_or(vec![1, 2, 20, 47, 112]);
        let mut bad = vec![];
        for (seed, went) in crate::light::each(&days, |seed| (*seed, random_day(*seed))) {
            if asked.is_some() {
                let (opens, [proved, other], nothing) = (went.opened, went.held, went.nothing);
                eprintln!("{seed}: opens after {opens:?} min, held for {proved} s and {other} s, nothing starts for {nothing} min");
            }
            if !went.goes_well(24 * 60, 60 * 60) {
                bad.push((seed, went));
            }
        }
        assert!(bad.is_empty(), "days that went wrong: {bad:?}");
    }

    /// How a `day` went.
    #[derive(Debug)]
    struct Went {
        /// After how many minutes its window opened.
        opened: Option<u64>,
        /// For how many seconds on end at most others could not start long work though a job had really worked for a
        /// minute and run for its round's time: one that never pauses and was proved to work within a quarter of an
        /// hour, and any other, in whose next pause the window opens, or beside which something newer may be what
        /// works.
        held: [u64; 2],
        /// For how many minutes on end at most nothing started.
        nothing: u64,
    }
    impl Went {
        /// Whether its window opened within so many `minutes`, and no such job held the others for longer than half
        /// a minute, nor any other for that many `seconds`.
        fn goes_well(&self, minutes: u64, seconds: u64) -> bool {
            let opens = self.opened.is_some_and(|after| after <= minutes);
            let [proved, other] = self.held;
            opens && proved <= 30 && other < seconds
        }
    }

    /// What a chat of a `day` runs or wants to.
    #[derive(Clone)]
    struct Work {
        id: String,
        run: &'static str,
        awaited: bool,
        seconds: u64,
        /// It works for the first so many seconds of every so many, as a job does that waits for something now and
        /// then, a server that is asked something, or a watcher that runs its tests again, or once, as one does
        /// that reads all first. None of a poll, which only waits.
        works: Option<(u64, u64)>,
        /// When it waits once, and for how long.
        waits: (u64, u64),
        until: u64,
    }
    impl Work {
        /// `run` for so many `seconds`, all of them at work.
        fn of(run: &'static str, awaited: bool, seconds: u64) -> Self {
            Self {
                id: String::new(),
                run,
                awaited,
                seconds,
                works: Some((1, 1)),
                waits: (0, 0),
                until: seconds,
            }
        }
        /// The same, begun so many `seconds` before the measurement asks.
        fn begun(self, seconds: u64) -> Self {
            Self {
                until: self.seconds - seconds,
                ..self
            }
        }
        fn pauses(&self) -> bool {
            self.works != Some((1, 1)) || self.waits != (0, 0)
        }
        fn ran(&self, second: u64) -> u64 {
            second + self.seconds - self.until
        }
        /// For how long it has run but for its wait, unless it waits now.
        fn ran_on(&self, second: u64) -> Option<u64> {
            let (from, waits) = self.waits;
            match self.ran(second) {
                ran if ran < from => Some(ran),
                ran => ran.checked_sub(from + waits),
            }
        }
        fn is_busy(&self, second: u64) -> bool {
            let (works, every) = self.works.unwrap_or((0, 1));
            let ran = self.ran_on(second);
            ran.is_some_and(|ran| ran % every < works)
        }
        /// For how long it has worked on end, but for pauses too short for a window to open in.
        fn at_work(&self, second: u64) -> Option<u64> {
            let (works, every) = self.works?;
            let ran = self.ran_on(second)?;
            match every - works < IDLE_FOR.as_secs() {
                true => Some(ran),
                false => (ran % every < works).then_some(ran % every),
            }
        }
    }

    /// Plays a day of five chats while another waits to measure behind `first`, each with the number of its chat:
    /// `next` says what a chat wants to start at a second, by what it runs and whether it already waits to start
    /// something. It tries again every twenty seconds until that may start.
    fn day(
        first: Vec<(usize, Work)>,
        mut next: impl FnMut(usize, u64, &[Work], bool) -> Option<Work>,
    ) -> Went {
        let broker = broker(None);
        let chats = ["a", "b", "c", "d", "e"];
        broker.set_settings(Settings::default()).unwrap();
        // The measurement asks some hours from now, so that what runs then may have begun before.
        let t0 = Instant::now() + 8 * LONG;
        let mut running: Vec<Vec<Work>> = vec![vec![]; chats.len()];
        let mut wanted: Vec<Vec<(Work, u64)>> = vec![vec![]; chats.len()];
        let mut made = 0;
        let mut named = |work: Work| {
            made += 1;
            let id = format!("work-{made}");
            Work { id, ..work }
        };
        let begins = |chat: &str, work: &Work, now: Instant| {
            let light = light::is_light(work.run);
            let load = match light {
                true => Load::Light,
                false => broker.load(work.run, None, work.awaited),
            };
            let mut state = broker.lock();
            let holds = |r: &Reservation| r.holds(chat, false, load);
            if state.queue.first().is_some_and(holds) {
                return false;
            }
            let id = work.id.as_str();
            count(&mut state, chat.into(), Some(id), || {
                Call::of(work.run, None)
            });
            note_takes(&mut state, Some(id), load);
            state.began.insert(id.into(), now);
            let run = state.runs.get_mut(&format!("run-{chat}")).unwrap();
            let call = run.calls.get_mut(id).unwrap();
            (call.begun, call.unreported, call.light) = (now, false, light);
            true
        };
        for chat in chats {
            broker.run_started(&format!("run-{chat}"), chat);
        }
        for (at, work) in first {
            let work = named(work);
            let ran = Duration::from_secs(work.ran(0));
            assert!(begins(chats[at], &work, t0 - ran));
            running[at].push(work);
        }
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        {
            let first = &mut broker.lock().queue[0];
            first.first = Some(t0);
            first.seen.clear();
        }
        let (mut none, mut nothing) = (0, 0);
        let (mut vain, mut held) = ([0, 0], [0, 0]);
        for second in (2..=86_400).step_by(2) {
            let now = t0 + Duration::from_secs(second);
            for (at, chat) in chats.iter().enumerate() {
                let ended = |work: &Work| work.until <= second;
                // A reading finds what a command did until it ended.
                let last = |work: &Work| ended(work) && work.is_busy(second - 2);
                let mut busy = running[at].iter().any(last);
                for work in running[at].iter().filter(|work| ended(work)) {
                    let mut state = broker.lock();
                    let run = state.runs.get_mut(&format!("run-{chat}")).unwrap();
                    run.calls.remove(&work.id);
                }
                running[at].retain(|work| !ended(work));
                let wants = next(at, second, &running[at], !wanted[at].is_empty());
                wanted[at].extend(wants.map(|work| (named(work), second)));
                wanted[at].retain(|(work, since)| {
                    let begun = (second - since) % 20 == 0 && begins(chat, work, now);
                    if begun {
                        let (until, work) = (second + work.seconds, work.clone());
                        running[at].push(Work { until, ..work });
                    }
                    !begun
                });
                busy |= running[at].iter().any(|work| work.is_busy(second));
                reads(&broker, chat, if busy { 1.0 } else { 0.0 }, now);
            }
            look(&broker, now);
            let state = broker.lock();
            let first = &state.queue[0];
            if first.opened.is_some() {
                return Went {
                    opened: Some(second / 60),
                    held,
                    nothing: nothing / 60,
                };
            }
            // Of a job that works for long, whether it never pauses and readings proved within a quarter of an hour
            // that it works.
            let long = running.iter().flatten().filter_map(|work| {
                let round = first.rounds.get(&work.id).copied().unwrap_or(0);
                let is_long = work.ran(second) > lets_after(round).as_secs();
                let works = work.run != SERVE && work.at_work(second) > Some(60);
                let seen = first.seen.get(&work.id)?;
                let since = now.saturating_duration_since(seen.proved);
                let proved = seen.proven > Some(0.0) && since < LONG / 2;
                (is_long && works).then_some(!work.pauses() && proved)
            });
            let long: Vec<bool> = long.collect();
            let lets = first.lets;
            for (at, any) in [long.contains(&true), !long.is_empty()]
                .into_iter()
                .enumerate()
            {
                let in_vain = any && lets != Lets::Long;
                vain[at] = if in_vain { vain[at] + 2 } else { 0 };
                held[at] = held[at].max(vain[at]);
            }
            none = if lets == Lets::Nothing { none + 2 } else { 0 };
            nothing = nothing.max(none);
        }
        Went {
            opened: None,
            held,
            nothing: nothing / 60,
        }
    }

    /// A day of chats that always want more, by numbers drawn from `seed`, behind a job of up to 110 minutes and
    /// what else they ran as the measurement asked.
    fn random_day(seed: u64) -> Went {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut draw = |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) % below
        };
        let seconds = 60 * (10 + draw(100));
        let mut first = vec![(0, Work::of("node fuzz.mjs", true, seconds))];
        for at in 0..5 {
            for _ in 0..draw(3) {
                let work = some_work(&mut draw);
                let before = draw(work.seconds.min(4_000));
                if !work.awaited {
                    first.push((at, work.begun(before)));
                }
            }
        }
        // One chat of three runs its long jobs one after the other, each begun a minute before the last ends.
        let on_end = [(); 5].map(|_| draw(3) == 0);
        // For five minutes of fifteen each runs one small command after the other, with a gap now and then or none.
        // In half a minute of these none does, or a poll beside them kept the window closed for a whole day.
        let small = [(); 5].map(|_| {
            (
                [LOOKS, LOOKS, "node patch.mjs"][draw(3) as usize],
                1 + draw(3),
            )
        });
        day(first, |at, second, running, wants| {
            let jobs = || running.iter().filter(|work| work.run == "node soak.mjs");
            let ends = |work: &Work| work.until - second <= 60;
            if on_end[at] && !wants && jobs().count() == 1 && jobs().any(ends) {
                return jobs().next().cloned();
            }
            if running.iter().any(|work| work.awaited) {
                return None;
            }
            let (run, gaps) = small[at];
            let looks = (second / 300 + at as u64).is_multiple_of(3) && second % 300 < 270;
            if looks && (run == LOOKS || !wants) && draw(gaps) == 0 {
                return Some(Work::of(run, true, 2));
            }
            if wants || draw(30) != 0 {
                return None;
            }
            // No more than three things at once in the background.
            let work = some_work(&mut draw);
            (work.awaited || running.len() < 3).then_some(work)
        })
    }

    /// What a chat of a `random_day` starts.
    fn some_work(draw: &mut impl FnMut(u64) -> u64) -> Work {
        let always = Some((1, 1));
        // Of four jobs one waits for something now and then, for up to a minute and a half, and one for a moment.
        let every = 60 + draw(600);
        let pauses = Some((every - (4 + draw(90)).min(every / 2), every));
        let moment = Some((every - 2 * (1 + draw(4)), every));
        let job = [pauses, moment, always, always][draw(4) as usize];
        let asked = Some((2 + draw(60), 90 + draw(300)));
        // One of four waits once, early on, for longer than it worked, or for long before it works.
        let once = (10 + draw(60), 20 + draw(200));
        let waits = [once, (0, draw(4_000)), (0, 0), (0, 0)][draw(8).min(3) as usize];
        // It reads all first, or works again now and then, for a quarter of the time at most.
        let reads_first = Some((5 + draw(100), 1 << 40));
        let runs = 60 + draw(240);
        let again = Some((runs, runs * (4 + draw(12))));
        let (run, awaited, seconds, works) = match draw(100) {
            0..=59 => ("node patch.mjs", true, 4 + draw(240), always),
            // Expected to end soon, and far off.
            60..=64 => ("node patch.mjs", true, 360 + draw(2_700), job),
            65..=79 => ("node soak.mjs", false, 60 + draw(3_500), job),
            80..=81 => ("node poll.mjs", false, 200_000, None),
            82 => ("node watch.mjs", false, 200_000, again),
            83 => ("node watch.mjs", false, 200_000, reads_first),
            84..=86 => (SERVE, false, 60 + draw(1_200), always),
            87..=93 => (SERVE, false, 600 + draw(9_000), asked),
            94..=96 => (SERVE, false, 600 + draw(9_000), reads_first),
            _ => (FOLLOWS, false, 200_000, None),
        };
        Work {
            works,
            waits,
            ..Work::of(run, awaited, seconds)
        }
    }

    /// The history says what was let in and how much later the window opened for it, also of what first kept
    /// it closed once it had run for half an hour and was older work: until then its chat's work idled.
    #[tokio::test]
    async fn what_was_let_in_stays_that_however_late_it_began_to_work() {
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        let t0 = Instant::now();
        look(&broker, t0 + minutes(31));
        assert!(asks(&broker, "art", "node soak.mjs", "soak", false).is_none());
        begins_at(&broker, "art", "soak", t0 + minutes(31));
        look(&broker, t0 + minutes(62));
        assert_eq!(broker.lock().queue[0].blockers.len(), 2);
        broker.tool("run-ui", &fuzzed);
        let report = broker.release("bench").unwrap();
        assert_eq!(report.record["meanwhile"]["commands"], 1);
    }

    /// A merge train waited for every measurement to end, whatever its length and however long the window was
    /// off: one repository's take half a minute, another's an hour.
    #[tokio::test]
    async fn a_merge_train_leaves_as_other_work_of_its_length_starts() {
        const REPOSITORY: &str = "github.com/simpx-tech/bluevox";
        // What the last ones took, how long the older work has run, and whether it leaves.
        let cases: [(&[u64], u64, bool); 5] = [
            (&[], 29, false),
            (&[], 30, true),
            (&[40_000, 90_000], 1, true),
            (&[61 * MINUTE], 29, false),
            (&[61 * MINUTE], 30, true),
        ];
        for (took, after, leaves) in cases {
            let folder = tempfile::tempdir().unwrap();
            let broker = broker(None);
            broker.read_with(roomy);
            let mut rails = rails(&broker);
            let (_, worktrees) = repository_with_train(folder.path(), &["rivers"]);
            let kind = train_kind(REPOSITORY);
            broker.lock().times.insert(kind.clone(), took.to_vec());
            let _fuzzed = held_by_a_long_job(&broker);
            let t0 = Instant::now();
            look(&broker, t0 + minutes(after));
            broker.land("art", &worktrees[0], "Fed rivers").unwrap();
            // Looking at the computer now and then, by the test's clock.
            let left = async {
                loop {
                    look(&broker, t0 + minutes(after));
                    broker.regrant();
                    tokio::select! {
                        _ = rails.next() => break,
                        _ = tokio::time::sleep(Duration::from_millis(20)) => {}
                    }
                }
            };
            let patience = Duration::from_millis(if leaves { 30_000 } else { 400 });
            let left = tokio::time::timeout(patience, left).await.is_ok();
            assert_eq!(left, leaves, "{took:?} after {after} minutes");
            if !left {
                continue;
            }
            // The next one goes by what this one took.
            rails.outcomes.send(Ok(Default::default())).unwrap();
            let times = || broker.lock().times[&kind].len();
            let arrives = async {
                while times() == took.len() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            };
            let arrived = tokio::time::timeout(Duration::from_secs(30), arrives).await;
            arrived.expect("it arrives");
        }
    }

    /// Codex reports a call of a tool a moment after its hook answered, as it does a command: a window
    /// opened beside the one that was let in.
    #[tokio::test]
    async fn a_tool_call_the_gate_lets_in_counts_from_its_answer_until_it_ends() {
        let mut decoder = ToolDecoder::default();
        let mut line = |method: &str, status: &str| {
            let item = json!({"type":"mcpToolCall","id":"late","server":"unreal-mcp","tool":"execute_python","status":status,"arguments":{}});
            let line =
                json!({"method":method,"params":{"threadId":"root","turnId":"t","item":item}});
            decoder.codex_server(&line, "root").pop().unwrap()
        };
        let started = line("item/started", "inProgress");
        let ended = line("item/completed", "completed");
        let asks = |broker: &Broker| {
            let (server, tool, id) = ("unreal-mcp", "execute_python", Some(started.id.as_str()));
            let refused = broker.gate_call("art", server, tool, id, "pc_wait");
            assert!(refused.is_none());
        };
        // Beside a long job, and before anybody reserves.
        for beside in [true, false] {
            let broker = broker(None);
            broker.run_started("run-art", "art");
            if beside {
                let fuzzed = held_by_a_long_job(&broker);
                broker.run_started("run-art", "art");
                look(&broker, Instant::now() + minutes(30));
                asks(&broker);
                broker.tool("run-ui", &fuzzed);
            } else {
                asks(&broker);
                broker.run_started("run-bench", "bench");
                broker.reserve("run-bench", "bench", "Frame timing", None);
            }
            assert_eq!(phase(&broker), "draining", "beside a job: {beside}");
            {
                let state = broker.lock();
                let call = &state.runs["run-art"].calls[&started.id];
                assert!(call.unreported && call.renders);
                assert_eq!(call.label, "execute_python of unreal-mcp");
            }
            // Its report names nothing new, and the call was let go of ten minutes later, as if never told of.
            broker.tool("run-art", &started);
            assert!(!broker.lock().runs["run-art"].calls[&started.id].unreported);
            let _ = broker.settled(&mut broker.lock(), Instant::now() + minutes(11));
            assert_eq!(phase(&broker), "draining", "beside a job: {beside}");
            broker.tool("run-art", &ended);
            assert_eq!(phase(&broker), "open", "beside a job: {beside}");
        }
    }

    /// The last older job may end between the gate's answer to a workflow's job and that job's start, which
    /// began beside a window that had opened meanwhile.
    #[tokio::test]
    async fn a_workflow_s_job_counts_from_the_gate_s_answer_on() {
        let broker = broker(None);
        broker.read_with(roomy);
        for (id, run) in [
            ("soak", "node soak.mjs"),
            ("build", "cargo build --release"),
        ] {
            let fuzzed = held_by_a_long_job(&broker);
            let id = format!("workflow:run-1:{id}");
            // Turned back while that job was young, it asks again as the same call.
            assert!(broker.gate(&id, run, Some(&id), "pc_wait").is_some());
            assert!(!broker.lock().runs.contains_key(&id), "it runs nothing yet");
            look(&broker, Instant::now() + minutes(30));
            assert!(broker.gate(&id, run, Some(&id), "pc_wait").is_none());
            broker.tool("run-ui", &fuzzed);
            assert_eq!(phase(&broker), "draining", "{run}");
            broker.job_started(&id, run);
            assert_eq!(phase(&broker), "draining", "{run}");
            broker.job_ended(&id);
            assert_eq!(phase(&broker), "open", "{run}");
            // The report leaves out the call it turned back, but not the one that ran.
            let report = broker.release("bench").unwrap();
            assert_eq!(report.record["meanwhile"]["commands"], 1, "{run}");
        }
    }

    /// Claude Code reports a build before it asks the gate, and Codex after: only the former's counted for
    /// as long as its kind takes, and a window opened beside the other as it waited for a lock.
    #[tokio::test]
    async fn a_build_counts_as_the_gate_read_it_whoever_tells_of_it_first() {
        for reported in [true, false] {
            let broker = broker(None);
            took(&broker, &[("cargo build --release", &[17, 15, 14])]);
            broker.run_started("run-x", "x");
            let report = || runs(&broker, "x", "build", "cargo build --release");
            let _built = reported.then(report);
            assert!(asks(&broker, "x", "cargo build --release", "build", true).is_none());
            let _built = (!reported).then(report);
            let takes = broker.lock().runs["run-x"].calls["claude:build"].takes;
            assert_eq!(takes, minutes(17), "reported first: {reported}");
        }
    }

    /// Claude Code tells of a command's end twice, a moment apart, and a build's time was kept for each (found by
    /// the run with a real one, 2026-12-31).
    #[tokio::test]
    async fn a_build_whose_end_is_told_twice_keeps_its_time_once() {
        let broker = broker(None);
        broker.read_with(roomy);
        let built = runs(&broker, "x", "build", "cargo build");
        assert!(asks(&broker, "x", "cargo build", "build", true).is_none());
        broker.tool("run-x", &built);
        broker.tool("run-x", &built);
        let state = broker.lock();
        let kept: Vec<usize> = state.times.values().map(Vec::len).collect();
        assert_eq!(kept, [1]);
    }

    /// A workflow's command counted for five minutes whatever the gate had read of it, and how long its
    /// server had run told when that would end.
    #[tokio::test]
    async fn what_a_workflow_runs_counts_as_the_gate_read_it() {
        let broker = broker(None);
        let jobs = ["node soak.mjs", "npm run dev"].map(|run| {
            let ticket = broker.ticket(&format!("workflow:run-1:{run}"));
            assert_eq!(ticket.admit(run, GAME), Ok(()));
            ticket
        });
        let state = broker.lock();
        let [soak, serve] = [0, 1].map(|at| &state.runs[&jobs[at].id].calls[&jobs[at].id]);
        assert_eq!((soak.takes, soak.lasts), (minutes(10), None));
        assert_eq!((serve.takes, serve.lasts), (minutes(10), Some(true)));
        drop(state);
    }

    /// Told that a measurement waited for nothing but its server, a chat was to stop it while another's
    /// build of 24 minutes, let in beside a long job, had 23 to go.
    #[tokio::test]
    async fn a_server_beside_a_long_build_that_was_let_in_tells_nobody() {
        let (broker, listing) = super::super::behind::tests::broker(0.0);
        for chat in ["bench", "ui", "api", "x"] {
            broker.run_started(&format!("run-{chat}"), chat);
        }
        took(&broker, &[("cargo build --release", &[24])]);
        let long = runs(&broker, "api", "long", "node fuzz.mjs");
        broker.reserve("run-bench", "bench", "Frame times", None);
        let t0 = Instant::now();
        look(&broker, t0 + minutes(33));
        assert!(asks(&broker, "ui", SERVE, "serve", false).is_none());
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        begins_at(&broker, "ui", "serve", t0 + minutes(33));
        *listing.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        look(&broker, t0 + minutes(33));
        assert!(asks(&broker, "x", "cargo build --release", "build", true).is_none());
        let built = runs(&broker, "x", "build", "cargo build --release");
        begins_at(&broker, "x", "build", t0 + minutes(33));
        broker.tool("run-api", &long);
        let says = |seconds: RangeInclusive<u64>| {
            let mut said = false;
            for second in seconds.step_by(2) {
                let now = t0 + minutes(33) + Duration::from_secs(second);
                for chat in ["ui", "x"] {
                    reads(&broker, chat, 1.0, now);
                }
                said |= look(&broker, now);
            }
            said
        };
        assert!(!says(2..=120));
        broker.tool("run-x", &built);
        assert!(says(122..=150), "it alone keeps the window closed now");
    }

    /// Nor does one beside a command that was to end soon and has run for longer: both had run for six
    /// minutes as the older work ended, and the server's chat was told to stop it (a review, 2026-12-30).
    #[tokio::test]
    async fn a_server_beside_a_command_that_took_longer_than_it_should_tells_nobody() {
        let (broker, listing) = super::super::behind::tests::broker(0.0);
        for chat in ["bench", "ui", "api", "x"] {
            broker.run_started(&format!("run-{chat}"), chat);
        }
        let long = runs(&broker, "api", "long", "node fuzz.mjs");
        broker.reserve("run-bench", "bench", "Frame times", None);
        let t0 = Instant::now();
        look(&broker, t0 + minutes(33));
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        begins_at(&broker, "ui", "serve", t0 + minutes(33));
        *listing.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        let patched = runs(&broker, "x", "patch", "node patch.mjs");
        begins_at(&broker, "x", "patch", t0 + minutes(33));
        look(&broker, t0 + minutes(33));
        let says = |seconds: RangeInclusive<u64>| {
            let mut said = false;
            for second in seconds.step_by(2) {
                let now = t0 + minutes(33) + Duration::from_secs(second);
                for chat in ["ui", "x"] {
                    reads(&broker, chat, 1.0, now);
                }
                said |= look(&broker, now);
            }
            said
        };
        assert!(!says(2..=360));
        broker.tool("run-api", &long);
        assert!(!says(362..=600));
        broker.tool("run-x", &patched);
        assert!(says(602..=630), "it alone keeps the window closed now");
    }

    /// Of a build that no CLI reports nothing tells the end, and it counted for five minutes however long
    /// its kind takes.
    #[tokio::test]
    async fn what_is_never_reported_counts_for_as_long_as_its_kind_takes() {
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        took(&broker, &[("cargo build --release", &[12])]);
        look(&broker, Instant::now() + minutes(30));
        assert!(asks(&broker, "art", "cargo build --release", "never", true).is_none());
        broker.tool("run-ui", &fuzzed);
        let t0 = Instant::now();
        for (after, open) in [(6, false), (11, false), (13, true)] {
            reads(&broker, "art", 1.0, t0 + minutes(after));
            let _ = broker.settled(&mut broker.lock(), t0 + minutes(after));
            assert_eq!(phase(&broker) == "open", open, "after {after} minutes");
        }
    }

    /// How long a kind takes is learned anew with each of its times, and a build that was turned back
    /// stayed what its agent waits for once it ran as one of a minute less.
    #[test]
    fn what_takes_longer_than_what_ends_soon_is_all_alike_to_a_wait() {
        let takes = |after: u64| Load::Takes(minutes(after));
        let all = [Load::Light, Load::SOON, takes(7), takes(20), Load::Heavy];
        let heavier: Vec<Vec<bool>> = all
            .iter()
            .map(|one| all.iter().map(|other| one.as_heavy_as(*other)).collect())
            .collect();
        let (yes, no) = (true, false);
        assert_eq!(
            heavier,
            [
                [yes, no, no, no, no],
                [yes, yes, no, no, no],
                [yes, yes, yes, yes, no],
                [yes, yes, yes, yes, no],
                [yes, yes, yes, yes, yes],
            ]
        );
    }

    /// One of 95 minutes held everybody for all of them, by the replay of a month's reservations. It is
    /// older work once it has run for half an hour, but only while it is proved to work, or for a quarter of an
    /// hour where something its chat began since may be what works: a watcher would wake with each command its
    /// chat was let in with, and keep the window closed for good.
    #[tokio::test]
    async fn what_was_let_in_is_older_work_once_it_has_run_for_half_an_hour_by_itself() {
        for works in [true, false] {
            let broker = broker(None);
            let fuzzed = held_by_a_long_job(&broker);
            let t0 = Instant::now();
            for second in (2..=minutes(77).as_secs()).step_by(2) {
                let now = t0 + Duration::from_secs(second);
                if second == 1_800 {
                    look(&broker, now);
                    assert!(asks(&broker, "ui", "node soak.mjs", "soak", false).is_none());
                    let _soaked = runs(&broker, "ui", "soak", "node soak.mjs");
                    begins_at(&broker, "ui", "soak", now);
                }
                // Its chat's next command runs all along, or ended.
                if second == 3_480 {
                    let next = runs(&broker, "ui", "next", "node patch.mjs");
                    begins_at(&broker, "ui", "next", now);
                    if works {
                        broker.tool("run-ui", &next);
                    }
                    broker.tool("run-ui", &fuzzed);
                }
                reads(&broker, "ui", 1.0, now);
                look(&broker, now);
                // What had proved it beside the job that ended lets only short work start beside another.
                let starts = match second {
                    ..1_800 => Lets::Short,
                    3_480..3_600 => Lets::Nothing,
                    3_600..4_500 if !works => Lets::Short,
                    4_500.. if !works => Lets::Nothing,
                    _ => Lets::Long,
                };
                assert_eq!(lets(&broker), starts, "{works}, {second}");
            }
            assert_eq!(phase(&broker), "draining");
        }
    }

    /// Turned back while the long job was young, an agent hears as it has run for half an hour, and those
    /// that want a game wait on.
    #[tokio::test]
    async fn a_chat_turned_away_hears_as_the_older_work_has_run_for_half_an_hour() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        assert!(asks(&broker, "x", "node soak.mjs", "1", false).is_some());
        assert!(asks(&broker, "y", "Tools/Run-Game.ps1", "2", true).is_some());
        let cancel = CancellationToken::new();
        let moment = Duration::from_millis(100);
        let goes_on = async {
            tokio::time::sleep(moment).await;
            look(&broker, Instant::now() + minutes(30));
            broker.version.send_modify(|version| *version += 1);
        };
        let (heard, plays, ()) = tokio::join!(
            tokio::time::timeout(moment * 30, broker.wait("x", &cancel, &quiet)),
            tokio::time::timeout(moment * 5, broker.wait("y", &cancel, &quiet)),
            goes_on
        );
        assert_eq!(
            heard.expect("it may run now").unwrap(),
            "Your command may run now, though the computer is still reserved: run it. Other chats' games and editors wait until the measurement ends."
        );
        assert!(plays.is_err(), "a game may stay");
    }

    /// An agent sat an hour in pc_wait behind a merge train for a measurement of two minutes: it was told
    /// three times what it waited for, and never that this takes long.
    #[tokio::test]
    async fn the_agent_that_measures_hears_how_far_off_its_window_is() {
        let broker = broker(None);
        let _fuzzed = held_by_a_long_job(&broker);
        let t0 = Instant::now();
        let reads = |after: u64| {
            look(&broker, t0 + minutes(after));
            let state = broker.lock();
            let items = items(&state, &[], t0 + minutes(after));
            let reserved = broker.standing(&state, "bench", &items);
            (reserved, broker.holding_text(&state, "bench"))
        };
        for after in [9, 29] {
            let (reserved, report) = reads(after);
            assert!(
                reserved.starts_with("Reserved: from now on other chats start only what usually ends within five minutes, and nothing but"),
                "{reserved}"
            );
            for text in [reserved, report] {
                assert!(!text.contains("may take a while"), "{text}");
            }
        }
        let (reserved, report) = reads(30);
        for text in [reserved, report] {
            assert!(
                text.contains(" for up to 30m 0s, and about half of what has run"),
                "{text}"
            );
        }
        let (reserved, report) = reads(78);
        let far = " That may take a while: what your window waits for has run for up to 1h 18m 0s, and about half of what has run for half an hour goes on for another quarter of an hour or longer.";
        for text in [&reserved, &report] {
            assert!(text.contains(far), "{text}");
        }
        // So does whoever is in line behind it.
        broker.run_started("run-next", "next");
        broker.reserve("run-next", "next", "Ticks", None);
        look(&broker, t0 + minutes(78));
        let in_line = broker.standing(&broker.lock(), "next", &[]);
        assert!(in_line.contains(&far.replace("your", "its")), "{in_line}");
        assert!(
            reserved.contains("\n- another chat: `node fuzz.mjs`, for 1h 18m"),
            "{reserved}"
        );
        assert!(
            reserved.starts_with("Reserved: from now on other chats start no game and no editor, and nothing but light commands such as git status once the work below has ended."),
            "{reserved}"
        );
        // Before it holds anybody it hears the same.
        let (lulls, _) = super::super::behind::tests::broker(3.0);
        lulls.run_started("run-ui", "ui");
        let _fuzzed = runs(&lulls, "ui", "fuzz", "node fuzz.mjs");
        lulls.run_started("run-bench", "bench");
        lulls.reserve("run-bench", "bench", "Frame timing", None);
        look(&lulls, t0 + minutes(1));
        begins_at(&lulls, "ui", "fuzz", t0);
        {
            let mut state = lulls.lock();
            let items = items(&state, &[], t0 + minutes(78));
            let blocking: Vec<&Item> = items.iter().collect();
            state.queue[0].note_lets(&blocking, t0 + minutes(78));
            assert!(state.queue[0].holding.is_none());
        }
        let state = lulls.lock();
        let reserved = lulls.standing(&state, "bench", &[]);
        assert!(
            reserved.contains("other chats start no game and no editor from then on")
                && reserved.contains(far),
            "{reserved}"
        );
    }

    /// Its own build waits for Cargo's lock, idle, for as long as such builds take, and compiles as that
    /// comes: a window opened beside one after five minutes.
    #[tokio::test]
    async fn an_idle_build_that_was_let_in_counts_for_as_long_as_its_kind_takes() {
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        took(&broker, &[("cargo build --release", &[12])]);
        let t0 = Instant::now();
        broker.run_started("run-x", "x");
        look(&broker, t0 + minutes(40));
        assert!(asks(&broker, "x", "cargo build --release", "waits", true).is_none());
        let _built = runs(&broker, "x", "waits", "cargo build --release");
        begins_at(&broker, "x", "waits", t0 + minutes(40));
        broker.tool("run-ui", &fuzzed);
        for (after, open) in [(46, false), (51, false), (53, true)] {
            for second in (0..=20).step_by(2) {
                let now = t0 + minutes(after) + Duration::from_secs(second);
                reads(&broker, "x", 0.0, now);
                look(&broker, now);
            }
            assert_eq!(phase(&broker) == "open", open, "after {after} minutes");
        }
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
        let says = "Your command may run now, though the computer is still reserved: run it. What may take other chats more than five minutes waits for now.";
        assert_eq!(heard, says);
        assert!(longer.is_err(), "what this one wants may go on for good");
        // One that asks to wait only now hears the same.
        assert_eq!(broker.wait("z", &cancel, &quiet).await.unwrap(), says);
        // Once that started, nothing of its waits.
        assert!(asks(&broker, "x", "node b.mjs", "1", true).is_none());
        let heard = tokio::time::timeout(moment * 30, broker.wait("x", &cancel, &quiet)).await;
        let heard = heard.expect("nothing holds it").unwrap();
        assert!(heard.starts_with("Nothing of yours waits"), "{heard}");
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

    /// Agents run a long job in the background while they build, and all others waited for each such build.
    /// Beside what its chat started since, nothing proves that it goes on. It counts for as long as it was
    /// proved to work, and for five minutes at least, or a quarter of an hour once it has run for half an hour.
    #[tokio::test]
    async fn older_work_counts_beside_what_its_chat_started_since_for_as_long_as_it_was_seen_at_work(
    ) {
        // From which minute on it is read, for how many of them alone, and for how long it counts since.
        for (from, alone, counts) in [(0, 0, 5), (0, 8, 8), (40, 0, 15), (40, 5, 15), (40, 25, 25)]
        {
            let broker = broker(None);
            let _fuzzed = held_by_a_long_job(&broker);
            let t0 = Instant::now();
            let turns = |seconds: RangeInclusive<u64>| turns(&broker, t0, seconds, |_| true);
            let since = minutes(from + alone).as_secs();
            if alone > 0 {
                turns(minutes(from).as_secs() + 2..=since);
            }
            let built = runs(&broker, "ui", "build", "node a.mjs");
            begins_at(&broker, "ui", "build", t0 + Duration::from_secs(since + 1));
            let ended = turns(since + 2..=since + 1_790).last().copied();
            let (until, counted) = ended.expect("it ends");
            let until = until.abs_diff(since + minutes(counts).as_secs());
            assert!(until <= 4 && !counted, "{from}, {alone}: {ended:?}");
            // Alone again, it is found at work.
            broker.tool("run-ui", &built);
            look(&broker, t0 + Duration::from_secs(since + 1_790));
            turns(since + 1_792..=since + 1_890);
            assert!(lets_in(&broker), "{from}, {alone}");
        }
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
        let t0 = Instant::now();
        let _built = runs(&broker, "ui", "build", "node a.mjs");
        begins_at(&broker, "ui", "build", t0 + minutes(59));
        for after in 1..=60 {
            look(&broker, t0 + minutes(after));
            assert!(lets_in(&broker), "after {after} minutes");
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
        // So does one that began before anybody reserved: a window opened beside it until its CLI told of it.
        for run in ["cargo test", "node soak.mjs"] {
            let broker = broker(None);
            broker.run_started("run-art", "art");
            assert!(asks(&broker, "art", run, "never", true).is_none());
            broker.run_started("run-bench", "bench");
            broker.reserve("run-bench", "bench", "Frame timing", None);
            assert_eq!(phase(&broker), "draining", "{run}");
            let _ = broker.settled(&mut broker.lock(), Instant::now() + minutes(5));
            assert_eq!(phase(&broker), "open", "{run}");
            assert!(broker.lock().runs["run-art"].calls.is_empty());
        }
        // One of eight minutes ago is no work any more, also to the first answer to who reserves.
        let broker = broker(None);
        broker.run_started("run-art", "art");
        assert!(asks(&broker, "art", "node soak.mjs", "never", true).is_none());
        let past = Instant::now().checked_sub(minutes(8)).unwrap();
        begins_at(&broker, "art", "never", past);
        broker.run_started("run-bench", "bench");
        let reserved = broker.reserve("run-bench", "bench", "Frame timing", None);
        assert!(
            reserved.starts_with("Reserved, and the window is open"),
            "{reserved}"
        );
        // Nor to who asks how the computer stands, by which the window opens as by any look at it: it stayed
        // closed, and let long work start beside nothing.
        let broker = self::broker(None);
        broker.run_started("run-art", "art");
        assert!(asks(&broker, "art", "node soak.mjs", "never", true).is_none());
        broker.run_started("run-bench", "bench");
        broker.reserve("run-bench", "bench", "Frame timing", None);
        assert_eq!(phase(&broker), "draining");
        begins_at(&broker, "art", "never", past);
        let status = broker.status("bench", None);
        assert!(status.contains("its window is open"), "{status}");
        assert_eq!(phase(&broker), "open");
    }

    /// The reply of a sub-agent's chat may be taken over between the gate's answer and the CLI's report, and
    /// the call went with it: a window opened beside what the sub-agent ran (a review, 2026-12-30).
    #[tokio::test]
    async fn a_sub_agent_s_call_goes_on_with_the_reply_that_takes_over() {
        let broker = broker(None);
        let fuzzed = held_by_a_long_job(&broker);
        let one = Asker {
            chat: "art",
            agent: Some("one"),
        };
        let refusal = broker.start(&Start {
            asker: one,
            command: "node patch.mjs",
            folders: &[Path::new(GAME)],
            call: Some("claude:late"),
            wait: "pc_wait",
            awaited: true,
        });
        assert!(refusal.is_none());
        broker.run_started("run-art-2", "art");
        broker.run_ended("run-art");
        broker.tool("run-ui", &fuzzed);
        assert_eq!(phase(&broker), "draining");
        let (started, ended) = command("late", "node patch.mjs");
        broker.tool("run-art-2", &started);
        assert_eq!(phase(&broker), "draining");
        broker.tool("run-art-2", &ended);
        assert_eq!(phase(&broker), "open");
    }

    /// A workflow's build of three minutes waited for a measurement where a chat's started: the gate did
    /// not hear in which folder it ran, by which its kind is known.
    #[tokio::test]
    async fn a_workflow_s_build_goes_by_what_its_kind_took_in_its_folder() {
        let cases: [(&[u64], _); 2] = [(&[2, 3, 2], Ok(())), (&[19], Err("computer"))];
        for (took_minutes, starts) in cases {
            let broker = broker(None);
            broker.read_with(roomy);
            took(&broker, &[("cargo build --release", took_minutes)]);
            let before = broker.ticket("workflow:run-1:before");
            assert_eq!(before.admit("cargo build --release", GAME), Ok(()));
            let takes = broker.lock().runs[&before.id].calls[&before.id].takes;
            assert_eq!(takes, minutes(took_minutes[0].max(5)));
            drop(before);
            let _fuzzed = held_by_a_long_job(&broker);
            let beside = broker.ticket("workflow:run-1:beside");
            assert_eq!(beside.admit("cargo build --release", GAME), starts);
            // One that takes longer teaches that, as a chat's does, and the next one waits.
            if starts.is_ok() {
                let began = Instant::now().checked_sub(minutes(75)).unwrap();
                let id = beside.id.clone();
                for grant in broker.lock().grants.iter_mut() {
                    grant.at = if grant.conversation == id {
                        began
                    } else {
                        grant.at
                    };
                }
                beside.took(false);
                drop(beside);
                let times = broker.lock().times.values().next().cloned();
                assert!(times.unwrap().last() >= Some(&(75 * MINUTE)));
                let next = broker.ticket("workflow:run-1:next");
                let next = next.admit("cargo build --release", GAME);
                assert_eq!(next, Err("computer"));
            }
        }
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
        assert_eq!(load("1", false), Load::UNKNOWN);
        assert_eq!(load("2", true), Load::SOON);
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
        assert!(asks(&broker, "y", "Tools/Run-Game.ps1", "game", true).is_some());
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
        // The chat it asked goes on with what it needs, which was not let in, however long that takes.
        assert!(tries(&broker, "art", "node c.mjs", "2", true).is_none());
        took(&broker, &[("cargo build --release", &[12])]);
        assert!(asks(&broker, "art", "cargo build --release", "3", true).is_none());
        let _built = runs(&broker, "art", "3", "cargo build --release");
        assert_eq!(lets(&broker), Lets::Nothing);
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
                    "hat may take other chats more than five minutes waits for now",
                    "ther chats' commands and MCP tool calls wait for now",
                ),
                Scope::Gpu => (
                    "ther chats' games, editors, longer browser tests and MCP tool calls of programs here wait for now",
                    "ther chats' games, editors, browser tests and MCP tool calls of programs here wait for now",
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
            // Once that work has run for half an hour they wait with games and editors alone.
            {
                broker.reserve("run-next", "next", "Ticks", None);
                let began = Instant::now().checked_sub(minutes(31)).unwrap();
                begins_at(&broker, "ui", "play", began);
                look(&broker, Instant::now());
                let state = broker.lock();
                let first = &state.queue[0];
                let refusal = broker.refusal(first, "art", Asked::Command, "pc_wait");
                let in_line = broker.standing(&state, "next", &[]);
                drop(state);
                let games = "ther chats' games and editors wait until it ends";
                for text in [&refusal, &broker.status("art", None), &in_line] {
                    assert!(text.contains(games), "{text}");
                }
                let rest = match scope {
                    Scope::Computer => "until it ends, this among them, and it waits for other chats' commands and tool calls to finish first. Call pc_wait, which returns once it may run, then run the same command again. Meanwhile work on: commands, builds and tests still run for now, however long they take.",
                    Scope::Gpu => "until it ends, while builds and headless tests run on",
                };
                assert!(refusal.contains(rest), "{refusal}");
                broker.release("next").unwrap();
                begins_at(&broker, "ui", "play", Instant::now());
                look(&broker, Instant::now());
            }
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
            // Beside its open window nothing starts any more.
            let ends = later.replace("for now", "until it ends");
            reads(&ends, later);
        }
    }
}
