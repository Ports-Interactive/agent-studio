# Local settings and caches

`src/device_prefs.rs` exposes one asynchronous JSON store interface. Get the store on the UI thread. Each operation submits immediately and returns a future that owns its request. Await the future to display any error. A missing value reads as `Ok(None)`, including after a successful removal. JSON null reads as `Ok(Some(Value::Null))`. Corrupt data reports an error and remains intact until an explicit write or removal.

```rust
let prefs = crate::device_prefs::Store::device();
let read = prefs.read("workflow-agent");
cx.spawn(async move |this, cx| {
    let saved = read.await;
    let _ = this.update(cx, |view, cx| view.loaded(saved, cx));
}).detach();
```

Choose the scope for the value.

| Store | Intended contents | Persistence |
| --- | --- | --- |
| `Store::device()` | Small settings that follow the device, such as a chosen workflow mode or panel width | Native profile, browser `agent-studio.<key>` local storage |
| `Store::workspace(&relay)` | Per-workspace caches, such as retained usage readings | Native profile keyed by the verified relay origin, instance and workspace, Viewer in the relay's guarded IndexedDB store |
| `Store::local()` | Native-only caches for a local, unpaired workspace | Dedicated namespace in the native profile |

Clone the workspace store while its verified session remains active. Acquire a fresh store from the new relay on a session change and clear any in-memory cache immediately. A retired relay fails requests. The Viewer also rechecks its session and workspace inside the IndexedDB transaction, with the same invalidation path as drafts and checkpoints. A shared origin's local storage must never hold workspace contents. No scope is intended for credentials, cookies, secrets, the workspace itself or conversation files.

At native startup retain `let _prefs = device_prefs::prepare(profile_dir());` outside the application loop. The worker waits for input, drains dirty values on exit and performs all reads, JSON conversion and file replacement outside the window thread. A missing profile path selects memory-only preview storage. An unmarked profile rejects reads and writes. Non-file entries and Windows reparse points are refused. The key is hashed into a flat filename. Saving flushes a new same-directory file and renames it in one operation. Back-to-back writes to a key may be coalesced into one commit of the newest value. Reads of that key form a barrier. Each value is committed independently.

The Viewer defers writes to a browser task. Small device preferences follow 1.x JSON encoding, including scalar widths. Workspace values use `Relay::read_preference` and `Relay::write_preference`. Submit one key per unit updated together and keep measurements, credentials and conversations out of device preferences.
