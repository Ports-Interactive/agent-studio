# Agent Studio relay client

`studio-relay = { path = "relay-client" }` works for both GPUI targets without features. The library has its own Cargo workspace and lock. Native HTTP futures require a Tokio runtime. WebAssembly futures run on the browser executor. Keep one sync worker per active workspace, with separate tasks holding `Relay` clones for heartbeats, remote runs and cancellation. Send edits to the sync worker in order. No function starts a provider, guesses another account, logs a pairing key or schedules execution for a later connection.

## Pairing

Desktop uses the relay origin, this installation's UUID, the private workspace key and a previously retained `Binding`, if present. Pairing identifies the workspace before returning a usable connection. Keep the returned binding across disconnects, apart from exported data. A different instance or workspace fails closed.

For a desktop that already owns a studio-host service, use `Relay::from_service` with its authenticated `DesktopLink`. That route keeps protected pairing inside the host and delegates image reads and uploads to its store. Direct `Relay::pair` leaves credentials only in the connection's memory. The isolated loopback checks use that route.

```rust
use studio_relay::{Binding, Relay, Result};

async fn pair(origin: &str, installation: &str, input: &str, bound: Option<&Binding>) -> Result<Relay> {
    Relay::pair(origin, installation, input, bound).await
}
```

The Viewer uses its current origin, a separate device UUID and the server's HttpOnly browser session. Never store the key or pass it in a URL. Drop the sign-in input after use. Keep the shell unmounted until restore or pairing succeeds. A transient failure retries restore on the gate. A missing session presents sign-in.

```rust
#[cfg(target_family = "wasm")]
async fn open(input: Option<&str>) -> studio_relay::Result<Option<(studio_relay::Relay, studio_relay::Replica)>> {
    use studio_relay::{Relay, Replica};
    let id = Relay::environment_id()?;
    let relay = match input {
        None => match Relay::restore(&id).await? {
            None => return Ok(None),
            Some(connection) => connection,
        },
        Some(key) => Relay::pair("", &id, key, None).await?,
    };
    let replica = Replica::load(&relay).await?;
    Ok(Some((relay, replica)))
}
```

Keep `relay.on_session_end(move || { /* clear visible state and return to sign-in */ })?` alive on web. Explicit sign-out calls `relay.disconnect().await`. Remove the replica, composer, dialogs, host list, commands and drafts from memory immediately, even if the server is unavailable. Likewise on any `error.session_ended()` or once `!relay.is_connected()`. `error.transient()` on a read means retain the session and reconnect. Never automatically replay a submitted job, including one with an ambiguous response.

Remote sign-in tickets stay in memory on the submitting connection. An explicit disconnect retires that connection and waits for login submissions and cancellations already on the wire. It rechecks each unresolved job against its original id, source, target, provider and account before requesting cancellation. It leaves ordinary jobs and other sessions alone. `Error::StopSignIn` means the user should check the executing computer. Local sign-out still proceeds. A newer browser session supersedes all cleanup requests from an older tab. Closing a window with `retire()` preserves the pairing.

On web, use `relay.read_preference(key).await` for per-workspace device data, for example cached usage readings. It returns `Result<Option<String>>`. Use `relay.write_preference(key, Some(&text)).await` to replace one entry, and `None` to delete it. Both check the session inside an IndexedDB transaction. A workspace switch or sign-out removes all these local entries. The checkpoint's cursor skips their bodies, and preference writes never change its revision. Device-wide appearance settings belong outside this database.

## Synchronization

Native creates `Replica::new(&relay)` or restores a checkpoint. Web calls `Replica::load` after server verification. Hydrate settings from `replica.meta()`, rows from `replica.chats()` and drafts from `replica.drafts()` immediately after loading. The first poll returns changes since the checkpoint. Each subsequent poll returns only changed records. On a newly paired client, show each page as it arrives. A complete idle tick performs a revision GET only.

```rust
use studio_relay::{Changes, Relay, Replica, Result};

async fn synchronize(relay: &Relay, replica: &mut Replica, mut apply: impl FnMut(Changes)) -> Result<()> {
    loop {
        let delta = replica.poll(relay).await?;
        let again = delta.more;
        apply(delta);
        if !again { return Ok(()); }
    }
}
```

Poll every 2.5 seconds while connected. A competing write yields `retry` and leaves pending records for the next merge. `drain_changes` exposes partial progress after an error. Handle `upsert` by id with field replacement, `remove` as deleted ids, `meta` as a replacement of the shared fields, and `drafts` by key including cleared entries. A conflict between two edits to routing metadata returns `Error::Conflict`. Never silently redirect that work. `missing_images` lists hashes holding individual uploads. Upload bytes with `relay.upload_image` when available. Other chats continue to synchronize. A Viewer keeps conversations light. Use `replica.full_chat(&relay, id).await?` to open one, fork or export.

Send explicit local changes with `put_chat`, `delete_chat` and `set_meta`. Use `put_stream(chat, quiet)` for paced reply updates and `put_chat` for completion, questions and other immediate edits. `set_meta` accepts the v1 replicated settings or a workspace with those fields. Never place local installation data or provider diagnostics inside a conversation. Queue `put_draft(key, text, &details)` on edits, including an empty text on send or discard. A key is `chat:<uuid>` or `scratch:<uuid>`. Details may include mentions, staleMentions, mentionScope and the scratch chat. Draft images remain in session memory. Call `flush_drafts` after a second and on blur or hide. On web, `save(&relay).await` commits local changes to IndexedDB without needing the network. Drafts, chats and the index have separate keys. Sign-out clears the database contents. An old generation cannot save over a new session.

Native storage can call `save_checkpoint(full, |checkpoint| ...)` off the UI thread. Write each changed `checkpoint.rows()` value to its own file, delete tombstones after replacing `checkpoint.index` atomically and save `checkpoint.draft_file` separately when present. Mark success only after durable writes. The index and records are a GPUI sync cache and do not replace workspace v3/v4 files. Restore via `Replica::restore_checkpoint(&relay, index_bytes, |id| ...)`, followed by `restore_drafts` with the separate v1 drafts file and any newer local edits. A missing clean row is downloaded again. A missing pending edit is a storage error.

Use `publish_meta(edited, || observed)` for a queued editor save which can cross a poll. Supply the last shared projection the editor applied, or its previous edit if it has not applied another projection since. An unchanged chat-only save avoids computing the baseline. The return value indicates when the bridge should deliver a corrected projection after the save receipt. A conflicting fleet retains its original ancestor so the next poll or restart must check the external change again.

## Remote execution

The native host publishes connection statuses and running ids with `relay.heartbeat(&details).await` on a task independent of large transfers. The Viewer calls `relay.heartbeat(&json!({})).await`. Render all computers in the replicated fleet. Match `Presence.environment_id` to the actual execution host and check `Presence::available(connection_id)` before a run. A managed WSL distribution resolves through its `discoveredOn` environment. Preserve the selected connection and the original folder location. The Viewer cannot claim jobs or advertise a CLI.

The following function receives the complete v1 RunRequest assembled by the app, including the pinned agent, conversation, history, current message and provider settings. Publish the latest conversation and its image references first. Hold the job id across ambiguous transport failures so the caller can check its status.

```rust
use serde_json::{Value, json};
use studio_relay::{Error, Job, Relay, Result, job_target};

async fn submit_run(relay: &Relay, fleet: &Value, request: &Value) -> Result<Job> {
    let id = request["runId"].as_str().ok_or(Error::InvalidId)?;
    let args = json!({"connectionId":request["agent"]["connectionId"], "request":request});
    let target = job_target(fleet, "run", &args)?;
    relay.submit(id, target, "run", &args).await
}
```

Keep one `EventCursor::default()` per job. The UI schedules this step approximately every 700 ms until terminal. Events can be cumulative snapshots. Apply them through the same typed run reducer used by local execution. Cancel with `relay.cancel(run_id).await`. Terminal success, cancellation and failure are distinct.

```rust
use studio_relay::{EventCursor, Job, Relay, Result};
use serde_json::Value;

async fn step(relay: &Relay, id: &str, cursor: &mut EventCursor, mut apply: impl FnMut(&Value)) -> Result<Job> {
    let job = relay.job(id).await?;
    for event in cursor.changed(&job) { apply(event); }
    Ok(job)
}
```

On the native host call `relay.claim().await` once per pass, then `job.authorize(&relay, fleet)?` before validating the method payload with the host's native command schema. Never execute a raw command string. For each accepted job record every provider event to the owning conversation, then use `job.push_event(event)` to produce the relay's live window. Coalesce updates and call `relay.update(&job).await` while work continues, immediately for a pending answer, and once with terminal status. Respect the returned cancellation bit. Claims and job submissions are not replayable. An application restart can reconcile a previous interruption only for a run the local execution host knows to be dead via `replica.interrupted_here`.

## Isolated checks

Run from `desktop-gpui/relay-client` on Windows with the repository JavaScript dependencies available.

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown -- -D warnings
cargo test --locked
node tests/browser.mjs
```

The tests use `relay/server.ts` with a fresh directory and random key for each loopback relay. No installed profile, external relay, provider credentials or push service are used. The test gateway can drop a draft receipt, introduce a real competing write, simulate an older relay by hiding the manifest route, or return an incomplete page. For GPUI integration, run after building the PWA and import the helper in a Node test.

```javascript
import { pwaFixture, testDevice } from './tests/fixture.mjs';
const relay = await pwaFixture();
try {
  const host = testDevice(relay);
  const { revision } = await host.call('v1/state/revision');
  // Seed a synthetic workspace, then open relay.origin in a fresh browser context.
  // Enter relay.key only in the test's isolated sign-in field.
  await host.call('v1/state/patch', { revision, upsert: [] });
  // Use relay.offline = true or await relay.restart() for recovery checks.
} finally {
  await relay.close();
}
```

`pwaFixture` reuses the GPUI static handler with WASM MIME and gzip support. It forwards only same-origin `/v1/` calls to the private test relay. Session cookies and origin checks remain real. The default fixture deliberately pages one conversation at a time. Pass `{answer: 32_000_000}` for the ordinary relay budget.

The browser check builds a WASM adapter around the same Rust library. It uses the pinned wasm-bindgen from the GPUI build, or `WASM_BINDGEN` pointing to that version. Chromium and WebKit run in fresh emulated mobile contexts. Each tests incorrect keys, session restore over server restarts, transient startup failure, a remote job with synthetic provider events, cancellation, image upload and validation, light chat hydration, multiline Unicode storage, a concurrent tab writing while offline, private workspace isolation, stale tabs, rotation and explicit sign-out. Neither browser submits a push or replays a job.

Native checks cover multi-device jobs, cancellation, incremental transfer, conflict copies, offline drafts, interrupted saves, corrupted pages and image holds. Both targets pass Clippy. These checks verify the library and its real transport against a local 1.x relay. GPUI controls, real provider delivery, physical iPhone behavior and production infrastructure remain separate checks.

### Unsent text during navigation

The editor batches saves during typing. Clearing a 25-byte Unicode scratch and reloading immediately used to restore those 25 bytes on both engines. Waiting for the relay tombstone before reload hid the bug. Even an explicit IndexedDB commit started in the departure handler lost writes in WebKit. Keep the `DraftGuard` returned by `Relay::protect_drafts` on the verified view. The callback reads only edits newer than the last local save receipt, including clears. The active service worker writes their projected bytes to IndexedDB under `event.waitUntil`. The transaction checks the current origin, workspace, relay instance and generation. No user content goes to Web Storage or the shell cache. A direct transaction stages clears early and covers input before a service worker controls the page.

A second edit can enter the save queue before the previous relay echo arrives. Overwriting the first timestamp on submission made a clear after a wrapped replacement restore old text, even with both departure records saved. Each page now tracks the last local commit and the outstanding submission per key in `DraftReceipts`. Local content digests distinguish two different edits with an identical timestamp. Only the matching successful save advances the commit. The editor drops both receipts after accepting the authoritative row. `qa/scratch-reload.mjs` repeats the immediate clear and reload three times without waiting for persistence, then tests a replacement, two tabs and stale sessions. Run with and without `--no-worker` in both engines.

On the next verified load the replica consumes these records and commits the resulting drafts in one transaction. A later clear wins over a stale entry. Concurrent text survives a clear from a tab that never saw it. This handles page navigation. An abrupt process kill that prevents both the scheduled save and the departure event can still lose recent edits.

Run from `desktop-gpui` after building the viewer.

```powershell
node qa/scratch-reload.mjs
node qa/scratch-reload.mjs --no-worker
node qa/workspace-native.mjs --viewer-drafts
```

The first two commands exercise Chromium and mobile WebKit with a fresh browser context, including real reloads after editing and clearing a Unicode scratch, an open second tab and foreign records. The third checks the native desktop and both browsers, including save failures, continuing input and merge on retry. A physical iPhone check remains necessary for app suspension and forced eviction.

`tests/paging.mjs` holds a page request while a second tab saves an unrelated draft. It checks that a three-page workspace needs exactly three page reads, that a real removal survives the same timing, and that a stale writer keeps newly cached edits. Each tab keeps pointers to locally pending rows while it edits, so its own previous offline save is a common ancestor. The test also covers two actual title edits producing a conflict copy, cancellation of an unpublished chat with a pending draft, saved removals and independent metadata changes.

GPUI preserves deliberate renames when a chat has a shared run ID. In 1.x, a model title and a chosen title both carry `titleStatus: "generated"`. Only the former has `titleSource`. When the ancestor is known, one deliberate rename stays with the merged reply. Two different deliberate names retain the relay name on the active chat and the local name in a settled conflict copy. The native sync test checks an advancing live reply and the browser test checks two tabs editing a completed reply.

When publishing through an asynchronous editor, keep the first outstanding `Changes::previous` entry per affected chat until the editor receives the row. Pass it to `publish_editor` or `remove_from_editor` if a local save crosses the poll. This also covers two tabs updating the cache before a publication. Each `EditorRow` is a pointer scoped to a single verified replica and chat. An earlier generation or a different chat cannot supply its merge base. Newer edits on a deleted chat can only reappear in a distinct conflict copy. `studio-bridge` manages these receipts for the application.

Failed cache transactions keep the affected rows staged. A retry uses the editor's last published version as the common ancestor, so the same merged rename or rescued deletion survives repeated saves without generating extra copies. A successful commit delivers the reconciled row and retires its receipt.

Older writers may omit newer settings such as folder icons, per-account colors or individual sidebar lists. Preserve their last confirmed values during a pull. An incremental relay receives one corrective patch if needed. A whole-workspace relay that omits unsupported fields keeps those values locally without repeatedly sending them. Explicit empty lists remain valid clears.

## Private workspace administration

`Relay::administer` takes a typed `administration::Request`. Use `Read` on the current verified session. An administrator receives `Answer::List`. A member or an older relay without the endpoint yields `Answer::Hidden`. A temporary failure suspends writes until the next successful role check. Dropping the verified session invalidates a pending response.

`Create` always creates an enabled member. Transfer administration in a subsequent confirmed `Update`. `Rotate` and `Disable` cannot target the owner or current administrator. A successful creation or rotation returns an `IssuedKey` for immediate display only. Keep it in the open dialog, drop it on close or access loss, and never log, cache, export or put it in a probe. The relay remains authoritative for every action. Error messages use its public operation codes.

Run `cargo test --manifest-path desktop-gpui/relay-client/Cargo.toml --locked --test administration` for real loopback tests against a temporary registry, including role transfer, protected targets, duplicate names, disabled members, rotation, session revocation and restart. A loopback proxy simulates an old endpoint or temporary outage. The tests use synthetic keys and never contact a deployed relay.

## Sync status and settings recovery

Every successful revision, manifest or chat page must match the active relay instance and any returned workspace ID. A mismatch retires all clones and clears the matching browser cache before the next login. A fresh installation behind the same address does not inherit the old workspace. A concurrently established session has its own generation.

`Relay::stores_images()` follows the latest verified revision, including upgrades and downgrades in one connection. A relay without image storage receives no image writes. Previously uploaded hashes are rechecked on upgrade. Drafts stay in device storage while the server lacks draft exchange.

If the draft store changes ID or rolls back its revision, the next exchange reads all draft entries and sends missing and newer edits, including retained clears. A matching echo retires the previously acknowledged version even if the first response was lost. A different local edit stays pending. The loopback sync and browser suites replace only the temporary fixture’s draft store and verify the restored text, the clear, one recovery write and subsequent idle revision reads.

`Replica::remaining()` counts local conversation writes and remote conversations waiting for the next page. `image_hold()` identifies conversations and queued messages waiting on a missing image and distinguishes a relay without image support. A missing image does not prevent syncing unrelated work.

Only an incompatible three-way merge of the fleet sets `fleet_conflict()`. A competing write to the manifest, an expired session, an offline network, an image hold and a stale IndexedDB transaction do not qualify. A recovery caller checks `matches_fleet()` against the local snapshot, creates a durable backup, then calls `recovery_fleet()`. This call authenticates the same workspace, checks the relay instance, reads metadata, and falls back to a legacy state read only if the metadata endpoint is absent. It returns the fleet without modifying the replica. Republish the accepted fleet through the ordinary save path. A newer edit on either side will trigger another review if needed.

Browser backups use one IndexedDB transaction per local snapshot. A new backup replaces only the previous backup in this binding. A failed write rolls the transaction back. The cache cursor skips the backup and preference key ranges while opening live conversations. Sign-out clears both. These rows retain the viewer’s light conversation bodies and stable image references. They are separate from portable export.

The loopback sync tests cover the metadata fallback, repeated conflicts, image holds and rejection before a collision. The bridge browser journey adds transaction failures and cross-tab retry.

## Review unpublished 1.x Viewer changes

The WebAssembly client opens the old browser store only on explicit request, after the relay verifies the active connection. `Replica::handoff` requires a synchronized replica and matching relay origin, workspace, server instance and browser session marker. It reads the old scoped index, checkpoint, unpublished chat rows and local drafts. It can also read a scoped legacy whole-workspace copy. It ignores unscoped data. Opening a missing database aborts its creation. No sign-in state or credential is copied into the GPUI stores.

Pass `None` for a review. Show every returned `ImportItem` and its action, including skips. A review holds labels, scope and version checks, and a digest of the source. Passing the same review back confirms those changes. The replica reads the source again and checks for a changed session, revision, cache stamp, draft exchange or source. The caller validates typed changes before the write. A guarded IndexedDB transaction persists the affected rows and their pending marks together. The next normal sync publishes them. A failed transaction leaves the prior cache and live replica intact.

The review can recover an unsynced title, settings, complete additional messages, new conversations with a matching base revision, compatible shared preferences and previously unshared drafts. It skips competing edits, missing ancestors, changed providers or locations, drafts already present or cleared, queued work, active runs, session changes and removals. An import cannot execute queued prompts. Unavailable images still use the ordinary image hold. The original Viewer keeps every skipped change.

The tests in `replica/handoff/tests.rs` cover legacy and indexed formats, scope isolation, stale ancestors, corrupt rows, missing bodies and draft tombstones. `node desktop-gpui/relay-client/tests/browser.mjs` runs the original 1.x store and serializer against fresh Chromium and WebKit databases and checks cancellation, stale reviews, rejected data, quota rollback, durable retry and no replay. All pairing and writes use a disposable loopback relay.

Each explicit review or confirmation reads the authenticated destination stamp. An offline change from another GPUI tab invalidates the old review even if the relay revision is unchanged. A stale destination reloads the already committed cache through the normal merge path. The bridge schedules one poll, letting the next review see the edit or clear without a page reload. The import still needs a new confirmation. Idle polling does not read this stamp.

Older Viewer copies can hold base64 images where the current relay already has a content reference. Review compares the validated byte hash, media type, file name, ID and length without sending the bytes anywhere. Applying the review commits the original changes in IndexedDB before network publication. On the next verified poll the client checks which unique images are missing and uploads each missing body once. Only confirmed references replace inline data, including copies kept in the common ancestor and removed messages. If the server refuses an image, the local bytes stay inline for the usual conversation update or the next verified load. The 1.x database is read-only throughout.

`tests/photos.mjs` exercises this migration with two actual PNGs. It interrupts both an image upload and a conversation patch, checks the partially converted IndexedDB row, then restores the session and checks the final relay and cache records. The first image is already present on the server and requires no upload. The second occurs twice with different names and IDs.
