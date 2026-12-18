//! A separate IndexedDB database for the GPUI Viewer. No key or cookie is persisted here.
//! Every write checks the current generation inside the transaction, including sign-out.
use crate::{
    Binding, Error, Result,
    transport::browser::{SIGNED_OUT, epoch},
};
use js_sys::Promise;
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{IdbDatabase, IdbObjectStore, IdbRequest, IdbTransaction, IdbTransactionMode};

const DATABASE: &str = "studio-gpui.relay";
const OBJECTS: &str = "workspace";
const SESSION: &str = ":session";

#[derive(Serialize, Deserialize)]
struct Scope {
    binding: Binding,
    generation: String,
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
    let next = Scope {
        binding: binding.clone(),
        generation: generation.into(),
    };
    guarded(generation.into(), move |store, previous| {
        if let Some(previous) = previous
            && previous.binding == next.binding
        {
            if previous.generation == next.generation {
                return Ok(());
            }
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
