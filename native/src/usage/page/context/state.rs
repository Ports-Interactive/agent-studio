//! What the window knows of the files that tell each computer's agents something, and what its reader
//! opened, sorted and wrote there. One for the window: the page and what stands at its side both read it.
use super::{
    data::{Agent, Asked, Begun, Done, Look, Opened, Proposal},
    table::Order,
    tidy,
};
use crate::{
    client::Host,
    format::Millis,
    kit,
    model::{HasModel, Location, settings::ComputerView},
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, SharedString, Task,
    base::input::{InputState, TextareaState},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

/// How long a look stands before the page asks for another, and while the chats are still counted.
const AGAIN: Millis = 45_000;
const SOON: Millis = 1_200;
/// The same while what became of a change is yet to be told, for which the page waits.
const SETTLES: Millis = 5_000;
/// How often what an agent proposes is read while its chat works, and where that failed.
const PROPOSES: Millis = 3_000;
const FAILED: Millis = 10_000;
/// How long a proposal may be of a chat this window does not know yet, in seconds.
const NEW: i64 = 10 * 60;
/// How often a computer that does not answer is told which chat a proposal is of, and how long after one
/// another.
const TOLD: usize = 5;
const TELLS: Duration = Duration::from_secs(3);

/// Which picture of all of it shows.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum View {
    /// What a chat of each project starts with.
    #[default]
    Starts,
    Table,
    Map,
    /// The memories by which of them lead to which.
    Web,
}

/// What the areas of the map are.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Measure {
    #[default]
    Size,
    Use,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Column {
    Name,
    Project,
    #[default]
    Size,
    Loads,
    Used,
    Last,
    Writer,
}

/// What stands at the side of the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Beside {
    /// The file of this path.
    File(SharedString),
    /// Several that a part of the map stands for.
    Some {
        name: SharedString,
        paths: Rc<Vec<SharedString>>,
    },
}

/// How much a computer had told of its files by a moment: by its looks, and as news of them, which are other files than
/// before, or what was done to them here. What was asked before may be another since.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Told {
    looks: u64,
    news: u64,
}

/// What is known of a computer's files.
#[derive(Default)]
pub struct Known {
    pub look: Option<Rc<Look>>,
    /// How many things there are to tidy up in it.
    pub tidies: usize,
    pub error: Option<SharedString>,
    asked: Option<Millis>,
    asks: bool,
    /// Which question is the last: an answer may come after that of a later one.
    turn: u64,
    told: Told,
}

/// A text its reader is changing. What they wrote stays until it is saved or let go of.
pub struct Edit {
    pub area: Entity<TextareaState>,
    /// What stood there as it began.
    began: SharedString,
    /// The version it began from.
    was: SharedString,
    /// Its lines end as Windows ends them.
    crlf: bool,
    pub saving: bool,
    pub trouble: Option<SharedString>,
    /// Why it was not saved, until what its file says by now is known: the next press goes over that and nothing else.
    refused: Option<String>,
}

impl Edit {
    /// Whether its reader made another text of it than its file has.
    fn is_written(&self, cx: &App) -> bool {
        self.area.read(cx).value() != self.began
    }
}

/// What of an opened file may be another by now, though it is yet to be read again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stale {
    All,
    /// It says what was saved here, and what is told of that is of the text before.
    Around,
}

/// Something of a computer, by its environment and its path or its id.
pub type Key = (SharedString, SharedString);

pub struct Files {
    /// The environment that shows, this computer's own until another is chosen.
    chosen: Option<SharedString>,
    known: HashMap<SharedString, Known>,
    pub view: View,
    pub agent: Agent,
    /// The project whose files show under what a chat starts with: none for the first of them, and an
    /// empty path for chats without a folder.
    pub project: Option<SharedString>,
    pub kind: Option<&'static str>,
    pub find: Option<Entity<InputState>>,
    /// The table as it was put in order last.
    pub table: RefCell<Option<Order>>,
    pub sort: (Column, bool),
    /// How the files under a start are sorted.
    pub order: Column,
    /// How many of a list show, where its reader asked for more.
    pub shown: HashMap<SharedString, usize>,
    pub open: HashSet<SharedString>,
    pub measure: Measure,
    /// What of the map its reader went into.
    pub into: Option<SharedString>,
    pub tidies: bool,
    pub beside: Option<Beside>,
    /// What was open before, for the way back.
    trail: Vec<Beside>,
    opened: HashMap<Key, Result<Rc<Opened>, SharedString>>,
    stale: HashMap<Key, Stale>,
    asked: HashMap<Key, Question>,
    /// How many questions there were about any of them: each has a number of its own.
    questions: u64,
    pub edits: HashMap<Key, Edit>,
    /// The proposal that shows, and what is known of each.
    pub proposal: Option<SharedString>,
    proposals: HashMap<Key, Result<Rc<Proposal>, SharedString>>,
    /// The chats begun here for proposals, which their computer tells of a moment later.
    begun: HashMap<Key, Began>,
    /// The proposals an agent may be at work on whose chat nobody here knows: another computer has them begun a
    /// moment ago, and which chat each is of comes after.
    fresh: HashSet<Key>,
    /// What an agent is to look into on each computer.
    asks: HashMap<SharedString, Ask>,
    /// How many changes of each computer are under way, and what is asked for again after one: until that
    /// is there the page tells what was, of which nothing more is to be changed.
    changing: HashMap<SharedString, usize>,
    settles: HashSet<Key>,
    /// The page shows from its top as it is drawn next.
    pub goes_up: bool,
}

/// A chat begun here for a proposal.
struct Began {
    chat: SharedString,
    /// It is kept by now.
    kept: bool,
    /// Its computer has told of the proposal, or was asked for all of them after it knew of this one's chat, which was
    /// with the question of this number: once it does not tell of it, that was put away elsewhere.
    told: bool,
    since: Option<u64>,
}

/// What an agent was sent to look into and with what account, by which what was chosen or written for the next
/// one is told.
struct Sent {
    project: Option<SharedString>,
    files: Option<(SharedString, Rc<Vec<SharedString>>)>,
    words: SharedString,
    accounts: usize,
}

/// What an agent is to look into, as it is put together.
#[derive(Clone, Default)]
pub struct Ask {
    pub open: bool,
    /// The folder of a project, none for all of them.
    pub project: Option<SharedString>,
    /// These files alone, and what they are called together.
    pub files: Option<(SharedString, Rc<Vec<SharedString>>)>,
    pub words: Option<Entity<TextareaState>>,
    pub settings: Option<crate::model::ChatSettings>,
    /// How often its reader chose an account, the same one again too.
    pub accounts: usize,
    pub starts: bool,
}

/// When something was asked for last, and by which question: an answer may come after that of a later one.
#[derive(Clone, Default)]
struct Question {
    at: Millis,
    turn: u64,
    /// Its answer is on the way.
    waits: bool,
    /// The last one said nothing but why it could not.
    failed: bool,
    /// What was told by the time it was asked, and by that of the question whose answer stands.
    since: Told,
    stands: Option<Told>,
    /// How the chat of a proposal was by then, and as its last answer was asked for: one that worked, or was
    /// written in since, may have made it another.
    chat: ChatState,
    read: Option<ChatState>,
}

/// Whether a chat works, and when it was written in last. None for one that is not there.
type ChatState = Option<(bool, SharedString)>;

struct Shared(Entity<Files>);

impl Global for Shared {}

/// The window's one.
pub fn files(cx: &mut App) -> Entity<Files> {
    if let Some(own) = cx.try_global::<Shared>() {
        return own.0.clone();
    }
    let own = cx.new(|_| Files::new());
    cx.set_global(Shared(own.clone()));
    own
}

/// Begins again over the app a test stages.
#[cfg(test)]
pub fn forget(cx: &mut App) {
    if cx.has_global::<Shared>() {
        cx.remove_global::<Shared>();
    }
}

/// The environments whose files show, by the computers the pickers name: this one first, with its
/// distributions.
pub fn computers(cx: &App) -> Vec<(SharedString, SharedString)> {
    let workspace = cx.model().workspace.read(cx);
    let here = workspace.installation().map(|own| own.id.clone());
    let mut views = workspace.settings().fleet.computer_views();
    let host = views.iter().find_map(|view| {
        let own = view
            .environments
            .iter()
            .any(|place| Some(&place.id) == here.as_ref());
        own.then(|| view.computer_id.clone())
    });
    views.sort_by_key(|view: &ComputerView| (Some(&view.computer_id) != host.as_ref(), view.wsl));
    let first = |view: &ComputerView| {
        let twins = views.iter().filter(|own| own.name == view.name).count();
        // Two distributions of one name are told apart by the computers they run on.
        let name = match twins > 1 && !view.host_name.is_empty() {
            true => format!("{}, {}", view.name, view.host_name).into(),
            false => view.name.clone(),
        };
        Some((view.environments.first()?.id.clone(), name))
    };
    views.iter().filter_map(first).collect()
}

fn place(environment: &str, cx: &App) -> Option<Location> {
    let workspace = cx.model().workspace.read(cx);
    let own = workspace.settings().fleet.environment(environment)?;
    Some(Location {
        computer_id: own.computer_id.clone(),
        environment_id: own.id.clone(),
        execution_environment_id: None,
        path: SharedString::default(),
    })
}

/// Where a chat of the environment works in `folder`.
pub fn location(environment: &str, folder: &str, cx: &App) -> Option<Location> {
    let own = place(environment, cx)?;
    Some(Location {
        path: folder.to_owned().into(),
        ..own
    })
}

/// Asks the computer that has the environment.
pub fn call<T: DeserializeOwned + Send + 'static>(
    environment: &SharedString,
    request: Value,
    cx: &App,
) -> futures::future::BoxFuture<'static, Result<T, String>> {
    let model = cx.model();
    let host: Host = model.workspace.read(cx).host_of_environment(environment);
    let args = json!({ "environmentId": environment, "request": request });
    model.client.at::<T>(&host, "manage_context_files", args)
}

impl Files {
    fn new() -> Self {
        Self {
            chosen: None,
            known: HashMap::new(),
            view: View::default(),
            agent: Agent::default(),
            project: None,
            kind: None,
            find: None,
            table: RefCell::default(),
            sort: (Column::default(), true),
            order: Column::Size,
            shown: HashMap::new(),
            open: HashSet::new(),
            measure: Measure::default(),
            into: None,
            tidies: false,
            beside: None,
            trail: Vec::new(),
            opened: HashMap::new(),
            stale: HashMap::new(),
            asked: HashMap::new(),
            questions: 0,
            edits: HashMap::new(),
            proposal: None,
            proposals: HashMap::new(),
            begun: HashMap::new(),
            fresh: HashSet::new(),
            asks: HashMap::new(),
            changing: HashMap::new(),
            settles: HashSet::new(),
            goes_up: false,
        }
    }

    /// Whether a change of the computer that shows is under way, or the page has yet to tell what became of
    /// the last one.
    pub fn is_busy(&self, cx: &App) -> bool {
        self.at(cx).is_some_and(|at| {
            let changes = self.changing.get(&at).is_some_and(|count| *count > 0);
            changes || self.settles.iter().any(|(own, _)| *own == at)
        })
    }

    fn is_changing(&mut self, environment: &SharedString, cx: &mut Context<Self>) {
        *self.changing.entry(environment.clone()).or_default() += 1;
        cx.notify();
    }

    fn has_changed(&mut self, environment: &SharedString) {
        if let Some(count) = self.changing.get_mut(environment) {
            *count = count.saturating_sub(1);
        }
    }

    /// Notes a question about `key`, by whose number its answer is told from those of others.
    fn asks_about(&mut self, key: &Key, now: Millis) -> u64 {
        // Of all there were: one that was let go of and is asked about again waits for this answer alone.
        self.questions += 1;
        let told = self.told(&key.0);
        let own = self.asked.entry(key.clone()).or_default();
        (own.at, own.turn, own.waits, own.since) = (now, self.questions, true, told);
        own.turn
    }

    fn told(&self, environment: &str) -> Told {
        let known = self.known.get(environment);
        known.map(|known| known.told).unwrap_or_default()
    }

    /// Whether a look has another version of a file than `own`, that came `since` this was asked for.
    fn is_another(&self, key: &Key, own: &Opened, since: Told) -> bool {
        let look = self.known.get(&key.0).and_then(|own| own.look.as_ref());
        let told = look.and_then(|look| look.item(&key.1));
        let differs = |version: &SharedString| told.is_some_and(|told| told.version != *version);
        since.looks < self.told(&key.0).looks && own.version.as_ref().is_some_and(differs)
    }

    /// Whether what stands of a file or of a proposal is known to be another by now, and is yet to be read again.
    pub fn is_old(&self, key: &Key) -> bool {
        if self.stale.get(key) == Some(&Stale::All) {
            return true;
        }
        let Some(since) = self.asked.get(key).and_then(|own| own.stands) else {
            return false;
        };
        match (self.opened.get(key), self.proposals.get(key)) {
            (Some(Ok(own)), _) => self.is_another(key, own, since),
            (_, Some(Ok(_))) => since.news < self.told(&key.0).news,
            _ => false,
        }
    }

    /// Whether nothing of the file or the proposal `id` is to be pressed now: a change is under way, or what stands of
    /// it is another by now.
    pub fn rests(&self, id: &SharedString, cx: &App) -> bool {
        let is_old = |at| self.is_old(&(at, id.clone()));
        self.is_busy(cx) || self.at(cx).is_some_and(is_old)
    }

    /// Whether this is the answer of the last question about `key`, which waits for none after.
    fn is_last(&mut self, key: &Key, turn: u64) -> bool {
        let own = self.asked.get_mut(key).filter(|own| own.turn == turn);
        own.map(|own| own.waits = false).is_some()
    }

    /// Lets go of the texts that are no longer open, with an editor nobody wrote in, and of what was asked about them.
    fn lets_go(&mut self, cx: &App) {
        let of = |own: &Beside| match own {
            Beside::File(path) => Some(path.clone()),
            Beside::Some { .. } => None,
        };
        let open: HashSet<SharedString> = self
            .trail
            .iter()
            .chain(&self.beside)
            .filter_map(of)
            .collect();
        self.edits
            .retain(|key, edit| open.contains(&key.1) || edit.saving || edit.is_written(cx));
        let edits = &self.edits;
        self.opened
            .retain(|key, _| open.contains(&key.1) || edits.contains_key(key));
        let (opened, proposals) = (&self.opened, &self.proposals);
        self.stale.retain(|key, _| opened.contains_key(key));
        // One whose answer is on the way is told from later ones by its number.
        self.asked.retain(|key, own| {
            own.waits || opened.contains_key(key) || proposals.contains_key(key)
        });
    }

    /// The files of a computer whose texts its reader changed and did not save, but for the one that stands at the
    /// side: nothing else leads to one that is there no more.
    pub fn drafts(&self, environment: &str, cx: &App) -> Vec<SharedString> {
        let own = self
            .edits
            .iter()
            .filter(|(key, edit)| key.0 == environment && edit.is_written(cx));
        let shows =
            |path: &SharedString| matches!(&self.beside, Some(Beside::File(own)) if own == path);
        let paths = own
            .map(|(key, _)| key.1.clone())
            .filter(|path| !shows(path));
        let mut paths: Vec<SharedString> = paths.collect();
        paths.sort();
        paths
    }

    /// How many texts it holds.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.opened.len()
    }

    /// What an agent is to look into on a computer, as far as that is put together.
    pub fn ask(&self, environment: &str) -> Ask {
        self.asks.get(environment).cloned().unwrap_or_default()
    }

    pub fn ask_mut(&mut self, environment: &SharedString) -> &mut Ask {
        self.asks.entry(environment.clone()).or_default()
    }

    /// The environment that shows, unless its computer is gone.
    pub fn at(&self, cx: &App) -> Option<SharedString> {
        let all = computers(cx);
        let chosen = self.chosen.as_ref();
        let own = chosen
            .filter(|own| all.iter().any(|(id, _)| id == *own))
            .cloned();
        own.or_else(|| Some(all.first()?.0.clone()))
    }

    pub fn known(&self, environment: &str) -> Option<&Known> {
        self.known.get(environment)
    }

    pub fn look(&self, cx: &App) -> Option<Rc<Look>> {
        self.known.get(&self.at(cx)?)?.look.clone()
    }

    pub fn show(&mut self, environment: SharedString, cx: &mut Context<Self>) {
        // The one that shows stays as it is, with what is open.
        if self.at(cx).as_ref() == Some(&environment) {
            return;
        }
        self.chosen = Some(environment);
        self.shown.clear();
        (self.into, self.beside, self.proposal, self.project) = (None, None, None, None);
        self.kind = None;
        self.trail.clear();
        self.lets_go(cx);
        self.tidies = false;
        cx.notify();
        self.turns(cx);
    }

    // ── What is asked of a computer ─────────────────────────────────────

    /// Asks what is due: all of it again after a while, or soon while the chats are still counted, and
    /// what an agent proposes while that shows.
    pub fn turns(&mut self, cx: &mut Context<Self>) {
        let Some(environment) = self.at(cx) else {
            return;
        };
        let now = cx.now();
        let whole = (environment.clone(), SharedString::default());
        let known = self.known.entry(environment.clone()).or_default();
        let reads = known
            .look
            .as_ref()
            .is_some_and(|look| look.reading.is_some());
        let every = match reads {
            true => SOON,
            false if self.settles.contains(&whole) => SETTLES,
            false => AGAIN,
        };
        if known.asked.is_none_or(|asked| now - asked >= every) {
            self.asks(&environment, false, cx);
        }
        self.follows_file(&environment, cx);
        if self.tidies {
            self.is_older(&environment, cx);
            self.follows(&environment, cx);
        }
    }

    /// Reads what was proposed for the first time, before anybody opens the list of what there is to tidy up: that says
    /// it from its first frame.
    fn reads_ahead(&mut self, environment: &SharedString, cx: &mut Context<Self>) {
        let look = self
            .known
            .get(environment)
            .and_then(|known| known.look.clone());
        for told in look.iter().flat_map(|look| &look.proposals) {
            let key = (environment.clone(), told.id.clone());
            if !self.asked.contains_key(&key) {
                self.reads(environment, &told.id, false, cx);
            }
        }
    }

    /// Reads what agents propose: again and again while one works, once more after it ended, and again
    /// where its chat went on since.
    fn follows(&mut self, environment: &SharedString, cx: &mut Context<Self>) {
        let look = self
            .known
            .get(environment)
            .and_then(|known| known.look.clone());
        let told = look.iter().flat_map(|look| &look.proposals);
        // One begun here is followed before its computer tells of it.
        let begun = self.begun.keys().filter(|key| key.0 == *environment);
        let all = told.map(|own| &own.id).chain(begun.map(|key| &key.1));
        let all = all.filter(|id| self.proposal.as_ref().is_none_or(|own| own == *id));
        let due = all.filter(|id| {
            let key = (environment.clone(), (*id).clone());
            // What its chat did to the files themselves is known a moment after it ended.
            let counts = self
                .proposals
                .get(&key)
                .and_then(|own| own.as_ref().ok()?.counted);
            let now = self.told(environment);
            let is_due = |last: &Question| {
                // What becomes of its files between two looks and is so no more by the second is news to none.
                let is_old = last.since.news < now.news || last.since.looks < now.looks;
                is_old || last.failed || counts == Some(false) || !self.is_settled(&key, cx)
            };
            let last = self.asked.get(&key);
            last.is_none_or(|last| !last.waits && is_due(last))
        });
        let due: HashSet<SharedString> = due.cloned().collect();
        for id in due {
            self.reads(environment, &id, false, cx);
        }
    }

    /// Whether what is known of a proposal is what its chat came to: not while that works, nor before it was
    /// read once more after that ended.
    pub fn is_settled(&self, key: &Key, cx: &App) -> bool {
        let read = self.asked.get(key).and_then(|last| last.read.as_ref());
        !self.is_working(key, cx) && read.is_none_or(|read| *read == self.chat_state(key, cx))
    }

    /// Whether an agent is at work on a proposal.
    pub fn is_working(&self, key: &Key, cx: &App) -> bool {
        let begins = self.begun.get(key).is_some_and(|own| !own.kept);
        // Its own computer knows it before anybody else hears of that chat.
        let read = self.proposals.get(key).and_then(|own| own.as_ref().ok());
        begins
            || read.is_some_and(|own| own.works)
            || match self.chat_state(key, cx) {
                Some((works, _)) => works,
                None => self.fresh.contains(key),
            }
    }

    /// Notes which proposals of a computer are as fresh as that by now, which nothing but the time may change.
    fn is_older(&mut self, environment: &SharedString, cx: &mut Context<Self>) {
        let look = self
            .known
            .get(environment)
            .and_then(|known| known.look.clone());
        let told = look.iter().flat_map(|look| &look.proposals);
        let fresh = told.filter(|own| self.is_new(environment, own, cx));
        let fresh = fresh.map(|own| (environment.clone(), own.id.clone()));
        let fresh: HashSet<Key> = fresh.collect();
        let before = self.fresh.iter().filter(|key| key.0 == *environment);
        if before.count() != fresh.len() || !fresh.iter().all(|key| self.fresh.contains(key)) {
            self.fresh.retain(|key| key.0 != *environment);
            self.fresh.extend(fresh);
            cx.notify();
        }
    }

    /// Whether an agent may be at work on a proposal whose chat nobody here knows: another computer has it
    /// begun a moment ago, and which chat that is comes after, or that chat itself does.
    fn is_new(&self, environment: &SharedString, told: &Begun, cx: &App) -> bool {
        let read = self.proposals.get(&(environment.clone(), told.id.clone()));
        let read = read.and_then(|own| own.as_ref().ok());
        let is_named = told.chat.is_some() || read.is_some_and(|own| own.chat.is_some());
        let young = cx.now() / 1000 - told.at < NEW;
        young && (is_named || !read.is_some_and(|own| own.ready))
    }

    /// The chat of a proposal's agent, as its computer says or as it was begun here.
    pub fn chat_of(&self, key: &Key, cx: &App) -> Option<tidy::Chat> {
        let look = self.known.get(&key.0).and_then(|known| known.look.as_ref());
        let told = look.and_then(|look| look.proposals.iter().find(|own| own.id == key.1));
        let told = told.and_then(|own| own.chat.as_ref());
        // The proposal itself may know by now what the look before it did not.
        let read = self.proposals.get(key).and_then(|own| own.as_ref().ok());
        let read = read.and_then(|own| own.chat.as_ref());
        let begun = self.begun.get(key).map(|own| &own.chat);
        tidy::chat_of(told.or(read).or(begun), cx)
    }

    /// Whether the chat of a proposal works now, and when it was written in last.
    fn chat_state(&self, key: &Key, cx: &App) -> ChatState {
        let chat = self.chat_of(key, cx)?;
        Some((chat.works, chat.updated))
    }

    /// Shows a proposal, or the list of what there is to tidy up.
    pub fn shows(&mut self, proposal: Option<SharedString>, cx: &mut Context<Self>) {
        (self.tidies, self.goes_up) = (true, true);
        self.beside = None;
        self.trail.clear();
        self.lets_go(cx);
        if let (Some(environment), Some(id)) = (self.at(cx), &proposal) {
            self.reads(&environment, id, true, cx);
        }
        self.proposal = proposal;
        cx.notify();
    }

    /// Lets go of a proposal and of the copies it was made with, whose reader knows of the changes `seen`, or
    /// that nobody can read them where there are none. One that has others by now stays, and shows them.
    pub fn puts_away(
        &mut self,
        id: &SharedString,
        seen: Option<Vec<SharedString>>,
        cx: &mut Context<Self>,
    ) {
        let Some(environment) = self.at(cx) else {
            return;
        };
        self.is_changing(&environment, cx);
        let request = match seen {
            Some(seen) => json!({ "op": "dismiss", "id": id, "changes": seen }),
            None => json!({ "op": "dismiss", "id": id, "unread": true }),
        };
        let asked = call::<Value>(&environment, request, cx);
        let key = (environment, id.clone());
        cx.spawn(async move |files, cx| {
            let answer = asked.await;
            let _ = files.update(cx, |files, cx| {
                files.has_changed(&key.0);
                match answer {
                    Ok(_) => files.is_away(&key, cx),
                    Err(error) => {
                        kit::tell(error, cx);
                        files.reads(&key.0, &key.1, true, cx);
                    }
                }
                files.asks(&key.0, true, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// A proposal is there no more. Whoever reads something else stays with that, and what stands at the side stays
    /// where it is.
    fn is_away(&mut self, key: &Key, cx: &mut Context<Self>) {
        self.proposals.remove(key);
        self.begun.remove(key);
        // What was told of it goes with it: it may be there again. Nobody waits for what became of it.
        self.asked.remove(key);
        self.settles.remove(key);
        if self.proposal.as_ref() == Some(&key.1) && self.at(cx).as_ref() == Some(&key.0) {
            self.proposal = None;
            self.goes_up |= self.tidies;
            cx.notify();
        }
    }

    /// Asks a computer for all of it, `again` where it may have changed just now.
    pub fn asks(&mut self, environment: &SharedString, again: bool, cx: &mut Context<Self>) {
        let now = cx.now();
        let known = self.known.entry(environment.clone()).or_default();
        if known.asks && !again {
            return;
        }
        (known.asks, known.asked, known.turn) = (true, Some(now), known.turn + 1);
        let turn = known.turn;
        let request = json!({ "op": "look", "again": again });
        let asked = call::<Look>(environment, request, cx);
        let whole = (environment.clone(), SharedString::default());
        let environment = environment.clone();
        cx.spawn(async move |files, cx| {
            let answer = asked.await;
            let _ = files.update(cx, |files, cx| {
                let known = files.known.entry(environment).or_default();
                if known.turn != turn {
                    return;
                }
                known.asks = false;
                // Where this fails, what became of a change is still to be told, and asked for again soon.
                if answer.is_ok() && files.settles.remove(&whole) {
                    cx.notify();
                }
                match answer {
                    Ok(look) => {
                        known.told.looks += 1;
                        let same = known.look.as_ref().is_some_and(|own| {
                            // The moment it was made is no news.
                            own.items == look.items
                                && own.counted == look.counted
                                && own.asks == look.asks
                                && own.projects == look.projects
                                && own.gone == look.gone
                                && own.nowhere == look.nowhere
                                && own.reading == look.reading
                                && own.undo == look.undo
                                && own.proposals == look.proposals
                        });
                        let new = known.error.take().is_some() || !same;
                        let mut before = known.look.clone();
                        if !same {
                            known.tidies = tidy::count(&look);
                            let is_news = before.as_ref().is_some_and(|own| look.is_news(own));
                            known.told.news += u64::from(is_news);
                            before = known.look.replace(Rc::new(look));
                        }
                        files.follows_file(&whole.0, cx);
                        // One begun here may never have been told of, which is no news either.
                        let mut begun = files.begun.iter();
                        if !same || begun.any(|(key, own)| key.0 == whole.0 && !own.told) {
                            files.proposes(&whole.0, before.as_deref(), turn, cx);
                            files.reads_ahead(&whole.0, cx);
                        }
                        if new {
                            cx.notify();
                        }
                    }
                    Err(error) => {
                        known.error = Some(error.into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Lets go of the proposals a computer told of `before` and does not tell of in its answer to the question
    /// `turn`: another window put them away.
    fn proposes(
        &mut self,
        environment: &SharedString,
        before: Option<&Look>,
        turn: u64,
        cx: &mut Context<Self>,
    ) {
        let look = self
            .known
            .get(environment)
            .and_then(|known| known.look.clone());
        let there: HashSet<SharedString> = look
            .iter()
            .flat_map(|look| &look.proposals)
            .map(|own| own.id.clone())
            .collect();
        let mut gone: Vec<SharedString> = Vec::new();
        for (key, own) in self
            .begun
            .iter_mut()
            .filter(|(key, _)| key.0 == *environment)
        {
            own.told |= there.contains(&key.1) || own.since.is_some_and(|since| since < turn);
            if own.told {
                gone.push(key.1.clone());
            }
        }
        let told = before.iter().flat_map(|look| &look.proposals);
        gone.extend(told.map(|own| own.id.clone()));
        gone.retain(|id| !there.contains(id));
        let shown = self
            .proposal
            .clone()
            .filter(|_| self.at(cx).as_ref() == Some(environment));
        if self.tidies && shown.is_some_and(|id| gone.contains(&id)) {
            kit::tell("This proposal was put away elsewhere.", cx);
        }
        for id in gone {
            self.is_away(&(environment.clone(), id), cx);
        }
        self.is_older(environment, cx);
        let begun = &self.begun;
        self.proposals.retain(|key, _| {
            key.0 != *environment || there.contains(&key.1) || begun.contains_key(key)
        });
        self.lets_go(cx);
    }

    /// Reads the file that stands open once more where a look has another version of it since it was asked for, and
    /// where that failed a while ago.
    fn follows_file(&mut self, environment: &SharedString, cx: &mut Context<Self>) {
        let Some(Beside::File(path)) = self.beside.clone() else {
            return;
        };
        let key = (environment.clone(), path);
        let last = self.asked.get(&key).filter(|last| !last.waits);
        let Some(last) = last.filter(|_| self.at(cx).as_ref() == Some(environment)) else {
            return;
        };
        let look = self.known.get(environment).and_then(|own| own.look.clone());
        if look.is_none_or(|look| look.item(&key.1).is_none()) {
            return;
        }
        let is_old = last.since.looks < self.told(environment).looks && self.is_old(&key);
        if is_old || last.failed && cx.now() - last.at >= FAILED {
            self.reads_key(&key, cx);
        }
    }

    // ── One of them opened ──────────────────────────────────────────────

    pub fn opened(&self, key: &Key) -> Option<&Result<Rc<Opened>, SharedString>> {
        self.opened.get(key)
    }

    /// Opens the file at `path` at the side, to go back from there to what `from` stood there.
    pub fn opens(&mut self, path: &SharedString, from: Option<Beside>, cx: &mut Context<Self>) {
        self.trail = match from {
            Some(from) => {
                let mut trail = std::mem::take(&mut self.trail);
                trail.push(from);
                trail
            }
            None => Vec::new(),
        };
        self.beside = Some(Beside::File(path.clone()));
        self.lets_go(cx);
        self.open.remove("text");
        self.open.remove("readers");
        cx.notify();
        self.reads_file(path, cx);
    }

    pub fn opens_some(
        &mut self,
        name: SharedString,
        paths: Vec<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.trail.clear();
        self.beside = Some(Beside::Some {
            name,
            paths: Rc::new(paths),
        });
        self.lets_go(cx);
        cx.notify();
    }

    pub fn can_go_back(&self) -> bool {
        !self.trail.is_empty()
    }

    pub fn goes_back(&mut self, cx: &mut Context<Self>) {
        self.beside = self.trail.pop();
        self.lets_go(cx);
        if let Some(Beside::File(path)) = self.beside.clone() {
            self.reads_file(&path, cx);
        }
        cx.notify();
    }

    pub fn closes(&mut self, cx: &mut Context<Self>) {
        self.trail.clear();
        self.beside = None;
        self.lets_go(cx);
        cx.notify();
    }

    /// Has the file read, also one that is known: another chat may have written it.
    pub fn reads_file(&mut self, path: &SharedString, cx: &mut Context<Self>) {
        if let Some(environment) = self.at(cx) {
            self.reads_key(&(environment, path.clone()), cx);
        }
    }

    /// The same of any computer.
    fn reads_key(&mut self, key: &Key, cx: &mut Context<Self>) {
        let turn = self.asks_about(key, cx.now());
        let request = json!({ "op": "open", "path": key.1 });
        let asked = call::<Opened>(&key.0, request, cx);
        let key = key.clone();
        cx.spawn(async move |files, cx| {
            let answer = asked.await.map(Rc::new).map_err(SharedString::from);
            let _ = files.update(cx, |files, cx| {
                if !files.is_last(&key, turn) {
                    return;
                }
                let since = files.asked.get(&key).map(|own| own.since);
                let since = since.unwrap_or_default();
                // It is what the file said before a look that came meanwhile.
                if matches!(&answer, Ok(own) if files.is_another(&key, own, since)) {
                    return files.reads_key(&key, cx);
                }
                // What stood until now, where its computer does not say what does.
                let is_old = files.is_old(&key).then_some(Stale::All);
                if let Some(asked) = files.asked.get_mut(&key) {
                    asked.failed = answer.is_err();
                    if !asked.failed {
                        asked.stands = Some(since);
                    }
                }
                if let Ok(now) = &answer {
                    files.compares(&key, now, cx);
                }
                let stale = is_old.or(files.stale.get(&key).copied());
                let answer = match (files.opened.get(&key), answer) {
                    // What is known of it stands while its computer does not answer, but for what is another by now.
                    // One that is gone leaves the look, which says so.
                    (Some(Ok(own)), Err(error)) => match stale {
                        None => return,
                        Some(Stale::All) => Err(error),
                        Some(Stale::Around) => Ok(Rc::new(Opened {
                            why: None,
                            leads: vec![],
                            dead: vec![],
                            ..(**own).clone()
                        })),
                    },
                    (_, Ok(new)) => {
                        files.stale.remove(&key);
                        Ok(new)
                    }
                    (_, error) => error,
                };
                if files.opened.get(&key) != Some(&answer) {
                    files.opened.insert(key, answer);
                    // It may have been closed meanwhile.
                    files.lets_go(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ── Changes ─────────────────────────────────────────────────────────

    /// Makes the change `request` and says `says` of it, by how many it reached, with the way back.
    pub fn changes(
        &mut self,
        request: Value,
        says: impl FnOnce(usize) -> String + 'static,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let Some(environment) = self.at(cx) else {
            return Task::ready(());
        };
        self.is_changing(&environment, cx);
        let asked = call::<Done>(&environment, request, cx);
        cx.spawn(async move |files, cx| {
            let answer = asked.await;
            let _ = files.update(cx, |files, cx| {
                files.has_changed(&environment);
                files.is_changed(&environment, cx);
                match answer {
                    Ok(done) => tells(&environment, done, says, cx),
                    Err(error) => kit::tell(error, cx),
                }
            });
        })
    }

    /// What a change reached is another than what is known: all of it is asked for again, and nothing else
    /// is changed until that is there.
    fn is_changed(&mut self, environment: &SharedString, cx: &mut Context<Self>) {
        self.settles
            .insert((environment.clone(), SharedString::default()));
        // What is on its way tells of what was, and so does what is known of those that are open.
        for key in self.opened.keys().filter(|key| key.0 == *environment) {
            self.stale.insert(key.clone(), Stale::All);
            self.asked.remove(key);
        }
        self.is_done_to(environment);
        self.asks(environment, true, cx);
        if self.at(cx).as_ref() != Some(environment) {
            return;
        }
        if let Some(Beside::File(path)) = self.beside.clone() {
            self.reads_file(&path, cx);
        }
        if let Some(id) = self.proposal.clone() {
            self.settles.insert((environment.clone(), id.clone()));
            self.reads(environment, &id, true, cx);
        }
        cx.notify();
    }

    /// Notes that something was done to a computer's files here.
    fn is_done_to(&mut self, environment: &SharedString) {
        self.known.entry(environment.clone()).or_default().told.news += 1;
    }

    /// Takes a change back.
    pub fn undoes(
        &mut self,
        environment: &SharedString,
        id: &SharedString,
        cx: &mut Context<Self>,
    ) {
        self.is_changing(environment, cx);
        let request = json!({ "op": "undo", "id": id });
        let asked = call::<Done>(environment, request, cx);
        let environment = environment.clone();
        cx.spawn(async move |files, cx| {
            let answer = asked.await;
            let _ = files.update(cx, |files, cx| {
                files.has_changed(&environment);
                files.is_changed(&environment, cx);
                match answer {
                    Ok(done) => kit::tell(left_as_is(&done).unwrap_or("As it was.".into()), cx),
                    Err(error) => kit::tell(error, cx),
                }
            });
        })
        .detach();
    }

    /// Begins to change the text that is open.
    pub fn edits(&mut self, key: Key, area: Entity<TextareaState>, cx: &mut Context<Self>) {
        let Some(Ok(opened)) = self.opened.get(&key) else {
            return;
        };
        let (Some(text), Some(was)) = (&opened.text, &opened.version) else {
            return;
        };
        let edit = Edit {
            began: area.read(cx).value(),
            area,
            was: was.clone(),
            crlf: text.contains("\r\n"),
            saving: false,
            trouble: None,
            refused: None,
        };
        self.edits.insert(key, edit);
        cx.notify();
    }

    /// Saves what was made of a text in its place, unless that is another by now: a second press then puts
    /// it over that.
    pub fn saves(&mut self, key: &Key, cx: &mut Context<Self>) {
        let Some(edit) = self.edits.get_mut(key).filter(|edit| !edit.saving) else {
            return;
        };
        (edit.saving, edit.trouble, edit.refused) = (true, None, None);
        let typed = edit.area.clone();
        let sent = typed.read(cx).value();
        let text = match edit.crlf {
            true => sent.replace("\r\n", "\n").replace('\n', "\r\n"),
            false => sent.to_string(),
        };
        let request = json!({ "op": "write", "path": key.1, "text": text, "was": edit.was });
        let asked = call::<Done>(&key.0, request, cx);
        let (key, text) = (key.clone(), SharedString::from(text));
        cx.notify();
        cx.spawn(async move |files, cx| {
            let answer = asked.await;
            let _ = files.update(cx, |files, cx| {
                let edit = files.edits.get_mut(&key);
                match (answer, edit) {
                    (Ok(done), edit) => {
                        match edit.filter(|_| typed.read(cx).value() != sent) {
                            // What they typed while it was saved stays theirs to save.
                            Some(edit) => {
                                (edit.saving, edit.began) = (false, sent);
                                // It goes over what they saved, and not over what another wrote there since.
                                edit.was = done.version.clone().unwrap_or_default();
                            }
                            None => drop(files.edits.remove(&key)),
                        }
                        files.is_done_to(&key.0);
                        files.is_saved(&key, text, done.version.clone());
                        files.lets_go(cx);
                        files.asks(&key.0, true, cx);
                        // How it came to be is another by now too.
                        files.reads_key(&key, cx);
                        tells(&key.0, done, |_| "Saved.".into(), cx);
                    }
                    (Err(error), Some(edit)) => {
                        edit.saving = false;
                        edit.trouble = Some(error.clone().into());
                        edit.refused = Some(error);
                        files.reads_key(&key, cx);
                    }
                    (Err(_), None) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A file says what was saved, whether or not it can be read again at once.
    fn is_saved(&mut self, key: &Key, text: SharedString, version: Option<SharedString>) {
        if let Some(Ok(known)) = self.opened.get(key) {
            let own = Opened {
                text: Some(text),
                version,
                ..(**known).clone()
            };
            self.opened.insert(key.clone(), Ok(Rc::new(own)));
            self.stale.insert(key.clone(), Stale::Around);
            let told = self.told(&key.0);
            if let Some(asked) = self.asked.get_mut(key) {
                asked.stands = Some(told);
            }
        }
    }

    /// Has the next press put a text that was refused over what its file says `now`, where that is another: what is
    /// known of the file from here on, and no version nobody here was told of.
    fn compares(&mut self, key: &Key, now: &Opened, cx: &mut Context<Self>) {
        let edit = self.edits.get_mut(key).filter(|edit| !edit.saving);
        let (Some(edit), Some(version)) = (edit, now.version.clone()) else {
            return;
        };
        let Some(refused) = edit.refused.take().filter(|_| edit.was != version) else {
            return;
        };
        edit.was = version;
        edit.trouble = Some(format!("{refused} Save puts yours in its place.").into());
        cx.notify();
    }

    // ── What an agent proposes ──────────────────────────────────────────

    pub fn proposal_of(&self, key: &Key) -> Option<&Result<Rc<Proposal>, SharedString>> {
        self.proposals.get(key)
    }

    pub fn reads(
        &mut self,
        environment: &SharedString,
        id: &SharedString,
        again: bool,
        cx: &mut Context<Self>,
    ) {
        let key = (environment.clone(), id.clone());
        let now = cx.now();
        let settled = self.is_settled(&key, cx);
        let news = self.told(environment).news;
        let is_early = |asked: &Question| {
            let every = if asked.failed || settled {
                FAILED
            } else {
                PROPOSES
            };
            asked.waits || asked.since.news >= news && now - asked.at < every
        };
        if !again && self.asked.get(&key).is_some_and(is_early) {
            return;
        }
        let chat = self.chat_state(&key, cx);
        let turn = self.asks_about(&key, now);
        if let Some(asked) = self.asked.get_mut(&key) {
            asked.chat = chat;
        }
        let request = json!({ "op": "proposal", "id": id });
        let asked = call::<Proposal>(environment, request, cx);
        cx.spawn(async move |files, cx| {
            let answer = asked.await.map(Rc::new).map_err(SharedString::from);
            let _ = files.update(cx, |files, cx| {
                if !files.is_last(&key, turn) {
                    return;
                }
                let before = (files.is_settled(&key, cx), files.is_old(&key));
                if let Some(asked) = files.asked.get_mut(&key) {
                    asked.failed = answer.is_err();
                    if !asked.failed {
                        asked.read = Some(asked.chat.clone());
                        asked.stands = Some(asked.since);
                    }
                }
                let settles = files.settles.remove(&key);
                if settles || (files.is_settled(&key, cx), files.is_old(&key)) != before {
                    cx.notify();
                }
                let same = match (files.proposals.get(&key), &answer) {
                    (Some(Ok(own)), Ok(new)) => own == new,
                    (Some(Err(own)), Err(new)) => own == new,
                    _ => false,
                };
                if !same {
                    let environment = key.0.clone();
                    files.proposals.insert(key, answer);
                    files.is_older(&environment, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Has copies made for an agent and begins its chat, which works beside everything else. What its reader
    /// wrote for it stays theirs until the chat has it.
    pub fn begins(&mut self, cx: &mut Context<Self>) {
        let Some(environment) = self.at(cx) else {
            return;
        };
        let ask = self.ask(&environment);
        let Some(settings) = ask.settings.clone().filter(|_| !ask.starts) else {
            return;
        };
        let words = ask.words.as_ref().map(|words| words.read(cx).value());
        let sent = Sent {
            accounts: ask.accounts,
            project: ask.project,
            files: ask.files,
            words: words.unwrap_or_default(),
        };
        let mut request = json!({ "op": "ask", "words": sent.words.trim() });
        match (&sent.files, &sent.project) {
            (Some((_, paths)), _) => request["files"] = json!(**paths),
            (None, Some(project)) => request["projects"] = json!([project]),
            (None, None) => {}
        }
        self.ask_mut(&environment).starts = true;
        cx.notify();
        let asked = call::<Asked>(&environment, request, cx);
        cx.spawn(async move |files, cx| {
            let answer = asked.await;
            let begun = files.update(cx, |files, cx| {
                let begun = files.begins_chat(&environment, answer, settings, cx);
                if begun.is_none() {
                    files.ask_mut(&environment).starts = false;
                    cx.notify();
                }
                begun
            });
            let Ok(Some((id, chat, kept))) = begun else {
                return;
            };
            let kept = kept.await;
            let _ = files.update(cx, |files, cx| {
                files.has_begun(&environment, &id, kept, &sent, cx);
            });
            // One nobody can be told of is found by nobody, so that a computer that is away is told again.
            let request = match kept {
                true => json!({ "op": "begun", "id": id, "chat": chat }),
                false => json!({ "op": "dismiss", "id": id }),
            };
            let mut failed = None;
            for turn in 0..TOLD {
                let request = request.clone();
                let told = cx.update(|cx| call::<Value>(&environment, request, cx));
                failed = told.await.err();
                if failed.is_none() || turn + 1 == TOLD {
                    break;
                }
                cx.background_executor().timer(TELLS).await;
            }
            let _ = files.update(cx, |files, cx| {
                let turn = files.known.get(&environment).map(|known| known.turn);
                // Told of or not, its computer has the proposal from here on, or somebody put it away.
                let begun = files.begun.get_mut(&(environment.clone(), id.clone()));
                if let Some(begun) = begun {
                    begun.since = turn;
                }
                if let Some(error) = failed.filter(|_| kept) {
                    let says = "Which chat this proposal is of could not be noted:";
                    kit::tell(format!("{says} {error}"), cx);
                }
                if kept {
                    files.reads(&environment, &id, true, cx);
                }
                files.asks(&environment, true, cx);
            });
        })
        .detach();
    }

    /// Begins the chat of a proposal whose copies are made, and shows what it comes to: the proposal's id, the
    /// chat's, and whether that is kept.
    fn begins_chat(
        &mut self,
        environment: &SharedString,
        answer: Result<Asked, String>,
        settings: crate::model::ChatSettings,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, SharedString, Task<bool>)> {
        let asked = match answer {
            Ok(asked) => asked,
            Err(error) => {
                kit::tell(error, cx);
                return None;
            }
        };
        let Some(location) = location(environment, &asked.folder, cx) else {
            kit::tell("This computer is gone.", cx);
            return None;
        };
        let begins = crate::composer::Begins {
            location,
            settings,
            title: asked.title,
            text: asked.message.to_string(),
        };
        let (chat, kept) = crate::composer::begin_beside(begins, cx);
        let key = (environment.clone(), asked.id.clone());
        let began = Began {
            chat: chat.clone(),
            kept: false,
            told: false,
            since: None,
        };
        self.begun.insert(key, began);
        // Whoever went elsewhere meanwhile, or to another proposal, stays there.
        let waits = self.tidies && self.proposal.is_none();
        if waits && self.at(cx).as_ref() == Some(environment) {
            self.shows(Some(asked.id.clone()), cx);
        }
        Some((asked.id, chat, kept))
    }

    /// The chat of a proposal is kept, or nothing of it is there. What its reader chose or wrote since it was
    /// `sent` is for the next one.
    fn has_begun(
        &mut self,
        environment: &SharedString,
        id: &SharedString,
        kept: bool,
        sent: &Sent,
        cx: &mut Context<Self>,
    ) {
        let key = (environment.clone(), id.clone());
        if let Some(begun) = self.begun.get_mut(&key) {
            begun.kept = kept;
        }
        let written = self.ask(environment).words;
        let words = written.is_none_or(|own| own.read(cx).value() == sent.words);
        let balances = crate::workflows::pickers::balances(cx);
        let own = self.ask_mut(environment);
        own.starts = false;
        if kept {
            // Words are of what they were written for: where either is another by now, both stay.
            let of = (&own.files, &own.project) == (&sent.files, &sent.project);
            if of && words {
                (own.files, own.project, own.words, own.open) = (None, None, None, false);
            }
            // The next one begins with the account that has the most room by then, unless one was chosen since.
            let is_same = balances && own.accounts == sent.accounts;
            if let Some(settings) = own.settings.as_mut().filter(|_| is_same) {
                settings.connection_id = None;
            }
        } else {
            own.open = true;
            self.is_away(&key, cx);
        }
        cx.notify();
    }
}

/// What was left as it is and why, where anything was.
fn left_as_is(done: &Done) -> Option<SharedString> {
    let first = done.left.first()?;
    let name = first.path.rsplit('/').next().unwrap_or(&first.path);
    Some(match done.left.len() {
        1 => format!("{name}: {}", first.why).into(),
        count => format!("{count} stay as they are. {name}: {}", first.why).into(),
    })
}

/// Says what a change came to, with its way back where it has one.
fn tells(
    environment: &SharedString,
    done: Done,
    says: impl FnOnce(usize) -> String,
    cx: &mut Context<Files>,
) {
    let left = left_as_is(&done);
    if done.done == 0 {
        return kit::tell(left.unwrap_or("Nothing changed.".into()), cx);
    }
    let said = says(done.done);
    let said = match left {
        Some(left) => format!("{said} {left}"),
        None => said,
    };
    let Some(id) = done.undo else {
        return kit::tell(said, cx);
    };
    let (own, environment) = (cx.entity(), environment.clone());
    let back = move |_: &mut gpui_kit::Window, cx: &mut App| {
        own.update(cx, |files, cx| files.undoes(&environment, &id, cx));
    };
    kit::tell_with(said, "Undo", back, cx);
}
