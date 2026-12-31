//! What a replying chat runs in the background while another chat's measurement waits for it
//! (requested 2026-12-25, after two windows stayed closed for 22 and 18 minutes, with nine and eleven
//! chats waiting, for a page server nobody used any more: its agent sat in `pc_wait` for the
//! measurement that waited for that server, nothing told either, and handing over left it running).
//!
//! Such work may go on until somebody stops it (`builds::lasts`), so a window that waits for nothing
//! else never opens by itself. Its chat hears so once that lasted `STUCK`, and the chat that measures
//! once the other had `UNANSWERED` to act on it (`Broker::tell_stuck`). A test run or a build ends by
//! itself, and nobody hears of one: of the 93 windows of a month that waited 20 seconds or more for
//! nothing but background work, 47 waited for those, ten for a server, and 36 for work whose command
//! does not say.
//!
//! A chat that hands over has what it runs in the background stopped by its own CLI, as its agent
//! would stop it, before the programs it left running are closed (`Broker::hand_over`). One told that
//! a window waits for that work alone has it stopped and nothing else (`Broker::stop_background`),
//! which answers no ask to hand over. What did not stop keeps the window closed no more; what its
//! agent starts afterwards does, as ever.
use super::*;
use std::collections::BTreeMap;

/// How long a window waits only for work that goes on, but for what ends within minutes, before the chats
/// it is of hear so.
pub(super) const STUCK: Duration = Duration::from_secs(20);
/// How long they have to stop it before the chat that measures hears of it.
pub(super) const UNANSWERED: Duration = Duration::from_secs(60);
/// How long a CLI has to stop what it is asked to: a liveness bound, after which a hand-over goes on
/// without it and says so.
const HALT: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(10)
};
/// How often it looks whether that ended.
const HALT_POLL: Duration = Duration::from_millis(100);
/// How long the processes of what a CLI stopped have to go before those left are looked for.
const GOING: Duration = Duration::from_millis(300);

/// Asks the CLI of a running reply to stop commands its chat runs in the background
/// (`tools::Session`).
pub type Halt =
    Arc<dyn Fn(Vec<BackgroundWork>) -> futures_util::future::BoxFuture<'static, ()> + Send + Sync>;

/// What became of a command a chat ran in the background, which its CLI was asked to stop.
#[derive(Clone, Debug, PartialEq)]
pub struct Halted {
    id: String,
    label: String,
    ended: bool,
}
impl Halted {
    /// What became of it, for text.
    pub fn text(&self) -> String {
        match self.ended {
            true => format!("{} stopped", self.label),
            false => format!("{} did not stop", self.label),
        }
    }
    /// The same for the history, as a program closed there is (`programs::Stopped`).
    pub fn record(&self) -> Value {
        // Its description, where its call has one.
        let name = self.label.split('`').find(|part| !part.trim().is_empty());
        json!({
            "name": shortened(name.unwrap_or_default().trim(), 80),
            "outcome": if self.ended { "stopped" } else { "failed" },
        })
    }
}

/// Background work that keeps a window closed and goes on until it is stopped.
#[derive(Clone, Debug, PartialEq)]
struct Work {
    conversation: String,
    key: String,
    label: String,
}
/// A chat told that a window waits only for what it runs in the background.
struct Told {
    conversation: String,
    works: HashSet<String>,
    at: Instant,
    read: Option<Instant>,
    /// The chat that measures heard of it too.
    passed_on: bool,
}
/// Background work a chat had its CLI stop for a reservation (`Broker::stop_background`), which is no
/// answer to an ask to hand over: it holds what else it does, and its commands run as they did.
struct Stop {
    conversation: String,
    /// When it was told that the window waits for that work, or, where it was not, when it began.
    from: Instant,
    told: bool,
    ended: Option<Instant>,
    halted: Vec<Halted>,
    /// Programs that work left, which were closed after it.
    closed: Vec<programs::Stopped>,
}
/// How long a window has waited for nothing but work that goes on, and who heard of it.
#[derive(Default)]
pub(super) struct Stuck {
    /// Since it was last looked at, when it did then: other chats' commands come and go between.
    since: Option<Instant>,
    works: Vec<Work>,
    /// How long it did in all for each of them, by its call.
    lasted: HashMap<String, Duration>,
    told: Vec<Told>,
    stops: Vec<Stop>,
}
impl Stuck {
    /// Whether, as of `now`, the window waits for nothing else than such work: `works`, which keeps
    /// it closed beside whatever else does.
    pub fn note(&mut self, stuck: bool, works: Vec<&Item>, now: Instant) {
        if let Some(since) = self.since.take() {
            for work in &self.works {
                let lasted = self.lasted.entry(work.key.clone()).or_default();
                *lasted += now.saturating_duration_since(since);
            }
        }
        self.since = stuck.then_some(now);
        let work = |item: &Item| Work {
            conversation: item.conversation.clone(),
            key: item.key.clone(),
            label: item.label.clone(),
        };
        self.works = works.into_iter().map(work).collect();
    }
    /// The work to tell of at `now`, by chat: what the window waited for alone for `STUCK` and does.
    fn lasting(&self, now: Instant) -> BTreeMap<String, Vec<Work>> {
        let mut chats: BTreeMap<String, Vec<Work>> = BTreeMap::new();
        let Some(since) = self.since else {
            return chats;
        };
        for work in &self.works {
            let before = self.lasted.get(&work.key).copied().unwrap_or_default();
            if before + now.saturating_duration_since(since) >= STUCK {
                let works = chats.entry(work.conversation.clone()).or_default();
                works.push(work.clone());
            }
        }
        chats
    }
    /// What `conversation` was told, earliest first.
    fn told<'a>(&'a self, conversation: &'a str) -> impl Iterator<Item = &'a Told> {
        let told = self.told.iter();
        told.filter(move |told| told.conversation == conversation)
    }
    /// The chats whose background work is being stopped now.
    pub fn stopping(&self) -> impl Iterator<Item = &String> {
        let stops = self.stops.iter().filter(|stop| stop.ended.is_none());
        stops.map(|stop| &stop.conversation)
    }
    /// `conversation` read what it was told.
    pub fn read(&mut self, conversation: &str, now: Instant) {
        for told in self.told.iter_mut() {
            if told.conversation == conversation {
                told.read.get_or_insert(now);
            }
        }
    }
    /// Who was told, for the history: how long after the reservation, asked for at `asked`.
    pub fn heard(&self, asked: Instant) -> Vec<Value> {
        let after = |at: Instant| ms(at.saturating_duration_since(asked));
        let told = self.told.iter().map(|told| {
            json!({
                "conversationId": told.conversation,
                "atMs": after(told.at),
                "readMs": told.read.map(after),
                "passedOn": told.passed_on,
            })
        });
        told.collect()
    }
}

impl Item {
    /// Says of a running reply's command, in what agents read, that it goes on in the background: a
    /// hand-over stops it. The label of what its CLI keeps of an earlier reply says so itself.
    pub(super) fn behind(&self) -> &'static str {
        match self.background && !self.kept {
            true => " (in the background)",
            false => "",
        }
    }
    /// Whether it runs in the background until somebody stops it: a server, or work whose command does
    /// not say, once its chat waits for the computer (`waiting`) that waits for that work. Work the last
    /// reading found idle keeps its window closed for a moment longer alone (`IDLE_FOR`).
    fn goes_on(&self, waiting: &HashSet<String>) -> bool {
        let waits = waiting.contains(&self.conversation);
        self.background && !self.quiet && self.lasts.unwrap_or(waits)
    }
}

/// The chats waiting in `pc_wait` for the computer now, those in line to reserve it among them, whose
/// own reservation they wait for (`Broker::wait`).
pub(super) fn waiting(state: &State) -> HashSet<String> {
    let held = state.waits.iter().filter(|w| w.until.is_none());
    let held = held.map(|w| &w.conversation);
    let waits = |chat: &&String| state.listening.iter().any(|(waits, _)| waits == *chat);
    let queued = state.queue.iter().skip(1).map(|r| &r.conversation);
    held.chain(queued.filter(waits)).cloned().collect()
}

impl Reservation {
    /// Notes whether nothing of `blocking`, which keeps its window closed at `now`, ends by itself.
    /// Those begun since it holds the others that end soon (`soon`) say nothing until they have run for
    /// longer than that, and a chat asked to hand over is at it. Nor does a server beside other work of its chat: that may be all that works, since a
    /// reading tells of a chat alone.
    pub(super) fn note_stuck(
        &mut self,
        blocking: &[&Item],
        waiting: &HashSet<String>,
        now: Instant,
    ) {
        let alone = |item: &Item| {
            let mut others = blocking
                .iter()
                .filter(|other| other.conversation == item.conversation);
            others.all(|other| other.goes_on(waiting))
        };
        let works: Vec<&Item> = blocking
            .iter()
            .copied()
            .filter(|item| item.goes_on(waiting) && alone(item))
            .collect();
        let asked = self.asks.iter().any(|ask| ask.ended.is_none());
        let ends_soon = |item: &Item| self.let_in(item) && item.takes <= SOON && item.ran < SOON;
        let stuck = !asked
            && !works.is_empty()
            && blocking
                .iter()
                .all(|item| item.goes_on(waiting) || ends_soon(item));
        self.stuck.note(stuck, works, now);
    }

    /// Whether `conversation` handed over what it held: its commands wait from then on, also while other
    /// chats work on until a lull.
    pub(super) fn handed_over(&self, conversation: &str) -> bool {
        self.asks.iter().any(|ask| {
            let over = ask.ended.is_some_and(|(_, how)| how == HANDED_OVER);
            ask.conversation == conversation && over
        })
    }

    /// The background work its chats handed over that did not stop, each with its chat.
    fn went_on(&self) -> impl Iterator<Item = (&String, &Halted)> {
        let asks = self.asks.iter().map(|a| (&a.conversation, &a.halted));
        let stops = self
            .stuck
            .stops
            .iter()
            .map(|s| (&s.conversation, &s.halted));
        let halted = asks.chain(stops);
        let halted = halted.flat_map(|(chat, halted)| halted.iter().map(move |one| (chat, one)));
        halted.filter(|(_, one)| !one.ended)
    }

    /// Whether its window waits no more for the background work `id`, which its CLI did not stop as its
    /// chat handed it over. What a chat starts afterwards is waited for as ever.
    pub(super) fn lets_go(&self, id: &str) -> bool {
        self.went_on().any(|(_, one)| one.id == id)
    }

    /// Whether `key` keeps its window closed now.
    fn waits_for(&self, key: &str) -> bool {
        let mut open = self.blockers.iter().filter(|span| span.until.is_none());
        open.any(|span| span.key == key)
    }
}

/// What the chat of `asker` runs in the background that a measurement of `scope` waits for: what the
/// calls of its reply left there, and what its CLI keeps of earlier replies (`listed`). What the chat
/// was `told` of is among it, whatever it is.
fn behind(
    state: &State,
    listed: &[BackgroundWork],
    asker: Asker,
    scope: Scope,
    told: &HashSet<String>,
) -> Vec<BackgroundWork> {
    let own = |thread: &str| {
        let readers = state.readers.values();
        let mut of_chat = readers.filter(|reader| reader.conversation == asker.chat);
        asker.agent == Some(thread) || of_chat.any(|r| r.thread.as_deref() == Some(thread))
    };
    let mut reported = HashSet::new();
    let mut works = vec![];
    let runs = state.runs.values().filter(|r| r.conversation == asker.chat);
    for (id, call) in runs.flat_map(|run| &run.calls) {
        let known = listed.iter().find(|work| work.id == *id);
        reported.insert(id.as_str());
        // Codex says of no command that its agent went on beside it. A sub-agent that looks at its
        // test run now and then is at work, and is waited for as a Claude chat's is.
        let thread = id.strip_prefix("codex:").and_then(|id| id.split_once(':'));
        let works_on = thread.is_some_and(|(thread, _)| !own(thread))
            && call.lasts != Some(true)
            && !told.contains(id);
        let counts = !call.light && (scope == Scope::Computer || call.renders);
        if counts && !works_on && (call.background || known.is_some()) {
            works.push(BackgroundWork {
                conversation: asker.chat.into(),
                id: id.clone(),
                label: call.label.clone(),
                lasts: call.lasts,
                monitor: call.monitor,
                task: known.and_then(|work| work.task.clone()),
                ran: call.begun.elapsed(),
            });
        }
    }
    let earlier = listed.iter().filter(|work| {
        work.conversation == asker.chat
            && !reported.contains(work.id.as_str())
            && (scope == Scope::Computer || builds::renders(&work.label))
    });
    works.extend(earlier.cloned());
    works.sort_by(|a, b| a.id.cmp(&b.id));
    works
}

/// Texts as one.
fn joined<'a>(texts: impl Iterator<Item = &'a String>) -> String {
    texts.cloned().collect::<Vec<_>>().join("; ")
}

/// The reservation a chat hands something over to.
struct Over {
    holder: String,
    purpose: String,
    scope: Scope,
}
impl Over {
    fn of(first: &Reservation) -> Self {
        Self {
            holder: first.conversation.clone(),
            purpose: first.purpose.clone(),
            scope: first.scope,
        }
    }
}

impl Broker {
    /// How the reply `run_id`'s CLI stops what its chat runs in the background.
    pub fn halts(&self, run_id: &str, halt: Halt) {
        if let Some(reader) = self.lock().readers.get_mut(run_id) {
            reader.halt = Some(halt);
        }
    }

    /// The Codex thread `thread` of the reply `run_id` ended a request, or, with `on`, took a step of
    /// its own after one: the commands it began before that request ended are left running in the
    /// background, which Codex says of none (`ToolActivity::background`). A second request's end says
    /// so too.
    pub fn codex_stepped(&self, run_id: &str, thread: &str, on: bool) {
        let mut state = self.lock();
        let Some(run) = state.runs.get_mut(run_id) else {
            return;
        };
        let of_thread = format!("codex:{thread}:");
        for (_, call) in run
            .calls
            .iter_mut()
            .filter(|(id, _)| id.starts_with(&of_thread))
        {
            call.background |= call.stepped;
            call.stepped |= !on;
        }
    }

    /// Tells the chats of the work alone that keeps the first reservation's window closed, once it did
    /// for `STUCK`, that it goes on until it is stopped, and the agent that reserved, once they left it
    /// at that for `UNANSWERED`. Each hears of the same work once. Returns whether anything was said.
    pub(super) fn tell_stuck(&self, state: &mut State, now: Instant) -> bool {
        let Some(first) = state.queue.first_mut() else {
            return false;
        };
        if first.opened.is_some() {
            return false;
        }
        let (id, holder) = (first.id.clone(), first.conversation.clone());
        let message = |to: &str, agent: Option<String>, text: String| Message {
            agent,
            about: Some(id.clone()),
            ..Message::notice(to, text)
        };
        let mut said = vec![];
        let mut unanswered = vec![];
        for (chat, works) in first.stuck.lasting(now) {
            let its = |told: &&mut Told| {
                told.conversation == chat && works.iter().all(|w| told.works.contains(&w.key))
            };
            let what = joined(works.iter().map(|w| &w.label));
            match first.stuck.told.iter_mut().find(its) {
                None => {
                    said.push(message(&chat, None, format!(
                        "{} reserved this computer for a performance measurement ({}), and what you run in the background keeps its window closed: {what}. If you no longer need it, stop it now, or call pc_release with background: true (Claude: mcp__agent_studio__pc_release), which has Agent Studio stop it. If you still use it, or it soon ends by itself, go on.",
                        capitalized(&self.named(&holder)),
                        first.purpose,
                    )));
                    first.stuck.told.push(Told {
                        conversation: chat,
                        works: works.into_iter().map(|w| w.key).collect(),
                        at: now,
                        read: None,
                        passed_on: false,
                    });
                }
                Some(told) if !told.passed_on => {
                    let since = now.saturating_duration_since(told.at);
                    if since >= UNANSWERED {
                        told.passed_on = true;
                        let read = match told.read {
                            Some(_) => "and it read that",
                            None => "and it has not read that yet",
                        };
                        unanswered.push(format!(
                            "\n- {}: {what} (Agent Studio told it {} ago, {read})",
                            self.named(&chat),
                            duration(since)
                        ));
                    }
                }
                Some(_) => {}
            }
        }
        if !unanswered.is_empty() {
            said.push(message(&holder, first.agent.clone(), format!(
                "What other chats run in the background keeps your window closed, and it may go on until somebody stops it. Ask the chat to hand over with chat_message and hand_over: true, which has Agent Studio stop that work, or call pc_release if the measurement can wait:{}",
                unanswered.concat()
            )));
        }
        let told = !said.is_empty();
        state.messages.extend(said);
        told
    }

    /// Ends what the chat of `asker` was asked to hand over: has its CLI stop the commands it runs in
    /// the background, closes the programs it left running, and from then on holds its commands. None
    /// when nothing was asked of it.
    pub async fn hand_over<'a>(
        &self,
        asker: impl Into<Asker<'a>>,
    ) -> Option<Result<String, String>> {
        let asker = asker.into();
        let over = {
            let mut state = self.lock();
            let first = state.queue.first_mut()?;
            let over = Over::of(first);
            let mut asks = first.asks.iter_mut();
            let ask = asks.find(|a| a.conversation == asker.chat && a.ended.is_none())?;
            if ask.closing {
                return Some(Err(
                    "Agent Studio is already closing what this chat left running.".into(),
                ));
            }
            ask.closing = true;
            ask.read.get_or_insert_with(Instant::now);
            // Another agent of its chat that has not read the ask has none to answer any more.
            let holder = over.holder.as_str();
            state.messages.retain(|m| {
                !(m.hand_over && m.to == asker.chat && m.from.as_deref() == Some(holder))
            });
            over
        };
        let (halted, watching) = self.halt(asker, over.scope).await;
        // What a command it ran in the background started and let go of among them.
        let mut left = self.left_running().await;
        let closed = self
            .close(left.remove(asker.chat).unwrap_or_default())
            .await;
        let ended = ended(&halted, &closed);
        let goes_on = self.finish(asker, &over, &watching, move |first| {
            let mut asks = first.asks.iter_mut();
            let ask = asks.find(|a| a.conversation == asker.chat && a.ended.is_none());
            if let Some(ask) = ask {
                ask.ended = Some((Instant::now(), HANDED_OVER));
                ask.closing = false;
                ask.closed = closed;
                ask.halted = halted;
            }
        });
        // Its `pc_wait`, which it is told to call, ends with the measurement.
        self.turned_away(asker, Load::Heavy, None, true);
        let what = match ended.is_empty() {
            true => "This chat left nothing running.".into(),
            false => format!("What this chat left running: {}.", ended.join("; ")),
        };
        Some(Ok(format!(
            "Handed over to {} for its measurement ({}). {what}{goes_on} From now on your commands and MCP tool calls wait until that measurement ends, except light commands: call pc_wait before running one.",
            self.named(&over.holder),
            over.purpose
        )))
    }

    /// Has the CLI of `asker`'s chat stop the commands it runs in the background, for another chat's
    /// measurement whose window waits for them, and nothing else: the programs it left running keep
    /// none closed, and what it was asked to hand over it still holds.
    pub async fn stop_background<'a>(&self, asker: impl Into<Asker<'a>>) -> Result<String, String> {
        let asker = asker.into();
        let (over, asked) = {
            let mut state = self.lock();
            let first = state.queue.first_mut();
            let first = first.filter(|r| r.conversation != asker.chat && r.opened.is_none());
            let Some(first) = first else {
                return Err("No measurement waits for what this chat runs in the background: stop that with your own tools when you no longer need it.".into());
            };
            let mut asks = first.asks.iter();
            let ask = asks.find(|a| a.conversation == asker.chat && a.ended.is_none());
            let stopping = first.stuck.stopping().any(|chat| chat == asker.chat);
            if stopping || ask.is_some_and(|ask| ask.closing) {
                return Err(
                    "Agent Studio is already stopping what this chat runs in the background."
                        .into(),
                );
            }
            let (over, asked) = (Over::of(first), ask.is_some());
            let told = first.stuck.told(asker.chat).last().map(|told| told.at);
            first.stuck.stops.push(Stop {
                conversation: asker.chat.into(),
                from: told.unwrap_or_else(Instant::now),
                told: told.is_some(),
                ended: None,
                halted: vec![],
                closed: vec![],
            });
            (over, asked)
        };
        // What runs under its CLI now, which stopping it may leave behind: nothing else of the chat's
        // is closed, and nothing at all where this could not be read.
        let inside = programs::inside(self.jobs.members(), asker.chat).await;
        let (halted, watching) = self.halt(asker, over.scope).await;
        let mut left = match halted.is_empty() {
            true => vec![],
            false => self
                .left_running()
                .await
                .remove(asker.chat)
                .unwrap_or_default(),
        };
        left.retain(|program| program.processes.iter().any(|p| inside.contains(p)));
        let closed = self.close(left).await;
        let ended = ended(&halted, &closed);
        let goes_on = self.finish(asker, &over, &watching, move |first| {
            let mut stops = first.stuck.stops.iter_mut();
            let stop = stops.find(|s| s.conversation == asker.chat && s.ended.is_none());
            if let Some(stop) = stop {
                stop.ended = Some(Instant::now());
                stop.halted = halted;
                stop.closed = closed;
            }
        });
        if !asked {
            self.turned_away(asker, Load::Heavy, None, true);
        }
        let what = match ended.is_empty() {
            true => "this chat runs nothing in the background that it waits for".into(),
            false => ended.join("; "),
        };
        let then = match asked {
            true => "It asked this chat to hand over what it holds, which this does not: finish what you need, then call pc_release alone.",
            false => "Once its window opens, your commands and MCP tool calls wait until it ends, except light commands: call pc_wait before running one.",
        };
        Ok(format!(
            "For the measurement of {} ({}): {what}.{goes_on} {then}",
            self.named(&over.holder),
            over.purpose
        ))
    }

    /// Closes `programs`, which run again first where a measurement holds them.
    async fn close(&self, programs: Vec<programs::Program>) -> Vec<programs::Stopped> {
        let processes: Vec<_> = programs.iter().flat_map(|p| p.processes.clone()).collect();
        self.thaw(&processes);
        programs::stop(programs).await
    }

    /// Notes with `record`, on the reservation `over` names while its chat's is still first in line,
    /// what `asker`'s chat handed over, and says what of it goes on: the Monitors `watching`, and what
    /// else the window waits for, such as a sub-agent's command.
    fn finish(
        &self,
        asker: Asker,
        over: &Over,
        watching: &[BackgroundWork],
        record: impl FnOnce(&mut Reservation),
    ) -> String {
        let (snapshot, running) = {
            let mut state = self.lock();
            let now = Instant::now();
            let first = state.queue.first_mut();
            if let Some(first) = first.filter(|r| r.conversation == over.holder) {
                record(first);
            }
            self.settled(&mut state, now);
            let items = items(&state, &(self.background)(), now);
            let running = items.into_iter().filter(|i| {
                i.conversation == asker.chat
                    && (i.in_progress && !i.light && !i.idle)
                    && (over.scope == Scope::Computer || i.renders)
                    && !watching.iter().any(|one| one.id == i.key)
            });
            let running: Vec<String> = running.map(|i| i.label).collect();
            (self.view(&state), running)
        };
        self.publish(snapshot);
        let mut text = String::new();
        if !watching.is_empty() {
            let watching = joined(watching.iter().map(|one| &one.label));
            text.push_str(&format!(
                " Your Monitors go on, and the measurement waits while one works: {watching}."
            ));
        }
        if !running.is_empty() {
            text.push_str(&format!(
                " The measurement still waits for what else this chat runs: {}.",
                running.join("; ")
            ));
        }
        text
    }

    /// Has the CLI of `asker`'s chat stop the commands it runs in the background that a measurement of
    /// `scope` waits for, and waits until they ended: what became of each, and the Monitors that go
    /// on. One that watches does: it rarely works, and may be all that brings its agent back. One over a
    /// server is that server, and one its chat was told of works.
    async fn halt(&self, asker: Asker<'_>, scope: Scope) -> (Vec<Halted>, Vec<BackgroundWork>) {
        let (halt, told) = {
            let state = self.lock();
            let mut readers = state.readers.values();
            let halt =
                readers.find_map(|r| r.halt.clone().filter(|_| r.conversation == asker.chat));
            let first = state.queue.first().into_iter();
            let told = first.flat_map(|r| r.stuck.told(asker.chat));
            let told: HashSet<String> = told.flat_map(|told| told.works.clone()).collect();
            (halt, told)
        };
        let running = || {
            let listed = (self.background)();
            behind(&self.lock(), &listed, asker, scope, &told)
        };
        let watches = |work: &BackgroundWork| {
            work.monitor && work.lasts != Some(true) && !told.contains(&work.id)
        };
        let (watching, works): (Vec<_>, Vec<_>) = running().into_iter().partition(watches);
        let mut left: HashSet<String> = works.iter().map(|w| w.id.clone()).collect();
        if let Some(halt) = halt.filter(|_| !works.is_empty()) {
            let until = tokio::time::Instant::now() + HALT;
            let _ = tokio::time::timeout_at(until, halt(works.clone())).await;
            loop {
                let still: HashSet<String> = running().into_iter().map(|w| w.id).collect();
                left.retain(|id| still.contains(id));
                if left.is_empty() || tokio::time::Instant::now() >= until {
                    break;
                }
                tokio::time::sleep(HALT_POLL).await;
            }
            tokio::time::sleep(GOING).await;
        }
        let halted = works.into_iter().map(|work| Halted {
            ended: !left.contains(&work.id),
            id: work.id,
            label: work.label,
        });
        (halted.collect(), watching)
    }

    /// What goes on beside the window of `r` though its chats handed it over, for the agent that
    /// measures: until the report, nothing else says so.
    pub(super) fn beside_text(&self, r: &Reservation) -> String {
        let went_on = r.went_on().map(|(chat, one)| {
            format!(
                " {} handed over, but this did not stop and goes on beside it: {}.",
                capitalized(&self.chat(chat)),
                one.label
            )
        });
        went_on.collect()
    }

    /// What chats had stopped of their background work for `r`, a line each for its report.
    pub(super) fn stops_text(&self, r: &Reservation) -> Vec<String> {
        let stops = r.stuck.stops.iter().filter_map(|stop| {
            let after = duration(stop.ended?.saturating_duration_since(stop.from));
            let chat = self.chat(&stop.conversation);
            let ended = ended(&stop.halted, &stop.closed);
            let what = match ended.is_empty() {
                true => "nothing was left of it".into(),
                false => ended.join("; "),
            };
            Some(match stop.told {
                true => format!(
                    "Agent Studio told {chat} that what it ran in the background kept the window closed: {what}, {after} later."
                ),
                false => format!(
                    "{} had what it ran in the background stopped: {what}.",
                    capitalized(&chat)
                ),
            })
        });
        stops.collect()
    }
}

/// What a chat had stopped of its background work, for the history, which the window lists with the
/// hand-overs: how long after the reservation it was told, or began.
pub(super) fn stops_record(r: &Reservation) -> Vec<Value> {
    let stops = r.stuck.stops.iter().filter_map(|stop| {
        let took = ms(stop.ended?.saturating_duration_since(stop.from));
        Some(json!({
            "conversationId": stop.conversation,
            "readMs": Value::Null,
            "endedMs": took,
            "ended": HANDED_OVER,
            "background": true,
            "programs": programs_record(&stop.halted, &stop.closed),
        }))
    });
    stops.collect()
}

/// What became of what a chat ran in the background, then of the programs closed, for the history.
pub(super) fn programs_record(halted: &[Halted], closed: &[programs::Stopped]) -> Vec<Value> {
    let closed = closed
        .iter()
        .map(|one| json!({"name": one.program.name, "outcome": one.key()}));
    halted.iter().map(Halted::record).chain(closed).collect()
}

/// The same as texts.
pub(super) fn ended(halted: &[Halted], closed: &[programs::Stopped]) -> Vec<String> {
    let closed = closed.iter().map(programs::Stopped::text);
    halted.iter().map(Halted::text).chain(closed).collect()
}

/// Lets go of what a chat was to hear of a window that waits for background work alone, once that work
/// keeps it closed no more. Unread, it counts as not said: the chat hears so where that comes again.
pub(super) fn forget_stale(state: &mut State) {
    let State {
        queue, messages, ..
    } = state;
    let mut first = queue.first_mut();
    messages.retain(|message| {
        let Some(about) = message.about.as_deref() else {
            return true;
        };
        let Some(first) = first.as_deref_mut().filter(|r| r.id == about) else {
            return false;
        };
        let to_holder = message.to == first.conversation;
        let its = |told: &Told| match to_holder {
            true => told.passed_on,
            false => told.conversation == message.to && told.read.is_none(),
        };
        let mut told = first.stuck.told.iter().filter(|told| its(told));
        let waits = |told: &Told| told.works.iter().any(|key| first.waits_for(key));
        if first.opened.is_none() && told.any(waits) {
            return true;
        }
        match to_holder {
            true => first
                .stuck
                .told
                .iter_mut()
                .for_each(|told| told.passed_on = false),
            false => first.stuck.told.retain(|told| !its(told)),
        }
        false
    });
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{command, quiet};
    use super::*;
    use crate::protocol::activity::ToolDecoder;

    /// What the app lists of chats' background work, which a test changes as it goes.
    pub type Listed = Arc<Mutex<Vec<BackgroundWork>>>;

    /// A broker that holds the others at once, or waits for a lull first, and what it lists.
    pub fn broker(lull_minutes: f64) -> (Arc<Broker>, Listed) {
        let listed = Listed::default();
        let list = listed.clone();
        let broker = Broker::new(
            Box::new(|_| {}),
            Box::new(|c| match c {
                "bench" => Some("Chunk benchmark".into()),
                "ui" => Some("Fix inventory UI".into()),
                _ => None,
            }),
            Box::new(move || list.lock().unwrap().clone()),
            None,
        );
        broker
            .set_settings(Settings {
                lull_minutes,
                ..Default::default()
            })
            .unwrap();
        (broker, listed)
    }

    /// A Claude command `id` left in the background, described as `detail`: as its launch returned,
    /// then as its task ended, stopped.
    pub fn left(id: &str, detail: &str, run: &str) -> (ToolActivity, ToolActivity) {
        let mut decoder = ToolDecoder::default();
        let mut decode = |line: Value| decoder.decode("claude", &line).pop().unwrap();
        decode(
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":id,"name":"Bash",
            "input":{"command":run,"description":detail,"run_in_background":true}}]}}),
        );
        let launched = decode(
            json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":id,
            "content":"Command running in background"}]},"tool_use_result":{"backgroundTaskId":format!("task-{id}")}}),
        );
        assert!(launched.background && launched.status == "running");
        let ended = decode(
            json!({"type":"system","subtype":"task_notification","task_id":format!("task-{id}"),
            "tool_use_id":id,"status":"stopped"}),
        );
        assert_ne!(ended.status, "running");
        (launched, ended)
    }
    /// The same as the app lists it.
    pub fn listed(chat: &str, tool: &ToolActivity, task: &str) -> BackgroundWork {
        BackgroundWork {
            conversation: chat.into(),
            id: tool.id.clone(),
            label: tool.detail().unwrap_or_default().into(),
            lasts: tool.command().and_then(builds::lasts),
            monitor: tool.is_monitor(),
            task: Some(task.into()),
            ..Default::default()
        }
    }

    /// A command `id` a Codex agent began in `thread`, which runs.
    fn codex(thread: &str, id: &str, run: &str) -> ToolActivity {
        let line = json!({"method":"item/started","params":{"threadId":"root","item":{"id":id,
            "type":"commandExecution","command":run,"status":"inProgress"}}});
        let mut decoder = ToolDecoder::default();
        let mut tool = decoder.codex_server(&line, "root").pop().unwrap();
        tool.id = format!("codex:{thread}:{id}");
        tool
    }

    /// Looks at the first reservation at `now`, as a tick does, and says what it has to.
    pub fn look(broker: &Broker, now: Instant) -> bool {
        let mut state = broker.lock();
        let items = items(&state, &(broker.background)(), now);
        settle(&mut state, &items, now, broker.settings().lull());
        broker.tell_stuck(&mut state, now)
    }
    /// A reading of `chat`'s work, `cores` busy in the two seconds before `now`.
    pub fn reads(broker: &Broker, chat: &str, cores: f64, now: Instant) {
        let mut state = broker.lock();
        let work = HashMap::from([(chat.to_string(), cores)]);
        let from = now.checked_sub(Duration::from_secs(2)).unwrap_or(now);
        heard_work(&mut state, false, [chat.to_string()], &work, from, now);
    }
    /// Looks every two seconds from `from` to `to`, with the work of `ui` busy meanwhile: the seconds
    /// at which it said something.
    fn goes(broker: &Broker, t0: Instant, seconds: std::ops::RangeInclusive<u64>) -> Vec<u64> {
        let looks = seconds.step_by(2).filter(|second| {
            let now = t0 + Duration::from_secs(*second);
            reads(broker, "ui", 1.0, now);
            look(broker, now)
        });
        looks.collect()
    }

    const SERVE: &str = "cd /e/work && npm run dev -- --port 1485 --host 127.0.0.1";

    /// The evening of 2026-12-24: the reply that handed over had begun the server itself, which went on
    /// after it, and kept the window closed for five minutes more.
    #[tokio::test]
    async fn what_the_reply_handing_over_runs_in_the_background_stops_and_keeps_no_window_closed() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        let (serve, stopped) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        let monitor = BackgroundWork {
            conversation: "ui".into(),
            id: "claude:watch".into(),
            label: "Watch the pull request".into(),
            monitor: true,
            task: Some("task-watch".into()),
            ..Default::default()
        };
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve"), monitor.clone()];
        // Its CLI stops what it is asked to, and says so, as Claude Code does.
        let asked = Arc::new(Mutex::new(vec![]));
        let (record, follows, works) = (asked.clone(), broker.clone(), list.clone());
        broker.halts(
            "run-ui",
            Arc::new(move |halted| {
                record
                    .lock()
                    .unwrap()
                    .extend(halted.into_iter().map(|w| w.task));
                works.lock().unwrap().retain(|w| w.id != "claude:serve");
                follows.tool("run-ui", &stopped);
                Box::pin(async {})
            }),
        );
        broker.reserve("run-bench", "bench", "Frame times", None);
        assert_eq!(broker.snapshot().reservations[0].phase, "draining");
        // The chat that measures reads what a hand-over would stop.
        let status = broker.status("bench", None);
        assert!(
            status.contains(&format!("Serve the page `{SERVE}` (in the background)\n")),
            "{status}"
        );
        broker
            .message("bench", "ui", "Hand over, please.", true)
            .unwrap();
        let told = broker.deliver("ui").unwrap();
        assert!(
            told.contains("Agent Studio stops the commands you run in the background, closes the programs you left running"),
            "{told}"
        );
        let handed = broker.hand_over("ui").await.unwrap().unwrap();
        assert_eq!(
            handed,
            format!("Handed over to the chat \"Chunk benchmark\" (id bench) for its measurement (Frame times). What this chat left running: Serve the page `{SERVE}` stopped. Your Monitors go on, and the measurement waits while one works: Watch the pull request. From now on your commands and MCP tool calls wait until that measurement ends, except light commands: call pc_wait before running one.")
        );
        // The Monitor alone went on. It only watches, which ten seconds of readings say, and then the
        // window opens beside it as beside any idle work.
        assert_eq!(*asked.lock().unwrap(), [Some("task-serve".to_string())]);
        assert_eq!(broker.snapshot().reservations[0].phase, "draining");
        let t0 = Instant::now();
        for second in (2..=12).step_by(2) {
            let now = t0 + Duration::from_secs(second);
            reads(&broker, "ui", 0.01, now);
            assert!(!look(&broker, now));
        }
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        let report = broker.release("bench").unwrap();
        assert_eq!(report.record["contaminated"], false, "{}", report.text);
        assert_eq!(
            report.record["idle"][0]["label"],
            "background Watch the pull request"
        );
        assert!(
            report
                .text
                .contains(&format!("(Serve the page `{SERVE}` stopped)")),
            "{}",
            report.text
        );
        assert_eq!(
            report.record["asks"][0]["programs"],
            json!([{"name": "Serve the page", "outcome": "stopped"}])
        );
    }

    /// A CLI that stops nothing keeps no window closed either, and both agents hear that it goes on.
    /// What the chat runs in the foreground, such as a sub-agent's command, is waited for and named.
    #[tokio::test]
    async fn a_hand_over_goes_on_without_what_does_not_stop_and_names_what_still_runs() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        broker.halts("run-ui", Arc::new(|_| Box::pin(async {})));
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        let (test, tested) = command("test", "node scripts/check-links.mjs");
        broker.tool("run-ui", &test);
        broker.reserve("run-bench", "bench", "Frame times", None);
        broker
            .message("bench", "ui", "Hand over, please.", true)
            .unwrap();
        let handed = broker.hand_over("ui").await.unwrap().unwrap();
        assert!(
            handed.contains(&format!("What this chat left running: Serve the page `{SERVE}` did not stop. The measurement still waits for what else this chat runs: `node scripts/check-links.mjs`.")),
            "{handed}"
        );
        assert_eq!(broker.snapshot().reservations[0].phase, "draining");
        broker.tool("run-ui", &tested);
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        let beside = format!("The chat \"Fix inventory UI\" handed over, but this did not stop and goes on beside it: Serve the page `{SERVE}`.");
        let news = broker.deliver("bench").unwrap();
        assert!(news.ends_with(&beside), "{news}");
        let opened = broker
            .wait("bench", &CancellationToken::new(), &quiet)
            .await;
        assert!(opened.unwrap().contains(&beside));
        let report = broker.release("bench").unwrap();
        assert_eq!(report.record["asks"][0]["programs"][0]["outcome"], "failed");
        // It ran beside the measurement, which its report says.
        assert!(
            report.text.contains("Other chats' work that ran during it anyway: the chat \"Fix inventory UI\" Serve the page"),
            "{}",
            report.text
        );
    }

    /// The same evening: a server was all that kept the window closed, its agent waited in `pc_wait` for
    /// the measurement that waited for it, and nobody told either.
    #[tokio::test]
    async fn a_window_that_waits_for_a_server_alone_tells_its_chat_and_then_the_one_that_measures()
    {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.run_started("run-api", "api");
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        let (build, built) = command("build", "cargo build --release");
        broker.tool("run-api", &build);
        broker.reserve("run-bench", "bench", "Frame times", None);
        assert!(broker
            .gate("ui", "Tools/Run-Game.ps1", None, "pc_wait")
            .is_some());
        let wait = |chat: &'static str| {
            let broker = broker.clone();
            tokio::spawn(async move { broker.wait(chat, &CancellationToken::new(), &quiet).await })
        };
        let (waits, measures) = (wait("ui"), wait("bench"));
        tokio::time::sleep(Duration::from_millis(20)).await;
        let t0 = Instant::now();
        // Another chat's build ends by itself: nothing to say while it runs, however long.
        assert!(goes(&broker, t0, 0..=300).is_empty());
        broker.lock().runs.get_mut("run-api").unwrap().calls.clear();
        let _ = built;
        // Then the server alone keeps the window closed: its chat hears so after twenty seconds.
        assert_eq!(goes(&broker, t0, 302..=380), [322]);
        broker.version.send_modify(|version| *version += 1);
        let read = waits.await.unwrap().unwrap();
        assert_eq!(
            read,
            format!("Agent Studio: The chat \"Chunk benchmark\" (id bench) reserved this computer for a performance measurement (Frame times), and what you run in the background keeps its window closed: Serve the page `{SERVE}`. If you no longer need it, stop it now, or call pc_release with background: true (Claude: mcp__agent_studio__pc_release), which has Agent Studio stop it. If you still use it, or it soon ends by itself, go on.\n\nThe computer is still reserved: call pc_wait again before running what waits for it.")
        );
        assert!(!measures.is_finished());
        // It left it at that for a minute: the chat that measures hears so, once.
        assert_eq!(goes(&broker, t0, 382..=600), [382]);
        broker.version.send_modify(|version| *version += 1);
        let heard = measures.await.unwrap().unwrap();
        assert!(
            heard.starts_with("Agent Studio: What other chats run in the background keeps your window closed, and it may go on until somebody stops it. Ask the chat to hand over with chat_message and hand_over: true"),
            "{heard}"
        );
        assert!(
            heard.contains(&format!("\n- the chat \"Fix inventory UI\" (id ui): Serve the page `{SERVE}` (Agent Studio told it 1m 0s ago, and it read that)\n\nYour window has not opened yet: call pc_wait again to wait for it.")),
            "{heard}"
        );
        // Told so, the chat has it stopped, unasked: its server goes, and the window opens.
        let (follows, works) = (broker.clone(), list.clone());
        broker.attach("run-ui", "ui", None);
        broker.halts(
            "run-ui",
            Arc::new(move |_| {
                works.lock().unwrap().clear();
                follows.lock().runs.get_mut("run-ui").unwrap().calls.clear();
                Box::pin(async {})
            }),
        );
        assert!(broker.hand_over("ui").await.is_none());
        let stopped = broker.stop_background("ui").await.unwrap();
        assert_eq!(
            stopped,
            format!("For the measurement of the chat \"Chunk benchmark\" (id bench) (Frame times): Serve the page `{SERVE}` stopped. Once its window opens, your commands and MCP tool calls wait until it ends, except light commands: call pc_wait before running one.")
        );
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        // Nothing waits for it any more.
        let nothing = broker.stop_background("ui").await.unwrap_err();
        assert!(
            nothing.starts_with("No measurement waits for what this chat runs in the background")
        );
        let report = broker.release("bench").unwrap();
        assert!(
            report.text.contains(&format!("Agent Studio told the chat \"Fix inventory UI\" that what it ran in the background kept the window closed: Serve the page `{SERVE}` stopped, ")),
            "{}",
            report.text
        );
        assert_eq!(report.record["told"][0]["conversationId"], "ui");
        assert_eq!(report.record["told"][0]["passedOn"], true);
        assert_eq!(report.record["asks"][0]["background"], true);
        assert_eq!(
            report.record["asks"][0]["programs"],
            json!([{"name": "Serve the page", "outcome": "stopped"}])
        );
    }

    /// A chat that was told of its server and keeps it gives up its place in line with `pc_release`, which
    /// stops nothing: only `background` does.
    #[tokio::test]
    async fn releasing_a_place_in_line_stops_nothing_a_chat_was_told_of() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        let asked = Arc::new(Mutex::new(0));
        let count = asked.clone();
        broker.halts(
            "run-ui",
            Arc::new(move |_| {
                *count.lock().unwrap() += 1;
                Box::pin(async {})
            }),
        );
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        broker.reserve("run-bench", "bench", "Frame times", None);
        broker.reserve("run-ui", "ui", "Paint times", None);
        assert_eq!(goes(&broker, Instant::now(), 0..=40), [20]);
        assert!(broker.deliver("ui").unwrap().contains("background: true"));
        assert!(broker.hand_over("ui").await.is_none());
        assert!(broker.release("ui").is_some());
        assert_eq!(*asked.lock().unwrap(), 0);
        assert_eq!(broker.snapshot().reservations.len(), 1);
        // The chat that measures stops its own with its own tools.
        assert!(broker.stop_background("bench").await.is_err());
    }

    /// What does not stop as its chat asks for that alone keeps the window closed no more either.
    #[tokio::test]
    async fn background_work_that_does_not_stop_is_let_go_of() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        let follows = broker.clone();
        broker.halts(
            "run-ui",
            Arc::new(move |_| {
                follows.changed();
                Box::pin(async {})
            }),
        );
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        broker.reserve("run-bench", "bench", "Frame times", None);
        let stopped = broker.stop_background("ui").await.unwrap();
        assert!(stopped.contains(" did not stop. Once its"), "{stopped}");
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        // Asked for by nobody, which the report does not say it was. Nor was it let in meanwhile.
        let report = broker.release("bench").unwrap();
        assert!(report.record["meanwhile"].is_null(), "{:#}", report.record);
        assert!(
            report.text.contains("The chat \"Fix inventory UI\" had what it ran in the background stopped: Serve the page"),
            "{}",
            report.text
        );
    }

    /// Stopping its background work answers no ask to hand over, whether that came before or meanwhile:
    /// its chat works on with what it holds, and the window waits until it hands that over.
    #[tokio::test]
    async fn stopping_background_work_answers_no_ask_to_hand_over() {
        for before in [true, false] {
            let (broker, list) = broker(0.0);
            broker.run_started("run-bench", "bench");
            broker.run_started("run-ui", "ui");
            broker.attach("run-ui", "ui", None);
            let (serve, _) = left("serve", "Serve the page", SERVE);
            *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
            broker.reserve("run-bench", "bench", "Frame times", None);
            let ask = {
                let broker = broker.clone();
                move || {
                    let sent = broker.message("bench", "ui", "Close the editor, please.", true);
                    sent.unwrap();
                }
            };
            let (works, asks) = (list.clone(), ask.clone());
            broker.halts(
                "run-ui",
                Arc::new(move |_| {
                    if !before {
                        asks();
                    }
                    works.lock().unwrap().clear();
                    Box::pin(async {})
                }),
            );
            if before {
                ask();
            }
            let stopped = broker.stop_background("ui").await.unwrap();
            assert!(stopped.contains("Serve the page stopped."), "{stopped}");
            let says = "It asked this chat to hand over what it holds, which this does not: finish what you need, then call pc_release alone.";
            assert_eq!(stopped.ends_with(says), before, "{stopped}");
            assert_eq!(broker.snapshot().reservations[0].phase, "draining");
            assert!(broker.gate("ui", "cargo test", None, "pc_wait").is_none());
            broker.hand_over("ui").await.unwrap().unwrap();
            assert_eq!(broker.snapshot().reservations[0].phase, "open");
            assert!(broker.gate("ui", "cargo test", None, "pc_wait").is_some());
        }
    }

    /// What a chat starts after it handed over is waited for, and its commands wait: the reservation
    /// may still wait for a lull then, in which other chats work on.
    #[tokio::test]
    async fn what_a_chat_starts_after_it_handed_over_is_waited_for() {
        let (broker, list) = broker(3.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.run_started("run-api", "api");
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        let (build, built) = command("build", "cargo build --release");
        broker.tool("run-api", &build);
        broker.reserve("run-bench", "bench", "Frame times", None);
        broker
            .message("bench", "ui", "Hand over, please.", true)
            .unwrap();
        // Its server does not stop, and is let go of: that alone.
        broker.hand_over("ui").await.unwrap().unwrap();
        assert_eq!(broker.snapshot().reservations[0].phase, "lull");
        assert!(broker.gate("ui", "cargo test", None, "pc_wait").is_some());
        assert!(broker.gate("ui", "git status", None, "pc_wait").is_none());
        assert!(broker.gate("api", "node a.mjs", None, "pc_wait").is_none());
        assert!(broker
            .status("ui", None)
            .contains("This chat handed over to it"));
        // One that ran all the same, as a Codex chat's whose gate gave up.
        let (tests, tested) = left("tests", "Run the tests", "node scripts/tests.mjs");
        broker.tool("run-ui", &tests);
        list.lock()
            .unwrap()
            .push(listed("ui", &tests, "task-tests"));
        broker.tool("run-api", &built);
        assert_eq!(broker.snapshot().reservations[0].phase, "lull");
        let status = broker.status("bench", None);
        assert!(
            status.contains("(did not stop as its chat handed over)"),
            "{status}"
        );
        broker.tool("run-ui", &tested);
        list.lock().unwrap().pop();
        broker.changed();
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
    }

    /// A Monitor over a server is a server, and one its chat was told of is stopped as it hands over.
    #[tokio::test]
    async fn a_monitor_that_works_is_stopped_and_one_that_watches_goes_on() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        let watch = |id: &str, label: &str, run: &str| BackgroundWork {
            conversation: "ui".into(),
            id: id.into(),
            label: label.into(),
            lasts: builds::lasts(run),
            monitor: true,
            task: Some(id.into()),
            ..Default::default()
        };
        *list.lock().unwrap() = vec![
            watch(
                "errors",
                "Errors of the page",
                "npm run dev 2>&1 | grep --line-buffered error",
            ),
            watch(
                "checks",
                "The checks",
                "gh pr checks 4550 --watch --interval 60",
            ),
            watch("log", "The log", "tail -f out.log"),
            watch("merge", "The merge", "./watch-merge.sh 5845"),
            watch(
                "tests",
                "The tests",
                "cargo test 2>&1 | grep --line-buffered FAILED",
            ),
        ];
        let works = list.clone();
        broker.halts(
            "run-ui",
            Arc::new(move |halted| {
                let halted: Vec<String> = halted.into_iter().map(|w| w.id).collect();
                works.lock().unwrap().retain(|w| !halted.contains(&w.id));
                Box::pin(async {})
            }),
        );
        broker.reserve("run-bench", "bench", "Frame times", None);
        let ask = || {
            broker
                .message("bench", "ui", "Hand over, please.", true)
                .unwrap()
        };
        ask();
        let handed = broker.hand_over("ui").await.unwrap().unwrap();
        assert!(
            handed.contains("What this chat left running: Errors of the page stopped. Your Monitors go on, and the measurement waits while one works: The checks; The log; The merge; The tests."),
            "{handed}"
        );
        // Its tests are waited for, and nobody is told of them.
        assert!(goes(&broker, Instant::now(), 0..=40).is_empty());
        let ended = |work: &BackgroundWork| ["checks", "tests"].contains(&work.id.as_str());
        list.lock().unwrap().retain(|work| !ended(work));
        // One of them works all the while, and its chat waits for the measurement: it hears so.
        broker.lock().waits.push(Wait {
            id: 99,
            conversation: "ui".into(),
            from: Instant::now(),
            until: None,
        });
        assert_eq!(goes(&broker, Instant::now(), 0..=40), [20]);
        let stopped = broker.stop_background("ui").await.unwrap();
        assert!(
            stopped.contains("The log stopped; The merge stopped."),
            "{stopped}"
        );
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
    }

    /// What a chat is told stays until it reads it, though a reading in between finds its server idle;
    /// and once its server keeps the window closed no more, it hears nothing, and of the next time again.
    #[tokio::test]
    async fn an_unread_notice_stays_while_the_window_waits_and_comes_again() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.run_started("run-api", "api");
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        broker.reserve("run-bench", "bench", "Frame times", None);
        let t0 = Instant::now();
        assert_eq!(goes(&broker, t0, 0..=20), [20]);
        reads(&broker, "ui", 0.0, t0 + Duration::from_secs(22));
        look(&broker, t0 + Duration::from_secs(22));
        // Any chat's next call looks for messages.
        assert!(broker.deliver("api").is_none());
        assert!(broker.deliver("ui").unwrap().contains("Serve the page"));
        // Another build keeps the window closed as the server rests for good: nothing to hear of it.
        let (other, list) = super::tests::broker(0.0);
        other.run_started("run-bench", "bench");
        other.run_started("run-ui", "ui");
        other.run_started("run-api", "api");
        other.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        other.reserve("run-bench", "bench", "Frame times", None);
        assert_eq!(goes(&other, t0, 0..=20), [20]);
        let (build, _) = command("build", "cargo build --release");
        let call = reported_call(&build, &[], "api");
        other.lock().runs.get_mut("run-api").unwrap().calls =
            HashMap::from([(build.id.clone(), call)]);
        for second in (22..=36).step_by(2) {
            let now = t0 + Duration::from_secs(second);
            reads(&other, "ui", 0.0, now);
            look(&other, now);
        }
        assert!(other.deliver("ui").is_none());
        // It works again, alone: its chat hears so, as it never did.
        other.lock().runs.get_mut("run-api").unwrap().calls.clear();
        assert_eq!(goes(&other, t0, 38..=60).len(), 1);
        // Unread as the window opens at last, and the window closes again for another chat.
        for second in (62..=76).step_by(2) {
            let now = t0 + Duration::from_secs(second);
            reads(&other, "ui", 0.0, now);
            look(&other, now);
        }
        assert_eq!(other.snapshot().reservations[0].phase, "open");
        assert!(other.deliver("api").is_none());
        other
            .message("bench", "api", "Hand over, please.", true)
            .unwrap();
        other.hand_over("api").await.unwrap().unwrap();
        assert_eq!(goes(&other, t0, 78..=100).len(), 1);
        assert!(other.deliver("ui").unwrap().contains("Serve the page"));
    }

    /// A chat in line to measure waits for the one before it with its own reservation.
    #[tokio::test]
    async fn a_chat_in_line_to_measure_hears_of_its_own_background_work() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        let (serve, _) = left(
            "serve",
            "Start the backend",
            "cd ~/e2e && ./run-backend.sh before",
        );
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        broker.reserve("run-bench", "bench", "Frame times", None);
        broker.reserve("run-ui", "ui", "Paint times", None);
        // It works on: its command does not say whether it ends.
        assert!(goes(&broker, Instant::now(), 0..=60).is_empty());
        broker.lock().listening.push(("ui".into(), None));
        assert_eq!(goes(&broker, Instant::now(), 0..=40).len(), 1);
    }

    /// A measurement of GPU work alone waits for no build, and a hand-over to it stops none.
    #[tokio::test]
    async fn a_hand_over_stops_what_the_measurement_waits_for_alone() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        let (serve, _) = left("serve", "Serve the page", SERVE);
        let (game, _) = left("game", "Run the game", "& Tools/Run-Game.ps1 -Name tour");
        // Reading a log, or waiting for one, is none of it.
        let (reads, _) = left(
            "log",
            "Wait for the log",
            "until grep -q done out.log; do sleep 5; done",
        );
        for tool in [&serve, &game, &reads] {
            broker.tool("run-ui", tool);
        }
        *list.lock().unwrap() = [("s", &serve), ("g", &game), ("l", &reads)]
            .map(|(task, tool)| listed("ui", tool, task))
            .to_vec();
        let asked = Arc::new(Mutex::new(vec![]));
        let record = asked.clone();
        broker.halts(
            "run-ui",
            Arc::new(move |halted| {
                let tasks = halted.into_iter().filter_map(|w| w.task);
                record.lock().unwrap().extend(tasks);
                Box::pin(async {})
            }),
        );
        for (scope, stopped) in [(Scope::Gpu, vec!["g"]), (Scope::Computer, vec!["g", "s"])] {
            broker.reserve_scoped("run-bench", "bench", "Frame times", None, scope);
            broker
                .message("bench", "ui", "Hand over, please.", true)
                .unwrap();
            broker.hand_over("ui").await.unwrap().unwrap();
            assert_eq!(*std::mem::take(&mut *asked.lock().unwrap()), stopped);
            broker.release("bench");
        }
    }

    /// The shell `cli` runs a command in.
    #[cfg(windows)]
    async fn shell_of(cli: u32) -> u32 {
        for _ in 0..100 {
            let reading = machine::read().unwrap();
            let shell = reading.processes.iter().find(|p| {
                let runs = reading.processes.iter().any(|c| c.parent == p.pid);
                p.parent == cli && p.name.eq_ignore_ascii_case("cmd.exe") && runs
            });
            if let Some(shell) = shell {
                return shell.pid;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("no shell");
    }

    /// Work a chat has stopped goes with what it left behind, and a program the chat had left running
    /// before, such as an editor it works with, stays: only a hand-over it was asked for closes that.
    #[cfg(windows)]
    #[tokio::test]
    async fn stopping_background_work_closes_no_program_left_running_before() {
        use std::os::windows::process::CommandExt;
        let (broker, list) = broker(0.0);
        let mut cli = std::process::Command::new("cmd.exe");
        cli.raw_arg(
            "/C \"cmd /C start /B ping -n 120 127.0.0.1 >NUL & cmd /C \"ping -n 120 127.0.0.2 >NUL & rem\" & ping -n 120 127.0.0.3 >NUL\"",
        )
        .stdout(std::process::Stdio::null())
        .creation_flags(0x08000000);
        let mut cli = tokio::process::Command::from(cli).spawn().unwrap();
        broker.jobs.adopt("ui", &cli, None);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        let left_running = || async {
            let mut left = programs::now(broker.jobs.members()).await;
            left.remove("ui").unwrap_or_default().len()
        };
        for _ in 0..100 {
            if left_running().await == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let (serve, _) = left("serve", "Serve the page", SERVE);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        // Its CLI ends the shell of the command alone, which leaves the program it ran.
        let (works, shell) = (list.clone(), shell_of(cli.id().unwrap()).await);
        let follows = broker.clone();
        broker.halts(
            "run-ui",
            Arc::new(move |_| {
                let ended = std::process::Command::new("taskkill")
                    .args(["/F", "/PID", &shell.to_string()])
                    .creation_flags(0x08000000)
                    .output();
                assert!(ended.unwrap().status.success());
                works.lock().unwrap().clear();
                // What it left still runs, so the window waits.
                follows.changed();
                let phase = follows.snapshot().reservations[0].phase;
                assert_eq!(phase, "draining");
                Box::pin(async {})
            }),
        );
        broker.reserve("run-bench", "bench", "Frame times", None);
        let stopped = broker.stop_background("ui").await.unwrap();
        assert!(
            stopped.to_lowercase().contains(
                "(frame times): serve the page stopped; ping.exe ended. once its window opens"
            ),
            "{stopped}"
        );
        // The one it had let go of before.
        assert_eq!(left_running().await, 1);
        broker
            .message("bench", "ui", "Hand over, please.", true)
            .unwrap();
        let handed = broker.hand_over("ui").await.unwrap().unwrap();
        assert!(handed.to_lowercase().contains("ping.exe ended"), "{handed}");
        assert_eq!(left_running().await, 0);
        crate::runner::kill_tree(&mut cli).await;
    }

    /// Codex's agents look at a test run now and then, which reads as going on beside it: a sub-agent's
    /// is waited for as its chat hands over, and one a chat's own agent left is stopped.
    #[tokio::test]
    async fn a_codex_sub_agent_s_test_run_is_waited_for() {
        let (broker, _) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.attach("run-ui", "ui", None);
        broker.thread("run-ui", "root");
        for (thread, id, run) in [
            ("root", "own", "node scripts/tests.mjs"),
            ("sub", "tests", "node scripts/tests.mjs"),
            ("sub", "serve", SERVE),
        ] {
            broker.tool("run-ui", &codex(thread, id, run));
        }
        for thread in ["root", "sub"] {
            broker.codex_stepped("run-ui", thread, false);
            broker.codex_stepped("run-ui", thread, true);
        }
        let state = broker.lock();
        let mut told = HashSet::new();
        let works = |agent: Option<&str>, told: &HashSet<String>| {
            let told = told.clone();
            let asker = Asker { chat: "ui", agent };
            let works = behind(&state, &[], asker, Scope::Computer, &told).into_iter();
            works.map(|w| w.id).collect::<Vec<_>>()
        };
        assert_eq!(works(None, &told), ["codex:root:own", "codex:sub:serve"]);
        // Its own agent is the one that hands over, or its chat was told of it.
        let all = ["codex:root:own", "codex:sub:serve", "codex:sub:tests"];
        assert_eq!(works(Some("sub"), &told), all);
        told.insert("codex:sub:tests".into());
        assert_eq!(works(None, &told), all);
    }

    #[tokio::test]
    async fn work_that_ends_by_itself_tells_nobody_and_work_that_may_tells_a_chat_that_waits() {
        for (run, waits, told) in [
            ("cargo test --workspace 2>&1 | tail -40", true, false),
            (
                "powershell -NoProfile -File tools/check.ps1 > out/pipeline.txt 2>&1",
                true,
                false,
            ),
            ("npx playwright test > e2e.txt 2>&1", true, false),
            // Its command does not say: its chat hears once it waits for the measurement itself.
            (
                "cd ~/e2e && ./run-backend.sh before > backend.log 2>&1",
                false,
                false,
            ),
            (
                "cd ~/e2e && ./run-backend.sh before > backend.log 2>&1",
                true,
                true,
            ),
            (SERVE, false, true),
        ] {
            let (broker, list) = broker(0.0);
            broker.run_started("run-bench", "bench");
            broker.run_started("run-ui", "ui");
            let (work, _) = left("work", "Work on", run);
            broker.tool("run-ui", &work);
            *list.lock().unwrap() = vec![listed("ui", &work, "task-work")];
            broker.reserve("run-bench", "bench", "Frame times", None);
            if waits {
                let from = Instant::now();
                broker.lock().waits.push(Wait {
                    id: 99,
                    conversation: "ui".into(),
                    from,
                    until: None,
                });
            }
            let said = goes(&broker, Instant::now(), 0..=59);
            assert_eq!(!said.is_empty(), told, "{run}, waiting {waits}: {said:?}");
        }
    }

    /// A server nobody uses is idle, and its window opens once ten seconds say so: until then the last
    /// reading alone does, and its chat hears nothing, however often its other commands wake it.
    #[tokio::test]
    async fn a_server_the_last_reading_found_idle_tells_nobody() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        broker.reserve("run-bench", "bench", "Frame times", None);
        let t0 = Instant::now();
        for second in (2..=120).step_by(2) {
            let now = t0 + Duration::from_secs(second);
            // Busy for two seconds of every ten.
            reads(&broker, "ui", if second % 10 == 0 { 1.0 } else { 0.0 }, now);
            let said = look(&broker, now);
            assert_eq!(broker.snapshot().reservations[0].phase, "draining");
            // Twenty seconds in all, with the two before the first reading.
            assert_eq!(said, second == 100, "{second}");
        }
    }

    /// Other chats' short commands run while the server keeps the window closed, and come and go.
    #[tokio::test]
    async fn other_chats_short_commands_do_not_put_off_what_a_chat_hears() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        broker.run_started("run-api", "api");
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        broker.reserve("run-bench", "bench", "Frame times", None);
        let t0 = Instant::now();
        let mut said = vec![];
        for second in (0..=30).step_by(2) {
            let (one, _) = command(&format!("short-{second}"), "node scripts/links.mjs");
            let call = reported_call(&one, &[], "api");
            let calls = HashMap::from([(one.id, call)]);
            broker.lock().runs.get_mut("run-api").unwrap().calls = calls;
            said.extend(goes(&broker, t0, second..=second));
        }
        assert_eq!(said, [20]);
    }

    /// A chat asked to hand over is at it: nothing more is said to it, nor to the chat that asked.
    #[tokio::test]
    async fn a_chat_asked_to_hand_over_is_not_told_of_its_server_as_well() {
        let (broker, list) = broker(0.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        broker.reserve("run-bench", "bench", "Frame times", None);
        broker
            .message("bench", "ui", "Hand over, please.", true)
            .unwrap();
        assert!(goes(&broker, Instant::now(), 0..=120).is_empty());
    }

    /// Before it holds the others, a reservation whose lull a server alone prevents tells its chat too.
    #[tokio::test]
    async fn a_server_that_keeps_a_lull_from_coming_is_told_of_before_anybody_waits() {
        let (broker, list) = broker(3.0);
        broker.run_started("run-bench", "bench");
        broker.run_started("run-ui", "ui");
        let (serve, _) = left("serve", "Serve the page", SERVE);
        broker.tool("run-ui", &serve);
        *list.lock().unwrap() = vec![listed("ui", &serve, "task-serve")];
        broker.reserve("run-bench", "bench", "Frame times", None);
        let t0 = Instant::now();
        assert_eq!(goes(&broker, t0, 0..=60), [20]);
        assert_eq!(broker.snapshot().reservations[0].phase, "lull");
        // Unread, it is no news any more once the server ended and the window opened.
        broker.lock().runs.get_mut("run-ui").unwrap().calls.clear();
        list.lock().unwrap().clear();
        look(&broker, t0 + Duration::from_secs(62));
        assert_eq!(broker.snapshot().reservations[0].phase, "open");
        assert!(broker.deliver("ui").is_none());
    }

    /// Codex says of no command that it goes on in the background while its reply runs: it does once
    /// the agent that began it took a step of its own after the request that asked for it.
    #[tokio::test]
    async fn a_codex_command_its_agent_went_on_beside_runs_in_the_background() {
        let (broker, _) = broker(0.0);
        broker.run_started("run-ui", "ui");
        let serve = |thread: &str| codex(thread, "serve", SERVE);
        broker.tool("run-ui", &serve("root"));
        broker.tool("run-ui", &serve("other"));
        let background = |thread: &str| {
            let state = broker.lock();
            behind(&state, &[], "ui".into(), Scope::Computer, &HashSet::new())
                .iter()
                .any(|w| w.id == format!("codex:{thread}:serve"))
        };
        // A step of the request that began it, then that request's end: its agent may wait for it.
        broker.codex_stepped("run-ui", "root", true);
        broker.codex_stepped("run-ui", "root", false);
        assert!(!background("root"));
        broker.codex_stepped("run-ui", "root", true);
        assert!(background("root") && !background("other"));
        // Reported again, it stays so, and a second request's end says as much of another.
        broker.tool("run-ui", &serve("root"));
        broker.codex_stepped("run-ui", "other", false);
        broker.codex_stepped("run-ui", "other", false);
        assert!(background("root") && background("other"));
    }
}
