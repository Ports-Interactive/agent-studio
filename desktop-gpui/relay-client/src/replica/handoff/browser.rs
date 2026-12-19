//! The 1.x database and its localStorage are strictly read-only. Open the
//! user's matching, already authenticated scope only on explicit request.
use super::*;
use crate::cache;
use js_sys::Promise;
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{IdbDatabase, Storage};

const SESSION: &str = "agent-studio.browser-session-change";
const DATABASE: &str = "agent-studio";
const STORE: &str = "private-workspaces";

/// The edit bodies stay out of the review. Confirmation reopens the same
/// storage and rejects a source or destination changed since this review.
pub struct ViewerReview {
    generation: String,
    cache_stamp: Option<String>,
    revision: Revision,
    signal: Option<String>,
    source: [u8; 32],
    items: Vec<ImportItem>,
}
impl ViewerReview {
    pub fn items(&self) -> &[ImportItem] {
        &self.items
    }
    pub fn ready(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.kind != ImportKind::Skipped)
            .count()
    }
}

pub enum Handoff {
    Review(Box<ViewerReview>),
    Imported(Changes),
}

struct Legacy {
    signal: Option<String>,
    storage: Storage,
    key: String,
}
fn storage<T>(r: std::result::Result<T, JsValue>) -> Result<T> {
    r.map_err(|_| Error::Storage)
}

async fn open() -> Result<Option<IdbDatabase>> {
    let window = web_sys::window().ok_or(Error::Storage)?;
    let factory = storage(window.indexed_db())?.ok_or(Error::Storage)?;
    // Opening without a version never upgrades an existing store. Aborting
    // the initial upgrade leaves a previously absent database absent.
    let request = storage(factory.open(DATABASE))?;
    let initial = request.clone();
    let absent = Rc::new(Cell::new(false));
    let missing = absent.clone();
    let abort = Closure::wrap(Box::new(move || {
        if let Some(tx) = initial.transaction() {
            missing.set(tx.abort().is_ok());
        }
    }) as Box<dyn FnMut()>);
    request.set_onupgradeneeded(Some(abort.as_ref().unchecked_ref()));
    let finished = Promise::new(&mut |resolve, reject| {
        request.set_onsuccess(Some(&resolve));
        request.set_onerror(Some(&reject));
    });
    let result = JsFuture::from(finished).await;
    request.set_onupgradeneeded(None);
    if absent.get() {
        return Ok(None);
    }
    storage(result)?;
    let db = storage(storage(request.result())?.dyn_into::<IdbDatabase>())?;
    if db.version() != 1.0 {
        db.close();
        return Err(Error::Unsupported);
    }
    Ok(Some(db))
}

async fn read(db: &IdbDatabase, keys: Vec<String>) -> Result<Vec<Option<String>>> {
    let tx = storage(db.transaction_with_str(STORE))?;
    let store = storage(tx.object_store(STORE))?;
    let reads = keys
        .into_iter()
        .map(|key| storage(store.get(&key.into())))
        .collect::<Result<Vec<_>>>()?;
    let finished = Promise::new(&mut |resolve, reject| {
        tx.set_oncomplete(Some(&resolve));
        tx.set_onabort(Some(&reject));
    });
    storage(JsFuture::from(finished).await)?;
    reads
        .into_iter()
        .map(|item| {
            let value = storage(item.result())?;
            if value.is_undefined() {
                Ok(None)
            } else {
                value.as_string().map(Some).ok_or(Error::Storage)
            }
        })
        .collect()
}

impl Legacy {
    fn new(binding: &Binding) -> Result<Self> {
        let window = web_sys::window().ok_or(Error::Storage)?;
        let local = storage(window.local_storage())?.ok_or(Error::Storage)?;
        let signal = storage(local.get_item(SESSION))?.filter(|item| {
            serde_json::from_str::<Value>(item)
                .ok()
                .is_some_and(|value| {
                    value["workspaceId"] == binding.workspace_id
                        && value["nonce"]
                            .as_str()
                            .is_some_and(|id| verify_id(id).is_ok())
                })
        });
        let tuple =
            serde_json::to_string(&[&binding.origin, &binding.workspace_id, &binding.instance_id])
                .map_err(|_| Error::Storage)?;
        let key = format!(
            "agent-studio.private-workspace.v1:{}",
            js_sys::encode_uri_component(&tuple)
                .as_string()
                .ok_or(Error::Storage)?
        );
        Ok(Self {
            signal,
            storage: local,
            key,
        })
    }

    fn local(&self, suffix: &str) -> Result<Option<String>> {
        storage(self.storage.get_item(&format!("{}{suffix}", self.key)))
    }

    fn current(&self, drafts: &Option<String>) -> Result<()> {
        if storage(self.storage.get_item(SESSION))? != self.signal
            || self.local(":drafts")? != *drafts
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    async fn snapshot(&self) -> Result<Source> {
        if self.signal.is_none() {
            return Ok(Source::default());
        }
        let mut source = Source::default();
        if let Some(db) = open().await? {
            let result = self.records(&db, &mut source).await;
            db.close();
            result?;
        }
        if source.index.is_none() && source.whole.is_none() && source.previous.is_none() {
            source.whole = self.local("")?;
            if source.whole.is_some() {
                source.previous = self.local(":sync")?;
            }
        }
        source.drafts = self.local(":drafts")?;
        self.current(&source.drafts)?;
        Ok(source)
    }

    async fn records(&self, db: &IdbDatabase, source: &mut Source) -> Result<()> {
        let index = format!("{}:index", self.key);
        let previous = format!("{}:sync", self.key);
        // The small index selects precisely which rows to read. Read the
        // index once more alongside those rows in one readonly transaction.
        let first = read(db, vec![index.clone()]).await?.pop().flatten();
        if let Some(raw) = &first {
            let (ids, meta, removed) = parsed::<Index>(raw)?.selected()?;
            if ids.is_empty() && !meta && removed == 0 {
                source.index = first;
                return Ok(());
            }
            let mut keys = vec![index, previous];
            keys.extend(ids.iter().map(|id| format!("{}:chat:{id}", self.key)));
            let mut items = read(db, keys).await?.into_iter();
            source.index = items.next().flatten();
            if first != source.index {
                return Err(Error::Conflict);
            }
            source.previous = items.next().flatten();
            source.rows = ids
                .into_iter()
                .zip(items)
                .filter_map(|(id, value)| value.map(|v| (id, v)))
                .collect();
        } else {
            let mut items = read(db, vec![index, self.key.clone(), previous])
                .await?
                .into_iter();
            if items.next().flatten().is_some() {
                return Err(Error::Conflict);
            }
            source.whole = items.next().flatten();
            source.previous = items.next().flatten();
        }
        Ok(())
    }
}

impl Replica {
    /// A competing GPUI writer can commit offline without advancing the
    /// relay revision. Adopt only this already-committed state and refuse
    /// the old review. Ordinary sync then publishes the newer tab edit.
    async fn changed_destination(
        &mut self,
        relay: &Relay,
        active: &impl Fn() -> bool,
    ) -> Result<bool> {
        let current = cache::stamp(relay).await?;
        if !active() {
            return Err(Error::Conflict);
        }
        if self.cache_stamp == current {
            return Ok(false);
        }
        let next = Self::load(relay).await?;
        if !active() {
            return Err(Error::Conflict);
        }
        self.reconcile(next)?;
        Ok(true)
    }

    /// Run on the serial viewer actor. Exactly one guarded write persists the
    /// changed records, their unpublished marks and any new drafts. Only then
    /// can the actor update the displayed workspace or schedule an upload.
    pub async fn handoff(
        &mut self,
        relay: &Relay,
        review: Option<Box<ViewerReview>>,
        active: impl Fn() -> bool + 'static,
        validate: impl FnOnce(&Changes) -> Result<()>,
    ) -> Result<Handoff> {
        self.guard(relay)?;
        if !active() || self.pending() || self.checkpoint_due() || self.remote_remaining != 0 {
            return Err(Error::Conflict);
        }
        let revision = relay.revision().await?;
        if self.revision != Some(revision.revision)
            || !self.drafts.current(revision.drafts.as_ref())
        {
            return Err(Error::Conflict);
        }
        self.guard(relay)?;
        if !active() || self.changed_destination(relay, &active).await? {
            return Err(Error::Conflict);
        }
        let legacy = Legacy::new(&self.binding)?;
        if review.as_ref().is_some_and(|r| {
            r.generation != self.generation
                || r.cache_stamp != self.cache_stamp
                || r.signal != legacy.signal
                || r.revision != revision
                || r.ready() == 0
        }) {
            return Err(Error::Conflict);
        }
        let source = legacy.snapshot().await?;
        self.guard(relay)?;
        if !active() {
            return Err(Error::Conflict);
        }
        let stamp = source.stamp();
        if review.as_ref().is_some_and(|r| r.source != stamp) {
            return Err(Error::Conflict);
        }
        let plan = Plan::collect(&source, self)?;
        let Some(previous) = review else {
            return Ok(Handoff::Review(Box::new(ViewerReview {
                generation: self.generation.clone(),
                cache_stamp: self.cache_stamp.clone(),
                signal: legacy.signal,
                revision,
                source: stamp,
                items: plan.items,
            })));
        };
        if plan.items != previous.items {
            return Err(Error::Conflict);
        }
        let drafts = source.drafts;
        let mut staged = Self::new(relay);
        staged.revision = self.revision;
        staged.meta_revision = self.meta_revision;
        staged.light = self.light;
        staged.pages = self.pages;
        staged.meta = self.meta.clone();
        staged.base_meta = self.base_meta.clone();
        staged.rows = self.rows.clone();
        let mut changed = Changes::default();
        for (id, chat) in plan.chats {
            staged.put_chat(chat)?;
            if staged.pending_chat(&id) {
                changed
                    .upsert
                    .push(staged.chat_handle(&id).ok_or(Error::Storage)?);
            }
        }
        if let Some(meta) = plan.meta {
            staged.set_meta(meta)?;
            if staged.meta_dirty {
                changed.meta = Some(staged.meta.clone());
            }
        }
        for item in plan.drafts {
            let key = item["key"].as_str().ok_or(Error::Storage)?;
            let text = item["text"].as_str().ok_or(Error::Storage)?;
            staged.put_draft(key, text, &item)?;
            changed
                .drafts
                .push(staged.drafts.save(key).ok_or(Error::Storage)?);
        }
        validate(&changed)?;
        let checkpoint = staged
            .unsaved
            .index
            .then(|| staged.checkpoint(false, false))
            .transpose()?;
        let entries = changed
            .drafts
            .iter()
            .map(|item| {
                Ok((
                    item["key"].as_str().ok_or(Error::Storage)?.to_owned(),
                    item.clone(),
                ))
            })
            .collect::<Result<_>>()?;
        let active = Rc::new(active);
        let check = active.clone();
        let written = cache::write_checked(
            relay,
            self.cache_stamp.clone(),
            checkpoint,
            entries,
            move || {
                if !check() {
                    return Err(Error::Conflict);
                }
                legacy.current(&drafts)
            },
        )
        .await;
        if matches!(written, Err(Error::Conflict)) && active() {
            // A concurrent transaction may have landed between the read
            // and the guarded write. Never commit the stale import on retry.
            self.changed_destination(relay, active.as_ref()).await?;
        }
        let stamp = written?;
        self.guard(relay)?;
        self.cache_stamp = Some(stamp);
        self.rows = staged.rows;
        self.inline.extend(staged.inline);
        self.changed = staged.changed;
        self.meta = staged.meta;
        self.meta_dirty = staged.meta_dirty;
        self.remember_cache(true);
        for item in &changed.drafts {
            self.drafts.restore_entry(item, false);
        }
        Ok(Handoff::Imported(changed))
    }
}
