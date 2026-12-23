//! Devices that exchange drafts through a relay's store (relay/drafts.ts) and its image store
//! (relay/images.ts), both played in memory, over a clock a test moves.
use super::*;
use crate::composer::drafts::saved::{
    Change, Cleared, Content, Draft, File, Saved, known_at, next_stamp,
};
use futures::{FutureExt, future::LocalBoxFuture};
use gpui_kit::TestAppContext;
use serde_json::json;
use std::cell::{Cell, RefCell};

const START: Millis = 1_796_904_000_000;
const DAY: Millis = 24 * 60 * 60_000;
const LOST: &str = "Relay connection lost.";

/// The time all of them share, but for how far each one's own clock is off.
fn time(cx: &App) -> Millis {
    thread_local!(static BEGAN: Cell<Option<std::time::Instant>> = const { Cell::new(None) });
    let now = cx.background_executor().now();
    let began = BEGAN.get().unwrap_or(now);
    BEGAN.set(Some(began));
    START + now.saturating_duration_since(began).as_millis() as Millis
}

fn image(name: &str) -> Attached {
    let of = |at: usize| name.as_bytes()[at % name.len()] % 16;
    let hash: String = (0..64).map(|at| format!("{:x}", of(at))).collect();
    Attached {
        id: crate::model::new_id(),
        name: name.to_owned().into(),
        media_type: "image/png".into(),
        hash: hash.into(),
        bytes: 8,
    }
}

fn names(images: &Value) -> Vec<String> {
    let images = images.as_array().into_iter().flatten();
    let names = images.map(|image| image["name"].as_str().unwrap().to_owned());
    names.collect()
}

struct Relay {
    id: String,
    revision: u64,
    held: BTreeMap<String, (Value, u64)>,
    /// Whether it keeps the images drafts name, and when each came or stopped being named.
    pictures: bool,
    images: HashMap<String, Millis>,
}

impl Relay {
    fn new(pictures: bool) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            id: crate::model::new_id().into(),
            revision: 0,
            held: BTreeMap::new(),
            pictures,
            images: HashMap::new(),
        }))
    }

    fn store(&self) -> Store {
        Store {
            id: self.id.clone().into(),
            revision: self.revision,
            images: self.pictures,
        }
    }

    fn answer(&self, since: u64, also: &[String]) -> Answer {
        let held = self.held.iter();
        let moved = held.filter(|(key, (_, at))| *at > since || also.contains(key));
        Answer {
            id: self.id.clone().into(),
            revision: self.revision,
            drafts: moved.map(|(_, (entry, _))| entry.clone()).collect(),
        }
    }

    fn drafts(&self) -> Value {
        self.answer(0, &[]).drafts
    }

    fn write(&mut self, drafts: Vec<Value>, since: u64, now: Millis) -> Answer {
        let mut changed: BTreeMap<String, Value> = BTreeMap::new();
        let mut asked = Vec::new();
        for mut sent in drafts {
            let base = sent.as_object_mut().unwrap().remove("base");
            let base = base.and_then(|base| base.as_i64()).unwrap_or(-1);
            let key = sent["key"].as_str().unwrap().to_owned();
            assert!(Key::read(&key).is_some_and(|key| key.is_shared()));
            asked.push(key.clone());
            let held = self.held.get(&key).map(|(entry, _)| entry);
            let current = changed.get(&key).or(held).cloned();
            let known = current.as_ref().and_then(|held| held.get("images"));
            let images = sent.get("images").or(known).cloned();
            let some = images.as_ref().and_then(Value::as_array);
            let mut entry = match some.is_some_and(|images| !images.is_empty()) {
                false if sent["cleared"] == true => {
                    json!({ "key": key, "updatedAt": sent["updatedAt"], "cleared": true })
                }
                _ => sent,
            };
            if let Some(images) = images {
                entry["images"] = images;
            }
            let at = |entry: &Value| entry["updatedAt"].as_i64().unwrap();
            let last = current.as_ref().map_or(-1, at);
            let seen = current.is_none() || last <= base;
            if current.as_ref() != Some(&entry) && seen && at(&entry) > last {
                changed.insert(key, entry);
            }
        }
        if !changed.is_empty() {
            self.revision += 1;
        }
        for (key, entry) in changed {
            let hashes = |entry: &Value| -> Vec<String> {
                let images = entry["images"].as_array().into_iter().flatten();
                let hashes = images.map(|image| image["hash"].as_str().unwrap().to_owned());
                hashes.collect()
            };
            let stays = hashes(&entry);
            let before = self.held.insert(key, (entry, self.revision));
            for gone in before.map_or(vec![], |(before, _)| hashes(&before)) {
                if !stays.contains(&gone) {
                    self.images.entry(gone).and_modify(|at| *at = now);
                }
            }
        }
        self.answer(since, &asked)
    }

    /// Lets go of the images no draft has named for a day.
    fn sweep(&mut self, now: Millis) {
        let drafts = self.drafts().to_string();
        self.images
            .retain(|hash, at| drafts.contains(&**hash) || now - *at <= DAY);
    }
}

type Uploads = Rc<dyn Fn(AsyncApp) -> LocalBoxFuture<'static, Result<(), Failure>>>;
type Arrived = Box<dyn FnOnce(&mut App)>;
type Meanwhile = Box<dyn FnOnce(AsyncApp) -> LocalBoxFuture<'static, ()>>;

/// A device as the window is one: its drafts, what it saves of them, and their exchange.
struct Own {
    relay: Rc<RefCell<Relay>>,
    skew: Millis,
    drafts: RefCell<BTreeMap<Key, Draft>>,
    cleared: RefCell<BTreeMap<Key, Millis>>,
    /// The store as its last answer named it, which a poll of the relay brings up to date.
    named: RefCell<Option<Store>>,
    online: Cell<bool>,
    /// The relay takes what it is sent, and its answer never arrives.
    loses_answers: Cell<bool>,
    /// Runs while a write is on its way, once.
    meanwhile: RefCell<Option<Meanwhile>>,
    /// Runs while an image is on its way, which fails where this does.
    uploading: RefCell<Option<Uploads>>,
    /// Runs as the relay took one, before this device hears of it, once.
    arrived: RefCell<Option<Arrived>>,
    /// The relay never answers which images it lacks.
    unanswered: Cell<bool>,
    /// The images it sent, by name, whether they arrived or not.
    uploads: RefCell<Vec<String>>,
    exchange: RefCell<Option<Entity<Exchange>>>,
}

#[derive(Clone)]
struct Own_(Rc<Own>);

impl std::ops::Deref for Own_ {
    type Target = Own;

    fn deref(&self) -> &Own {
        &self.0
    }
}

fn chat() -> Key {
    Key::chat("00000000-0000-4000-8000-000000000001")
}

fn device(relay: &Rc<RefCell<Relay>>, skew: Millis, cx: &mut TestAppContext) -> Own_ {
    let own = Own_(Rc::new(Own {
        relay: relay.clone(),
        skew,
        drafts: RefCell::default(),
        cleared: RefCell::default(),
        named: RefCell::default(),
        online: Cell::new(true),
        loses_answers: Cell::default(),
        meanwhile: RefCell::default(),
        uploading: RefCell::default(),
        arrived: RefCell::default(),
        unanswered: Cell::default(),
        uploads: RefCell::default(),
        exchange: RefCell::default(),
    }));
    let device = Rc::new(own.clone());
    *own.exchange.borrow_mut() = Some(cx.update(|cx| Exchange::new(device, cx)));
    own
}

impl Own_ {
    fn exchange(&self) -> Entity<Exchange> {
        self.exchange.borrow().clone().unwrap()
    }

    fn text(&self) -> String {
        let drafts = self.drafts.borrow();
        let draft = drafts.get(&chat());
        draft.map_or(String::new(), |draft| draft.content.text.to_string())
    }

    fn images(&self) -> Vec<String> {
        let drafts = self.drafts.borrow();
        let images = drafts.get(&chat()).map(|draft| json!(draft.content.images));
        names(&images.unwrap_or_default())
    }

    fn put(&self, change: impl FnOnce(&mut Content), cx: &mut App) {
        let key = chat();
        let held = self.drafts.borrow().get(&key).cloned();
        let cleared = self.cleared.borrow().get(&key).copied();
        let known = known_at(held.as_ref().map(|draft| draft.updated_at), cleared);
        let updated_at = next_stamp(known, self.now(cx));
        let had = held.is_some();
        let mut content = held.unwrap_or_default().content;
        change(&mut content);
        if !content.is_empty() {
            let draft = Draft {
                content,
                updated_at,
            };
            self.drafts.borrow_mut().insert(key.clone(), draft);
        } else if had {
            self.drafts.borrow_mut().remove(&key);
            self.cleared.borrow_mut().insert(key.clone(), updated_at);
        }
        self.exchange()
            .update(cx, |exchange, cx| exchange.change(&key, updated_at, cx));
    }

    fn write(&self, text: &str, cx: &mut App) {
        self.put(|content| content.text = text.to_owned().into(), cx);
    }

    fn attach(&self, name: &str, cx: &mut App) {
        self.put(|content| content.images.push(image(name)), cx);
    }

    fn remove(&self, name: &str, cx: &mut App) {
        self.put(
            |content| content.images.retain(|image| image.name != name),
            cx,
        );
    }

    /// Its message goes out, or it is discarded.
    fn sends(&self, cx: &mut App) {
        self.put(|content| *content = Content::default(), cx);
    }

    fn begin(&self, polled: bool, cx: &mut App) -> oneshot::Receiver<()> {
        if polled {
            let store = self.relay.borrow().store();
            *self.named.borrow_mut() = Some(store);
        }
        self.exchange().update(cx, |exchange, _| exchange.run())
    }

    /// Runs one exchange, and what follows from it at once.
    fn run(&self, cx: &mut TestAppContext) {
        drop(cx.update(|cx| self.begin(true, cx)));
        cx.run_until_parked();
    }

    /// The app closes and opens again with what it saved.
    fn restart(&self, cx: &mut App) {
        let exchange = self.exchange();
        let agreed = |key: &Key| exchange.read(cx).agreed(key).cloned().unwrap_or_default();
        let shared = |key: &Key| {
            let known = exchange.read(cx).agreed(key);
            known.map(|version| version.updated_at)
        };
        let drafts = self.drafts.borrow_mut().clone();
        let drafts = drafts.iter().map(|(key, draft)| {
            let saved = Saved::of(key, draft, None).unwrap();
            let saved = Saved {
                shared: shared(key),
                shared_images: agreed(key).images.unwrap_or_default(),
                ..saved
            };
            (key.clone(), saved)
        });
        let cleared = self.cleared.borrow().clone();
        let cleared = cleared.iter().map(|(key, updated_at)| {
            let cleared = Cleared {
                key: key.clone(),
                updated_at: *updated_at,
                shared: shared(key),
            };
            (key.clone(), cleared)
        });
        let now = time(cx);
        let file = File {
            drafts: drafts.collect(),
            cleared: cleared.collect(),
        };
        let file = File::read(&file.write(now), now);
        let held = file.drafts.iter();
        let held = held.map(|(key, saved)| (key.clone(), saved.draft.clone()));
        *self.drafts.borrow_mut() = held.collect();
        let gone = file.cleared.iter();
        *self.cleared.borrow_mut() = gone
            .map(|(key, cleared)| (key.clone(), cleared.updated_at))
            .collect();
        let next = Exchange::new(Rc::new(self.clone()), cx);
        next.update(cx, |next, _| {
            next.restore(file.drafts.values(), file.cleared.values());
        });
        *self.exchange.borrow_mut() = Some(next);
    }
}

impl Device for Own_ {
    fn now(&self, cx: &App) -> Millis {
        time(cx) + self.skew
    }

    fn store(&self, _: &App) -> Option<Store> {
        self.named.borrow().clone().filter(|_| self.online.get())
    }

    fn read(&self, since: u64, _: &mut App) -> Task<Result<Answer, String>> {
        if !self.online.get() {
            return Task::ready(Err(LOST.into()));
        }
        let relay = self.relay.borrow();
        *self.named.borrow_mut() = Some(relay.store());
        Task::ready(Ok(relay.answer(since, &[])))
    }

    fn write(&self, since: u64, drafts: Vec<Value>, cx: &mut App) -> Task<Result<Answer, String>> {
        let own = self.clone();
        cx.spawn(async move |cx| {
            let meanwhile = own.meanwhile.borrow_mut().take();
            if let Some(meanwhile) = meanwhile {
                meanwhile(cx.clone()).await;
            }
            if !own.online.get() {
                return Err(LOST.into());
            }
            let now = cx.update(|cx| time(cx));
            let answer = own.relay.borrow_mut().write(drafts, since, now);
            if own.loses_answers.get() {
                return Err(LOST.into());
            }
            *own.named.borrow_mut() = Some(own.relay.borrow().store());
            Ok(answer)
        })
    }

    fn keys(&self, _: &App) -> Vec<Key> {
        let (drafts, cleared) = (self.drafts.borrow(), self.cleared.borrow());
        drafts.keys().chain(cleared.keys()).cloned().collect()
    }

    fn entry(&self, key: &Key, _: &App) -> Option<Entry> {
        if let Some(draft) = self.drafts.borrow().get(key) {
            return Saved::of(key, draft, None).map(Entry::of);
        }
        let at = self.cleared.borrow().get(key).copied()?;
        Some(Entry::cleared(key.clone(), at))
    }

    fn take(&self, entry: Entry, now: Taken, _: &mut App) {
        let content = Content {
            text: now.text,
            images: now.images,
            ..Content::default()
        };
        if content.is_empty() {
            self.drafts.borrow_mut().remove(&entry.key);
            self.cleared.borrow_mut().insert(entry.key, now.updated_at);
        } else {
            let draft = Draft {
                content,
                updated_at: now.updated_at,
            };
            self.drafts.borrow_mut().insert(entry.key, draft);
        }
    }

    fn agreed(&self, _: &Key, _: &mut App) {}

    fn pictured(&self, _: &App) -> Vec<Key> {
        let drafts = self.drafts.borrow();
        let pictured = drafts
            .iter()
            .filter(|(_, draft)| !draft.content.images.is_empty());
        pictured.map(|(key, _)| key.clone()).collect()
    }

    fn restamp(&self, key: &Key, updated_at: Millis, _: &mut App) {
        self.drafts.borrow_mut().get_mut(key).unwrap().updated_at = updated_at;
    }

    fn lacking(
        &self,
        hashes: Vec<SharedString>,
        cx: &mut App,
    ) -> Task<Result<HashSet<SharedString>, String>> {
        if self.unanswered.get() {
            return cx.spawn(async |_| futures::future::pending().await);
        }
        if !self.online.get() {
            return Task::ready(Err(LOST.into()));
        }
        let relay = self.relay.borrow();
        let lacking = hashes
            .into_iter()
            .filter(|hash| !relay.images.contains_key(&**hash));
        Task::ready(Ok(lacking.collect()))
    }

    fn upload(&self, image: Attached, cx: &mut App) -> Task<Result<(), Failure>> {
        let own = self.clone();
        own.uploads.borrow_mut().push(image.name.to_string());
        cx.spawn(async move |cx| {
            let uploading = own.uploading.borrow().clone();
            if let Some(uploading) = uploading {
                uploading(cx.clone()).await?;
            }
            if !own.online.get() {
                return Err(Failure::Lost);
            }
            let now = cx.update(|cx| time(cx));
            own.relay
                .borrow_mut()
                .images
                .insert(image.hash.to_string(), now);
            let arrived = own.arrived.borrow_mut().take();
            if let Some(arrived) = arrived {
                cx.update(arrived);
            }
            Ok(())
        })
    }
}

/// Lets `ms` go by, and all that falls due in it happen in its turn.
fn pass(ms: Millis, cx: &mut TestAppContext) {
    cx.executor()
        .advance_clock(Duration::from_millis(ms as u64));
    cx.run_until_parked();
}

/// Uploads that wait until the test lets the last one arrive.
fn held_uploads(own: &Own_) -> Rc<RefCell<Option<oneshot::Sender<()>>>> {
    let arrive = Rc::new(RefCell::new(None));
    let waits = arrive.clone();
    let uploading: Uploads = Rc::new(move |_| {
        let (sender, arrives) = oneshot::channel();
        *waits.borrow_mut() = Some(sender);
        async move { arrives.await.map_err(|_| Failure::Lost) }.boxed_local()
    });
    *own.uploading.borrow_mut() = Some(uploading);
    arrive
}

fn arrives(arrive: &Rc<RefCell<Option<oneshot::Sender<()>>>>, cx: &mut TestAppContext) {
    let _ = arrive.borrow_mut().take().unwrap().send(());
    cx.run_until_parked();
}

macro_rules! at {
    ($cx:ident, $own:ident . $method:ident ( $($argument:expr),* )) => {
        $cx.update(|cx| $own.$method($($argument,)* cx))
    };
}

// After the macro, which reaches only what follows it.
mod images;
mod simulation;
mod texts;
