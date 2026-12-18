# Rust workflows

`studio-workflow = { path = "workflow-engine" }` works on native and WebAssembly. Both targets read and edit 1.x definitions, store and follow runs, merge concurrent changes, show the graph and edit notes, controls and answers. Eligible native installations drive work. The browser never claims leases or starts a process.

## Controller integration

Create one service per GPUI root and receive events through one foreground task. Give the service its own bridge session subscription. A cloned receiver would divide updates between consumers.

The ordinary workspace revision probe wakes subscribers when the workflow revision changes, even when all chat files stay the same. This uses the current paired session. Each subscriber keeps the newest hint and fetches every intervening change. A separate ten-second refresh still picks up lease changes and helps recovery after outages.

```rust
#[cfg(not(target_family = "wasm"))]
let (workflows, events) = WorkflowService::desktop(client.clone(), environment_id, bridge.sessions());
#[cfg(target_family = "wasm")]
let (workflows, events) = WorkflowService::viewer(bridge.sessions());

workflows.send(WorkflowAction::Watch(vec![document_id]))?;
```

- Send `WorkflowAction::Sync(full_patch)` once the desktop store is open. A driver cannot start until that snapshot arrives. Send committed deltas after each save, including remote changes. A patch includes the complete id order, metadata and changed chat handles. Forward computer heartbeats with `Presence` and account readings with `Usage`. Use the exact account that returned the reading.
- Send each native `studio-workflow-call` signal as `Tool(value)`. A signal only wakes the service. It reads the host's registered calls using `pending_workflow_calls`, checks their parent and mission and answers through `answer_workflow_call`. It recovers calls already pending at startup. Do not reply a second time from GPUI.
- `Index` carries summary rows, lease holders and this computer's watch status. Replace the entire watched set whenever the visible documents change. `Opened` contains a current document, its last sequence and complete activity since creation. Reads after the initial load request only the unseen events. `Clear` invalidates all documents, dialogs and callbacks from the old workspace. Keep the Viewer signed out until its bridge verifies the binding.
- `Save` takes the original revision and definition as the merge base for an existing document. `Response` with the same id contains either an error or the accepted revision. Adopt the returned `body` on save, as another writer may have changed the graph. `Remove` takes the last observed revision. `Start`, `Dynamic` and `DynamicFromChat` take a fresh run id. `Command`, `Answer` and `Note` amend the saved run. A successful command response means the command was saved. Await `Opened` to see what the driver did.
- Show `Alert` once and surface `Error` independently of document responses. Desktop receipts share the installation's trigger file. Browser receipts use the verified workspace in IndexedDB. An explicit sign-out clears that browser scope. `Shutdown` releases current native leases when it can still reach the store.

For each `WorkflowUpdate::Host { id, method, args }`, use the ordinary account and workspace send gates. Respond with the same id in `WorkflowAction::HostResult`. Never move the call to a different environment or account silently. Methods whose result is unused accept JSON null.

| Method | Arguments | Result |
| --- | --- | --- |
| `startChat` | `id`, `title`, `settings`, optional `location`, `text`, optional `mission` | `{ "replyId": "…" }` after durable acceptance |
| `sendToChat` | `conversationId`, `text` | The accepted reply id as above |
| `steerChat` | `conversationId`, `text` | Null |
| `stopChat` | `conversationId` | Null |
| `releaseChat` | `conversationId`, `closed` | Null |
| `switchAccount` | `conversationId`, `connectionId` | Null |
| `refreshUsage` | `provider`, optional `connectionId` | Send the actual snapshot separately through `Usage` |
| `screens` | `environmentId`, `request` | Unmodified `manage_screen` or remote `screens` response |

Keep `mission` with the orchestrator's chat, including resumed turns. Use the assigned conversation id on retries. Apply a release only after the current turn ends. Job polling reads headers first and all output after the command ends. Nothing truncates a job's output or imposes a duration on user work. A user-specified timeout on a command remains part of that command.

## Persistence and execution

Native storage uses the host's workflow file commands. The index commits lease changes and tombstones. A document commits the event cursor in its segmented history. Recovery ignores an uncommitted append. When a paired relay advertises workflow support, local documents move only after a successful write or verification of identical content and event history. Keep both copies when they differ. A browser without a verified relay has no workflow store.

The native driver uses lease renewal, conditional writes and deterministic identifiers. It persists an activation before dispatching work. An ambiguous write result requires rereading the run before effects resume. A dynamic run records plans, agents, notes, questions, timers, child work and session handover state. Watches, queued events and overlap records use `triggers.json` with the active workspace in 1.x format. Other scopes are retained separately. An unreadable trigger history is reported and left intact.

The seven automatic start types share 1.x trigger settings. These cover schedules, changed chat state, another workflow ending, webhooks, computer availability, usage resets and commands that print items to watch. Webhook authentication and delivery deduplication remain the relay's responsibility. The driver rechecks hours and overlap before it activates a pending delivery. The original scheduler's latest-slot catch-up rule applies. Stable watch versions and event ids match the production TypeScript implementation.

## Verification

Run from this directory with the root Node dependencies installed. The browser check also needs Playwright Chromium and WebKit, the Rust WebAssembly target and a matching wasm-bindgen CLI. It accepts the build guide's local binary or a path in `WASM_BINDGEN`.

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown --all-targets -- -D warnings
cargo test --locked
node tests/browser.mjs
```

The desktop fixtures create their own temporary profiles and start the actual native host helper. Each relay listens on loopback with an isolated directory and ephemeral key. Node 24 runs the original TypeScript reference for graph, storage, merge, watch and scheduling tests. The process fixture speaks the Codex app-server protocol using synthetic answers.

- `storage` covers 1.x interoperability, segmented history, an interrupted append and deletion. `controller` covers migration, concurrent writes, remote commands, answer races, temporary disconnection and alert deduplication.
- `runtime` covers two eligible hosts, exclusive driving, an answer during pause, failure before a commit, loss of the response after commit, single dispatch and streamed replies.
- `tools` exercises all six general and thirteen dynamic tools with a registered parent. It includes pending-call recovery, altered duplicate signals, stale saves, a child workflow, a timer, a native screen data round trip, a question and a resumed worker.
- `triggers` covers all seven automatic start types, signed webhook rejection and duplication, command output from an isolated folder, queued work across service and relay restarts, watch changes after a simulated absence and output handoff.
- `tests/browser.mjs` compiles a real wasm-bindgen client and pairs it through `Bridge::viewer` with a separate native app helper running `Bridge::isolated`. Chromium and WebKit in phone emulation both exercised create, run, lease ownership, pause, reload, receipt suppression, note, answer, resume, history, a worker chat, removal and sign-out. The browser cannot execute a host action in this harness.

The fixtures validate the service contracts. They do not render a GPUI window, sign in to a live provider, send a mobile notification or simulate iOS scheduling on real hardware. Native platform integration, the user-visible editor and physical-device behavior need separate verification. Workflow services build with the sibling domain, host, alerts, usage and relay crates. The browser test alone also links the sibling bridge.
