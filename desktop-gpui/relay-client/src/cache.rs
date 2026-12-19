//! A separate IndexedDB database for the GPUI Viewer. No key or cookie is persisted here.
//! Every write checks the current generation inside the transaction, including sign-out.
use crate::{
    Binding, Checkpoint, Error, Relay, Result,
    transport::browser::{SIGNED_OUT, epoch},
};
use js_sys::{Promise, Uint8Array};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};
use uuid::Uuid;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    IdbCursorWithValue, IdbDatabase, IdbObjectStore, IdbRequest, IdbTransaction, IdbTransactionMode,
};

mod departure;
pub(crate) use departure::Departures;
pub use departure::DraftGuard;

const DATABASE: &str = "studio-gpui.relay";
const OBJECTS: &str = "workspace";
const SESSION: &str = ":session";
const PREFERENCE: &str = ":preference:";
const BACKUP: &str = ":backup:";

#[derive(Serialize, Deserialize)]
struct Scope {
    binding: Binding,
    generation: String,
    #[serde(default)]
    stamp: Option<String>,
}

fn storage<T>(result: std::result::Result<T, JsValue>) -> Result<T> {
    result.map_err(|_| Error::Storage)
}

async fn open() -> Result<IdbDatabase> {
    let window = web_sys::window().ok_or(Error::Storage)?;
    let factory = storage(window.indexed_db())?.ok_or(Error::Storage)?;
    let request = storage(factory.open_with_u32(DATABASE, 1))?;
    let opened = request.clone();
    let upgrade = Closure::wrap(Box::new(move || {
        if let Ok(value) = opened.result()
            && let Ok(db) = value.dyn_into::<IdbDatabase>()
        {
            let _ = db.create_object_store(OBJECTS);
        }
    }) as Box<dyn FnMut()>);
    request.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
    let completed = Promise::new(&mut |resolve, reject| {
        request.set_onsuccess(Some(&resolve));
        request.set_onerror(Some(&reject));
        request.set_onblocked(Some(&reject));
    });
    let result = JsFuture::from(completed).await;
    request.set_onupgradeneeded(None);
    storage(result)?;
    storage(storage(request.result())?.dyn_into())
}

fn completed(tx: &IdbTransaction) -> JsFuture {
    JsFuture::from(Promise::new(&mut |resolve, reject| {
        tx.set_oncomplete(Some(&resolve));
        tx.set_onabort(Some(&reject));
    }))
}

/// The follow-up requests must be created synchronously within onsuccess. Waiting for the GET
/// first would close an IndexedDB transaction before the changes could be queued on WebKit.
async fn guarded(
    expected: String,
    work: impl FnMut(&IdbObjectStore, Option<Scope>) -> Result<()> + 'static,
) -> Result<()> {
    let db = open().await?;
    let tx = storage(db.transaction_with_str_and_mode(OBJECTS, IdbTransactionMode::Readwrite))?;
    db.close();
    let store = storage(tx.object_store(OBJECTS))?;
    let done = completed(&tx);
    let read = storage(store.get(&SESSION.into()))?;
    let failure = Rc::new(RefCell::new(None));
    let failed = failure.clone();
    let active = tx.clone();
    let mut work = work;
    let changes = success(&read, move |value| {
        let result = (|| {
            if epoch()?.as_deref() != Some(&expected) {
                return Err(Error::WorkspaceChanged);
            }
            let session = value
                .as_string()
                .map(|v| serde_json::from_str(&v).map_err(|_| Error::Storage))
                .transpose()?;
            work(&store, session)
        })();
        if let Err(error) = result {
            *failed.borrow_mut() = Some(error);
            let _ = active.abort();
        }
    });
    let committed = done.await;
    read.set_onsuccess(None);
    drop(changes);
    if let Some(failure) = *failure.borrow() {
        return Err(failure);
    }
    storage(committed)?;
    Ok(())
}

fn success(request: &IdbRequest, mut f: impl FnMut(JsValue) + 'static) -> Closure<dyn FnMut()> {
    let current = request.clone();
    let closure = Closure::wrap(Box::new(move || {
        if let Ok(result) = current.result() {
            f(result);
        }
    }) as Box<dyn FnMut()>);
    request.set_onsuccess(Some(closure.as_ref().unchecked_ref()));
    closure
}

pub(crate) async fn activate(binding: &Binding, generation: &str) -> Result<()> {
    let mut next = Scope {
        binding: binding.clone(),
        generation: generation.into(),
        stamp: None,
    };
    guarded(generation.into(), move |store, previous| {
        if let Some(previous) = previous
            && previous.binding == next.binding
        {
            if previous.generation == next.generation {
                return Ok(());
            }
            next.stamp = previous.stamp;
        } else {
            storage(store.clear())?;
        }
        let data = serde_json::to_string(&next).map_err(|_| Error::Storage)?;
        storage(store.put_with_key(&data.into(), &SESSION.into()))?;
        Ok(())
    })
    .await
}

pub(crate) async fn clear() -> Result<()> {
    guarded(SIGNED_OUT.into(), |store, _| {
        storage(store.clear())?;
        Ok(())
    })
    .await
}

fn put(store: &IdbObjectStore, key: &str, bytes: &[u8]) -> Result<()> {
    let data = Uint8Array::from(bytes);
    storage(store.put_with_key(&data, &JsValue::from_str(key)))?;
    Ok(())
}

impl Relay {
    /// Device-local data that must be discarded with the current verified workspace.
    /// This does not advance the synchronization checkpoint or enable offline sign-in.
    pub async fn read_preference(&self, key: &str) -> Result<Option<String>> {
        let key = JsValue::from_str(&format!("{PREFERENCE}{key}"));
        let pending = Rc::new(RefCell::new(None));
        let reader = pending.clone();
        self.preference_transaction(move |store| {
            *reader.borrow_mut() = Some(storage(store.get(&key))?);
            Ok(())
        })
        .await?;
        let request = pending.borrow_mut().take().ok_or(Error::Storage)?;
        let value = storage(request.result())?;
        if value.is_undefined() {
            Ok(None)
        } else {
            value.as_string().map(Some).ok_or(Error::Storage)
        }
    }

    /// Replace one preference, or delete it with None. A stale tab cannot write even
    /// when it held a verified handle before another tab changed workspaces.
    pub async fn write_preference(&self, key: &str, value: Option<&str>) -> Result<()> {
        let key = JsValue::from_str(&format!("{PREFERENCE}{key}"));
        let value = value.map(JsValue::from_str);
        self.preference_transaction(move |store| {
            if let Some(data) = &value {
                storage(store.put_with_key(data, &key))?;
            } else {
                storage(store.delete(&key))?;
            }
            Ok(())
        })
        .await
    }

    /// Atomic read-modify-write for fields edited independently across tabs.
    /// Run the transformation inside the same guarded transaction as the
    /// verified session check. The closure must not block or start an await.
    pub async fn update_preference(
        &self,
        key: &str,
        edit: impl FnOnce(Option<String>) -> Result<Option<String>> + 'static,
    ) -> Result<()> {
        let key = JsValue::from_str(&format!("{PREFERENCE}{key}"));
        let pending = Rc::new(RefCell::new(None));
        let retained = pending.clone();
        let failure = Rc::new(RefCell::new(None));
        let failed = failure.clone();
        let relay = self.clone();
        let mut edit = Some(edit);
        let committed = self
            .preference_transaction(move |store| {
                let request = storage(store.get(&key))?;
                let store = store.clone();
                let key = key.clone();
                let relay = relay.clone();
                let failed = failed.clone();
                let mut edit = edit.take();
                let callback = success(&request, move |value| {
                    let result = (|| {
                        relay.ensure_current()?;
                        let incoming = if value.is_undefined() {
                            None
                        } else {
                            Some(value.as_string().ok_or(Error::Storage)?)
                        };
                        let transform = edit.take().ok_or(Error::Storage)?;
                        if let Some(data) = transform(incoming)? {
                            storage(store.put_with_key(&data.into(), &key))?;
                        } else {
                            storage(store.delete(&key))?;
                        }
                        Ok(())
                    })();
                    if let Err(error) = result {
                        *failed.borrow_mut() = Some(error);
                        let _ = store.transaction().abort();
                    }
                });
                *retained.borrow_mut() = Some((request, callback));
                Ok(())
            })
            .await;
        if let Some((request, _callback)) = pending.borrow_mut().take() {
            request.set_onsuccess(None);
        }
        if let Some(error) = *failure.borrow() {
            return Err(error);
        }
        committed
    }

    async fn preference_transaction(
        &self,
        mut work: impl FnMut(&IdbObjectStore) -> Result<()> + 'static,
    ) -> Result<()> {
        self.ensure_current()?;
        let relay = self.clone();
        guarded(self.epoch().to_owned(), move |store, session| {
            relay.ensure_current()?;
            let scope = session.ok_or(Error::WorkspaceChanged)?;
            if scope.generation != relay.epoch() || scope.binding != *relay.binding() {
                return Err(Error::WorkspaceChanged);
            }
            work(store)
        })
        .await?;
        self.ensure_current()
    }
}

/// Commit a subset and advance the stamp in one transaction. A competing tab cannot
/// make a chat disappear by overwriting the index with a stale list of ids.
pub(crate) async fn write(
    relay: &Relay,
    expected: Option<String>,
    checkpoint: Option<Checkpoint>,
    drafts: Vec<(String, Value)>,
) -> Result<String> {
    write_checked(relay, expected, checkpoint, drafts, || Ok(())).await
}

/// A reviewed transfer has a second, external source generation. Check it
/// in the same transaction as this device’s cache stamp before writing.
pub(crate) async fn write_checked(
    relay: &Relay,
    expected: Option<String>,
    checkpoint: Option<Checkpoint>,
    drafts: Vec<(String, Value)>,
    check: impl Fn() -> Result<()> + 'static,
) -> Result<String> {
    transact(relay, expected, checkpoint, drafts, move |_| check()).await
}

async fn transact(
    relay: &Relay,
    expected: Option<String>,
    checkpoint: Option<Checkpoint>,
    drafts: Vec<(String, Value)>,
    check: impl Fn(&IdbObjectStore) -> Result<()> + 'static,
) -> Result<String> {
    let stamp = Uuid::new_v4().to_string();
    let next = stamp.clone();
    let generation = relay.epoch().to_string();
    let binding = relay.binding().clone();
    guarded(generation.clone(), move |store, session| {
        let mut scope = session.ok_or(Error::WorkspaceChanged)?;
        if scope.binding != binding || scope.generation != generation {
            return Err(Error::WorkspaceChanged);
        }
        if scope.stamp != expected {
            return Err(Error::Conflict);
        }
        check(store)?;
        if let Some(data) = &checkpoint {
            for row in data.rows() {
                let (id, bytes) = row?;
                let key = format!(":chat:{id}");
                if let Some(value) = bytes {
                    put(store, &key, &value)?;
                } else {
                    storage(store.delete(&key.into()))?;
                }
            }
            put(store, ":index", &data.index)?;
        }
        for (key, value) in &drafts {
            let bytes = serde_json::to_vec(value).map_err(|_| Error::Storage)?;
            put(store, &format!(":draft:{key}"), &bytes)?;
        }
        scope.stamp = Some(next.clone());
        let value = serde_json::to_string(&scope).map_err(|_| Error::Storage)?;
        storage(store.put_with_key(&value.into(), &SESSION.into()))?;
        Ok(())
    })
    .await?;
    relay.ensure_current()?;
    Ok(stamp)
}

/// Snapshot a specific immutable local version. Feed one chat per IndexedDB
/// success callback so the browser can paint and process input between rows.
/// This does not change the checkpoint timestamp or copy any draft records.
pub(crate) async fn backup(
    relay: &Relay,
    index: Vec<u8>,
    chats: Vec<(String, std::sync::Arc<Value>)>,
) -> Result<()> {
    relay.ensure_current()?;
    let binding = relay.binding().clone();
    let generation = relay.epoch().to_owned();
    // Hold a single callback while the transaction is live. The callback
    // keeps only a weak back-reference, even if the database aborts.
    let callback = Rc::new(RefCell::new(None::<Closure<dyn FnMut()>>));
    let live = callback.clone();
    let mut chats = Some(chats);
    guarded(generation.clone(), move |store, session| {
        let scope = session.ok_or(Error::WorkspaceChanged)?;
        if scope.binding != binding || scope.generation != generation {
            return Err(Error::WorkspaceChanged);
        }
        let range = storage(web_sys::IdbKeyRange::bound_with_lower_open_and_upper_open(
            &BACKUP.into(),
            &":backup;".into(),
            false,
            true,
        ))?;
        storage(store.delete(&range))?;
        let first = storage(
            store.put_with_key(&Uint8Array::from(index.as_slice()), &":backup:index".into()),
        )?;
        let mut rows = chats.take().ok_or(Error::Storage)?.into_iter();
        let table = store.clone();
        let current = generation.clone();
        let weak = Rc::downgrade(&live);
        let tx = store.transaction();
        let next = Closure::wrap(Box::new(move || {
            let enqueue = (|| -> Result<()> {
                if epoch()?.as_deref() != Some(current.as_str()) {
                    return Err(Error::WorkspaceChanged);
                }
                let Some((id, chat)) = rows.next() else {
                    return Ok(());
                };
                let bytes = serde_json::to_vec(chat.as_ref()).map_err(|_| Error::Storage)?;
                let key = format!(":backup:chat:{id}");
                let write =
                    storage(table.put_with_key(&Uint8Array::from(bytes.as_slice()), &key.into()))?;
                let handler = weak.upgrade().ok_or(Error::Storage)?;
                let borrowed = handler.borrow();
                let callback = borrowed.as_ref().ok_or(Error::Storage)?;
                write.set_onsuccess(Some(callback.as_ref().unchecked_ref()));
                Ok(())
            })();
            if enqueue.is_err() {
                let _ = tx.abort();
            }
        }) as Box<dyn FnMut()>);
        first.set_onsuccess(Some(next.as_ref().unchecked_ref()));
        *live.borrow_mut() = Some(next);
        Ok(())
    })
    .await?;
    drop(callback);
    relay.ensure_current()
}

fn verified_stamp(relay: &Relay, scope: Scope) -> Result<Option<String>> {
    relay.ensure_current()?;
    if scope.generation != relay.epoch() || scope.binding != *relay.binding() {
        return Err(Error::WorkspaceChanged);
    }
    Ok(scope.stamp)
}

/// A review must refer to the actual destination, even if another tab
/// saved offline. Read just the binding and stamp on this explicit action.
pub(crate) async fn stamp(relay: &Relay) -> Result<Option<String>> {
    relay.ensure_current()?;
    let db = open().await?;
    let tx = storage(db.transaction_with_str_and_mode(OBJECTS, IdbTransactionMode::Readonly))?;
    db.close();
    let store = storage(tx.object_store(OBJECTS))?;
    let done = completed(&tx);
    let request = storage(store.get(&SESSION.into()))?;
    storage(done.await)?;
    let raw = storage(request.result())?
        .as_string()
        .ok_or(Error::WorkspaceChanged)?;
    verified_stamp(
        relay,
        serde_json::from_str(&raw).map_err(|_| Error::Storage)?,
    )
}

/// A cursor keeps one transaction across the index, conversations and drafts without
/// materializing the entire database as a JavaScript array on memory-constrained phones.
pub(crate) async fn read(
    relay: &Relay,
    mut take: impl FnMut(&str, &[u8]) -> Result<()> + 'static,
) -> Result<Option<String>> {
    relay.ensure_current()?;
    let db = open().await?;
    let tx = storage(db.transaction_with_str_and_mode(OBJECTS, IdbTransactionMode::Readonly))?;
    db.close();
    let store = storage(tx.object_store(OBJECTS))?;
    let done = completed(&tx);
    let request = storage(store.open_cursor())?;
    let failure = Rc::new(RefCell::new(None));
    let scope = Rc::new(RefCell::new(None));
    let (failed, received) = (failure.clone(), scope.clone());
    let active = tx.clone();
    let generation = relay.epoch().to_owned();
    let handler = success(&request, move |value| {
        let result = (|| {
            if value.is_null() || value.is_undefined() {
                return Ok(());
            }
            if epoch()?.as_deref() != Some(generation.as_str()) {
                return Err(Error::WorkspaceChanged);
            }
            let cursor = storage(value.dyn_into::<IdbCursorWithValue>())?;
            let key = storage(cursor.key())?.as_string().ok_or(Error::Storage)?;
            // Never request preference bodies for checkpoint or draft restoration.
            if key.starts_with(PREFERENCE) || key.starts_with(BACKUP) {
                // Skip the entire range without transferring bodies to WASM.
                let end = if key.starts_with(PREFERENCE) {
                    ":preference;"
                } else {
                    ":backup;"
                };
                storage(cursor.continue_with_key(&end.into()))?;
                return Ok(());
            }
            let value = storage(cursor.value())?;
            if key == SESSION {
                let scope: Scope = serde_json::from_str(&value.as_string().ok_or(Error::Storage)?)
                    .map_err(|_| Error::Storage)?;
                *received.borrow_mut() = Some(scope);
            } else {
                let bytes = storage(value.dyn_into::<Uint8Array>())?;
                take(&key, &bytes.to_vec())?;
            }
            storage(cursor.continue_())?;
            Ok(())
        })();
        if let Err(error) = result {
            *failed.borrow_mut() = Some(error);
            let _ = active.abort();
        }
    });
    let committed = done.await;
    request.set_onsuccess(None);
    drop(handler);
    if let Some(error) = *failure.borrow() {
        return Err(error);
    }
    storage(committed)?;
    let scope = scope.borrow_mut().take().ok_or(Error::WorkspaceChanged)?;
    verified_stamp(relay, scope)
}
