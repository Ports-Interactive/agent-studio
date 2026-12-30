//! Unsent drafts: what the composer holds for each chat, and for each new one not sent yet. They
//! live on this device through its restarts, and the workspace's other devices show them through
//! the relay's drafts store (exchange.rs), but they are never a part of the workspace, its exports
//! or its sync. They outlive the window that shows them, which can be built again. What was sent leaves
//! its composer at once and stays its draft, here and there, until it is saved where it went
//! (going.rs).
mod exchange;
mod going;
mod merge;
mod relay;
pub mod saved;

pub use going::Sending;

use super::images::Images;
use crate::{
    client::Client,
    format::{self, Millis},
    model::{self, HasModel, Nav, Next, Scratch, Workspace, link::Polled, next::ScratchesChanged},
};
use exchange::{Exchange, Store, Taken};
use futures::{FutureExt, future::Shared};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, SharedString, Task};
use saved::{Change, Content, Draft, Entry, File, Key, Place, Saved, known_at, next_stamp};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

/// How often what is typed is saved, so that closing loses little.
const SAVE_EVERY: Duration = Duration::from_millis(300);

/// What became of the drafts, for the composer that shows one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// Those this device saved were read.
    Loaded,
    /// The draft of the open composer is not what it holds any more.
    Changed,
}

impl EventEmitter<Told> for Drafts {}

type Kept = Shared<Task<()>>;

pub struct Drafts {
    client: Client,
    workspace: Entity<Workspace>,
    next: Entity<Next>,
    nav: Entity<Nav>,
    /// What each composer holds.
    held: HashMap<Key, Draft>,
    /// What each sent that is saved nowhere else yet.
    going: going::All,
    cleared: HashMap<Key, Millis>,
    /// Where each new chat is as its draft was last written.
    places: HashMap<Key, Place>,
    /// The drafts to save, with the time of each change.
    changed: BTreeMap<Key, Millis>,
    loaded: bool,
    exchange: Option<Entity<Exchange>>,
    /// The relay's drafts store, while this device reaches one.
    store: Option<Store>,
    /// The draft the composer shows, and where the mentions it holds are chosen.
    open: Option<(Key, SharedString)>,
    timer: Option<Task<()>>,
    /// Ends as the last save did, and as all it named was kept too.
    saving: Kept,
    keeping: Kept,
    /// Whether the last save of each draft kept it, and which of the saves that was.
    ended: HashMap<Key, (u64, bool)>,
    saves: u64,
    /// The drafts a save of which failed, as they were at that time, each with why, which was told once.
    failed: BTreeMap<Key, (Millis, SharedString)>,
}

struct Shown(Entity<Drafts>);

impl Global for Shown {}

impl Drafts {
    /// The app's own, which are read the first time anybody asks for them.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(shown) = cx.try_global::<Shown>() {
            return shown.0.clone();
        }
        let model = cx.model().clone();
        let drafts = cx.new(|cx| {
            cx.subscribe(
                &model.next,
                |drafts: &mut Self, _, _: &ScratchesChanged, cx| {
                    drafts.follow(cx);
                },
            )
            .detach();
            cx.subscribe(&model.link, |drafts: &mut Self, link, _: &Polled, cx| {
                let store = relay::store(link.read(cx));
                drafts.found(store, cx);
            })
            .detach();
            cx.subscribe(&model.workspace, |drafts: &mut Self, _, told, cx| {
                if let model::Told::Removed(chats) = told {
                    drafts.removed(chats, cx);
                }
            })
            .detach();
            cx.observe(&model.workspace, |drafts: &mut Self, _, cx| {
                drafts.look_at_queues(cx);
            })
            .detach();
            Self {
                client: model.client.clone(),
                workspace: model.workspace.clone(),
                next: model.next.clone(),
                nav: model.nav.clone(),
                held: HashMap::new(),
                going: going::All::default(),
                cleared: HashMap::new(),
                places: HashMap::new(),
                changed: BTreeMap::new(),
                loaded: false,
                exchange: None,
                store: None,
                open: None,
                timer: None,
                saving: Task::ready(()).shared(),
                keeping: Task::ready(()).shared(),
                ended: HashMap::new(),
                saves: 0,
                failed: BTreeMap::new(),
            }
        });
        cx.set_global(Shown(drafts.clone()));
        let device = Rc::new(relay::Window::of(&drafts, &model.client));
        let exchange = Exchange::new(device, cx);
        drafts.update(cx, |drafts, cx| {
            drafts.exchange = Some(exchange);
            drafts.load(cx);
        });
        drafts
    }

    /// Whether what was written for `key` is kept, once its save ended. Where that failed, which was told, it is here
    /// alone.
    pub fn is_kept(&self, key: &Key) -> bool {
        self.ended.get(key).is_none_or(|(_, kept)| *kept)
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// What the composer of `key` holds.
    pub fn content(&self, key: &Key) -> Content {
        let held = self.held.get(key);
        held.map(|draft| draft.content.clone()).unwrap_or_default()
    }

    /// The composer shows the draft of `key` from now on, with mentions chosen at `scope`.
    pub fn show(&mut self, key: Key, scope: SharedString) {
        self.open = Some((key, scope));
    }

    fn is_open(&self, key: &Key) -> bool {
        self.open.as_ref().is_some_and(|(open, _)| open == key)
    }

    /// The new chat written last, which a start of the app goes on with. Those of workflows wait
    /// under Workflows.
    pub fn last_scratch(&self, cx: &App) -> Option<SharedString> {
        let scratches = self.next.read(cx).scratches().iter();
        let written = scratches.filter(|scratch| scratch.flow.is_none());
        let written = written.filter_map(|scratch| {
            let draft = self.held.get(&Key::scratch(&scratch.id))?;
            Some((draft.updated_at, scratch.id.clone()))
        });
        written
            .max_by_key(|(at, _)| *at)
            .map(|(_, scratch)| scratch)
    }

    /// Takes what the composer of `key` holds now.
    pub fn keep(&mut self, key: &Key, content: Content, cx: &mut Context<Self>) {
        let before = self.held.get(key);
        let (title, filled) = (content.title(), !content.is_empty());
        if !filled {
            self.forget(key, cx);
        } else if before.is_none_or(|before| !before.content.is_same(&content)) {
            self.put(key, content, cx);
        }
        self.name(key, title, filled, cx);
    }

    /// Puts `content` in the composer of `key`, which may be the open one.
    pub fn replace(&mut self, key: &Key, content: Content, cx: &mut Context<Self>) {
        self.keep(key, content, cx);
        if self.is_open(key) {
            cx.emit(Told::Changed);
        }
    }

    /// The sidebar calls a new chat by its first line while something is written in it.
    fn name(&mut self, key: &Key, title: SharedString, filled: bool, cx: &mut Context<Self>) {
        if let Some(id) = key.scratch_id() {
            self.next.update(cx, |next, cx| {
                let change = |scratch: &mut Scratch| {
                    (scratch.title, scratch.filled) = (title, filled);
                };
                next.change_scratch(id, change, cx);
            });
        }
    }

    fn put(&mut self, key: &Key, content: Content, cx: &mut Context<Self>) {
        let updated_at = self.stamp(key);
        let draft = Draft {
            content,
            updated_at,
        };
        self.held.insert(key.clone(), draft);
        self.mark(key, updated_at, cx);
    }

    /// Lets go of what a composer holds: it was sent, emptied or discarded.
    pub fn forget(&mut self, key: &Key, cx: &mut Context<Self>) {
        let at = self.stamp(key);
        if self.held.remove(key).is_some() {
            self.left(key, at, cx);
        }
    }

    /// Lets go of a new chat with its draft: it was sent, or discarded.
    pub fn drop_scratch(&mut self, id: &str, cx: &mut Context<Self>) {
        let key = Key::scratch(id);
        self.forget(&key, cx);
        self.places.remove(&key);
        self.next.update(cx, |next, cx| next.drop_scratch(id, cx));
    }

    /// The drafts of chats that are gone go with them, but for what is being typed in one another
    /// device deleted.
    fn removed(&mut self, chats: &[SharedString], cx: &mut Context<Self>) {
        let open = self.nav.read(cx).of_chat().cloned();
        let is_open = |of: &str| open.as_ref().is_some_and(|open| open == of);
        let gone = |key: &Key| {
            let of = key.of_chat();
            of.is_some_and(|of| !is_open(of) && chats.iter().any(|chat| chat == of))
        };
        let theirs: Vec<Key> = self.held.keys().filter(|key| gone(key)).cloned().collect();
        for key in theirs {
            self.forget(&key, cx);
        }
    }

    /// The time of a change made here, which comes after all this device knows of the draft.
    fn stamp(&self, key: &Key) -> Millis {
        let unsent = self.unsent(key).map(|draft| draft.updated_at);
        next_stamp(
            known_at(unsent, self.cleared.get(key).copied()),
            format::now(),
        )
    }

    fn mark(&mut self, key: &Key, at: Millis, cx: &mut Context<Self>) {
        self.save_soon(key, at, cx);
        if let Some(exchange) = self.exchange.clone() {
            exchange.update(cx, |exchange, cx| exchange.change(key, at, cx));
        }
    }

    fn save_soon(&mut self, key: &Key, at: Millis, cx: &mut Context<Self>) {
        let last = self.changed.entry(key.clone()).or_insert(at);
        *last = at.max(*last);
        if self.loaded && self.timer.is_none() {
            self.timer = Some(cx.spawn(async move |drafts, cx| {
                cx.background_executor().timer(SAVE_EVERY).await;
                let _ = drafts.update(cx, |drafts, cx| drop(drafts.save(cx)));
            }));
        }
    }

    /// A new chat's draft is written again as its computer, folder, start or settings change.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let scratches = self.next.read(cx).scratches().iter();
        let now: HashMap<Key, Place> = scratches
            .map(|scratch| (Key::scratch(&scratch.id), Place::of(scratch)))
            .collect();
        for (key, place) in &now {
            let moved = self.places.get(key).is_some_and(|known| known != place);
            if moved && let Some(draft) = self.held.get(key) {
                self.put(key, draft.content.clone(), cx);
            }
        }
        self.places = now;
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let read = self.client.call::<Value>("load_drafts", json!({}));
        cx.spawn(async move |drafts, cx| {
            let read = read.await;
            let _ = drafts.update(cx, |drafts, cx| {
                let file = match read {
                    Ok(saved) => File::read(&saved, format::now()),
                    Err(error) => {
                        let told = "Saved drafts could not be read on this device.";
                        drafts.tell(format!("{told} {error}"), cx);
                        File::default()
                    }
                };
                drafts.restore(file, cx);
            });
        })
        .detach();
    }

    fn tell(&self, notice: String, cx: &mut Context<Self>) {
        self.nav.update(cx, |nav, cx| nav.tell(notice, cx));
    }

    /// Goes on from the copy this device saved.
    fn restore(&mut self, file: File, cx: &mut Context<Self>) {
        let cleared = file.cleared.values();
        self.cleared
            .extend(cleared.map(|gone| (gone.key.clone(), gone.updated_at)));
        if let Some(exchange) = self.exchange.clone() {
            exchange.update(cx, |exchange, _| {
                exchange.restore(file.drafts.values(), file.cleared.values());
            });
        }
        let mut scratches = Vec::new();
        let mut drafts: Vec<(Key, Saved)> = file.drafts.into_iter().collect();
        drafts.sort_by_key(|(key, saved)| (-saved.draft.updated_at, key.clone()));
        for (key, saved) in drafts {
            if key.of_chat().is_some() {
                let written = self.held.remove(&key);
                let typed = written.is_some();
                self.held.insert(key.clone(), saved.draft);
                // What was typed while they were read follows what was there.
                if let Some(written) = written {
                    let content = after(self.content(&key), written.content);
                    self.put(&key, content, cx);
                }
                if typed && self.is_open(&key) {
                    cx.emit(Told::Changed);
                }
                continue;
            }
            let Some(scratch) = saved.scratch() else {
                continue;
            };
            let new = Key::scratch(&scratch.id);
            // An earlier release's draft for a folder or a computer becomes a new chat.
            if new != key {
                self.mark(&key, format::now(), cx);
                self.mark(&new, saved.draft.updated_at, cx);
            }
            self.places.insert(new.clone(), Place::of(&scratch));
            self.held.insert(new, saved.draft);
            scratches.push(scratch);
        }
        self.next.update(cx, |next, cx| next.restore(scratches, cx));
        self.loaded = true;
        cx.emit(Told::Loaded);
        cx.notify();
        self.settles(cx);
        self.exchange_now(cx);
    }

    /// Has the other devices see what changed here, and this one what changed there, now.
    pub fn exchange_now(&mut self, cx: &mut Context<Self>) {
        if let Some(exchange) = self.exchange.clone() {
            exchange.update(cx, |exchange, _| drop(exchange.run()));
        }
    }

    /// What this device saves of a draft, with the version of it the relay was last known to hold.
    fn saved(&self, key: &Key, cx: &App) -> Option<Saved> {
        let mut saved = Saved::of(key, &self.unsent(key)?, self.place(key))?;
        (saved.shared, saved.shared_images) = self.agreed(key, cx);
        Some(saved)
    }

    fn agreed(&self, key: &Key, cx: &App) -> (Option<Millis>, Vec<SharedString>) {
        let exchange = self.exchange.as_ref().map(|exchange| exchange.read(cx));
        match exchange.and_then(|exchange| exchange.agreed(key)) {
            Some(last) => (
                Some(last.updated_at),
                last.images.clone().unwrap_or_default(),
            ),
            None => (None, Vec::new()),
        }
    }

    /// Every draft this window has, which is the best copy to keep where the saved one cannot be
    /// read.
    fn whole(&self, cx: &App) -> File {
        let drafts = self.written();
        let drafts = drafts.filter_map(|key| Some((key.clone(), self.saved(key, cx)?)));
        let cleared = self.cleared.iter().map(|(key, updated_at)| {
            let cleared = saved::Cleared {
                key: key.clone(),
                updated_at: *updated_at,
                shared: self.agreed(key, cx).0,
            };
            (key.clone(), cleared)
        });
        File {
            drafts: drafts.collect(),
            cleared: cleared.collect(),
        }
    }

    /// Saves what changed since the last save. What it answers ends once that and all before it
    /// are kept, with the images they name.
    pub fn save(&mut self, cx: &mut Context<Self>) -> Kept {
        self.timer = None;
        if !self.loaded || self.changed.is_empty() {
            return self.keeping.clone();
        }
        let changed = std::mem::take(&mut self.changed);
        let mut images = Vec::new();
        let changes: BTreeMap<Key, Change> = changed
            .into_iter()
            .map(|(key, at)| {
                let draft = self.saved(&key, cx);
                let change = Change {
                    at: draft.as_ref().map_or(at, |draft| draft.draft.updated_at),
                    shared: self.agreed(&key, cx).0,
                    draft,
                };
                let named = change.draft.iter();
                images.extend(named.flat_map(|draft| draft.draft.content.images.clone()));
                (key, change)
            })
            .collect();
        let named: Vec<(Key, Millis)> = changes
            .iter()
            .map(|(key, change)| (key.clone(), change.at))
            .collect();
        let client = self.client.clone();
        let before = self.saving.clone();
        let (told, saved) = futures::channel::oneshot::channel::<Result<(), String>>();
        // One save after another, each over what the last one left, another window's among it.
        let saving = cx.spawn(async move |drafts, cx| {
            before.await;
            let read = client.call::<Value>("load_drafts", json!({})).await;
            let read = match read {
                Ok(read) => Ok(read),
                Err(_) => match drafts.update(cx, |drafts, cx| drafts.whole(cx)) {
                    Ok(own) => Err(own),
                    Err(_) => return,
                },
            };
            let file = cx.background_spawn(async move {
                let now = format::now();
                let mut file = read.map_or_else(|own| own, |read| File::read(&read, now));
                file.apply(&changes);
                file.write(now)
            });
            let file = json!({ "drafts": file.await });
            let _ = told.send(client.call::<Value>("save_drafts", file).await.map(drop));
        });
        self.saving = saving.shared();
        self.saves += 1;
        let (save, all) = (self.saves, self.keeping.clone());
        // The images follow the drafts that name them, and no later save waits for one.
        let keeping = cx.spawn(async move |drafts, cx| {
            let saved = saved.await.unwrap_or_else(|gone| Err(gone.to_string()));
            let kept = match saved {
                Ok(()) => {
                    let store = cx.update(Images::of);
                    store.update(cx, |store, cx| store.keep(&images, cx)).await
                }
                Err(error) => Err(error),
            };
            let _ = drafts.update(cx, |drafts, cx| drafts.kept(save, kept, named, cx));
            all.await;
        });
        self.keeping = keeping.shared();
        self.keeping.clone()
    }

    fn kept(
        &mut self,
        save: u64,
        kept: Result<(), String>,
        named: Vec<(Key, Millis)>,
        cx: &mut Context<Self>,
    ) {
        for (key, _) in &named {
            let own = (save, kept.is_ok());
            // One whose images took long says nothing of what a later one kept.
            let last = self.ended.entry(key.clone()).or_insert(own);
            *last = own.max(*last);
        }
        let Err(error) = kept else {
            // Others may have failed beside it, and what was written later in the same ones.
            for (key, at) in &named {
                if self.failed.get(key).is_some_and(|(failed, _)| failed <= at) {
                    self.failed.remove(key);
                }
            }
            // An image no draft names any more goes, and is kept again if it is attached again.
            let drafts = self.written().filter_map(|key| self.unsent(key));
            let images = drafts.flat_map(|draft| draft.content.images);
            let held: HashSet<SharedString> = images.map(|image| image.hash).collect();
            Images::of(cx).update(cx, |images, cx| images.hold_only(&held, cx));
            return;
        };
        let why = format!("Unsent drafts could not be saved on this device. {error}");
        let is_news = self.failed.is_empty();
        for (key, at) in named {
            let failed = (at, SharedString::from(why.clone()));
            match self.failed.get_mut(&key) {
                Some(own) if own.0 >= at => {}
                Some(own) => *own = failed,
                None => drop(self.failed.insert(key.clone(), failed)),
            }
            self.changed.entry(key).or_insert(at);
        }
        if is_news {
            self.tell(why, cx);
        }
    }

    /// Why something written here is not saved, where its last save failed.
    pub fn unsaved(&self) -> Option<SharedString> {
        self.failed.values().next().map(|(_, why)| why.clone())
    }

    /// A draft as the other devices get it: what this one saves of it, or when it was cleared.
    fn entry(&self, key: &Key) -> Option<Entry> {
        let draft = self.unsent(key);
        if let Some(saved) = draft.and_then(|draft| Saved::of(key, &draft, self.place(key))) {
            return Some(Entry::of(saved));
        }
        let cleared = self.cleared.get(key).copied()?;
        Some(Entry::cleared(key.clone(), cleared))
    }

    /// Shows a draft as another device left it, or put together with what was written and attached
    /// here. A new chat open here keeps the computer, folder and settings chosen here.
    fn take(&mut self, entry: Entry, now: Taken, cx: &mut Context<Self>) {
        let key = entry.key.clone();
        // What is on its way from here is a message's by now, and only what follows it is shown.
        let now = self.going.without(&key, now);
        let scope = self.open.as_ref().filter(|(open, _)| *open == key);
        let scope = scope.map(|(_, scope)| scope.clone());
        let place = entry.said.as_ref().and_then(|said| said.place.clone());
        let theirs = entry.draft().map(|draft| draft.content);
        let local = self.held.get(&key).map(|draft| draft.content.clone());
        let base = match now.merged {
            true => local.or_else(|| theirs.clone()),
            false => theirs.clone(),
        }
        .unwrap_or_default();
        // Mentions chosen under another account or folder, or for the other of two texts, are
        // chosen again, as when a chat opens.
        let mentions = match &scope {
            Some(scope) if *scope != base.scope => Vec::new(),
            _ => base.mentions.clone(),
        };
        let theirs = theirs.iter().flat_map(|draft| &draft.mentions);
        let again = base.mentions.iter().chain(theirs).filter(|mention| {
            let mut chosen = mentions.iter();
            !chosen.any(|chosen| chosen.token == mention.token)
        });
        let mut stale = base.stale.clone();
        stale.extend(again.map(|mention| mention.token.clone()));
        let content = Content {
            text: now.text,
            images: now.images,
            stale,
            scope: match mentions.is_empty() {
                true => scope.clone().unwrap_or_default(),
                false => base.scope,
            },
            mentions,
        }
        .kept();
        let (title, filled) = (content.title(), !content.is_empty());
        if filled {
            let draft = Draft {
                content,
                updated_at: now.updated_at,
            };
            self.held.insert(key.clone(), draft);
            self.cleared.remove(&key);
        } else {
            self.held.remove(&key);
            if !self.going.has(&key) {
                self.cleared.insert(key.clone(), now.updated_at);
            }
        }
        self.save_soon(&key, now.updated_at, cx);
        if scope.is_some() {
            self.name(&key, title, filled, cx);
            cx.emit(Told::Changed);
            return;
        }
        let Some(id) = key.scratch_id().map(|id| SharedString::from(id.to_owned())) else {
            return;
        };
        let next = self.next.clone();
        let known = next.read(cx).scratches().iter();
        let known = known.clone().find(|scratch| scratch.id == id).cloned();
        if !filled {
            self.places.remove(&key);
            next.update(cx, |next, cx| next.drop_scratch(&id, cx));
            return;
        }
        // Another device's choices follow its text, as far as nothing here was put with it.
        let place = place.filter(|_| known.is_none() || !now.merged);
        let row = |mut scratch: Scratch| {
            (scratch.title, scratch.filled) = (title, true);
            scratch
        };
        let scratch = match (known, place) {
            (Some(known), Some(place)) => row(Scratch {
                balanced: known.balanced,
                ..place.scratch(id.clone(), &Content::default())
            }),
            (Some(known), None) => row(known),
            (None, Some(place)) => row(place.scratch(id.clone(), &Content::default())),
            // One whose place this version cannot read waits for a device that can.
            (None, None) => return,
        };
        self.places.insert(key, Place::of(&scratch));
        next.update(cx, |next, cx| {
            next.restore(vec![scratch.clone()], cx);
            next.change_scratch(&id, |known| *known = scratch, cx);
        });
    }

    /// Stamps a draft again as it is, for the others to take it with an image it now names.
    fn restamp(&mut self, key: &Key, updated_at: Millis, cx: &mut Context<Self>) {
        if let Some(draft) = self.held.get_mut(key) {
            draft.updated_at = updated_at;
            self.save_soon(key, updated_at, cx);
        }
    }

    /// The store holds a draft of this device's, which its saved copy then tells.
    fn agrees(&mut self, key: &Key, cx: &mut Context<Self>) {
        let unsent = self.unsent(key).map(|draft| draft.updated_at);
        let at = known_at(unsent, self.cleared.get(key).copied());
        self.save_soon(key, at, cx);
    }

    /// The relay's drafts store as the relay last named it.
    fn found(&mut self, store: Option<Store>, cx: &mut Context<Self>) {
        if self.store == store {
            return;
        }
        // It may have an image this device lacks.
        if self.store.is_none() {
            Images::of(cx).update(cx, |images, cx| images.look_again(cx));
        }
        self.store = store;
        self.exchange_now(cx);
    }
}

/// What was typed while the saved copy was read, after what that holds.
fn after(saved: Content, typed: Content) -> Content {
    let chosen = typed.mentions.into_iter().map(|mention| mention.token);
    let stale = saved.stale.into_iter().chain(typed.stale).chain(chosen);
    Content {
        text: merge::texts(None, &saved.text, &typed.text).into(),
        images: saved.images.into_iter().chain(typed.images).collect(),
        mentions: saved.mentions,
        stale: stale.collect(),
        scope: saved.scope,
    }
}

#[cfg(test)]
mod tests;
