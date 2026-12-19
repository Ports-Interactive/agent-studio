//! A navigation can discard a running future before it even opens IndexedDB.
//! Hand uncommitted edits to the active service worker on pagehide.
//! For uninstalled browsers without one, stage edits from the input event. No keys,
//! cookies, images, or other workspace data enter the journal.
use super::*;
use crate::drafts::{Drafts, pending};

const PREFIX: &str = ":leaving:";

#[derive(Serialize, Deserialize)]
struct Departure {
    generation: String,
    binding: Binding,
    drafts: Vec<Value>,
}

pub struct DraftGuard {
    database: IdbDatabase,
    listener: Closure<dyn FnMut()>,
    upgrade: Closure<dyn FnMut()>,
    relay: Relay,
    last: RefCell<Option<String>>,
}

impl Drop for DraftGuard {
    fn drop(&mut self) {
        if let Some(window) = web_sys::window() {
            let _ = window.remove_event_listener_with_callback(
                "pagehide",
                self.listener.as_ref().unchecked_ref(),
            );
        }
        self.database.set_onversionchange(None);
        self.database.close();
    }
}

fn controller() -> Option<web_sys::ServiceWorker> {
    let nav = web_sys::window()?.navigator();
    let container = js_sys::Reflect::get(&nav, &"serviceWorker".into()).ok()?;
    js_sys::Reflect::get(&container, &"controller".into())
        .ok()?
        .dyn_into()
        .ok()
}

impl DraftGuard {
    /// A clear is cheap to stage immediately. Do not serialize ordinary
    /// keystrokes on an installed Viewer. Only an uncontrolled first visit
    /// or a browser with workers disabled needs the per-input fallback.
    pub fn stage(&self, cleared: bool, edits: impl FnOnce() -> Vec<Value>) -> Result<()> {
        if !cleared && controller().is_some() {
            return Ok(());
        }
        let Some(bytes) = self.relay.departure(edits())? else {
            return Ok(());
        };
        let mut last = self.last.borrow_mut();
        let next = self
            .relay
            .enqueue(&self.database, &bytes, last.as_deref())?;
        *last = Some(next);
        Ok(())
    }

    pub fn saved(&self) {
        let Some(key) = self.last.borrow_mut().take() else {
            return;
        };
        if self.relay.is_connected()
            && let Ok(tx) = self
                .database
                .transaction_with_str_and_mode(OBJECTS, IdbTransactionMode::Readwrite)
            && let Ok(store) = tx.object_store(OBJECTS)
        {
            let _ = store.delete(&key.into());
        }
    }
}

impl Relay {
    /// Keep the guard on the authenticated view. The callback must be
    /// synchronous and return only edits not yet confirmed by the cache.
    pub async fn protect_drafts(
        &self,
        mut edits: impl FnMut() -> Vec<Value> + 'static,
    ) -> Result<DraftGuard> {
        self.ensure_current()?;
        let window = web_sys::window().ok_or(Error::Storage)?;
        let database = open().await?;
        let relay = self.clone();
        let connection = database.clone();
        let listener = Closure::new(move || {
            if relay.is_connected() {
                let _ = relay.queue_departure(&connection, edits());
            }
        });
        let old = database.clone();
        let guard = DraftGuard {
            listener,
            database,
            upgrade: Closure::new(move || old.close()),
            relay: self.clone(),
            last: RefCell::new(None),
        };
        self.ensure_current()?;
        guard
            .database
            .set_onversionchange(Some(guard.upgrade.as_ref().unchecked_ref()));
        storage(window.add_event_listener_with_callback(
            "pagehide",
            guard.listener.as_ref().unchecked_ref(),
        ))?;
        Ok(guard)
    }

    fn departure(&self, changes: Vec<Value>) -> Result<Option<Vec<u8>>> {
        let drafts: Vec<_> = changes.iter().filter_map(pending).collect();
        if drafts.is_empty() {
            return Ok(None);
        }
        let row = Departure {
            binding: self.binding().clone(),
            generation: self.epoch().to_owned(),
            drafts,
        };
        serde_json::to_vec(&row)
            .map(Some)
            .map_err(|_| Error::Storage)
    }

    fn queue_departure(&self, db: &IdbDatabase, changes: Vec<Value>) -> Result<()> {
        let Some(bytes) = self.departure(changes)? else {
            return Ok(());
        };
        self.ensure_current()?;
        if let Some(worker) = controller() {
            let expected = Scope {
                generation: self.epoch().to_owned(),
                binding: self.binding().clone(),
                stamp: None,
            };
            let scope = serde_json::to_string(&expected).map_err(|_| Error::Storage)?;
            let data = Uint8Array::from(bytes.as_slice());
            let packet = js_sys::Array::of3(&"studio-gpui.drafts".into(), &scope.into(), &data);
            let transfer = js_sys::Array::of1(&data.buffer());
            if worker
                .post_message_with_transferable(&packet, &transfer)
                .is_ok()
            {
                return Ok(());
            }
        }
        self.enqueue(db, &bytes, None)?;
        Ok(())
    }

    fn enqueue(&self, db: &IdbDatabase, bytes: &[u8], previous: Option<&str>) -> Result<String> {
        let key = format!("{PREFIX}{}", Uuid::new_v4());
        let tx = storage(db.transaction_with_str_and_mode(OBJECTS, IdbTransactionMode::Readwrite))?;
        // Check after entering the transaction. Either sign-out has already
        // invalidated this tab, or its subsequent clear also removes our row.
        self.ensure_current()?;
        let store = storage(tx.object_store(OBJECTS))?;
        put(&store, &key, bytes)?;
        if let Some(id) = previous {
            storage(store.delete(&JsValue::from_str(id)))?;
        }
        // Allow older engines to auto-commit if they lack explicit commit().
        #[allow(deprecated)]
        let _ = tx.commit();
        Ok(key)
    }
}

#[derive(Default)]
pub(crate) struct Departures(Vec<(String, Departure)>);

impl Departures {
    pub(crate) fn read(&mut self, key: &str, bytes: &[u8]) -> Result<()> {
        if key.starts_with(PREFIX) {
            let row = serde_json::from_slice(bytes).map_err(|_| Error::Storage)?;
            self.0.push((key.to_owned(), row));
        }
        Ok(())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Consume exactly the observed rows in the same guarded transaction
    /// as the recovered drafts. A newly arrived journal stays independent.
    pub(crate) async fn recover(
        self,
        relay: &Relay,
        stamp: Option<String>,
        drafts: &mut Drafts,
    ) -> Result<String> {
        let mut remove = Vec::new();
        let mut records = Vec::new();
        for (key, row) in self.0 {
            if row.binding == *relay.binding() && row.generation == relay.epoch() {
                records.extend(row.drafts);
            }
            remove.push(key);
        }
        records.sort_by_key(|v| v["updatedAt"].as_u64());
        for item in records {
            drafts.resume_pending(item)?;
        }
        let updates = drafts
            .unsaved
            .iter()
            .filter_map(|key| drafts.save(key).map(|value| (key.clone(), value)))
            .collect();
        let next = transact(relay, stamp, None, updates, move |store| {
            for id in &remove {
                storage(store.delete(&JsValue::from_str(id)))?;
            }
            Ok(())
        })
        .await?;
        drafts.committed();
        Ok(next)
    }
}
