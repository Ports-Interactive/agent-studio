# GPUI workspace bridge

Add `studio-bridge = { path = "bridge" }` on both targets. There are no feature flags. The crate uses a single ordered replica owner and independent jobs and heartbeats. Desktop runs this on a Tokio runtime outside the window. The Viewer uses browser futures. A GPUI component keeps the cloneable sender, receives `BridgeEvent` from the returned async channel in one task and uses `send(Command)` without waiting for I/O. Public shapes are in [src/api.rs](src/api.rs).

## Workspace administration

The Settings page calls `bridge.administer(studio_relay::administration::Request::Read)` and awaits the result off the rendering path. Send writes through this method only after the administrator list matched the current binding. Each invocation captures a verified session. Signing out or switching the workspace retires outstanding requests, including an already queued response that the application has yet to read. Use `Answer::Hidden` or `Failure::access_lost()` to clear all controls and secrets. A temporary read failure disables writes until access is verified again.

This method runs directly against the relay on both targets. Never send administration requests as jobs, inspect a provider account to determine privileges or persist a returned key. The isolated native and browser tests exercise owner and member roles, old relay responses and delayed requests during sign-out.

## Startup and saves

- Desktop creates `Bridge::desktop(client.clone(), installation_id, profile)` after starting its own host and loading the device workspace. Send `Seed` with the complete initial patch before `Restore`. A desktop always has a local store. Pairing passes through the host's protected credential and installation checks. An explicit disconnect removes the pairing and keeps the binding.
- On desktop, restoration checks the relay's instance and workspace before syncing, including when the host has a cached connection. A missing revision route on an older server falls back to `GET v1/state`. An interrupted response, 408, 425, 429 or 5xx retries on the same installation while that restoration is still current. Rejection (401 or 403), a different workspace or instance and a damaged local binding stop restoration. A pair, disconnect or shutdown retires the previous generation synchronously.
- The browser creates `Bridge::viewer()` and sends `Restore`. A verified `Ready` is the first point at which the workspace may mount. Use `Pair { origin: String::new(), key }` on this same origin, then drop the key and input. A temporary startup failure retries without publishing. On `SigningOut` or `Disconnected`, drop the Viewer's store, in-memory drafts, image data and dialogs. A changed browser session does not mount another workspace in its place.
- Send genuine local edits through `Publish` with the complete order and changed chats. On desktop first persist the patch via the local host. On the Viewer `Saved(revision)` means the IndexedDB transaction committed. A received sync delta is never an instruction to echo all rows back as local edits.
- Build patches through `Store::outgoing` on desktop and `Store::patch` on the Viewer. Keep their explicit removal IDs and in-memory `observed` reference. Call `Store::mark_published` for the initial desktop seed and on each desktop `Published` or Viewer `Saved` receipt. When `accepts_shared_meta()` is false, skip the older metadata in an incoming poll while continuing to apply its chat and draft rows. The bridge reconciles the pending editor state and returns any corrected projection after the receipt. An unrelated disk acknowledgment cannot retire an edit which the bridge has yet to process.
- On the Viewer only, `ViewerPreferences(value)` arrives after `Ready`, before the initial `Changes`. Assign it to the fresh store with `Arc::make_mut(&mut store.meta).preferences = value`. A verified binding owns its own local defaults. Successful `Publish` writes them before `Saved`. Each tab applies only its edited fields to the latest stored preferences. Sign-out and workspace changes clear the local cache. Native preferences stay in the local workspace file. No preferences travel to the server on either target.
- The viewer emits `SaveFailed { revision, error }` or `DraftSaveFailed { revision, error }` when a write fails. Reject the matching save, release its waiters, keep unsaved data dirty and retry with a fresh patch. On a failed draft save reset the last sent draft revision to the last durable one before retrying. Newer changes from another tab can still be merged before that commit.
- Apply `Changes` with the shared fields in `meta`, rows in `upsert`, removals by id, drafts by key and kept message ids. Use `Hydrate` to open a light Viewer chat. Only write a full export once these reads succeed. On desktop persist the received data before sending `SavedLocal(changes_id)` for a nonzero id. That receipt also covers preceding ids. Waiting for this acknowledgment keeps a sync checkpoint from getting ahead of a saved workspace. Inbound jobs use only settled state.
- Call `receipt.applied(&store)` immediately after `Store::receive`, before any other edits. A poll may have reached the actor while the editor still owned that row during a save or live reply. The bridge retains a reference to the preceding version only for these outstanding changes. It can then merge the queued publication against the same ancestor the editor saw. Applied rows release their old versions independently of the later disk receipt. A failed receive drops the receipt and releases the queued rows.
- A `Draft` carries the editor key, text, mention or scratch details, monotonic timestamp and local revision. A clear has empty text. The bridge returns shared timestamps on receipt, including clears. Desktop saves the separate draft file. On web `DraftsSaved` follows durable local writes. Send `Flush` when backgrounded. `Error` surfaces failed operations.
- Use `Shutdown` when stopping the network worker. An ordinary shutdown retains the pairing. `Disconnect` signs out.

`bridge.sessions()` returns an independent subscription for services such as workflows. The channel sends the currently verified Relay, or None, then each replacement. The previous session and its clones retire synchronously on a change. Discard private service state on None, including any agent commands waiting for a response.

## Commands and events

Desktop sends the latest v1 status in `Presence`, using `connections`, `running`, `monitoring`, `features`, `queues`, `repositories`, `start` and `accountUpdates` as supported. Browser heartbeats advertise no execution capability. Match the pinned connection to the owning computer, including a WSL environment's `discoveredOn`. Require that exact account's verified ready status before adding a reply.

```rust
use serde_json::json;
use studio_bridge::{Bridge, Command};

fn models(bridge: &Bridge, connection: &str) -> Result<String, String> {
    let id = studio_domain::new_id();
    bridge.send(Command::Request {
        id: id.clone(),
        method: "models".into(),
        args: json!({"connectionId":connection, "provider":"codex"}),
    })?;
    Ok(id)
}
```

Use the v1 `routed` payloads and camelCase job names from `src/lib/transport.ts`. Environment operations `folders`, `repository` and `screens` require `environmentId`. Other requests require `connectionId`. A native command name cannot dispatch through the relay. Each operation needs its own UUID. Match `RequestEvent` and `Response` by that id. Never log commands, sign-in views or workspace pairing keys. `AttachImage` returns the image reference in `Response` and `ReadImage` returns bytes in `Image`.

Use `Run` with the domain run and its original UUID. The bridge publishes the chat and image references before remote submission. A lost response triggers status reads by id without resubmission. On the execution host `Follow` names the imported chat and run to follow. Feed every `RunEvent` to the shared typed reducer. Resolve `Finished` with complete, cancelled or error, save and publish the changed host chat. The host retains history beyond the relay's live event window. `Cancel(id)` targets the matching operation.

After a failed cancellation POST the bridge reads that exact job again. A terminal state or an accepted cancellation settles through the normal job events. An active job without a cancellation emits `CancelFailed { id, error }`. Enable Stop again only while that run still belongs to its current chat. A new cancellation requires an explicit action. Temporary status read failures retry without posting another request.

For `signIn`, retain the original request id until the terminal response, including across a failed Cancel. Keep the provider, connection and login id together. A remote `signInCode` is accepted only if the pinned native helper still reports that connection and login id waiting for a code. A host restart cannot submit a code or a cancellation to the replacement helper.

## Workspace sync and recovery

The desktop heartbeat runs outside sync and GPUI. A successful destructive claim adds its job IDs to the verified session’s heartbeat until their last status write, including while a local save or a provider call is pending. The original GPUI run list and monitoring details are preserved. Unreceived claims expire on the relay and cannot be replayed. A terminal or retired job stops only its own waiting remote sign-in. The desktop still owns its ordinary replies. Desktop presence names the running application session. A service advertises the server feature and omits the session.

Listen for `BridgeEvent::SyncStatus` alongside `Connection`. Its `synced_at` is the last completed sync in Unix milliseconds. The event repeats when the revision, remaining conversations, held images, error or fleet collision changes. Idle checks do not invalidate the UI. Keep status in the current binding. Reset it on sign-out or a new Ready.

Expose the recovery action only for `fleet_conflict`. Flush local changes, retain the current metadata and ordered IDs and call `Bridge::resolve_settings(meta, order)`. The call returns a future owned by the active connection. Never hold a GPUI borrow across the await. Native recovery writes a version 3 backup in the isolated profile’s exports directory, including local preferences, queued work, restored light rows and available images. Browser recovery saves the local viewer state in one IndexedDB transaction. On success, recheck the session and current fleet before applying only `Recovery::fleet` through the store’s ordinary local save. Keep the old fleet if saving fails. Show `Recovery::path` and the count of unavailable images. A disconnected session, changed local copy, failed backup or invalid remote response cannot apply a fleet.

Native tests exercise the backup and verify the saved preferences and full conversation, repeated restore, outage retry and explicit logout. The WASM test injects an abort partway through a multi-chat backup, checks the transaction rolled back and retries before sign-out. The fixture stores the temporary pairing input only in memory and permits loopback addresses exclusively.

On the PWA, call `Bridge::flush_confirmed()` before `viewer_changes(None)` for a review of unpublished edits from the old Viewer. Keep the returned `ViewerReview` in the open dialog. Only after confirmation flush again and pass `Some(review)` to `viewer_changes`. Closing the dialog drops the pending future, canceling a request that has not reached its write. After typed validation and a successful cache transaction the actor emits the usual `BridgeEvent::Changes`, wakes polling and returns `Ok(None)`. A conflict needs a new review. The bridge never requests an old workspace key.

## Isolated checks

Run from this directory with the repository JavaScript dependencies and the pinned GPUI wasm-bindgen installed. The browser harness also accepts `WASM_BINDGEN` naming the matching executable.

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown --all-targets -- -D warnings
cargo test --locked
cargo test --locked --manifest-path ../host/Cargo.toml --lib relay::pairing_store:: -- --test-threads=1
node tests/browser.mjs
```

The native test checks the API with the real 1.x loopback relay, a new profile, host child, disk checkpoints, drafts, dropped connections, stale runs, account ownership, deletions and the Codex protocol fixture from the host tests. `Bridge::isolated` is for this setup alone. It accepts a literal loopback address and keeps the transient key out of OS credential storage. A disposable profile retains a binding.

The same fixture exercises two simultaneous synthetic Claude sign-ins, a cancelled first login, successful second login, wrong host, stale code and mismatched account. It also uses Codex model discovery, context and a full remote file reply to retrieve the recorded PNG, document, table, file and model through the authenticated relay. Folder browsing reads only a synthetic home. It never starts real WSL or accesses an installed provider.

The relay test advances the loopback server’s injectable clock while a job update is held. It checks heartbeat renewal across three successive 20-second advances, then cancellation and removal of the lease. It separately drops a claim response, advances the server clock past expiry and verifies the helper never started a login. Expiry with a helper already waiting must release it and reject a stale code.

The filtered host tests run the mirrored connect, resume and disconnect functions with an in-memory pairing store in the unit-test build. The tests use fresh loopback origins and verify independent installations, a server restart, a replaced instance at the original origin, a second workspace, retryable failures, rejection, legacy fallback, and disconnect queued during restore. They leave the OS credential store untested. Keep the filter when checking these flows separately. The bridge test also holds an automatic retry until after sign-out, checks that no late session opens and pairs again explicitly.

The browser test runs the real WASM client in isolated emulated phone contexts in Chromium and WebKit. It signs in, loads the desktop chat light, hydrates it, exercises image references, saves a renamed chat and draft offline, restores during a temporary outage, observes the host receive the changes and starts a remote turn. An actual host process exchanges Codex app-server records with the synthetic executable and sends the reply through the real loopback relay. Both pages lose the session on sign-out. This harness exercises the public channel contract. GPUI rendering, real provider accounts, OS-protected credentials, signed notifications, physical iPhone and production networking require separate verification.

A native `toolOutputModelViews` job reuses eight cached views from renderer 2. On a miss the desktop receives `BridgeEvent::ModelViews { args, respond }`. Route the verified `{runId,toolId,index,format}` to the local surface renderer. Return `respond.try_send(Ok(json!({"views": views})))` or the rendering error. Dropping the channel fails the job. Concurrent requests for the same model share a read and render in this session. Unit tests exercise the cache criteria, deduplication, unavailable renderer and incomplete images with synthetic replies. Testing the actual rendering surface requires the desktop integration.
