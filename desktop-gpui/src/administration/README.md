# Workspace administration

Settings follows the verified workspace at the paired relay. The scope, role, rows, dialog, focus and visibility timer are owned by a single workspace instance. Names, error text and issued keys are excluded from the QA probe. A dedicated read-only editor is created for each issued key and discarded with its undo history. Warning and access checks remain available on a temporary outage. A 401, 403, a changed session, role transfer or a server without this feature withdraws administration.

## Hooks

- Add `pub(crate) mod administration;` to the application and `mod administration;` to the workspace. Add the unit variant `Panel::Administration` and a default `Workspace.administration: administration::AdministrationUi`.
- Call `self.observe_administration(w,cx)` in `render_workspace`. Add `.children(self.administration_card(width,cx))` after New chats in Settings. The renderer starts one 15-second check when Settings opens and skips hidden windows.
- In `workspace_panel`, match `Panel::Administration => self.administration_panel(cx)`. On dismissal of this panel, call `self.dismiss_administration(w,cx)` and return. Confirmation cancel returns to Manage. The generic Enter handler should ignore this panel.
- Call `ws.reset_administration()` when receiving a new Ready, SigningOut or Disconnected event. For opt-in QA only, set `report["administration"] = self.administration_probe(cx)`.
- Wire the private fixture driver via the instructions below. No credential service, installed workspace or external network is needed.

## Isolated verification

The `studio-relay` administration test uses the real 1.x relay with temporary synthetic keys. Bridge tests cover retired requests, a member unable to read administrative controls or write, a server missing the endpoint and temporary failures. The GPUI application tests under `administration::tests` cover access loss, old tickets, self-protection, stale edits and role transitions.

The product journey in `qa/journey.mjs` needs a new `pwaFixture()` and a fresh GPUI workspace with the synthetic CLI. **Do not capture a key screen.** Skip automatic failure screenshots in this scenario on both native and web. Never run it on a real workspace.

1. After `pairDesktop(relay)` run `administration({relay,press,shot,input,state:()=>frame.state,raw:text=>desktop.type(handle,text,18),until:async(...args)=>{await until(...args);return frame.state}})` for native. Use `--administration --native-only` for this pass.
2. Run the viewer after pairing to the same isolated host. After the welcome frame in each disposable context call `administration({relay,press:button,until,state,shot:screen,raw:text=>page.keyboard.insertText(text),page,engine:name})`. Assert a clean error list and finish the context. The fixture intercepts clipboard writes in the isolated page. It never writes to the Windows clipboard.
3. The journey uses Settings to create, manage, disable, rotate and transfer. It checks failed duplicate submissions, protected admin operations, temporary admin storage failure and a missing endpoint, then verifies new privileges in a second synthetic workspace and returns administration to the fixture owner.

The desktop fixture models loopback authentication in memory. It cannot attest to the installed operating system’s protected credential service. Browser emulation leaves physical iPhone acceptance open.

## Connections and settings recovery

Keep a default `sync: pairing::SyncPanel` in the workspace relay link. Reset on new Ready, SigningOut or Disconnected. Route `BridgeEvent::SyncStatus(status)` to `self.relay_sync_status(status,cx)` and return early. This invalidates only the open Connections page or Sync settings dialog. Use `Panel::Relay => self.relay_panel(cx)` in the shared panel dispatcher. Include `report["sync"] = self.relay_probe()` only when QA is opted in.

The recovery control asks the bridge to back up before it accepts any change. Only verified computer and account settings are applied to the live workspace. The local copy includes preferences, the queue and all current chat IDs. A native backup is a v3 JSON file in exports. A browser backup is an IndexedDB checkpoint of locally cached conversations, which may be light and is cleared on sign-out. A failed backup leaves the local settings unchanged. The original fleet is restored if the subsequent save fails.

The `qa/recovery.mjs` journey needs a fresh paired relay, the QA profile’s four synthetic accounts and a saved conversation. Send one synthetic message before pairing and wait for a complete response to persist. After pairing call `recoverSettings({relay,profile,press,shot,input,saved,state:()=>frame.state,type:t=>desktop.type(handle,t,18),until:async(...args)=>{await until(...args);return frame.state}})`. In the viewer after login call `recoverSettings({relay,press:button,shot:screen,state,saved:desktop.saved,until,page,name,type:t=>page.keyboard.insertText(t)})`. Trigger these as `--sync-recovery` in the isolated workspace drivers. The test holds manifest reads, changes the same account locally and at another synthetic client, waits for a genuine fleet conflict, accepts the relay changes and verifies the backup and retained chat.

Run `node desktop-gpui/qa/workspace-native.mjs --sync-recovery --overlap` to hold one desktop or mobile metadata request while the user saves an older account edit. The test requires both an explicit conflict and the unrelated remote instructions in the backup and the recovered workspace. Run without `--overlap` for the offline case.

## Session, job and relay compatibility journeys

Build the Windows and browser release candidates with the same source. Run these separately from the repository root. Each creates its own temporary 1.x server and QA profiles. The desktop fixture uses a memory-only pairing key. Phone-sized Chromium and WebKit use real HttpOnly browser sessions. The execution host runs the project’s synthetic Codex protocol fixture.

```powershell
node desktop-gpui/qa/workspace-native.mjs --relay-lifecycle
node desktop-gpui/qa/workspace-native.mjs --relay-jobs
node desktop-gpui/qa/workspace-native.mjs --remote-controls
node desktop-gpui/qa/workspace-native.mjs --remote-controls --leases
node desktop-gpui/qa/workspace-native.mjs --relay-versions
node desktop-gpui/qa/workspace-native.mjs --relay-versions --draft-store
node desktop-gpui/qa/workspace-native.mjs --viewer-handoff
node desktop-gpui/qa/workspace-native.mjs --viewer-handoff --cross-tab
node desktop-gpui/qa/workspace-native.mjs --chat-collisions
node desktop-gpui/qa/workspace-native.mjs --chat-collisions --renames
node desktop-gpui/qa/workspace-native.mjs --chat-collisions --renames --queued-edit
node desktop-gpui/qa/workspace-native.mjs --chat-collisions --renames --queued-edit --retry-save
node desktop-gpui/qa/workspace-native.mjs --sync-recovery --overlap --omitted-fields
node desktop-gpui/qa/workspace-native.mjs --viewer-drafts
node desktop-gpui/qa/workspace-native.mjs --legacy-images
```

- `--relay-lifecycle` replaces the backing server at the same URL with a different instance, attempts a different private workspace, disconnects midway through a poll and reconnects. The browser changes workspace, observes key rotation in two tabs, checks disabled-member rejection, restores after a server restart and signs out offline. Each engine restarts the loopback process on the same data directory and verifies no new pairing POST. A single uninterrupted process would otherwise rate-limit the combined pairing attempts with HTTP 429.
- `--relay-jobs` distinguishes a rejected submission from a lost response after acceptance. It stops a held run twice, first with a rejected request, then with a lost response after cancellation. The test counts every operation and checks the original run on both clients.
- `--remote-controls` rejects a remote Claude cancellation, loses the retry response after acceptance and signs in again with the synthetic CLI. It checks explicit logout with a background sign-in. The computer picker also selects a synthetic managed WSL distribution, obtains its models and project folder through its Windows peer and returns to the original machine and account. The peer supplies fixture metadata. No WSL process runs.
- `--remote-controls --leases` holds a desktop transfer and advances the loopback relay’s clock to exercise live heartbeat renewal and cancellation. Both clients lose connectivity and reconnect to the same waiting login without resubmitting it. The phone sees a failed sign-in and an explicit Retry after both a lost claim and an expired active login. The check verifies the session identifier persisted by the desktop. No platform or provider clocks change.
- `--relay-versions` uses the same origin and authenticated binding through an image and draft storage upgrade. The fixture removes the capability flags and returns HTTP 404 on those routes while simulating an older server. A photo stays local while text syncs. An unpublished draft survives a reload. An image refused before the upgrade sends afterward with its original bytes.
- `--relay-versions --draft-store` adds two server restarts after sending the draft. The first restores a pre-send draft file. The second creates a new draft store. Both must receive the original clear timestamp. The desktop and phone stay empty and send no more draft writes on subsequent idle polls.
- `--viewer-handoff` opens **Connections → Sync settings → Review 1.x changes** on a verified PWA with an isolated old Viewer cache. Each browser checks cancellation during a held revision request, a stale edit from another writer, a failed IndexedDB write, explicit import, sync to Windows and recovery after reload. The test verifies that the queued message never starts and the old database and drafts stay untouched. The relay client browser test separately writes the source data with the 1.x Svelte serializer.
- `--viewer-handoff --cross-tab` holds a review while a second GPUI tab saves a new draft offline, then repeats with a clear. The first tab must reject both stale approvals, sync each change exactly once and stop writing on subsequent polls. A fresh approval imports the title and instructions. The discarded draft must stay gone after a reload.
- `--chat-collisions` changes chat instructions in the UI. Another authenticated fixture device commits a different edit while the first conditional write is in flight. The real relay returns HTTP 409. The test checks both edits, the distinct copy ID and all tool history and diffs on Windows and on the relay, then opens the copy in the product. Each phone also reopens midway through a download, receives an incomplete page, checks the warning and recovers without losing a row or fetching the full workspace.
- `--chat-collisions --renames` changes an answered conversation’s name twice. The first deliberate name must survive a competing generated title. The second must remain recoverable in a distinct copy when another device also chooses a name. Both copies must retain the original reply, work history and diffs without running another job.
- `--queued-edit` with the rename journey holds an inbound page before the first device saves. The actor knows the latest server revision while its editor still sees the old name. Both names, the shared reply and the copy must converge without another write on subsequent idle polls.
- Add `--retry-save` to fail the browser’s IndexedDB transaction for the conflict copy. Retry must preserve the other device’s edit, save the local choice in exactly one copy and retain both through a restart.
- `--omitted-fields` changes instructions from a client that omits a previously confirmed folder icon. The receiving devices must recover it, stop writing after the repair and then honor an explicit empty icon list. This check runs before the conflicting account edits in the settings recovery journey.
- `--viewer-drafts` minimizes the isolated Windows window, checks the saved draft on disk and on the relay, then restores and clears it. The browser test holds the normal typing timer and dispatches visibility, page hide and blur events. Each must save in IndexedDB and reach Windows. A second offline tab edits the same draft while the first simulates a quota error. Retry must merge both edits once, survive reload, sync and preserve an explicit clear. Mobile page suspension and process termination on an actual phone need a separate check.

- `--legacy-images` reviews a 1.x edit with two occurrences of the same inline PNG. It verifies a single upload after approval, both names and IDs on Windows and the server, and a native preview. At 320 CSS pixels the browser receives a different valid PNG in place of the original and an HTTP 404 on retry. The entire Retry control must stay inside the preview. Only the next valid response can populate the image. Reload at the original width must retain the image references and restored draft without uploading again.

These cases do not use the installed application, Windows Credential Manager, provider accounts, production infrastructure or a physical phone.

Use `qa/reference.mjs` with the unmodified Svelte production build to capture the same management screens in a separate Chromium context. Pass `reference(build, out)` absolute paths to the local build and a fresh evidence directory. Both the application resources and pairing endpoint must be served from the disposable loopback origin.
