//! Unsent drafts between this device and the others of its workspace, through the relay's drafts
//! store (relay/drafts.ts), as every device exchanges them (src/lib/draft-exchange.ts). The store
//! takes a draft only from a device that had seen the one it replaces, so every version of a draft
//! follows the one before it. A device that had not shows what another wrote together with its own
//! (merge.rs) and sends that: text written on two devices at once is never lost on either.
//!
//! The images of a draft go through the relay's image store. A device puts each there before it
//! names it to the others, so that none shows one it cannot read, and the text waits for none.
//! Until then an image is this device's own, which nothing the others do to its draft takes away.
use super::{
    merge,
    saved::{Cleared, Entry, Key, Saved, next_stamp},
};
use crate::{composer::images::Attached, format::Millis};
use futures::{
    StreamExt,
    channel::{mpsc, oneshot},
};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, SharedString, Task, WeakEntity};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    rc::Rc,
    time::Duration,
};

/// How long writing goes on before the other devices see it.
const SOON: Millis = 1000;
/// How soon a failure is tried again.
const LATER: Millis = 10_000;
/// How long an image that keeps failing waits at most before it is tried again.
const LONGEST: Millis = 10 * 60_000;
/// How long an image counts as held by the relay before a draft names it there. The relay lets go
/// of one nothing names a day after it came, such as while this computer sleeps.
const HELD: Millis = 60 * 60_000;

/// The relay's drafts store: which one it is, a revision that moves with each change, and whether
/// the relay keeps the images its drafts name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    pub id: SharedString,
    pub revision: u64,
    pub images: bool,
}

/// Where the store stands, and the drafts it was asked for.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Answer {
    pub id: SharedString,
    pub revision: u64,
    #[serde(default)]
    pub drafts: Value,
}

/// A version of a draft: when it was written, with its text and its images' ids unless this device
/// no longer knows them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Version {
    pub updated_at: Millis,
    pub text: Option<SharedString>,
    pub images: Option<Vec<SharedString>>,
}

/// A draft another device changed, as this one shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    pub text: SharedString,
    pub images: Vec<Attached>,
    pub updated_at: Millis,
    /// Put together with what was here, which the others get in turn.
    pub merged: bool,
}

/// Why an image did not reach the relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Lost,
    /// Trying again changes nothing.
    Refused,
}

/// What the exchange reads and changes on the device it runs on.
pub trait Device: 'static {
    fn now(&self, cx: &App) -> Millis;
    /// The relay's drafts store as its last answer named it, while this device reaches one.
    fn store(&self, cx: &App) -> Option<Store>;
    /// The drafts that changed after a revision of the store.
    fn read(&self, since: u64, cx: &mut App) -> Task<Result<Answer, String>>;
    /// Sends drafts. The answer also holds those that changed after `since`, and all it was sent.
    fn write(&self, since: u64, drafts: Vec<Value>, cx: &mut App) -> Task<Result<Answer, String>>;
    /// The drafts this device has, and those it knows to have been cleared.
    fn keys(&self, cx: &App) -> Vec<Key>;
    /// A draft as it is here, with every image it has, or when it was cleared; none where this
    /// device never had it.
    fn entry(&self, key: &Key, cx: &App) -> Option<Entry>;
    /// Shows a draft another device changed.
    fn take(&self, entry: Entry, now: Taken, cx: &mut App);
    /// The store holds a draft of this device's, which its saved copy then tells.
    fn agreed(&self, key: &Key, cx: &mut App);
    /// The drafts here that have images.
    fn pictured(&self, cx: &App) -> Vec<Key>;
    /// Stamps a draft again as it is, for the others to take it with an image it now names.
    fn restamp(&self, key: &Key, updated_at: Millis, cx: &mut App);
    /// Which of these images the relay does not hold, all by hash.
    fn lacking(
        &self,
        hashes: Vec<SharedString>,
        cx: &mut App,
    ) -> Task<Result<HashSet<SharedString>, String>>;
    /// Puts an image of a draft here on the relay.
    fn upload(&self, image: Attached, cx: &mut App) -> Task<Result<(), Failure>>;
}

/// When an image that failed goes again, and how long it waited for that.
#[derive(Clone, Copy)]
struct Rest {
    /// None for one the relay refused.
    until: Option<Millis>,
    pause: Millis,
}

/// What lets nothing of an exchange go on: its window or its workspace has gone, or the relay
/// did not answer.
type Stopped = String;

/// The exchange of one workspace's drafts. Whatever of it is under way ends with it.
pub struct Exchange {
    device: Rc<dyn Device>,
    /// Drafts changed here that the store has not taken, with the time of each change.
    changed: BTreeMap<Key, Millis>,
    /// The version of each draft the store was last known to hold.
    agreed: HashMap<Key, Version>,
    /// Versions sent to it whose arrival is not known: an answer can be lost on its way.
    sent: HashMap<Key, Vec<Version>>,
    /// The store as this device last read it, by its id and revision, unless it has to compare all
    /// of it with its drafts.
    store: Option<(SharedString, u64)>,
    line: mpsc::UnboundedSender<oneshot::Sender<()>>,
    timer: Option<Task<()>>,
    /// Whether the relay this exchange reached keeps the images of drafts.
    pictures: bool,
    /// Images of drafts here, by id: when those whose draft may not name them there yet were found
    /// or put on the relay, those on their way, one after another, and when those that failed go
    /// again.
    there: HashMap<SharedString, Millis>,
    going: HashSet<SharedString>,
    resting: HashMap<SharedString, Rest>,
    uploads: mpsc::UnboundedSender<Attached>,
    picture_timer: Option<(Millis, Task<()>)>,
    _works: [Task<()>; 2],
}

fn ids(images: &[Attached]) -> Vec<SharedString> {
    images.iter().map(|image| image.id.clone()).collect()
}

/// Whether two versions name the same images; one that names none says the same as one without a
/// word of them.
fn same(a: Option<&Vec<SharedString>>, b: Option<&Vec<SharedString>>) -> bool {
    let list = |ids: Option<&Vec<SharedString>>| ids.cloned().unwrap_or_default();
    list(a) == list(b)
}

impl Exchange {
    pub fn new(device: Rc<dyn Device>, cx: &mut App) -> Entity<Self> {
        let (line, mut asked) = mpsc::unbounded::<oneshot::Sender<()>>();
        let (uploads, mut images) = mpsc::unbounded::<Attached>();
        cx.new(|cx: &mut Context<Self>| {
            let exchanging = cx.spawn(async move |own, cx| {
                while let Some(done) = asked.next().await {
                    if exchange(&own, cx).await.is_err() {
                        // What did not come in or go out does with the next one, or in a while.
                        let _ = own.update(cx, |own, cx| own.wait(LATER, cx));
                    }
                    let _ = done.send(());
                }
            });
            let uploading = cx.spawn(async move |own, cx| {
                while let Some(image) = images.next().await {
                    if upload(&own, image, cx).await.is_err() {
                        break;
                    }
                }
            });
            Self {
                device,
                changed: BTreeMap::new(),
                agreed: HashMap::new(),
                sent: HashMap::new(),
                store: None,
                line,
                timer: None,
                pictures: false,
                there: HashMap::new(),
                going: HashSet::new(),
                resting: HashMap::new(),
                uploads,
                picture_timer: None,
                _works: [exchanging, uploading],
            }
        })
    }

    /// Takes what changed elsewhere and sends what changed here, after any exchange under way.
    /// What it answers ends with that.
    pub fn run(&mut self) -> oneshot::Receiver<()> {
        self.timer = None;
        let (done, over) = oneshot::channel();
        let _ = self.line.unbounded_send(done);
        over
    }

    fn wait(&mut self, ms: Millis, cx: &mut Context<Self>) {
        if self.timer.is_none() {
            self.timer = Some(cx.spawn(async move |own, cx| {
                sleep(ms, cx).await;
                let _ = own.update(cx, |own, _| drop(own.run()));
            }));
        }
    }

    /// The version of a draft the store was last known to hold.
    pub fn agreed(&self, key: &Key) -> Option<&Version> {
        self.agreed.get(key)
    }

    /// Goes on from a copy saved on this device, which tells what the store was known to hold.
    pub fn restore<'a>(
        &mut self,
        drafts: impl IntoIterator<Item = &'a Saved>,
        cleared: impl IntoIterator<Item = &'a Cleared>,
    ) {
        let mut known = |key: &Key, shared: Option<Millis>, own: Millis, text, images| {
            if let Some(updated_at) = shared {
                let text = (updated_at == own).then_some(text);
                let version = Version {
                    updated_at,
                    text,
                    images,
                };
                self.agree(key, version);
            }
        };
        for saved in drafts {
            let (at, text) = (saved.draft.updated_at, saved.draft.content.text.clone());
            let images = Some(saved.shared_images.clone());
            known(&saved.key, saved.shared, at, text, images);
        }
        for gone in cleared {
            known(&gone.key, gone.shared, gone.updated_at, "".into(), None);
        }
    }

    /// A draft changed here: the other devices see it within a second or two.
    pub fn change(&mut self, key: &Key, at: Millis, cx: &mut Context<Self>) {
        if key.is_shared() {
            self.changed.insert(key.clone(), at);
            self.wait(SOON, cx);
        }
    }

    /// The store was known to hold this version of a draft, which what is written here follows.
    fn agree(&mut self, key: &Key, version: Version) {
        if let Some(sent) = self.sent.get_mut(key) {
            sent.retain(|sent| sent.updated_at > version.updated_at);
            if sent.is_empty() {
                self.sent.remove(key);
            }
        }
        self.agreed.insert(key.clone(), version);
    }

    /// Whether a draft names an image to the others: it did already, or the relay holds it.
    fn names(&self, key: &Key, image: &Attached, cx: &App) -> bool {
        if !self.pictures {
            return false;
        }
        let found = self.there.get(&image.id);
        if found.is_some_and(|at| self.device.now(cx) - at < HELD) {
            return true;
        }
        let known = self.agreed.get(key).and_then(|last| last.images.as_ref());
        known.is_some_and(|ids| ids.contains(&image.id))
    }

    /// A draft as the others get it: without the images the relay does not have yet, or keep.
    fn shared(&self, key: &Key, cx: &App) -> Option<Entry> {
        let mut entry = self.device.entry(key, cx)?;
        let mut images = entry.images.take().unwrap_or_default();
        images.retain(|image| self.names(key, image, cx));
        let speaks = !entry.text().is_empty() || !images.is_empty();
        Some(Entry {
            images: self.pictures.then_some(images),
            said: entry.said.filter(|_| speaks),
            ..entry
        })
    }

    /// Takes the drafts the store answered with, and tells which they were and of when.
    fn take(&mut self, answer: Answer, cx: &mut Context<Self>) -> HashMap<Key, Millis> {
        let entries = Entry::read_all(&answer.drafts);
        self.store = Some((answer.id, answer.revision));
        let held = entries
            .iter()
            .map(|entry| (entry.key.clone(), entry.updated_at));
        let held = held.collect();
        for entry in entries {
            self.take_entry(entry, cx);
        }
        held
    }

    fn take_entry(&mut self, entry: Entry, cx: &mut Context<Self>) {
        let (key, updated_at) = (entry.key.clone(), entry.updated_at);
        let last = self.agreed.get(&key).cloned();
        // This device had this version, or one that came after it.
        if last
            .as_ref()
            .is_some_and(|last| updated_at <= last.updated_at)
        {
            return;
        }
        let device = self.device.clone();
        let theirs: SharedString = entry.text().to_owned().into();
        // What it says of images, unless its writer or the relay knows of none in drafts.
        let pictured = entry.images.as_ref().filter(|_| self.pictures);
        let named = pictured.map(|images| ids(images));
        let local = device.entry(&key, cx);
        let here = local.as_ref().and_then(|local| local.images.clone());
        let here = here.unwrap_or_default();
        // One it names is told, also where this device never heard that the relay took its word.
        let told = |image: &Attached| {
            let named = named.as_ref().is_some_and(|ids| ids.contains(&image.id));
            named || self.names(&key, image, cx)
        };
        let (mine, untold): (Vec<_>, Vec<_>) = here.into_iter().partition(|image| told(image));
        // Two devices can write at the same time, by clocks that are behind what both had seen.
        let own = self.sent.get(&key).is_some_and(|sent| {
            sent.iter().any(|version| {
                version.updated_at == updated_at
                    && version.text.as_ref() == Some(&theirs)
                    && same(version.images.as_ref(), named.as_ref())
            })
        });
        let known = last.as_ref().and_then(|last| last.images.clone());
        let version = Version {
            updated_at,
            text: Some(theirs.clone()),
            images: named.clone().or(known.clone()),
        };
        if !own {
            // The relay takes a version only over the one it names, so none this device sent before
            // another's can be taken any more: one like it is another device's too.
            self.sent.remove(&key);
        }
        self.agree(&key, version);
        let written = local.as_ref().map(|local| local.updated_at);
        if own {
            device.agreed(&key, cx);
            // Written on since, and not taken then.
            if let Some(written) = written.filter(|written| *written > updated_at) {
                self.change(&key, written, cx);
            }
            return;
        }
        let mine_text = local.as_ref().map_or("", Entry::text);
        let before = match &last {
            Some(last) => last.text.as_deref(),
            None => Some(""),
        };
        let text: SharedString = merge::texts(before, &theirs, mine_text).into();
        let mut images = match pictured {
            Some(theirs) => {
                let had = if last.is_some() { known } else { Some(vec![]) };
                merge::images(had.as_deref(), theirs, &mine)
            }
            None => mine,
        };
        let is_merged = text != theirs || !same(Some(&ids(&images)), named.as_ref());
        let at = if is_merged {
            let known = updated_at.max(written.unwrap_or(-1));
            next_stamp(known, device.now(cx))
        } else {
            self.changed.remove(&key);
            updated_at
        };
        // Images the others were never told of stay here, whatever they did to the draft.
        images.extend(untold);
        let taken = Taken {
            text,
            images,
            updated_at: at,
            merged: is_merged,
        };
        device.take(entry, taken, cx);
        if is_merged {
            self.change(&key, at, cx);
        }
    }

    /// Has a draft whose version there does not name an image the relay holds go again.
    fn name_again(&mut self, cx: &mut Context<Self>) {
        let device = self.device.clone();
        for key in device.pictured(cx) {
            let (Some(entry), Some(last)) = (self.shared(&key, cx), self.agreed.get(&key)) else {
                continue;
            };
            let named = last.images.clone().unwrap_or_default();
            let told = entry.images.is_none_or(|images| {
                let mut images = images.iter();
                images.all(|image| named.contains(&image.id))
            });
            if entry.updated_at > last.updated_at || told {
                continue;
            }
            let at = next_stamp(entry.updated_at, device.now(cx));
            device.restamp(&key, at, cx);
            self.changed.insert(key, at);
        }
    }

    fn offer_again(&mut self, ms: Millis, cx: &mut Context<Self>) {
        let at = self.device.now(cx) + ms;
        if self
            .picture_timer
            .as_ref()
            .is_some_and(|(due, _)| at >= *due)
        {
            return;
        }
        let waits = cx.spawn(async move |own, cx| {
            sleep(ms, cx).await;
            let _ = own.update(cx, |own, _| {
                own.picture_timer = None;
                drop(own.run());
            });
        });
        self.picture_timer = Some((at, waits));
    }
}

async fn sleep(ms: Millis, cx: &AsyncApp) {
    let ms = Duration::from_millis(ms.max(0) as u64);
    cx.background_executor().timer(ms).await;
}

type Own = WeakEntity<Exchange>;

fn on<T>(
    own: &Own,
    cx: &mut AsyncApp,
    does: impl FnOnce(&mut Exchange, &mut Context<Exchange>) -> T,
) -> Result<T, Stopped> {
    own.update(cx, does).map_err(|gone| gone.to_string())
}

async fn exchange(own: &Own, cx: &mut AsyncApp) -> Result<(), Stopped> {
    let Some(found) = on(own, cx, |own, cx| own.device.store(cx))? else {
        return Ok(());
    };
    let read = on(own, cx, |own, _| {
        own.pictures = found.images;
        let read = own.store.as_ref();
        read.filter(|(id, _)| *id == found.id)
            .map(|(_, revision)| *revision)
    })?;
    let mut whole = read.is_none();
    if read != Some(found.revision) {
        let since = read.unwrap_or(0);
        let answer = on(own, cx, |own, cx| own.device.read(since, cx))?;
        let mut answer = answer.await?;
        // A relay put back on a backup of its data went back: all of it is compared again.
        if !whole && (answer.id != found.id || answer.revision < since) {
            whole = true;
            answer = on(own, cx, |own, cx| own.device.read(0, cx))?.await?;
        }
        on(own, cx, |own, cx| {
            let held = own.take(answer, cx);
            if !whole {
                return;
            }
            let device = own.device.clone();
            for key in device.keys(cx).into_iter().filter(Key::is_shared) {
                let entry = device.entry(&key, cx);
                let at = entry.map_or(-1, |entry| entry.updated_at);
                if held.get(&key).copied().unwrap_or(-1) < at {
                    own.changed.insert(key, at);
                }
            }
        })?;
    }
    // Text first: a window being closed may have no time for more.
    send(own, cx).await?;
    if !found.images {
        return Ok(());
    }
    offer_images(own, whole, cx).await?;
    send(own, cx).await
}

/// Sends the drafts that changed here, and takes what the store holds of them.
async fn send(own: &Own, cx: &mut AsyncApp) -> Result<(), Stopped> {
    let asked = on(own, cx, |own, cx| {
        let (id, since) = own.store.clone()?;
        if own.changed.is_empty() {
            return None;
        }
        let sending = own.changed.clone();
        let mut drafts = Vec::new();
        let entries = sending.keys().filter_map(|key| own.shared(key, cx));
        for entry in entries.collect::<Vec<_>>() {
            let version = Version {
                updated_at: entry.updated_at,
                text: Some(entry.text().to_owned().into()),
                images: entry.images.as_ref().map(|images| ids(images)),
            };
            let mut draft = entry.write();
            if let Some(last) = own.agreed.get(&entry.key) {
                draft["base"] = last.updated_at.into();
            }
            own.sent.entry(entry.key).or_default().push(version);
            drafts.push(draft);
        }
        let device = own.device.clone();
        Some((id, sending, device.write(since, drafts, cx)))
    })?;
    let Some((id, sending, answer)) = asked else {
        return Ok(());
    };
    let answer = answer.await;
    on(own, cx, |own, cx| {
        let answer = answer.inspect_err(|_| {
            // It may have taken them all the same, which the next exchange reads before it sends
            // more.
            own.store = None;
        })?;
        let sent = |key: &Key, at: &Millis| sending.get(key) == Some(at);
        own.changed.retain(|key, at| !sent(key, at));
        let another = answer.id != id;
        own.take(answer, cx);
        // Another store took them, which is compared with every draft here.
        if another {
            own.store = None;
            own.wait(SOON, cx);
        }
        Ok(())
    })?
}

/// Has the relay hold the images of the drafts here: asks which it lacks, also of those named to
/// the others already with `anew`, and sends those on their way.
async fn offer_images(own: &Own, anew: bool, cx: &mut AsyncApp) -> Result<(), Stopped> {
    let (now, mut next, waiting, asked) = on(own, cx, |own, cx| {
        let device = own.device.clone();
        let now = device.now(cx);
        let mut next: Option<Millis> = None;
        let mut waiting: Vec<Attached> = Vec::new();
        for key in device.pictured(cx).into_iter().filter(Key::is_shared) {
            let images = device.entry(&key, cx).and_then(|entry| entry.images);
            for image in images.into_iter().flatten() {
                if own.going.contains(&image.id) {
                    continue;
                }
                let rest = own.resting.get(&image.id).copied();
                if rest.is_none() && !anew && own.names(&key, &image, cx) {
                    continue;
                }
                match rest {
                    Some(Rest { until: None, .. }) => {}
                    Some(Rest {
                        until: Some(until), ..
                    }) if until > now => next = Some(next.map_or(until, |next| next.min(until))),
                    _ if waiting.iter().any(|known| known.id == image.id) => {}
                    _ => waiting.push(image),
                }
            }
        }
        let mut hashes: Vec<SharedString> = Vec::new();
        for image in &waiting {
            if !hashes.contains(&image.hash) {
                hashes.push(image.hash.clone());
            }
        }
        let asked = (!hashes.is_empty()).then(|| device.lacking(hashes, cx));
        (now, next, waiting, asked)
    })?;
    let lacking = match asked {
        Some(asked) => Some(asked.await),
        None => None,
    };
    on(own, cx, |own, cx| {
        match lacking {
            Some(Ok(lacking)) => {
                for image in waiting {
                    if lacking.contains(&image.hash) {
                        own.there.remove(&image.id);
                        own.going.insert(image.id.clone());
                        let _ = own.uploads.unbounded_send(image);
                    } else {
                        own.resting.remove(&image.id);
                        own.there.insert(image.id, now);
                    }
                }
            }
            Some(Err(_)) => next = Some(next.map_or(now + LATER, |next| next.min(now + LATER))),
            None => {}
        }
        if let Some(next) = next {
            own.offer_again(next - now, cx);
        }
        own.name_again(cx);
    })
}

/// Puts an image on the relay after those before it, and then has its draft name it.
async fn upload(own: &Own, image: Attached, cx: &mut AsyncApp) -> Result<(), Stopped> {
    let id = image.id.clone();
    // One removed or sent while it waited need not go.
    let going = on(own, cx, |own, cx| {
        let device = own.device.clone();
        let kept = device.pictured(cx).into_iter().any(|key| {
            let images = device.entry(&key, cx).and_then(|entry| entry.images);
            images.is_some_and(|images| images.iter().any(|other| other.id == id))
        });
        kept.then(|| device.upload(image, cx))
    })?;
    let done = match going {
        Some(going) => Some(going.await),
        None => None,
    };
    on(own, cx, |own, cx| {
        own.going.remove(&id);
        let now = own.device.now(cx);
        match done {
            Some(Ok(())) => {
                own.resting.remove(&id);
                own.there.insert(id, now);
                drop(own.run());
            }
            Some(Err(failure)) => {
                let before = own.resting.get(&id).map_or(LATER / 2, |rest| rest.pause);
                let pause = (before * 2).min(LONGEST);
                let until = (failure != Failure::Refused).then_some(now + pause);
                own.resting.insert(id, Rest { until, pause });
                if until.is_some() {
                    own.offer_again(pause, cx);
                }
            }
            None => {}
        }
    })
}

#[cfg(test)]
mod tests;
