//! Import chats (ImportChats.svelte): the chats the CLIs saved on this computer, from every account's
//! profile and each environment's default one, taken into History one at a time.
#[cfg(test)]
mod tests;
mod view;

use super::imports::{self, Found, Imported, Listed, Source};
use crate::{
    format::{self, Millis},
    kit::Opens,
    latest::{Latest, Question},
    model::{HasModel, Place, Provider, new_id, settings::Fleet},
    sidebar,
    ui::{Choice, Rows},
};
use agent_studio_core::relay_sync::schema::conversation_problem;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, SharedString, Task, Window,
    base::input::InputState,
};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
};

const NAME: &str = "import-chats";
/// The choice of every account's chats.
const ALL: &str = "all";

/// How far an import is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Progress {
    done: usize,
    of: usize,
}

/// The chats of all places, and whether one of those left some out.
#[derive(Clone, Default)]
struct List {
    chats: Vec<Listed>,
    truncated: bool,
}

/// What was listed last in this window, which shows as it is opened again until all places are read anew.
struct Last(Rc<List>);

impl Global for Last {}

struct ImportDialog {
    /// The chats of all places, once every one of them was read. By that alone a chat is brought in: another place may have a
    /// newer copy of it, and another device may have brought in what was listed last time.
    listed: Latest<Rc<List>>,
    /// What is being read for that, and what was read of it so far, which shows where there is no list of last time.
    asked: Option<Question>,
    coming: List,
    /// How many places are still being read.
    reading: usize,
    loading: bool,
    failures: Vec<SharedString>,
    query: Option<Entity<InputState>>,
    /// The agent whose chats are listed, or every one.
    agent: Option<Provider>,
    account: SharedString,
    /// The chats Agent Studio itself started are listed too.
    shows_studio: bool,
    selected: HashSet<SharedString>,
    /// The chats imported while it is open, each with the one that holds it now.
    imported: HashMap<SharedString, SharedString>,
    /// The import under way, and whether it stops after the chat it is at.
    progress: Option<Progress>,
    stopping: bool,
    errors: Vec<SharedString>,
    summary: Option<SharedString>,
    /// The chats it shows, by their places among them all, and the accounts there are.
    shown: Rc<Vec<usize>>,
    accounts: Rc<Vec<Choice>>,
    rows: Rows,
    opens: Opens,
    reads: Vec<Task<()>>,
}

pub fn open(cx: &mut App) {
    // One under way goes on.
    if cx.model().nav.read(cx).is_open(NAME) {
        return;
    }
    let view = cx.new(|cx| {
        let last = cx.try_global::<Last>();
        let last = last.map(|last| last.0.clone());
        let known = last.is_some();
        let mut opens = Opens::new(cx, |dialog: &mut ImportDialog| &mut dialog.opens);
        if known {
            opens.came();
        }
        let mut dialog = ImportDialog {
            listed: Latest::known(last),
            asked: None,
            coming: List::default(),
            reading: 0,
            loading: true,
            failures: Vec::new(),
            query: None,
            agent: None,
            account: ALL.into(),
            shows_studio: false,
            selected: HashSet::new(),
            imported: HashMap::new(),
            progress: None,
            stopping: false,
            errors: Vec::new(),
            summary: None,
            shown: Rc::default(),
            accounts: Rc::default(),
            rows: Rows::new(44.),
            opens,
            reads: Vec::new(),
        };
        dialog.read_all(cx);
        dialog
    });
    let nav = cx.model().nav.clone();
    nav.update(cx, |nav, cx| nav.open(NAME, view, cx));
}

fn counted(count: usize) -> String {
    format!("{count} {}", if count == 1 { "chat" } else { "chats" })
}

/// An error as it reads after what it is about.
fn cause(error: &str) -> &str {
    error.strip_prefix("Error: ").unwrap_or(error)
}

/// What a place is called where it could not be read.
fn source_name(source: &Source, fleet: &Fleet) -> String {
    let environment = fleet.environment(&source.environment_id);
    let wsl = environment.filter(|place| place.platform == "wsl");
    let within = wsl.map_or(String::new(), |place| format!(" in {}", place.name));
    let agent = source.provider.name();
    match &source.connection_id {
        None => format!("{agent} chats of this computer's CLI{within}"),
        Some(connection) => {
            let account = fleet.account_of(connection);
            let account = account.map_or("a removed account", |account| &account.name);
            format!("{agent} chats of {account}{within}")
        }
    }
}

/// Which of the picker's accounts a chat belongs to.
fn account_key(chat: &Listed) -> SharedString {
    chat.connection_id.clone().unwrap_or_else(|| {
        let environment = chat.location.as_ref().map(|place| &*place.environment_id);
        let environment = environment.unwrap_or_default();
        format!("none:{}:{environment}", chat.provider.id()).into()
    })
}

/// What the account of a chat is called.
fn account_name(chat: &Listed, fleet: &Fleet) -> SharedString {
    match &chat.connection_id {
        None => format!("No {} account", chat.provider.name()).into(),
        Some(connection) => fleet
            .account_of(connection)
            .map_or("Removed account".into(), |account| account.name.clone()),
    }
}

/// Where the account of a chat runs.
fn environment_of(chat: &Listed, fleet: &Fleet) -> Option<SharedString> {
    let connection = chat.connection_id.as_deref();
    match connection {
        Some(id) => Some(fleet.connection(id)?.environment_id.clone()),
        None => Some(chat.location.as_ref()?.environment_id.clone()),
    }
}

impl ImportDialog {
    /// What shows.
    fn seen(&self) -> &List {
        self.listed.shown().map_or(&self.coming, |list| list)
    }

    fn chats(&self) -> &[Listed] {
        &self.seen().chats
    }

    /// The chat that holds a listed one already.
    fn conversation_of(&self, chat: &Listed) -> Option<SharedString> {
        let imported = self.imported.get(&chat.key).cloned();
        imported.or_else(|| chat.conversation_id.clone())
    }

    fn can_choose(&self, chat: &Listed) -> bool {
        self.conversation_of(chat).is_none() && chat.location.is_some()
    }

    fn is_listed(&self, chat: &Listed) -> bool {
        let own = chat.origin == imports::Origin::Studio;
        self.shows_studio || !own || chat.imported || self.imported.contains_key(&chat.key)
    }

    /// Reads every place again, for whoever asks for it.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.listed.forgets();
        self.selected.clear();
        self.read_all(cx);
    }

    /// Reads every place, each on its own: Claude's files are quick, and Codex lists its own through its CLI.
    fn read_all(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.failures.clear();
        self.asked = Some(self.listed.asks());
        self.coming = List::default();
        self.arrange(cx);
        let client = cx.model().client.clone();
        let sources = client.call::<Vec<Source>>("list_import_sources", json!({}));
        self.reads = vec![cx.spawn(async move |dialog, cx| {
            let sources = sources.await;
            let _ = dialog.update(cx, |dialog, cx| match sources {
                Ok(sources) => {
                    dialog.reading = sources.len();
                    let none = sources.is_empty();
                    for source in sources {
                        dialog.read(source, cx);
                    }
                    if none {
                        dialog.is_read(cx);
                    }
                    cx.notify();
                }
                Err(error) => {
                    dialog.loading = false;
                    if let Some(asked) = dialog.asked.take() {
                        dialog.listed.answers(asked, None);
                    }
                    dialog.opens.came();
                    dialog.failures = vec![cause(&error).to_owned().into()];
                    cx.notify();
                }
            });
        })];
    }

    fn read(&mut self, source: Source, cx: &mut Context<Self>) {
        let client = cx.model().client.clone();
        let asked = json!({ "source": source.id });
        let listed = client.call::<Found>("list_importable_chats", asked);
        let provider = source.provider;
        let listed =
            cx.background_spawn(async move { Ok::<_, String>(listed.await?.of(provider)) });
        self.reads.push(cx.spawn(async move |dialog, cx| {
            let listed = listed.await;
            let _ = dialog.update(cx, |dialog, cx| {
                match listed {
                    Ok(found) => {
                        let into = &mut dialog.coming;
                        into.truncated |= found.truncated;
                        // What was chosen of a copy is chosen of the one that replaced it.
                        for (was, is) in imports::merge(&mut into.chats, found.chats) {
                            if dialog.selected.remove(&was) {
                                dialog.selected.insert(is.clone());
                            }
                            if let Some(holds) = dialog.imported.get(&was).cloned() {
                                dialog.imported.insert(is, holds);
                            }
                        }
                    }
                    Err(error) => {
                        let workspace = cx.model().workspace.read(cx);
                        let name = source_name(&source, &workspace.settings().fleet);
                        dialog
                            .failures
                            .push(format!("{name}: {}", cause(&error)).into());
                    }
                }
                dialog.reading = dialog.reading.saturating_sub(1);
                if dialog.reading == 0 {
                    dialog.is_read(cx);
                }
                dialog.arrange(cx);
            });
        }));
    }

    /// Every place was read.
    fn is_read(&mut self, cx: &mut Context<Self>) {
        self.loading = false;
        let list = Rc::new(std::mem::take(&mut self.coming));
        if let Some(asked) = self.asked.take() {
            self.listed.answers(asked, Some(list.clone()));
        }
        let mut selected = std::mem::take(&mut self.selected);
        let chats = list.chats.iter().filter(|chat| self.can_choose(chat));
        let there: HashSet<&SharedString> = chats.map(|chat| &chat.key).collect();
        selected.retain(|key| there.contains(key));
        self.selected = selected;
        self.opens.came();
        cx.set_global(Last(list));
    }

    /// Lists the chats again after what they are chosen by changed.
    fn arrange(&mut self, cx: &mut Context<Self>) {
        let query = self.query.as_ref().map(|query| query.read(cx).value());
        let query = query.unwrap_or_default().to_lowercase();
        let words: Vec<String> = query.split_whitespace().map(str::to_owned).collect();
        let workspace = cx.model().workspace.read(cx);
        let accounts = self.account_choices(&workspace.settings().fleet);
        if !accounts.iter().any(|choice| choice.id == self.account) {
            self.account = ALL.into();
        }
        let shows = |chat: &Listed| {
            let of = self.account == ALL || account_key(chat) == self.account;
            let of = of && self.agent.is_none_or(|agent| agent == chat.provider);
            of && self.is_listed(chat) && chat.has(&words)
        };
        let chats = self.chats().iter().enumerate();
        let mut shown: Vec<usize> = chats
            .filter(|(_, chat)| shows(chat))
            .map(|(at, _)| at)
            .collect();
        let chats = self.chats();
        shown.sort_by_key(|at| std::cmp::Reverse(chats[*at].used));
        let keys: Vec<SharedString> = shown.iter().map(|at| chats[*at].key.clone()).collect();
        self.rows.list(keys);
        (self.shown, self.accounts) = (Rc::new(shown), Rc::new(accounts));
        cx.notify();
    }

    /// Every account the listed chats are of, with how many each has.
    fn account_choices(&self, fleet: &Fleet) -> Vec<Choice> {
        let mut counts: BTreeMap<SharedString, (&Listed, usize)> = BTreeMap::new();
        for chat in self.chats().iter().filter(|chat| self.is_listed(chat)) {
            counts.entry(account_key(chat)).or_insert((chat, 0)).1 += 1;
        }
        let places: HashSet<_> = counts
            .values()
            .map(|(chat, _)| environment_of(chat, fleet))
            .collect();
        let total = counts.values().map(|(_, count)| count).sum();
        let mut choices: Vec<(Provider, Choice)> = counts
            .into_iter()
            .map(|(key, (chat, count))| {
                let place = environment_of(chat, fleet).filter(|_| places.len() > 1);
                let place = place.and_then(|id| Some(fleet.environment(&id)?.name.clone()));
                let place = place.map_or(String::new(), |name| format!(" · {name}"));
                let provider = chat.provider;
                let detail = format!("{}{place} · {}", provider.name(), counted(count));
                (
                    provider,
                    Choice::new(key, account_name(chat, fleet)).detail(detail),
                )
            })
            .collect();
        choices.sort_by(|(one, a), (other, b)| {
            let names = || format::by_name(&a.name, &b.name);
            one.id().cmp(other.id()).then_with(names)
        });
        let all = Choice::new(ALL, "All accounts").detail(counted(total));
        let accounts = choices.into_iter().map(|(_, choice)| choice);
        [all].into_iter().chain(accounts).collect()
    }

    /// The shown chats that can be chosen, by their keys.
    fn choosable(&self) -> Vec<SharedString> {
        let shown = self.shown.iter().map(|at| &self.chats()[*at]);
        let shown = shown.filter(|chat| self.can_choose(chat));
        shown.map(|chat| chat.key.clone()).collect()
    }

    fn choose(&mut self, key: &SharedString, chosen: bool, cx: &mut Context<Self>) {
        match chosen {
            true => self.selected.insert(key.clone()),
            false => self.selected.remove(key),
        };
        cx.notify();
    }

    /// Chooses every shown chat, or none of them.
    fn choose_all(&mut self, all: bool, cx: &mut Context<Self>) {
        for key in self.choosable() {
            self.choose(&key, all, cx);
        }
    }

    /// Imports the chosen chats, the newest first, each on its own: one that fails says why and can be
    /// tried again.
    fn import(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.listed.now() else {
            return;
        };
        let chosen = now.chats.iter();
        let chosen = chosen.filter(|chat| self.selected.contains(&chat.key));
        let mut queue: Vec<Listed> = chosen.cloned().collect();
        if self.progress.is_some() || queue.is_empty() {
            return;
        }
        queue.sort_by_key(|chat| std::cmp::Reverse(chat.used));
        self.progress = Some(Progress {
            done: 0,
            of: queue.len(),
        });
        self.stopping = false;
        self.errors.clear();
        self.summary = None;
        cx.notify();
        cx.spawn(async move |dialog, cx| {
            let (mut count, mut notes) = (0, 0);
            for chat in queue {
                let Ok(false) = dialog.update(cx, |dialog, _| dialog.stopping) else {
                    break;
                };
                let id = new_id();
                let taken = cx.update(|cx| take(&chat, id.clone(), cx)).await;
                let heard = dialog.update(cx, |dialog, cx| {
                    match taken {
                        Ok(left_out) => {
                            dialog.imported.insert(chat.key.clone(), id);
                            dialog.selected.remove(&chat.key);
                            (count, notes) = (count + 1, notes + left_out);
                        }
                        Err(error) => {
                            let error = format!("{}: {}", chat.title, cause(&error));
                            dialog.errors.push(error.into());
                        }
                    }
                    if let Some(progress) = &mut dialog.progress {
                        progress.done += 1;
                    }
                    cx.notify();
                });
                if heard.is_err() {
                    return;
                }
            }
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.progress = None;
                let left_out = match notes {
                    0 => "",
                    _ => {
                        " Some images or records could not be read; their replies say what was left out."
                    }
                };
                let says = format!("{} in History now.{left_out}", counted(count));
                dialog.summary = (count > 0).then(|| says.into());
                dialog.arrange(cx);
            });
        })
        .detach();
    }

    fn query(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(query) = &self.query {
            return query.clone();
        }
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        cx.observe(&query, |dialog, _, cx| dialog.arrange(cx))
            .detach();
        self.query = Some(query.clone());
        query
    }
}

/// Takes the chat into the workspace as `id`, and answers how much of it could not be read.
fn take(chat: &Listed, id: SharedString, cx: &mut App) -> Task<Result<usize, String>> {
    let model = cx.model().clone();
    let asked = json!({
        "key": chat.key, "conversationId": id, "connectionId": chat.connection_id,
    });
    let read = model.client.call::<Imported>("import_chat", asked);
    cx.spawn(async move |cx| {
        let imported = read.await?;
        let notes = imported.notes.len();
        let (label, sizes) = model.workspace.read_with(cx, |workspace, _| {
            let settings = workspace.settings();
            let connection = imported.connection_id.as_deref();
            let label = connection.map(|id| settings.fleet.connection_label(id));
            (label, settings.auto_compact_defaults.clone())
        });
        // A long chat is made of many thousands of events. One that is not as the devices read a
        // chat would stay out of all of them, and be in the way of the workspace's saves.
        let made = cx.background_spawn(async move {
            let made = imports::conversation(imported, &id, label, &sizes);
            match conversation_problem(&made) {
                Some(problem) => Err(format!("This chat could not be read ({problem}).")),
                None => Ok(made),
            }
        });
        let made = made.await?;
        let kept = model
            .workspace
            .update(cx, |workspace, _| workspace.add_whole(made));
        kept.await.map(|()| notes)
    })
}

/// Opens the chat that holds a listed one.
fn open_chat(chat: SharedString, cx: &mut App) {
    let model = cx.model().clone();
    if model.workspace.read(cx).row(&chat).is_none() {
        return;
    }
    sidebar::show(&chat, cx);
    model.nav.update(cx, |nav, cx| {
        nav.close(NAME, cx);
        nav.go(Place::Chat(chat), cx);
    });
}

/// When a chat was last used, by its day.
fn when(chat: &Listed, now: Millis) -> String {
    let created = || chat.created_at.as_deref().and_then(format::parse);
    let used = Some(chat.used).filter(|used| *used > 0).or_else(created);
    used.map(|used| format::day(used, now)).unwrap_or_default()
}
