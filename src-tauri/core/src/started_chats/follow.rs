//! What comes back to the agents that had other chats do something: one they started, or one they wrote to
//! that goes on with it (rest.rs). Each request is noted as it is made or seen at work (`StartedChats::note`),
//! and what comes of it is told once: to the reply that waits for it or reads it, or as the message with which
//! its chat goes on. Whoever tells it takes it first, and gives it back where nobody heard it.
//!
//! Whom an agent needs it for stands in its own chat (`Look::purpose`, requests.rs): its user, or another
//! chat's agent that had asked something of it. A chat that had others do something for a request has not
//! finished with that until it came back: its agent may simply end its reply, and then goes on with it for
//! whoever had asked (`Look::goes_further`).
use super::{
    asked_before, from_starter, is_reply, never_woken, report_of,
    requests::{self, exchanges, message_in, written, Asker, Request, Work},
    rest,
    room::{self, barred, Barred},
    standing, started_by_chat, state_of, taken_back, tell, StartedChats, Whose, ANSWER_TO,
    ASKED_FOR, ASKED_THROUGH, GOES_ON_WITH, NEEDED_FOR,
};
use crate::{
    cut_off,
    protocol::{Awaits, RunEvent},
    providers::workflow_calls::Call,
    relay_sync::json::{list, message_text, text, truthy},
    reservations::Open,
    runner::Runs,
    workflows::{
        chat,
        host::{Host, Listed},
        js,
        studio::Studio,
        supervisor,
    },
    App,
};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{hash_map::Entry, BTreeMap, BTreeSet, HashMap, HashSet},
    rc::Rc,
    sync::{atomic::Ordering, Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// How long a chat whose wake came to nothing waits before it is woken again.
const WAKE_AGAIN: Duration = Duration::from_secs(5);

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn field<'a>(chat: &'a Value, name: &str) -> &'a str {
    text(chat, name).unwrap_or_default()
}

/// What an agent has yet to hear of a request of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Owed {
    pub by: Asker,
    /// It asked that of a chat it started.
    pub started: bool,
    /// What that chat was called as it was asked: it may be deleted since.
    pub title: String,
    /// The run of its latest reply for this, at work or ended.
    pub run: String,
    /// This computer has run the asker's chat since that was noted, so nobody else tells it: whose it is may not be
    /// known here at first.
    pub here: bool,
}
pub(super) type Unheard = HashMap<Request, Owed>;

/// What an agent is told now, which nothing else tells it as well.
#[derive(Default)]
pub(super) struct Heard {
    owed: Unheard,
    /// The runs of the replies that it had not heard of before.
    runs: Vec<String>,
}

/// A chat as it was looked at last.
pub(super) struct Looked {
    head: Arc<Listed>,
    /// The runs of the replies it has had by then.
    runs: HashSet<String>,
}
impl Looked {
    fn at(head: &Arc<Listed>) -> Self {
        Self {
            head: head.clone(),
            runs: head.runs.iter().cloned().collect(),
        }
    }
    fn has<'a>(&mut self, runs: impl Iterator<Item = &'a String>) {
        for run in runs {
            if !self.runs.contains(run) {
                self.runs.insert(run.clone());
            }
        }
    }
}

/// For whom an agent needs what it asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Purpose {
    /// The user of its own chat.
    User,
    /// The agent that had asked this of it.
    Agent(Request),
    /// Nobody any more: its user took back what that agent was at work on, or deleted its chat.
    Nobody,
    /// That cannot be told just now.
    Unknown,
}

/// A chat_wait call, held until what it waits for is there.
#[derive(Clone)]
pub(super) struct Wait {
    pub call: Call,
    /// The chats it waits for, each with what it is called.
    pub chats: Vec<(String, String)>,
    /// Those of them that had yet to bring something as it was looked at last.
    pub left: Vec<String>,
    /// Its agent named them.
    pub named: bool,
}

/// How what an agent has yet to hear stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    /// Somebody is at work on it.
    Goes,
    /// Its chat, which its asker started, works for its own user or on what that one asked it since, after which
    /// that one hears of both.
    Busy,
    /// It can be told.
    Told,
    /// Its chat waits for a user, or for its usage limit, to have it go on, of which its asker was told if it
    /// is to be.
    Waits,
    /// A user ended it, who knows of that: they stopped that chat, deleted it or took the message back.
    Over,
    /// Its chat could not be read just now.
    Unread,
}

/// Whether the chat that something is for can take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Hearer {
    There,
    /// Its user put it away: what is for it waits until it is back. So it does where that cannot be told, as
    /// while a chat's file gives way to a newer one.
    Away,
    /// It was deleted, or what asked for it was taken back, and nobody needs that any more.
    Gone,
}

/// How a chat waits for another, without which it does not go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Closes {
    /// Its reply waits for that in chat_wait.
    Wait,
    /// Its agent asked that something under this number, as it replied.
    Question(u64),
    /// It goes on once that has answered it.
    Answer,
}

impl StartedChats {
    /// All that agents have yet to hear, in one order.
    fn all(&self) -> Vec<(Request, Owed)> {
        let unheard = lock(&self.unheard);
        let all = unheard
            .iter()
            .map(|(request, owed)| (request.clone(), owed.clone()));
        let mut all: Vec<(Request, Owed)> = all.collect();
        all.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        all
    }

    /// Keeps that these chats are here.
    fn finds(&self, heads: &[Arc<Listed>]) {
        let mut here = lock(&self.were_here);
        for head in heads {
            if !here.contains(&head.id) {
                here.insert(head.id.clone());
            }
        }
    }

    /// Notes that an agent is to hear what comes of a request, on which its chat works in the reply of this run,
    /// unless it was told of that one already.
    pub(super) fn note(&self, request: Request, owed: Owed) {
        if lock(&self.told).contains(&owed.run) {
            return;
        }
        match lock(&self.unheard).entry(request) {
            Entry::Occupied(mut known) => known.get_mut().run = owed.run,
            Entry::Vacant(new) => _ = new.insert(owed),
        }
    }
    /// The same of a request that this app just made, or had its chat go on with: at once, since that reply may
    /// end before the next look at the chats. The computer that runs the asker's chat follows what that asks.
    pub(super) fn owe(
        &self,
        studio: &Studio,
        request: Request,
        by: Asker,
        started: bool,
        run: String,
    ) {
        let heads = studio.chats();
        // It may be gone before the next look.
        self.finds(&heads);
        let head = |id: &str| heads.iter().find(|head| head.id == id);
        let asked = head(&request.chat);
        if let Some(asked) = asked {
            let mut looked = lock(&self.looked);
            let known = looked.entry(asked.id.clone());
            let known = known.or_insert_with(|| Looked::at(asked));
            known.runs.insert(run.clone());
        }
        // One that cannot be read just now is no other computer's.
        let host = head(&by.chat).and_then(|head| studio.chat_host(head));
        let here = host.map(|host| host == studio.here().environment);
        if here != Some(false) {
            let owed = Owed {
                by,
                started,
                title: asked.map_or_else(String::new, |head| head.title.clone()),
                run,
                here: here == Some(true),
            };
            self.note(request, owed);
        }
    }

    /// Takes what an agent is told now, so that nothing else tells it as well, with the runs of the replies that are
    /// part of that: `gives_back` puts it back where nobody heard it.
    pub(super) fn takes(
        &self,
        requests: impl IntoIterator<Item = Request>,
        runs: Vec<String>,
    ) -> Heard {
        let mut told = lock(&self.told);
        let mut unheard = lock(&self.unheard);
        let its = |request: Request| unheard.remove(&request).map(|owed| (request, owed));
        Heard {
            owed: requests.into_iter().filter_map(its).collect(),
            runs: runs
                .into_iter()
                .filter(|run| told.insert(run.clone()))
                .collect(),
        }
    }
    pub(super) fn gives_back(&self, heard: Heard) {
        let mut told = lock(&self.told);
        for run in &heard.runs {
            told.remove(run);
        }
        let mut unheard = lock(&self.unheard);
        for (request, owed) in heard.owed {
            // More of it may have come since.
            unheard.entry(request).or_insert(owed);
        }
    }
    /// Takes all that an agent had a chat do, which it stopped itself.
    pub(super) fn stops(&self, chat: &str, by: &str) -> Heard {
        let its = self.all().into_iter();
        let its = its.filter(|(own, owed)| own.chat == chat && owed.by.chat == by);
        self.takes(its.map(|(request, _)| request), Vec::new())
    }
}

/// The chats that each reply still waits for in chat_wait, by its run.
fn awaited(waits: &[Wait]) -> BTreeMap<String, BTreeSet<String>> {
    let mut awaited: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for wait in waits.iter().filter(|wait| !wait.left.is_empty()) {
        let its = awaited.entry(wait.call.run_id.clone()).or_default();
        its.extend(wait.left.iter().cloned());
    }
    awaited
}
impl StartedChats {
    /// Changes the waits that are held. A reply that waits for other chats since says so in its own, by which the
    /// other computers know it (`Look::awaited_there`).
    pub(super) fn holds<T>(&self, app: &App, change: impl FnOnce(&mut Vec<Wait>) -> T) -> T {
        let mut waits = lock(&self.waits);
        let before = awaited(&waits);
        let changed = change(&mut waits);
        let after = awaited(&waits);
        drop(waits);
        let runs: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
        for run in runs
            .into_iter()
            .filter(|run| before.get(*run) != after.get(*run))
        {
            let awaits = Awaits {
                revision: 1 + self.awaits.fetch_add(1, Ordering::SeqCst),
                chats: after.get(run).into_iter().flatten().cloned().collect(),
            };
            let feed = app.try_state::<Runs>().and_then(|runs| runs.2.get(run));
            let _ = feed.map(|feed| feed.send(RunEvent::Awaits { awaits }));
        }
        changed
    }
}

/// Why a chat whose reply ended does not go on by itself with what came for its agent, in words that follow its
/// title, or none where it does. Its user has it go on where they stopped it, put it away or rewound it, and
/// where it failed or something waits there for them.
pub(super) fn held(app: &App, studio: &Studio, chat: &Value) -> Option<String> {
    let messages = list(chat, "messages");
    if truthy(chat.get("archived")) {
        return Some("was put away by the user".into());
    }
    if never_woken(app, field(chat, "id")) {
        return Some("belongs to a workflow, which alone has it go on".into());
    }
    match standing(messages) {
        "working" | "asking" => return Some("is replying to something else".into()),
        "idle" => return Some("has not replied yet".into()),
        "cancelled" if !cut_off::waits(messages) => {
            return Some("was stopped by the user".into());
        }
        _ => {}
    }
    if let Some(waits) = rest::left_to_its_user(chat) {
        return Some(waits.into());
    }
    if messages.last().is_some_and(|last| !chat::assistant(last)) {
        return Some("has yet to answer what its user wrote there".into());
    }
    match barred(studio, chat)? {
        Barred::NotReady(_) => Some("cannot go on right now".into()),
        // Where that was read long ago it is asked again, and does not keep it meanwhile.
        Barred::Full(_) if room::is_asked(app, studio, chat, room::FULL_COUNTS) => None,
        Barred::Full(until) => Some(format!("is at its usage limit until {}", js::iso(until))),
    }
}

/// Whether a chat whose reply ended goes on by itself now. What its account has left is asked where nothing else keeps
/// it, and looked at after that.
pub(super) fn goes_on_now(app: &App, studio: &Studio, chat: &Value) -> bool {
    let is_held = || held(app, studio, chat).is_some();
    !is_held() && !room::is_asked(app, studio, chat, room::COUNTS) && !is_held()
}

/// Whether the latest reply of a chat runs.
fn runs(head: &Listed) -> bool {
    head.last.as_ref().is_some_and(|reply| reply.running)
}
/// Whether any reply of a chat runs.
fn at_work(chat: &Value) -> bool {
    super::at_work(list(chat, "messages"))
}

/// The chats as they are now, for one look at who waits for what.
pub(super) struct Look<'a> {
    pub(super) app: &'a App,
    pub(super) studio: &'a Studio,
    pub(super) chats: &'a StartedChats,
    heads: Vec<Arc<Listed>>,
    /// Those it read, each as it was then: what is told of a chat is what was found of it.
    lights: RefCell<HashMap<String, Option<Arc<Value>>>>,
    here: String,
    /// What agents asked of chats as those replied, and has yet to come back.
    open: Vec<Open>,
    /// What agents have yet to hear, and how each of that stands once it was looked at.
    all: RefCell<Rc<Vec<(Request, Owed)>>>,
    found: RefCell<HashMap<Request, Stands>>,
    purposes: RefCell<HashMap<Asker, Purpose>>,
}

/// What a chat_wait is told, which is no longer held.
struct Answered {
    call: Call,
    said: String,
    error: bool,
    heard: Heard,
    /// The messages of other chats' agents that the waiting reply shows as such, each with its chat.
    shown: Vec<(String, String)>,
}

impl<'a> Look<'a> {
    pub fn now(app: &'a App, studio: &'a Studio, chats: &'a StartedChats) -> Self {
        let heads = studio.chats();
        chats.finds(&heads);
        Self {
            app,
            studio,
            chats,
            heads,
            lights: RefCell::default(),
            here: studio.here().environment,
            open: rest::broker(app).map_or_else(Vec::new, |broker| broker.open()),
            all: RefCell::new(Rc::new(chats.all())),
            found: RefCell::default(),
            purposes: RefCell::default(),
        }
    }
    /// The same with what came by then noted, for whoever tells an agent of it: so nothing else tells it once more.
    /// `StartedChats::one` is held.
    pub fn followed(app: &'a App, studio: &'a Studio, chats: &'a StartedChats) -> Self {
        let look = Self::now(app, studio, chats);
        look.follow();
        look.looks_again();
        look
    }
    fn all(&self) -> Rc<Vec<(Request, Owed)>> {
        self.all.borrow().clone()
    }
    /// What an agent has yet to hear of a chat, of what it needs for the same as it does now. The rest its chat goes
    /// on with after that.
    fn owed(&self, chat: &str, by: &Asker) -> Vec<(Request, Owed)> {
        let all = self.all();
        let its = all.iter().filter(|(request, _)| request.chat == chat);
        let its = its.filter(|(_, owed)| owed.by.chat == by.chat && self.is_for_same(&owed.by, by));
        its.cloned().collect()
    }
    /// The same of what it asked chats as those replied, or that waits for them.
    fn asked_for<'b>(&'b self, by: &'b Asker) -> impl Iterator<Item = &'b Open> {
        let its = self.open.iter().filter(|open| open.by == by.chat);
        its.filter(|open| self.is_for_same(&Asker::named(&open.by, &open.needed_for), by))
    }
    fn head(&self, id: &str) -> Option<&Arc<Listed>> {
        self.heads.iter().find(|head| head.id == id)
    }
    /// A chat without the work of its replies.
    pub fn light(&self, id: &str) -> Option<Arc<Value>> {
        if let Some(read) = self.lights.borrow().get(id) {
            return read.clone();
        }
        let light = self.studio.light(id);
        let mut lights = self.lights.borrow_mut();
        lights.insert(id.to_owned(), light.clone());
        light
    }
    /// Whether this computer runs a chat, or none where that cannot be told just now.
    pub fn runs_here(&self, id: &str) -> Option<bool> {
        let host = self.studio.chat_host(self.head(id)?)?;
        Some(host == self.here)
    }
    pub fn is_here(&self, id: &str) -> bool {
        self.runs_here(id) == Some(true)
    }
    /// Whether a chat was here and is no more. One that never was may have yet to come from its computer.
    fn is_gone(&self, id: &str) -> bool {
        self.studio.saves(id) == Some(false) && lock(&self.chats.were_here).contains(id)
    }

    // ---- For whom it is -------------------------------------------------------------------------

    pub fn hearer(&self, id: &str) -> Hearer {
        if self.is_gone(id) {
            return Hearer::Gone;
        }
        match self.head(id).is_some_and(|head| !head.archived) {
            true => Hearer::There,
            false => Hearer::Away,
        }
    }

    /// For whom an agent needs what it asked for.
    pub fn purpose(&self, by: &Asker) -> Purpose {
        if let Some(known) = self.purposes.borrow().get(by) {
            return known.clone();
        }
        let purpose = self.purpose_in(by);
        let mut purposes = self.purposes.borrow_mut();
        purposes.insert(by.clone(), purpose.clone());
        purpose
    }
    fn purpose_in(&self, by: &Asker) -> Purpose {
        if self.is_gone(&by.chat) {
            return Purpose::Nobody;
        }
        let Some(message) = &by.message else {
            return Purpose::User;
        };
        let of = |request: Option<Request>| request.map_or(Purpose::User, Purpose::Agent);
        let asked = Request {
            chat: by.chat.clone(),
            message: message.clone(),
        };
        let chat = self.light(&by.chat);
        if let Some(message) = chat.as_ref().and_then(|chat| message_in(chat, message)) {
            lock(&self.chats.there).insert(asked);
            let chat = chat.as_ref().expect("the chat has it");
            return of(requests::asked_by(chat, message));
        }
        // Its chat has yet to get it.
        if let Some(message) = self.chats.coming(&by.chat, message) {
            let is_agent_s = message.get(ANSWER_TO).is_some();
            let first = requests::first(&message).filter(|_| is_agent_s);
            return of(first.map(|first| Request {
                chat: by.chat.clone(),
                message: first.into(),
            }));
        }
        match chat {
            None => Purpose::Unknown,
            // Its user can still undo that they went back.
            Some(chat) if rest::is_rewound(&chat) => Purpose::Unknown,
            // It was there, or this computer, which runs that chat, would have it.
            Some(_) if self.is_here(&by.chat) || lock(&self.chats.there).contains(&asked) => {
                Purpose::Nobody
            }
            // It has yet to come from the computer it was written on.
            Some(_) => Purpose::Unknown,
        }
    }
    /// Whether the chat of an agent has by now what that did as it asked for something.
    pub fn has_what_it_was_for(&self, by: &Asker) -> bool {
        let Some(message) = &by.message else {
            return true;
        };
        self.light(&by.chat)
            .is_some_and(|chat| message_in(&chat, message).is_some())
    }
    /// Whether whoever an agent needs something for can take it: its own user, or each chat's agent in turn that
    /// had asked for what it is part of.
    pub fn needed(&self, by: &Asker) -> Hearer {
        let mut next = None;
        let mut seen = HashSet::new();
        let mut by = by.clone();
        loop {
            let request = match self.purpose(&by) {
                Purpose::Nobody => return Hearer::Gone,
                Purpose::User => return next.unwrap_or(Hearer::There),
                Purpose::Unknown => return next.unwrap_or(Hearer::Away),
                Purpose::Agent(request) => request,
            };
            let Some((above, _)) = self.asker(&request).filter(|_| seen.insert(request)) else {
                return next.unwrap_or(Hearer::Away);
            };
            match self.hearer(&above.chat) {
                Hearer::Gone => return Hearer::Gone,
                hearer => _ = next.get_or_insert(hearer),
            }
            by = above;
        }
    }
    /// Who asked for something, as the chat that was asked keeps it, and whether that one had started it.
    fn asker(&self, request: &Request) -> Option<(Asker, bool)> {
        let chat = self.light(&request.chat);
        let chat = chat.as_deref().unwrap_or(&Value::Null);
        if let Some(asked) = message_in(chat, &request.message) {
            return requests::asker_by(chat, asked);
        }
        let asked = self.chats.coming(&request.chat, &request.message)?;
        let needed_for = text(&asked, NEEDED_FOR).unwrap_or_default();
        Some((Asker::named(text(&asked, ANSWER_TO)?, needed_for), false))
    }
    /// What a message says with which a chat goes on with what its agent had asked others for, all for the same
    /// purpose, and what is noted of it then where that is another agent's.
    pub fn goes_on(&self, by: &[&Asker], marks: &mut Value) -> Option<(Request, Asker, bool)> {
        let last = by.last()?;
        let own = self.light(&last.chat)?;
        let asked = message_in(&own, last.needed_for());
        let asked = asked.or_else(|| asked_before(list(&own, "messages"), None));
        marks[GOES_ON_WITH] = asked.and_then(requests::first)?.into();
        // Its own chat is that of the message.
        let mut through: Vec<String> = Vec::new();
        for above in by.iter().flat_map(|by| self.chats.through(&own, by)) {
            if above != last.chat && !through.contains(&above) {
                through.push(above);
            }
        }
        marks[ASKED_THROUGH] = through.into();
        let Purpose::Agent(request) = self.purpose(last) else {
            return None;
        };
        let (by, started) = self.asker(&request)?;
        marks[ANSWER_TO] = by.chat.as_str().into();
        Some((request, by, started))
    }

    /// Whether what a chat's agent does now, by what `reads` it there, comes back to this agent for what that does.
    pub fn comes_back(&self, reads: &Asker, by: &Asker) -> bool {
        let Purpose::Agent(request) = self.purpose(reads) else {
            return false;
        };
        let all = self.all();
        let mut its = all.iter().filter(|(own, _)| *own == request);
        its.any(|(_, owed)| owed.by.chat == by.chat && self.is_for_same(&owed.by, by))
    }
    /// The chat whose agent had asked for what this one is at work on, if one had.
    pub fn asked_by(&self, by: &Asker) -> Option<String> {
        match self.purpose(by) {
            Purpose::Agent(request) => Some(self.asker(&request)?.0.chat),
            _ => None,
        }
    }

    // ---- What there is to hear ------------------------------------------------------------------

    /// Notes what replies do for the agents of chats this computer runs, whichever computer runs those replies and
    /// whoever had them do it: those at work, and each that its chat did not have as it was looked at last. What a
    /// chat had when it was looked at first is no news.
    fn follow(&self) {
        self.those_came();
        let mut news: Vec<(&Arc<Listed>, Work)> = Vec::new();
        let mut looked = lock(&self.chats.looked);
        for head in &self.heads {
            let before = looked.get(&head.id);
            let is_same = before.is_some_and(|before| Arc::ptr_eq(&before.head, head));
            let works = runs(head) && head.works_for.is_some();
            let is_new = |before: &Looked| head.runs.iter().any(|run| !before.runs.contains(run));
            let came = before.filter(|before| !is_same && is_new(before));
            let mut its = Vec::new();
            if works || came.is_some() {
                // One that cannot be read just now is looked at again, as it was not seen yet.
                let Some(chat) = self.light(&head.id) else {
                    continue;
                };
                if let Some(before) = came {
                    its = requests::works(&chat, |run| !before.runs.contains(run));
                }
                // What is at work is noted each time: the chat it is for may have moved to this computer since.
                let replies = requests::replies(&chat).rev();
                let running = replies.take_while(|own| works && chat::running(own));
                let running = running.filter_map(|own| text(own, "runId"));
                its.extend(running.filter_map(|run| requests::work(&chat, run)));
            }
            if !is_same {
                let now = looked.entry(head.id.clone());
                let now = now.or_insert_with(|| Looked::at(head));
                now.head = head.clone();
                now.has(head.runs.iter().chain(its.iter().map(|work| &work.run)));
            }
            news.extend(its.into_iter().map(|work| (head, work)));
        }
        drop(looked);
        for (head, work) in news {
            self.notes(head, work);
        }
        // Whose chat it is for may be known since.
        for owed in lock(&self.chats.unheard).values_mut() {
            owed.here = owed.here || self.is_here(&owed.by.chat);
        }
    }
    /// Notes what a reply of a chat does for an agent.
    fn notes(&self, head: &Listed, work: Work) {
        let here = self.runs_here(&work.by.chat);
        if here != Some(false) && self.needed(&work.by) != Hearer::Gone {
            let owed = Owed {
                by: work.by,
                started: work.started,
                title: head.title.clone(),
                run: work.run,
                here: here == Some(true),
            };
            self.chats.note(work.request, owed);
        }
    }

    // ---- How it stands --------------------------------------------------------------------------

    fn stands(&self, request: &Request, owed: &Owed) -> Stands {
        if let Some(known) = self.found.borrow().get(request) {
            return *known;
        }
        // Nothing waits for what was asked for it, or its chat would say what cannot be.
        let mut found = self.found.borrow_mut();
        found.insert(request.clone(), Stands::Goes);
        drop(found);
        let stands = self.finds(request, owed);
        self.found.borrow_mut().insert(request.clone(), stands);
        stands
    }
    fn finds(&self, request: &Request, owed: &Owed) -> Stands {
        if self.is_gone(&request.chat) {
            return Stands::Over;
        }
        let Some(chat) = self.light(&request.chat) else {
            return Stands::Unread;
        };
        let Some(parts) = exchanges(&chat, &request.message) else {
            // Its user can still undo that they went back.
            return match rest::is_rewound(&chat) {
                true => Stands::Waits,
                false => Stands::Over,
            };
        };
        let last = parts.last().copied().unwrap_or_default();
        let is_told = self.unheard_of(&parts).is_none();
        match standing(last) {
            "working" | "asking" => match requests::at_work(&chat) {
                Some((own, _)) if own == *request => Stands::Goes,
                _ => Stands::Busy,
            },
            _ if is_told => Stands::Waits,
            "complete" | "error" | "limited" => match self.goes_further(&chat, request) {
                true => Stands::Goes,
                false if owed.started && self.is_asked_more(&chat, owed) => Stands::Busy,
                false => Stands::Told,
            },
            // Nobody is woken over a chat its user stopped, and one its agent started tells so where that waits.
            "cancelled" if !owed.started && !cut_off::waits(last) => Stands::Over,
            _ => Stands::Waits,
        }
    }

    /// Whether a chat whose reply ended goes on with a request by itself, once what its agent had others do for
    /// it has come back. Of one that another computer runs nobody here knows that: what it wrote so far is told
    /// then, and the rest once that came.
    fn goes_further(&self, chat: &Value, request: &Request) -> bool {
        // Its user may have it do something else first.
        let goes_on = at_work(chat) || held(self.app, self.studio, chat).is_none();
        goes_on && self.has_others_do(request)
    }
    /// Whether something that a chat had others do for a request has yet to come back to it.
    fn has_others_do(&self, request: &Request) -> bool {
        self.waits_for_others(|by| {
            by.chat == request.chat && self.purpose(by) == Purpose::Agent(request.clone())
        })
    }
    /// Whether something is still to come of what those agents asked others for.
    fn waits_for_others(&self, its: impl Fn(&Asker) -> bool) -> bool {
        let had_done = |(own, owed): &(Request, Owed)| {
            its(&owed.by) && !matches!(self.stands(own, owed), Stands::Waits | Stands::Over)
        };
        let asked = |open: &Open| its(&Asker::named(&open.by, &open.needed_for));
        self.all().iter().any(had_done) || self.open.iter().any(asked)
    }
    /// Whether a chat whose reply ended goes on by itself, for whomever that is.
    fn is_to_go_on(&self, chat: &Value) -> bool {
        !at_work(chat)
            && self.waits_for_others(|by| by.chat == field(chat, "id"))
            && held(self.app, self.studio, chat).is_none()
    }

    /// Whether a chat works on what the agent that started it asked of it since, for the same.
    fn is_asked_more(&self, chat: &Value, owed: &Owed) -> bool {
        let more = requests::at_work(chat).and_then(|(request, _)| self.asker(&request));
        more.is_some_and(|(by, _)| by.chat == owed.by.chat && self.is_for_same(&by, &owed.by))
    }

    /// Whether something of a chat that its agent has yet to hear is still to come.
    fn is_to_come(&self, (request, owed): &(Request, Owed)) -> bool {
        matches!(
            self.stands(request, owed),
            Stands::Goes | Stands::Busy | Stands::Unread
        )
    }

    /// What of these parts of a chat whoever had asked for them has yet to hear, or none where that was told of each
    /// reply.
    fn unheard_of<'b>(&self, parts: &[&'b [Value]]) -> Option<Vec<&'b [Value]>> {
        let left = requests::unheard(parts, &lock(&self.chats.told));
        let mut messages = left.iter().copied().flatten();
        messages.any(is_reply).then_some(left)
    }
    /// Takes these, which their asker is told now (`StartedChats::takes`), with every reply that is part of that.
    fn tells<'b>(&self, told: impl IntoIterator<Item = &'b (Request, Owed)>) -> Heard {
        let mut runs = Vec::new();
        let mut requests = Vec::new();
        for (request, _) in told {
            let chat = self.light(&request.chat);
            let parts = chat
                .as_ref()
                .and_then(|chat| exchanges(chat, &request.message));
            let messages = parts.iter().flatten().copied().flatten();
            let its = messages.filter_map(|own| text(own, "runId"));
            runs.extend(its.map(str::to_owned));
            requests.push(request.clone());
        }
        let heard = self.chats.takes(requests, runs);
        self.looks_again();
        heard
    }
    /// Has what follows go by what agents have yet to hear now.
    fn looks_again(&self) {
        *self.all.borrow_mut() = Rc::new(self.chats.all());
        self.found.borrow_mut().clear();
    }
    /// What their asker is told of these requests to one chat.
    fn report(&self, its: &[(Request, Owed)]) -> String {
        let Some((Request { chat, .. }, owed)) = its.first() else {
            return String::new();
        };
        let Some(light) = self.light(chat).filter(|_| !self.is_gone(chat)) else {
            return deleted(&owed.title, chat, owed.started);
        };
        let mut parts: Vec<&[Value]> = Vec::new();
        for (request, _) in its {
            if let Some(own) = exchanges(&light, &request.message) {
                parts.extend(self.unheard_of(&own).unwrap_or(own));
            }
        }
        // As they stand in the chat, which these are parts of.
        parts.sort_by_key(|part| part.as_ptr() as usize);
        let Some(last) = parts.last() else {
            return taken_back(&light);
        };
        let whose = match owed.started {
            true => Whose::Started,
            false => Whose::Asked,
        };
        // It would go on with what others have yet to answer it, but for what its user or its account keeps it from.
        let further = its.iter().any(|(request, _)| self.has_others_do(request));
        report_of(self.studio, &light, whose, last, &written(&parts), further)
    }

    /// What the message says with which a reply goes on, where that is what a chat answered its agent: that one
    /// may wait for it, or look for it there, all the same.
    fn answered_already(&self, chat: &str, by: &Asker) -> Option<String> {
        let own = self.light(&by.chat)?;
        let asked = message_in(&own, by.needed_for())?;
        let is_its = asked[ASKED_FOR] == true && from_starter(asked, chat);
        is_its.then(|| {
            let answer = message_text(asked);
            format!("What that chat answered to what you had asked it is the message you go on with in this reply:\n\n{answer}\n\nHow it stands now: ")
        })
    }
    /// How a chat stands, for a reply that has nothing to hear of it.
    fn state(&self, chat: &Value, by: &Asker) -> String {
        let already = self.answered_already(field(chat, "id"), by);
        let further = self.is_to_go_on(chat);
        already.unwrap_or_default() + &state_of(self.studio, chat, &by.chat, further)
    }

    /// What a reply is told of a chat it reads. It hears with that all that came of what its agent needs for the
    /// same as it does now.
    pub fn reads(&self, chat: &Value, by: &Asker) -> (String, Heard) {
        let mut its = self.owed(field(chat, "id"), by);
        its.retain(|own| !self.is_to_come(own));
        let mut said: Vec<String> = by_chat(&its).iter().map(|its| self.report(its)).collect();
        // Else, or where it went on since with something else, how it stands.
        if its.is_empty() || (at_work(chat) && its.iter().all(|(_, owed)| !owed.started)) {
            said.push(self.state(chat, by));
        }
        (joined(said), self.tells(&its))
    }
    /// What an agent hears that reads these messages of a chat: what it has yet to hear whose answers are among
    /// them.
    pub fn answered_by(&self, chat: &Value, shown: &[Value], by: &Asker) -> Heard {
        let mut its = self.owed(field(chat, "id"), by);
        its.retain(|own| {
            let parts = exchanges(chat, &own.0.message);
            let answer = parts.as_ref().and_then(|parts| {
                let mut last = parts.last()?.iter().rev();
                last.find(|own| is_reply(own))
            });
            let is_shown =
                |answer: &Value| shown.iter().any(|message| message["id"] == answer["id"]);
            answer.is_some_and(is_shown) && !self.is_to_come(own)
        });
        self.tells(&its)
    }

    // ---- Waits ----------------------------------------------------------------------------------

    /// Whether what a reply waits for of a chat is there, or none where that cannot be told just now.
    fn is_there(&self, chat: &str, by: &Asker) -> Option<bool> {
        if self.is_gone(chat) {
            return Some(true);
        }
        // For what it waits says its own chat.
        if self.purpose(by) == Purpose::Unknown {
            return None;
        }
        if self.asked_for(by).any(|open| open.of == chat) {
            return Some(false);
        }
        let owed = self.owed(chat, by);
        if owed.is_empty() {
            let own = self.light(chat)?;
            return Some(!at_work(&own) && !self.is_to_go_on(&own));
        }
        Some(!owed.iter().any(|own| self.is_to_come(own)))
    }
    /// Whether an agent needs two things for the same.
    pub fn is_for_same(&self, one: &Asker, other: &Asker) -> bool {
        let purpose = self.purpose(one);
        purpose != Purpose::Unknown && purpose == self.purpose(other)
    }

    /// The agent whose reply waits, or none where its chat cannot be read just now.
    fn waiter(&self, call: &Call) -> Option<Asker> {
        let own = self.light(&call.conversation_id)?;
        Some(self.chats.asker(&own, &call.run_id))
    }
    /// The chats that a reply waits for which names none: those that its agent has yet to hear of for what it does
    /// now, and those it started that are at work, but for one that works on something else of its own.
    pub fn all_for(&self, by: &Asker) -> Vec<(String, String)> {
        let started = started_by_chat(self.studio, &by.chat);
        let all = self.all();
        let (its, others): (Vec<_>, Vec<_>) = all
            .iter()
            .filter(|(_, owed)| owed.by.chat == by.chat)
            .partition(|(_, owed)| self.is_for_same(&owed.by, by));
        let is_in = |list: &[&(Request, Owed)], id: &str| {
            list.iter().any(|(request, _)| request.chat == id)
        };
        let started = started.iter().filter(|chat| {
            let id = field(chat, "id");
            is_in(&its, id) || (at_work(chat) && !is_in(&others, id))
        });
        let named = |chat: &Value| (field(chat, "id").into(), field(chat, "title").into());
        let mut waited: Vec<(String, String)> = started.map(|chat| named(chat)).collect();
        let asked = self
            .asked_for(by)
            .map(|open| (open.of.clone(), String::new()));
        let owed = its
            .iter()
            .map(|(request, owed)| (request.chat.clone(), owed.title.clone()));
        for (id, title) in owed.chain(asked) {
            if !waited.iter().any(|(waited, _)| *waited == id) {
                let head = self.head(&id).map(|head| head.title.clone());
                waited.push((id, head.unwrap_or(title)));
            }
        }
        waited
    }
    /// Whether an agent has yet to hear of anything it asked for, whatever that is for.
    pub fn has_others_do_more(&self, chat: &str) -> bool {
        self.all().iter().any(|(_, owed)| owed.by.chat == chat)
            || self.open.iter().any(|open| open.by == chat)
    }

    /// Lets go of a wait whose chats brought what it waits for, or that would never end, with what its reply is
    /// told. None where each goes on.
    fn ends_a_wait(&self) -> Option<Answered> {
        self.forgets_calls_given_up();
        let waits = lock(&self.chats.waits).clone();
        let goes = |call: &str| {
            self.chats.holds(self.app, |held| {
                let at = held.iter().position(|wait| wait.call.id == call);
                at.map(|at| held.remove(at))
            })
        };
        // What each still waits for, by its call, and by the chat whose reply does.
        let mut still: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut awaits: Vec<(&str, &str)> = Vec::new();
        for wait in &waits {
            let Some(by) = self.waiter(&wait.call) else {
                continue;
            };
            let own = wait.call.conversation_id.as_str();
            let chats = wait.chats.iter().map(|(chat, _)| chat.as_str());
            let left: Vec<&str> = chats
                .filter(|chat| self.is_there(chat, &by) != Some(true))
                .collect();
            if left.is_empty() {
                goes(&wait.call.id)?;
                return Some(self.brought(wait, &by));
            }
            awaits.extend(left.iter().map(|chat| (own, *chat)));
            still.insert(&wait.call.id, left);
        }
        self.chats.holds(self.app, |held| {
            for wait in held {
                if let Some(left) = still.get(wait.call.id.as_str()) {
                    wait.left = left.iter().map(|chat| (*chat).to_owned()).collect();
                }
            }
        });
        let stuck = self.stuck(&awaits);
        // The last of them to be asked for closed the circle.
        for wait in waits.iter().rev() {
            let own = wait.call.conversation_id.as_str();
            let closed = |chat: &str| {
                let waits = awaits.contains(&(own, chat));
                waits.then(|| closes(&stuck, chat, own)).flatten()
            };
            let (circle, rest): (Vec<_>, Vec<_>) = wait
                .chats
                .iter()
                .partition(|(chat, _)| closed(chat).is_some());
            let Some((first, _)) = circle.first() else {
                continue;
            };
            // It goes on for the others, of which it named none.
            if !wait.named && !rest.is_empty() {
                let rest = rest.into_iter().cloned().collect();
                self.chats.holds(self.app, |held| {
                    let mut held = held.iter_mut();
                    if let Some(held) = held.find(|held| held.call.id == wait.call.id) {
                        held.chats = rest;
                    }
                });
                return self.ends_a_wait();
            }
            let (chat, how) = closed(first)?;
            goes(&wait.call.id)?;
            return Some(Answered {
                call: wait.call.clone(),
                said: self.never_ends(&chat, how),
                error: true,
                heard: Heard::default(),
                shown: Vec::new(),
            });
        }
        None
    }

    /// Lets go of the waits whose replies wait no more. Only those held before the replies' calls are read:
    /// one asked for since may be missing from what was read.
    fn forgets_calls_given_up(&self) {
        let held = lock(&self.chats.waits);
        let before: HashSet<String> = held.iter().map(|wait| wait.call.id.clone()).collect();
        drop(held);
        if before.is_empty() {
            return;
        }
        if let Some(asked) = crate::workflows::calls::asked(self.app) {
            let lives =
                |wait: &Wait| asked.contains(&wait.call.id) || !before.contains(&wait.call.id);
            self.chats.holds(self.app, |held| held.retain(lives));
        }
    }

    /// What a wait is told once each of its chats brought what it had to: what its agent needs for what it does now,
    /// and else how the chat stands. What it needs for something else it goes on with after this reply.
    fn brought(&self, wait: &Wait, by: &Asker) -> Answered {
        let (mut said, mut heard, mut shown) = (Vec::new(), Vec::new(), Vec::new());
        for (chat, title) in &wait.chats {
            let its = self.owed(chat, by);
            for its in by_chat(&its) {
                said.push(self.report(its.as_slice()));
                let answer = its.iter().filter(|(_, owed)| !owed.started);
                shown.extend(answer.filter_map(|(request, _)| {
                    let chat = self.light(&request.chat)?;
                    let parts = exchanges(&chat, &request.message)?;
                    let words = written(&self.unheard_of(&parts).unwrap_or(parts));
                    (!words.is_empty()).then(|| (request.chat.clone(), words))
                }));
            }
            if its.is_empty() {
                said.push(match self.light(chat) {
                    Some(chat) => self.state(&chat, by),
                    None => deleted(title, chat, false),
                });
            }
            heard.extend(its);
        }
        Answered {
            call: wait.call.clone(),
            said: joined(said),
            error: false,
            heard: self.tells(&heard),
            shown,
        }
    }

    /// The chats that never go on, each with those it waits for, since none of what they wait for does either.
    /// `awaits` are the waits of this computer's replies, each by its chat and one that it waits for.
    fn stuck(&self, awaits: &[(&str, &str)]) -> Stuck {
        let mut stuck = Stuck::new();
        let mut next: Vec<String> = awaits.iter().map(|(own, _)| (*own).to_owned()).collect();
        while let Some(chat) = next.pop() {
            if let Entry::Vacant(chat) = stuck.entry(chat) {
                let waits = self.waits_for(awaits, chat.key());
                next.extend(waits.iter().map(|(other, _)| other.clone()));
                chat.insert(waits);
            }
        }
        leaves_those_that_go_on(&mut stuck);
        stuck
    }
    /// Whom a chat waits for before it goes on, and how: nobody, where it does by itself.
    fn waits_for(&self, awaits: &[(&str, &str)], chat: &str) -> Vec<(String, Closes)> {
        // What one waits for that could not be read just now nobody knows.
        let Some(head) = self.head(chat) else {
            return Vec::new();
        };
        let here = self.is_here(chat);
        if runs(head) {
            let its = awaits.iter().filter(|(own, _)| *own == chat);
            let mut awaited: Vec<String> = its.map(|(_, to)| (*to).to_owned()).collect();
            if awaited.is_empty() && !here {
                awaited = self.awaited_there(chat);
            }
            return awaited.into_iter().map(|to| (to, Closes::Wait)).collect();
        }
        let all = self.all();
        let its = all.iter().filter(|(_, owed)| owed.by.chat == chat);
        let its: Vec<(&Request, Stands)> = its
            .map(|(request, owed)| (request, self.stands(request, owed)))
            .collect();
        let asked: Vec<&Open> = self.open.iter().filter(|open| open.by == chat).collect();
        // It is about to go on with that.
        let came = its.iter().any(|(_, stands)| *stands == Stands::Told);
        if came || asked.iter().any(|open| open.came) {
            return Vec::new();
        }
        let its = its
            .into_iter()
            .filter(|(_, stands)| matches!(stands, Stands::Goes | Stands::Busy));
        let mut waits: Vec<(String, Closes)> = its
            .map(|(request, _)| (request.chat.clone(), Closes::Answer))
            .collect();
        waits.extend(asked.into_iter().map(|open| {
            let how = open.question.map_or(Closes::Answer, Closes::Question);
            (open.of.clone(), how)
        }));
        if !here {
            let its = self.works_there_for(chat);
            waits.extend(its.map(|its| (its, Closes::Answer)));
        }
        waits
    }
    /// The chats whose replies work for the agent of a chat, as they are saved.
    fn works_there_for(&self, chat: &'a str) -> impl Iterator<Item = String> + use<'_, 'a> {
        let its = move |head: &&Arc<Listed>| runs(head) && head.works_for.as_deref() == Some(chat);
        self.heads.iter().filter(its).map(|head| head.id.clone())
    }
    /// The chats that a reply on another computer waits for in chat_wait, as that one says in its chat
    /// (`StartedChats::holds`).
    fn awaited_there(&self, chat: &str) -> Vec<String> {
        let own = self.light(chat).unwrap_or_default();
        let replies = requests::replies(&own).filter(|own| chat::running(own));
        let awaited = replies.flat_map(|reply| list(&reply["awaits"], "chats"));
        awaited
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    }
    fn never_ends(&self, chat: &str, how: Closes) -> String {
        let title = self.head(chat).map(|head| head.title.as_str());
        let title = title.unwrap_or_default();
        match how {
            Closes::Question(number) => format!("\"{title}\" waits for your answer to its message {number}, so this wait would never end. Answer that first, with chat_message and answers: {number}."),
            Closes::Answer => format!("\"{title}\" goes on with your final answer once this reply ends, so this wait would never end. Put what you need of it into that answer."),
            Closes::Wait if self.is_here(chat) => format!("\"{title}\" waits for this chat with chat_wait, so neither reply would end. Write to it with chat_message what it needs of you, or end your reply, which it then reads."),
            Closes::Wait => format!("\"{title}\" waits for this chat with chat_wait, so neither reply would end. End yours: it reads your final answer then, and what it asked you comes to you after that."),
        }
    }

    // ---- What has its agent go on ---------------------------------------------------------------

    /// Lets go of what nobody hears any more, and leaves for its next reply what an agent waits for in vain,
    /// since a user ended it: nobody is woken over that. A chat_wait tells it by itself.
    fn tidy(&self) {
        let waits = lock(&self.chats.waits).clone();
        let is_awaited = |request: &Request, owed: &Owed| {
            let mut its = waits
                .iter()
                .filter(|wait| wait.call.conversation_id == owed.by.chat);
            its.any(|wait| wait.chats.iter().any(|(chat, _)| *chat == request.chat))
        };
        for own in self.all().iter() {
            let (request, owed) = own;
            // The computer that runs that chat follows what is for it: also what is still to come, where that chat
            // moved there from here.
            let elsewhere = self.runs_here(&owed.by.chat) == Some(false);
            let is_others = elsewhere && (!owed.here || self.is_to_come(own));
            let needs = self.hearer(&owed.by.chat).max(self.needed(&owed.by));
            if is_others || needs == Hearer::Gone {
                self.chats.takes([request.clone()], Vec::new());
            } else if self.stands(request, owed) == Stands::Over && !is_awaited(request, owed) {
                let said = self.report(std::slice::from_ref(own));
                self.chats.takes([request.clone()], Vec::new());
                if let Some(broker) = rest::broker(self.app) {
                    let of = (request.chat.as_str(), owed.title.as_str());
                    let by = (owed.by.chat.as_str(), owed.by.needed_for());
                    broker.nothing_comes(by, of, said, false);
                }
            }
        }
        self.looks_again();
    }

    /// Whether something came for the agent of a chat that it goes on with, and whoever that is for can take it.
    fn is_due(&self, (request, owed): &(Request, Owed)) -> bool {
        self.needed(&owed.by) == Hearer::There
            && self.has_what_it_was_for(&owed.by)
            && self.stands(request, owed) == Stands::Told
    }

    /// The chats that have not finished though their own reply ended, since their agents wait for others, and
    /// those of them for which something came.
    fn waiting(&self) -> (BTreeSet<String>, BTreeSet<String>) {
        let mut goes_on: HashMap<String, bool> = HashMap::new();
        let mut goes_on = |id: &str| {
            *goes_on.entry(id.to_owned()).or_insert_with(|| {
                let own = self.light(id);
                own.is_some_and(|own| held(self.app, self.studio, &own).is_none())
            })
        };
        let (mut waiting, mut due) = (BTreeSet::new(), BTreeSet::new());
        for (request, owed) in self.all().iter() {
            let stands = self.stands(request, owed);
            let comes = matches!(stands, Stands::Goes | Stands::Told);
            if comes && self.needed(&owed.by) == Hearer::There && goes_on(&owed.by.chat) {
                if stands == Stands::Told {
                    due.insert(owed.by.chat.clone());
                }
                waiting.insert(owed.by.chat.clone());
            }
        }
        // Those that asked one which replies go on with its answer as well.
        for open in &self.open {
            let by = Asker::named(&open.by, &open.needed_for);
            if self.needed(&by) == Hearer::There && goes_on(&open.by) {
                waiting.insert(open.by.clone());
            }
        }
        (waiting, due)
    }
}

/// Chats, each with those it waits for (`Look::waits_for`).
type Stuck = HashMap<String, Vec<(String, Closes)>>;

/// Takes out of these the chats that go on, until none of the rest does: a reply in chat_wait goes on once all
/// it waits for came, and a chat at rest with whatever comes first.
fn leaves_those_that_go_on(stuck: &mut Stuck) {
    loop {
        let goes_on = |waits: &Vec<(String, Closes)>| {
            let mut left = waits.iter().filter(|(other, _)| stuck.contains_key(other));
            match waits.first() {
                Some((_, Closes::Wait)) => left.next().is_none(),
                _ => left.count() < waits.len() || waits.is_empty(),
            }
        };
        let on = stuck.iter().filter(|(_, waits)| goes_on(waits));
        let on: Vec<String> = on.map(|(chat, _)| chat.clone()).collect();
        if on.is_empty() {
            return;
        }
        stuck.retain(|chat, _| !on.contains(chat));
    }
}

/// The chat among these that waits for the chat `to` itself, and how, where the chat `from` goes on only once
/// that did.
fn closes(stuck: &Stuck, from: &str, to: &str) -> Option<(String, Closes)> {
    let mut seen = HashSet::from([from]);
    let mut next = vec![from];
    while let Some(chat) = next.pop() {
        for (other, how) in stuck.get(chat).into_iter().flatten() {
            if other == to {
                return Some((chat.to_owned(), *how));
            }
            if seen.insert(other) {
                next.push(other);
            }
        }
    }
    None
}

fn joined(reports: Vec<String>) -> String {
    reports.join("\n\n---\n\n")
}

/// What an agent is told of at once: all that it asked of one chat it started, and each else by itself.
fn by_chat(its: &[(Request, Owed)]) -> Vec<Vec<(Request, Owed)>> {
    let mut all: Vec<Vec<(Request, Owed)>> = Vec::new();
    for own in its {
        let same = |group: &&mut Vec<(Request, Owed)>| {
            let (request, owed) = &group[0];
            own.1.started && owed.started && request.chat == own.0.chat
        };
        match all.iter_mut().find(same) {
            Some(group) => group.push(own.clone()),
            None => all.push(vec![own.clone()]),
        }
    }
    all
}

/// What an agent reads of a chat that was deleted, which it had started or asked for something.
fn deleted(title: &str, chat: &str, started: bool) -> String {
    let whose = match started {
        true => ", which you started,",
        false => "",
    };
    format!("The chat \"{title}\" (id {chat}){whose} was deleted, so nothing more comes of it.")
}

/// Who a message that wakes a chat is from: the chats that ended, and how each did (`endedSenders`).
fn ended_senders(look: &Look, ended: &[Vec<(Request, Owed)>]) -> Value {
    let ended = ended.iter().map(|its| {
        let (request, owed) = its.last().expect("a chat brought something");
        let chat = look.light(&request.chat).unwrap_or_default();
        let parts = exchanges(&chat, &request.message).unwrap_or_default();
        let result = match standing(parts.last().copied().unwrap_or_default()) {
            kind @ ("error" | "limited" | "cancelled") => kind,
            _ => "complete",
        };
        let name = text(&chat, "title").unwrap_or(&owed.title);
        json!({"chatId": request.chat, "name": name, "result": result})
    });
    ended.collect()
}

/// One look at the chats that work for others' agents: what each of those has yet to hear, the waits that
/// may be answered, and the chats that go on with what came. Tells the heartbeat which have not finished
/// though their own reply ended.
pub fn look(app: &App) {
    let Some(chats) = app.try_state::<StartedChats>() else {
        return;
    };
    let studio = supervisor::host(app);
    {
        let _one = lock(&chats.one);
        Look::now(app, &studio, &chats).follow();
    }
    rest::unread(app, &studio);
    settle_waits(app);
    let (waiting, due) = {
        let _one = lock(&chats.one);
        let look = Look::now(app, &studio, &chats);
        look.tidy();
        look.waiting()
    };
    crate::devices::awaiting(app, waiting.into_iter().collect());
    for hearer in due {
        wake(app, &chats, &studio, &hearer);
    }
}

/// Has a chat whose own reply ended go on with what came for its agent, as its next message. What the user
/// queued goes first, and what it needs for one request goes apart from what it needs for another, or for its
/// own user. Whether it goes on is asked of the chat as it was read, which it still is as it does. Nobody else
/// looks at what is to be heard until this noted what it told, and what comes of that.
pub(super) fn wake(app: &App, chats: &StartedChats, studio: &Studio, hearer: &str) {
    if chats.is_woken_again_later(hearer) {
        return;
    }
    let _one = lock(&chats.one);
    let look = Look::now(app, studio, chats);
    let Some(own) = look.light(hearer) else {
        return;
    };
    if studio.queued(hearer) {
        return;
    }
    let mut due = chats.all();
    due.retain(|it| it.1.by.chat == hearer && look.is_due(it));
    let Some(purpose) = due.first().map(|(_, owed)| look.purpose(&owed.by)) else {
        return;
    };
    due.retain(|(_, owed)| look.purpose(&owed.by) == purpose);
    if !goes_on_now(app, studio, &own) {
        return;
    }
    let told = by_chat(&due);
    let said = joined(told.iter().map(|its| look.report(its)).collect());
    let mut marks = json!({ "senders": ended_senders(&look, &told) });
    let by: Vec<&Asker> = due.iter().map(|(_, owed)| &owed.by).collect();
    let goes_on = look.goes_on(&by, &mut marks);
    let sent = studio.send_marked(hearer, &said, marks, None, rest::as_read(&own));
    let Ok((_, run)) = sent else {
        // It changed since: it is woken again later.
        return chats.wakes_again_later(hearer);
    };
    look.tells(&due);
    for (request, _) in due.iter().filter(|(_, owed)| !owed.started) {
        rest::carried(app, &request.chat, hearer);
    }
    if let Some((request, by, started)) = goes_on {
        chats.owe(studio, request, by, started, run);
    }
}

impl StartedChats {
    pub(super) fn is_woken_again_later(&self, hearer: &str) -> bool {
        let mut again = lock(&self.again);
        again.retain(|_, at| *at > Instant::now());
        again.contains_key(hearer)
    }
    pub(super) fn wakes_again_later(&self, hearer: &str) {
        lock(&self.again).insert(hearer.to_owned(), Instant::now() + WAKE_AGAIN);
    }
}

/// Answers the waits none of whose chats has anything more to bring, with what each brought, and those that
/// would never end.
pub(super) fn settle_waits(app: &App) {
    let Some(chats) = app.try_state::<StartedChats>() else {
        return;
    };
    let studio = supervisor::host(app);
    let next = || {
        let _one = lock(&chats.one);
        let waits = !lock(&chats.waits).is_empty();
        let look = waits.then(|| Look::followed(app, &studio, &chats))?;
        look.ends_a_wait()
    };
    while let Some(answered) = next() {
        if !tell(app, &answered.call, answered.said, answered.error) {
            chats.gives_back(answered.heard);
            continue;
        }
        for (chat, words) in &answered.shown {
            rest::answered(app, chat, &answered.call.conversation_id, words);
        }
    }
}

/// The chats whose agents need an answer of others, which they did not start, and have yet to hear it, each
/// with those, for the window: they have not finished. The others were asked at rest, or as they replied.
pub fn asked(app: &App) -> BTreeMap<String, BTreeSet<String>> {
    let mut asked: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut waits = |by: String, chat: String| {
        asked.entry(by).or_default().insert(chat);
    };
    if let Some(chats) = app.try_state::<StartedChats>() {
        let all = chats.all().into_iter();
        for (request, owed) in all.filter(|(_, owed)| !owed.started) {
            waits(owed.by.chat, request.chat);
        }
    }
    for open in rest::broker(app).iter().flat_map(|broker| broker.open()) {
        waits(open.by, open.of);
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(message: &str) -> Request {
        Request {
            chat: "b".into(),
            message: message.into(),
        }
    }
    fn owed(run: &str, started: bool) -> Owed {
        Owed {
            by: Asker::named("a", "u"),
            started,
            title: "B".into(),
            run: run.into(),
            here: true,
        }
    }

    #[test]
    fn a_reply_that_an_agent_was_told_of_is_news_no_more() {
        let chats = StartedChats::default();
        let unheard =
            || -> Vec<String> { chats.all().into_iter().map(|(_, owed)| owed.run).collect() };
        let told = |run: &str| chats.takes([asked("1")], vec![run.into()]);
        chats.note(asked("1"), owed("r", false));
        assert_eq!(unheard(), ["r"]);
        told("r");
        // The same reply, seen once more, is not another one.
        chats.note(asked("1"), owed("r", false));
        assert!(unheard().is_empty());
        chats.note(asked("1"), owed("s", false));
        assert_eq!(unheard(), ["s"]);
        // Where nobody heard it, it is as it was, but for what came since.
        let heard = told("s");
        assert!(unheard().is_empty());
        chats.gives_back(heard);
        assert_eq!(unheard(), ["s"]);
        assert!(!lock(&chats.told).contains("s"));
        let heard = told("s");
        chats.note(asked("1"), owed("t", false));
        chats.gives_back(heard);
        assert_eq!(unheard(), ["t"]);
        // One that somebody lets go of without a word may be told of all the same.
        chats.takes([asked("1")], Vec::new());
        chats.note(asked("1"), owed("t", false));
        assert_eq!(unheard(), ["t"]);
    }

    #[tokio::test]
    async fn nothing_is_noted_that_nobody_needs_any_more() {
        use crate::sends::tests::{answered, chat, said, Theater, CHAT, OTHER};
        let theater = Theater::open();
        let own = said("Fix it");
        for (needed_for, is_noted) in [("gone", false), (text(&own, "id").unwrap(), true)] {
            let mut asked = said("Did it fail there too?");
            asked[ANSWER_TO] = CHAT.into();
            asked[super::super::NEEDED_FOR] = needed_for.into();
            let mut running = answered("");
            running["status"] = "running".into();
            let chats = [
                chat(CHAT, &[own.clone(), answered("I ask.")]),
                chat(OTHER, &[asked, running]),
            ];
            theater.save(&chats, |_| {});
            let app = theater.app.clone();
            let noted = crate::panics::spawn_blocking_tokio(move || {
                let (studio, chats) = (supervisor::host(&app), app.state::<StartedChats>());
                Look::now(&app, &studio, &chats).follow();
                !chats.all().is_empty()
            });
            assert_eq!(noted.await.unwrap(), is_noted, "{needed_for}");
        }
    }

    #[test]
    fn only_what_nothing_can_end_waits_for_ever() {
        let of = |waits: &[(&str, &[&str], Closes)]| {
            let waits = waits.iter().map(|(chat, others, how)| {
                let others = others.iter().map(|other| ((*other).to_owned(), *how));
                ((*chat).to_owned(), others.collect())
            });
            let mut stuck: Stuck = waits.collect();
            leaves_those_that_go_on(&mut stuck);
            stuck
        };
        let left = |stuck: &Stuck| {
            let mut left: Vec<String> = stuck.keys().cloned().collect();
            left.sort();
            left.concat()
        };
        let (wait, answer) = (Closes::Wait, Closes::Answer);
        // Each waits for the other.
        let both = of(&[("a", &["b"], wait), ("b", &["a"], wait)]);
        assert_eq!(left(&both), "ab");
        assert_eq!(closes(&both, "b", "a"), Some(("b".into(), wait)));
        // One at rest goes on with the first answer, and a chat_wait only with the last.
        let rests = [
            ("a", &["b"][..], wait),
            ("b", &["a", "c"], answer),
            ("c", &[], answer),
        ];
        assert_eq!(left(&of(&rests)), "");
        let waits = [
            ("a", &["b"][..], wait),
            ("b", &["a", "c"], wait),
            ("c", &[], answer),
        ];
        assert_eq!(left(&of(&waits)), "ab");
        // One that waits for such a circle is not in it.
        let beside = of(&[
            ("a", &["b"], wait),
            ("b", &["c"], answer),
            ("c", &["b"], answer),
        ]);
        assert_eq!(left(&beside), "abc");
        assert_eq!(closes(&beside, "b", "a"), None);
        assert_eq!(closes(&beside, "b", "c"), Some(("b".into(), answer)));
    }

    #[test]
    fn what_came_of_one_started_chat_is_told_at_once() {
        let its = [
            (asked("1"), owed("r", true)),
            (asked("2"), owed("s", true)),
            (asked("3"), owed("t", false)),
            (asked("4"), owed("u", false)),
        ];
        let sizes: Vec<usize> = by_chat(&its).iter().map(Vec::len).collect();
        assert_eq!(sizes, [2, 1, 1]);
    }
}
