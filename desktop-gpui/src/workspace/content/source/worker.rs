//! A single visible source pane owns its private worker. It receives just
//! UTF-8 bytes and the language tag, no workspace state or embedded script.
use js_sys::{Array, Uint8Array, Uint32Array};
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{Event, MessageEvent, RequestCredentials, Worker, WorkerOptions, WorkerType};

struct Reader {
    worker: Worker,
    _data: Closure<dyn FnMut(MessageEvent)>,
    _error: Closure<dyn FnMut(Event)>,
}
impl Drop for Reader {
    fn drop(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.set_onmessageerror(None);
        self.worker.set_onerror(None);
        self.worker.terminate();
    }
}

pub(super) async fn scan(text: &str, language: &str) -> Option<Vec<u32>> {
    // Startup and message transfer cost more than directly indexing a
    // small card. This switches schedulers only, never truncates content.
    if text.len() < 64 * 1024 {
        return None;
    }
    let options = WorkerOptions::new();
    options.set_type(WorkerType::Module);
    options.set_credentials(RequestCredentials::Omit);
    let worker = Worker::new_with_options("source-worker.js", &options).ok()?;
    let (tx, rx) = async_channel::bounded(1);
    let done = tx.clone();
    let on_data = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let result = event.data().dyn_into::<Uint32Array>().ok();
        let _ = done.try_send(result);
    });
    let on_error = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        event.prevent_default();
        tx.close();
    });
    worker.set_onmessage(Some(on_data.as_ref().unchecked_ref()));
    worker.set_onmessageerror(Some(on_error.as_ref().unchecked_ref()));
    worker.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    let reader = Reader {
        worker,
        _data: on_data,
        _error: on_error,
    };
    let bytes = Uint8Array::from(text.as_bytes());
    let request = Array::of2(bytes.as_ref(), &language.into());
    let transfers = Array::of1(bytes.buffer().as_ref());
    reader
        .worker
        .post_message_with_transfer(&request, &transfers)
        .ok()?;
    let packed = rx.recv().await.ok()??;
    drop(reader);
    Some(packed.to_vec())
}
