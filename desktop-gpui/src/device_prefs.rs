//! Device settings and local, workspace-scoped caches, never exported or synced.
//!
//! Keep a native Guard outside Application::run. Creating a Store and submitting
//! an operation never waits for IO. Await its result to display failures. A read
//! is a barrier for earlier writes to its key. Back-to-back writes of the same
//! key share the result of committing their newest value.
use serde_json::Value;
use std::collections::HashMap;
use studio_relay::Relay;

#[cfg(not(target_family = "wasm"))]
pub use platform::{Guard, prepare};

pub const MODEL_LIGHTING: &str = "model-lighting";

#[derive(Clone)]
enum Scope {
    Device,
    #[cfg(not(target_family = "wasm"))]
    Local,
    Workspace(Relay),
}
impl Scope {
    fn active(&self) -> Result<(), String> {
        if let Self::Workspace(relay) = self
            && !relay.is_connected()
        {
            return Err("Workspace changed.".into());
        }
        Ok(())
    }
}

/// One logical store. Clone this handle when sharing a workspace cache.
/// Handles for a previous session never follow the user into a new session.
#[derive(Clone)]
pub struct Store {
    scope: Scope,
    batch_id: String,
    backend: platform::Backend,
}
type Response = Result<Option<Value>, String>;
type Sender = async_channel::Sender<Response>;
type Receiver = async_channel::Receiver<Response>;
impl Store {
    fn open(scope: Scope, batch_id: String) -> Self {
        Self {
            scope,
            batch_id,
            backend: platform::backend(),
        }
    }
    /// Small, non-sensitive preferences independent of the current workspace.
    /// Web keys use the standard agent-studio. prefix automatically.
    pub fn device() -> Self {
        Self::open(Scope::Device, "device".into())
    }
    /// Cache for a native profile which has never connected to a workspace.
    #[cfg(not(target_family = "wasm"))]
    pub fn local() -> Self {
        Self::open(Scope::Local, "local".into())
    }
    /// Workspace caches require a verified session. The web backend commits
    /// inside the relay's IndexedDB transaction and generation checks.
    pub fn workspace(relay: &Relay) -> Self {
        // Never coalesce requests from independently authenticated sessions.
        Self::open(Scope::Workspace(relay.clone()), studio_domain::new_id())
    }
    fn submit(&self, key: &str, operation: Operation) -> Pending {
        let (tx, rx) = async_channel::bounded(1);
        let request = Request {
            scope: self.scope.clone(),
            key: key.into(),
            operation,
            answers: vec![tx],
        };
        if let Err(error) = self.scope.active() {
            request.finish(Err(error))
        } else {
            self.backend.submit(&self.batch_id, request)
        }
        Pending(self.scope.clone(), rx)
    }
    pub fn read(&self, key: &str) -> impl Future<Output = Response> + use<> {
        self.submit(key, Operation::Read).receive()
    }
    pub fn write(
        &self,
        key: &str,
        value: Value,
    ) -> impl Future<Output = Result<(), String>> + use<> {
        self.submit(key, Operation::Write(Some(value))).committed()
    }
    pub fn remove(&self, key: &str) -> impl Future<Output = Result<(), String>> + use<> {
        self.submit(key, Operation::Write(None)).committed()
    }
}
struct Pending(Scope, Receiver);
impl Pending {
    async fn receive(self) -> Response {
        let result = self
            .1
            .recv()
            .await
            .map_err(|_| "Preference storage stopped.".to_owned())?;
        self.0.active()?;
        result
    }
    async fn committed(self) -> Result<(), String> {
        self.receive().await.map(|_| ())
    }
}
enum Operation {
    Read,
    Write(Option<Value>),
}
struct Request {
    key: String,
    scope: Scope,
    operation: Operation,
    answers: Vec<Sender>,
}
impl Request {
    fn finish(self, result: Response) {
        if self.answers.len() == 1 {
            let _ = self.answers[0].try_send(result);
        } else {
            // Only writes are coalesced, so no payloads are duplicated.
            for answer in self.answers {
                let _ = answer.try_send(result.clone());
            }
        }
    }
}
#[derive(Default)]
struct Batch {
    requests: Vec<Request>,
    slots: HashMap<String, (String, usize)>,
}
impl Batch {
    fn push(&mut self, store: &str, mut request: Request) {
        // Another handle may refer to the same workspace through a distinct
        // session. Treat a switch of submitting handles as a barrier too.
        let key = request.key.clone();
        if let Operation::Write(_) = request.operation {
            if let Some((previous_store, index)) = self.slots.get(&key)
                && previous_store == store
            {
                let previous = &mut self.requests[*index];
                previous.operation = request.operation;
                if previous.answers.last().is_some_and(Sender::is_closed) {
                    previous.answers.pop();
                }
                previous.answers.append(&mut request.answers);
                return;
            }
            self.slots.insert(key, (store.into(), self.requests.len()));
        } else {
            self.slots.remove(&key);
        }
        self.requests.push(request);
    }
}

#[cfg(not(target_family = "wasm"))]
mod platform {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        cell::RefCell,
        fs::{self, OpenOptions},
        io::{self, Write},
        path::{Path, PathBuf},
        sync::{
            Arc, Mutex,
            mpsc::{self, SyncSender},
        },
        thread::{self, JoinHandle},
    };
    const MARKER: &str = ".studio-gpui";
    const PROFILE: &str = "agent-studio/2";
    #[cfg(windows)]
    fn plain(metadata: &fs::Metadata) -> bool {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes junctions as well as symlinks.
        metadata.file_attributes() & 0x400 == 0
    }
    #[cfg(not(windows))]
    fn plain(metadata: &fs::Metadata) -> bool {
        !metadata.is_symlink()
    }
    fn profile(root: &Path) -> io::Result<()> {
        let marker = root.join(MARKER);
        if fs::symlink_metadata(root).is_ok_and(|m| m.is_dir() && plain(&m))
            && fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && plain(&m))
            && fs::read_to_string(marker).is_ok_and(|s| s.trim_end_matches(['\n', '\r']) == PROFILE)
        {
            return Ok(());
        }
        Err(io::Error::other("Missing Studio profile marker"))
    }
    fn existing_file(path: &Path) -> io::Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() && plain(&meta) => Ok(true),
            Ok(_) => Err(io::Error::other("Invalid preference file")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
    fn filename(scope: &Scope, key: &str) -> String {
        // No path component, even a key supplied by a remote host, is ever
        // used as a filename. Include all parts of the public binding.
        let mut digest = Sha256::new();
        match scope {
            Scope::Device => digest.update(b"device"),
            Scope::Local => digest.update(b"local"),
            Scope::Workspace(relay) => {
                digest.update(b"workspace");
                let b = relay.binding();
                for part in [&b.origin, &b.instance_id, &b.workspace_id] {
                    digest.update((part.len() as u64).to_be_bytes());
                    digest.update(part.as_bytes())
                }
            }
        }
        digest.update([0]);
        digest.update(key.as_bytes());
        format!("prefs-{:x}.json", digest.finalize())
    }
    fn persist(root: &Path, request: &Request, name: &str) -> io::Result<Option<Value>> {
        profile(root)?;
        let path = root.join(name);
        let exists = existing_file(&path)?;
        match &request.operation {
            Operation::Read => {
                if !exists {
                    return Ok(None);
                }
                serde_json::from_reader(io::BufReader::new(fs::File::open(path)?))
                    .map(Some)
                    .map_err(io::Error::other)
            }
            Operation::Write(None) => {
                if exists {
                    fs::remove_file(path)?
                }
                Ok(None)
            }
            Operation::Write(Some(value)) => {
                let tmp = root.join(format!(".prefs-{}.tmp", studio_domain::new_id()));
                let file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
                let result = (|| {
                    let mut stream = io::BufWriter::new(file);
                    serde_json::to_writer(&mut stream, value).map_err(io::Error::other)?;
                    stream.flush()?;
                    stream.get_ref().sync_all()?;
                    drop(stream);
                    profile(root)?;
                    existing_file(&path)?;
                    request.scope.active().map_err(io::Error::other)?;
                    // Same directory, one replace operation on Windows and Unix.
                    fs::rename(&tmp, path)?;
                    Ok(None)
                })();
                if result.is_err() {
                    let _ = fs::remove_file(tmp);
                }
                result
            }
        }
    }
    #[derive(Default)]
    struct Queue {
        batch: Batch,
        closed: bool,
    }
    #[derive(Clone)]
    pub(super) struct Backend {
        queue: Arc<Mutex<Queue>>,
        wake: SyncSender<()>,
    }
    impl Backend {
        pub(super) fn submit(&self, id: &str, request: Request) {
            if let Ok(mut queue) = self.queue.lock()
                && !queue.closed
            {
                queue.batch.push(id, request);
                let _ = self.wake.try_send(());
            }
        }
    }
    thread_local! {
        static WRITER:RefCell<Option<Backend>>=const{RefCell::new(None)};
    }
    pub(super) fn backend() -> Backend {
        WRITER.with_borrow(|slot| slot.clone()).unwrap_or_else(|| {
            // An unprepared window has no permission to touch any profile.
            let (wake, _) = mpsc::sync_channel(1);
            Backend {
                queue: Arc::new(Mutex::new(Queue {
                    closed: true,
                    ..Default::default()
                })),
                wake,
            }
        })
    }
    pub struct Guard {
        backend: Backend,
        thread: Option<JoinHandle<()>>,
    }
    impl Drop for Guard {
        fn drop(&mut self) {
            WRITER.with_borrow_mut(|slot| {
                if slot
                    .as_ref()
                    .is_some_and(|b| Arc::ptr_eq(&b.queue, &self.backend.queue))
                {
                    *slot = None
                }
            });
            if let Ok(mut queue) = self.backend.queue.lock() {
                queue.closed = true
            }
            let _ = self.backend.wake.try_send(());
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }
    /// Run before constructing the first GPUI window. None creates an
    /// in-memory store for the offline preview without touching the filesystem.
    pub fn prepare(root: Option<&Path>) -> Guard {
        let (wake, sleep) = mpsc::sync_channel(1);
        let queue = Arc::new(Mutex::new(Queue::default()));
        let backend = Backend {
            queue: queue.clone(),
            wake,
        };
        let root = root.map(PathBuf::from);
        let thread = thread::Builder::new()
            .name("device-prefs".into())
            .spawn(move || {
                let mut memory = HashMap::<String, Value>::new();
                while sleep.recv().is_ok() {
                    let (batch, closing) = {
                        let Ok(mut q) = queue.lock() else { break };
                        (std::mem::take(&mut q.batch), q.closed)
                    };
                    for request in batch.requests {
                        let result = request.scope.active().and_then(|_| {
                            let name = filename(&request.scope, &request.key);
                            if let Some(root) = &root {
                                return persist(root, &request, &name).map_err(|error| {
                                    format!("Could not access device preferences. {error}")
                                });
                            }
                            match &request.operation {
                                Operation::Read => Ok(memory.get(&name).cloned()),
                                Operation::Write(None) => {
                                    memory.remove(&name);
                                    Ok(None)
                                }
                                Operation::Write(Some(value)) => {
                                    memory.insert(name, value.clone());
                                    Ok(None)
                                }
                            }
                        });
                        request.finish(result);
                    }
                    if closing {
                        break;
                    }
                }
            })
            .ok();
        if thread.is_none()
            && let Ok(mut q) = backend.queue.lock()
        {
            q.closed = true
        }
        WRITER.with_borrow_mut(|slot| *slot = Some(backend.clone()));
        Guard { backend, thread }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;
        fn test_dir() -> PathBuf {
            let root = std::env::temp_dir().join(format!("gpui-prefs-{}", studio_domain::new_id()));
            fs::create_dir(&root).unwrap();
            root
        }
        fn receive(pending: Pending) -> Response {
            pending.1.recv_blocking().unwrap()
        }
        fn read(store: &Store, key: &str) -> Response {
            receive(store.submit(key, Operation::Read))
        }
        fn write(store: &Store, key: &str, value: Value) -> Response {
            receive(store.submit(key, Operation::Write(Some(value))))
        }
        #[test]
        fn native_unmarked_profile_never_opens_or_writes_and_corruption_surfaces() {
            let root = test_dir();
            let path = root.join(filename(&Scope::Device, "test"));
            fs::write(&path, b"1").unwrap();
            let guard = prepare(Some(&root));
            let store = Store::device();
            for marker in ["", "agent-studio/1", "agent-studio/2x"] {
                if !marker.is_empty() {
                    fs::write(root.join(MARKER), marker).unwrap()
                }
                assert!(read(&store, "test").is_err());
                assert!(write(&store, "test", json!(2)).is_err());
                assert!(receive(store.submit("test", Operation::Write(None))).is_err());
                assert_eq!(fs::read(&path).unwrap(), b"1");
            }
            fs::write(root.join(MARKER), PROFILE).unwrap();
            assert_eq!(read(&store, "test").unwrap(), Some(json!(1)));
            fs::write(&path, b"{").unwrap();
            assert!(read(&store, "test").is_err());
            assert_eq!(fs::read(&path).unwrap(), b"{");
            drop(guard);
            fs::remove_dir_all(root).unwrap();
        }
        #[test]
        fn atomic_replacement_survives_final_window_and_old_reader() {
            let root = test_dir();
            fs::write(root.join(MARKER), PROFILE).unwrap();
            let key = "../untrusted\0\\nested/印";
            let device = {
                let guard = prepare(Some(&root));
                let store = Store::device();
                write(&store, key, json!({"first":true})).unwrap();
                let old = fs::File::open(root.join(filename(&Scope::Device, key))).unwrap();
                for i in 0..1_000 {
                    drop(store.write(key, json!({"last":i})))
                }
                drop(guard);
                let initial: Value = serde_json::from_reader(old).unwrap();
                assert_eq!(initial, json!({"first":true}));
                store
            };
            assert!(
                device
                    .submit(key, Operation::Read)
                    .1
                    .recv_blocking()
                    .is_err()
            );
            {
                let _guard = prepare(Some(&root));
                assert_eq!(
                    read(&Store::device(), key).unwrap(),
                    Some(json!({"last":999}))
                );
                assert_eq!(read(&Store::local(), key).unwrap(), None);
                assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
                receive(Store::device().submit(key, Operation::Write(None))).unwrap();
                assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
            }
            fs::remove_dir_all(root).unwrap();
        }
        #[test]
        fn preview_reads_observe_order_and_separate_namespaces() {
            let _guard = prepare(None);
            let store = Store::device();
            drop(store.write("a", json!(1)));
            let a = store.submit("a", Operation::Read);
            drop(store.write("a", json!(2)));
            let b = store.submit("a", Operation::Read);
            drop(store.remove("a"));
            assert_eq!(receive(a).unwrap(), Some(json!(1)));
            assert_eq!(receive(b).unwrap(), Some(json!(2)));
            assert_eq!(read(&store, "a").unwrap(), None);
        }
        #[test]
        fn independent_handles_to_the_same_workspace_keep_submission_order() {
            let mut batch = Batch::default();
            for (n, id) in ["first", "second", "first"].iter().enumerate() {
                let (tx, _) = async_channel::bounded(1);
                batch.push(
                    id,
                    Request {
                        scope: Scope::Device,
                        key: "usage".into(),
                        operation: Operation::Write(Some(json!(n))),
                        answers: vec![tx],
                    },
                );
            }
            assert_eq!(batch.requests.len(), 3);
        }
        #[test]
        fn coalesce_each_key_only_until_its_next_read() {
            let mut batch = Batch::default();
            let mut receivers = vec![];
            for (key, op) in [
                ("a", Some(1)),
                ("b", Some(2)),
                ("a", Some(3)),
                ("a", None),
                ("a", Some(4)),
                ("b", Some(5)),
            ] {
                let (tx, rx) = async_channel::bounded(1);
                batch.push(
                    "device",
                    Request {
                        scope: Scope::Device,
                        key: key.into(),
                        operation: op.map_or(Operation::Read, |n| Operation::Write(Some(json!(n)))),
                        answers: vec![tx],
                    },
                );
                receivers.push(rx);
            }
            assert_eq!(batch.requests.len(), 4);
            for (request, expected) in
                batch
                    .requests
                    .into_iter()
                    .zip([Some(3), Some(5), None, Some(4)])
            {
                match &request.operation {
                    Operation::Read => assert_eq!(expected, None),
                    Operation::Write(value) => assert_eq!(value, &expected.map(Value::from)),
                }
                request.finish(Ok(None));
            }
            assert!(receivers.into_iter().all(|rx| rx.recv_blocking().is_ok()));
        }
    }
}

#[cfg(target_family = "wasm")]
mod platform {
    use super::*;
    use std::cell::RefCell;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(catch,js_namespace=localStorage,js_name=getItem)]
        fn get(key: &str) -> Result<Option<String>, JsValue>;
        #[wasm_bindgen(catch,js_namespace=localStorage,js_name=setItem)]
        fn set(key: &str, value: &str) -> Result<(), JsValue>;
        #[wasm_bindgen(catch,js_namespace=localStorage,js_name=removeItem)]
        fn remove(key: &str) -> Result<(), JsValue>;
    }
    fn storage_error(_: JsValue) -> String {
        "Could not access device preferences.".into()
    }
    async fn execute(request: &Request) -> Response {
        request.scope.active()?;
        let key = &request.key;
        match &request.operation {
            Operation::Read => {
                let raw = match &request.scope {
                    // 1.x keeps the lighting name as a bare word in localStorage.
                    Scope::Device if key == MODEL_LIGHTING => {
                        return get(&format!("agent-studio.{key}"))
                            .map(|raw| raw.map(Value::String))
                            .map_err(storage_error);
                    }
                    Scope::Device => get(&format!("agent-studio.{key}")).map_err(storage_error)?,
                    Scope::Workspace(relay) => relay
                        .read_preference(key)
                        .await
                        .map_err(|e| e.to_string())?,
                };
                raw.map(|text| {
                    serde_json::from_str(&text)
                        .map_err(|_| "Could not read device preferences.".to_owned())
                })
                .transpose()
            }
            Operation::Write(body) => {
                let raw = body
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|e| e.to_string())?;
                match &request.scope {
                    Scope::Device => {
                        let key = format!("agent-studio.{key}");
                        if request.key == MODEL_LIGHTING
                            && let Some(value) = body.as_ref().and_then(Value::as_str)
                        {
                            set(&key, value)
                        } else if let Some(value) = raw {
                            set(&key, &value)
                        } else {
                            remove(&key)
                        }
                        .map_err(storage_error)?;
                    }
                    Scope::Workspace(relay) => relay
                        .write_preference(key, raw.as_deref())
                        .await
                        .map_err(|e| e.to_string())?,
                }
                Ok(None)
            }
        }
    }
    thread_local! {
        static QUEUE:RefCell<Option<Batch>>=const{RefCell::new(None)};
    }
    #[derive(Clone)]
    pub(super) struct Backend;
    pub(super) fn backend() -> Backend {
        Backend
    }
    impl Backend {
        pub(super) fn submit(&self, id: &str, request: Request) {
            let start = QUEUE.with_borrow_mut(|queue| {
                let start = queue.is_none();
                queue.get_or_insert_with(Batch::default).push(id, request);
                start
            });
            if start {
                wasm_bindgen_futures::spawn_local(async {
                    loop {
                        let next = QUEUE.with_borrow_mut(|slot| {
                            let batch = slot.take()?;
                            if batch.requests.is_empty() {
                                return None;
                            }
                            *slot = Some(Batch::default());
                            Some(batch)
                        });
                        let Some(batch) = next else { break };
                        for request in batch.requests {
                            let result = execute(&request).await;
                            request.finish(result)
                        }
                    }
                });
            }
        }
    }
}
