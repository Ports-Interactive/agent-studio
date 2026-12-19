# Workflow verification

[F01–F09](../FEATURE-PARITY.md) include the GPUI user interface and the
[shared execution service](README.md). The source reference is
[the 1.x workflow specification](../../docs/WORKFLOWS.md) together with
`src/lib/workflow-*.ts`, `src/lib/components/Workflow*.svelte`,
`tests/workflows.spec.ts`, `tests/workflow-followups.spec.ts`,
`src-tauri/src/workflow_files.rs` and `relay/workflows.ts`.

## Scope of the checks

- Windows journeys start the actual GPUI release binary on an isolated
  desktop using disposable app data. Subprocesses implement a synthetic
  Codex app-server protocol. Chat state, tool routing, storage, graph
  editing and the host request handling are production code.
- Paired journeys use the original relay on a random loopback port. Each
  test creates a fresh private workspace. Independent clients read the
  saved definitions, logs, chats or runs and check the user's effects
  against their serialized results. Chromium and WebKit use touch and
  phone geometry. Device behavior on iOS still requires a physical test.
- The full Review requests preset is checked structurally against the
  original factory, without running its command. The UI test of that
  untouched preset has no desktop execution host. The separate review
  journey disables automatic starts and uses harmless local Watch output
  and synthetic reviews. It makes no GitHub requests or real posts.
- The command step checks a fixed script and a parameter in an isolated
  folder. The webhook test uses only its disposable loopback relay. No
  live provider logins, external actions or operating-system notifications
  are exercised. Lease transfers use separate temporary desktop identities
  on the same machine.

## Run the checks

Run the [build guide](../README.md) for Windows native release, browser
assets and browser dependencies first. Run the service tests from this
directory, including the browser exercise in [README.md](README.md#verification).

Run the following from `desktop-gpui` on Windows. The first group uses
Playwright directly. The remaining exercises start the isolated desktop
and, where applicable, also pair phones with it.

```powershell
node qa/workflow-graph.mjs
node qa/workflow-hours.mjs
node qa/workflow-preset.mjs

node qa/workspace-native.mjs --workflow
node qa/workspace-native.mjs --workflow-chat
node qa/workspace-native.mjs --workflow-chat --convert
node qa/workspace-native.mjs --workflow-chat --offline-run
node qa/workspace-native.mjs --workflow-worker
node qa/workspace-native.mjs --workflow-worker --drafts
node qa/workspace-native.mjs --workflow-worker --reviews
node qa/workspace-native.mjs --workflow-worker --operators
node qa/workspace-native.mjs --workflow-worker --agent-questions
node qa/workspace-native.mjs --workflow-worker --account-wait
node qa/workspace-native.mjs --workflow-dynamic
node qa/workspace-native.mjs --workflow-dynamic --tools-flow
node qa/workspace-native.mjs --workflow-dynamic --pickers
node qa/workspace-native.mjs --workflow-dynamic --overview
```

For a matched visual reference, build the unchanged Svelte app with
`npm run build` at the repository root and add `--workflow-reference`
to `--workflow-worker --agent-questions`. To reuse a separate local build,
set `STUDIO_SVELTE_BUILD` to its absolute output directory. A second
browser context loads Svelte assets through a private loopback listener
and reads the same running worker. The desktop comparison uses a Chromium
window matching the size of the test desktop. Both phone comparisons use
the same engine and viewport as the GPUI run. Compare each pair at
`worker-awaiting-answer` and `worker-owned`. No reference page submits
answers or starts work.

Each product exercise prints its artifact directory. The harness records
only opt-in QA state and visual checkpoints on the private desktop or
browser. Generated fixture directories can contain disposable credentials,
so share individual reviewed screenshots only. The browser tools expect
the matching build and a current Node version that can execute the 1.x
TypeScript reference.

## Evidence by feature

| Area | Product checks | Service checks |
| --- | --- | --- |
| F01 · Workflow chats | `--workflow-chat` delivers the first assistant tool call and checks chat ownership, width and restart. `--convert` converts existing chats both ways. `--agent-questions` opens a worker from its history panel and checks the fixed chat toolbar. `--pickers` checks account-specific models, reasoning and Persistent. | `tools` validates roles, duplicate calls and scope. The workspace verifies the same idle chat, connection and last message before a delayed conversion or account switch. |
| F02 · Graph and inspector | `workflow-graph.mjs` drives cards, pan, zoom, manual Fit, touch links, duplicate rejection, panel resizing, keyboard controls and cancellation. `--overview` reopens a completed twelve-task mission at readable scale, pans via its minimap and fits it without editing the run. `--pickers` edits two screen steps without opening Screens, then delays a lookup across a workspace switch with matching IDs. | Layout tests compare the original layering and branch order. UI tests check routing, footprint, picker scope and inverse transforms. |
| F03 · Static steps | `--workflow` submits inputs, answers and approvals on each platform and independently checks the chosen branch. Browser users also revisit a completed run via the keyboard. `--operators` exercises conditions, loops, joins, values, wait, Notify and completion. | Model, templates, runtime and driver tests cover invalid edges, branch activation, ordering and retry behavior. |
| F04 · Host operations | `--workflow-worker` checks a synthetic agent reply and its saved reference. `--agent-questions` answers a worker request and a private form through History, then verifies read-only access to a restored worker proposal. The harness also checks the saved answers, blank-input refusal and omission of private values and schema. `--account-wait` checks sign-in recovery without a fallback to an excluded connection. `--operators` reads and messages the chat, exercises screen data and actions, passes a command parameter and waits for a child. It also exercises a failed step with retries and an error port. | `tools` and `runtime` exercise the native protocol, screen persistence and one dispatch following an interrupted save. |
| F05 · Starts | `workflow-hours.mjs` edits active weekdays, schedules, pause and resume, queued starts and webhook URLs. It refuses clipboard access before accepting a second gesture. | `triggers` covers schedule, chat, computer, webhook, workflow, usage reset and Watch. Tests cover duplicate delivery, clock windows, pause and queued work across restart. |
| F06 · Dynamic execution | `--workflow-dynamic` records an orchestrator plan, question, answer and delegated reply. `--workflow-chat --offline-run` repeats this scenario without a relay and reopens the completed run after startup. | `handoff` moves the driver, original notes and an outstanding question across hosts, then continues without the original host's transcript. |
| F07 · Durability | `--drafts` reopens after failed saves, reload and lost receipts. `workflow-preset.mjs` concurrently edits the same definition from another device. | `storage`, `controller`, `runtime` and `handoff` exercise history, tombstones, migration, revision conflicts, lease ownership and ambiguous write receipts. |
| F08 · Calls and waits | `--tools-flow` uses all six general tools and holds the originating reply across status waits, answers and a lost save response. Background work remains out of Active until it asks. | `tools` covers all thirteen dynamic tools as well, with parent validation, pending-call recovery, timers and questions. Alert tests check device receipts and suppression. |
| F09 · Review requests | `workflow-preset.mjs` creates and edits the supplied preset. `--reviews` drives Post, Skip, then Post on one synthetic review key, retaining its account and chat. | `preset.mjs` compares the full factory output. Driver tests cover independent keys, no-action cases, contention, lost account availability, account changes and pause during a handover. |

## Recovery checks

A desktop can start the workflow driver before selecting a conversation.
Its first quota lookup uses the account's provider and connection directly.
Reading the active conversation here caused a startup panic reported as
`panic in a function that cannot unwind` on Windows. The earliest isolated
diagnostic identified `Workspace::settings` before the later panic in
Rust's unwinding guard. Check the first diagnostic in the test profile
and re-run `--workflow-chat --offline-run` on a fresh profile when changing
the startup sequence.

For an unpaired desktop the driver's readiness comes from local checks
including the host of a WSL connection. Waiting for the relay to echo
those checks stalled the first delegated step even after its user had
answered. On a binding change the service clears the old computer list
and quota readings. The desktop seeds its own checks again. The new
session supplies peer state.

A run summary can arrive before the chat that holds the worker's
question. The subsequent update can be a light projection. Requiring the
full transcript left History empty until someone opened the worker.
`--agent-questions` checks that either incoming update refreshes the
controls. History accepts answers and forms before the worker opens.
After choosing an answer, wait for `flow-submit-answers-ready`. A click
on the earlier, disabled control can leave the question unsent.

The phone check measures the full-width question panel, opens the worker
without changing its account or model and answers both a choice and a
private form through History. It constrains the viewport to 390 × 510
while the text editor still has focus, then scrolls to Accept and checks
the narrower timeline after completion. Physical keyboard occlusion and
safe areas still need a device check.

On Chromium with a scale factor of two, constructing a synthetic pointer
without its `view` produced canvas offsets at half the intended position.
An event at (41, 510) reached (20.5, 255), while the same trusted tap
reached (41, 510). The shared scrolling helper supplies `view: window`
and checks the actual canvas hit before sending the rest of the swipe.
Both Chromium and WebKit reached (41, 510) after this correction.

The workflow divider used to install its release listener on the next
frame. A fast click finished before that frame and the following arrow
key was ignored. `workflow-graph.mjs` uses an ordinary down and up, a
keyboard step, a subsequent drag, Escape and reset. It also checks that
these view changes leave the saved definition revision alone.

The account wait check starts from a fresh isolated profile with two
synthetic Codex accounts. It excludes the account with the higher usage
via Settings. The fake CLI then reports that the other one needs sign-in.
Both phone viewers see the waiting step and the saved run still contains
no worker. When the same connection becomes available again, the
desktop retries, creating one chat with the original connection and the
exclusion still in place. This verifies readiness handling. It does not
exercise a provider login.

## Watch recovery

A schedule can become due as the Watch restarts. Refusing a generic next
workflow write in this case can fail the schedule unexpectedly with
`Relay request failed (503)`. The Watch test scopes its rejection to the
run ID derived from the observation key and version. It checks that the
server has no document and the previous version remains in local
history, then advances only the disposable profile's next check. A
second check commits the item once. A third check makes no further
changes. Other tests retain the generic interrupted-write case.

## Nested JSON

Watch results, Set fields and command output can contain arbitrary JSON.
The ordinary recursive JSON visitor could turn a valid result into a
missing value or reject a saved file as unreadable. The workflow store
uses heap-backed traversal for nested input, output, equality and cleanup.
Trigger queues retain the raw value across a scope switch. Driver steps
share unchanged values when a loop or branch copies its input.

The browser test sends the original Wasm event strings across the test
boundary. Returning parsed JavaScript objects through Playwright instead
failed with `Cannot serialize result: object reference chain is too long.`
The harness parses the entire event on the test runner and checks every
level of the result plus the independently rendered workflow output.

The triggers test exports the history of a 512-level Watch result, reads
it back through `WorkflowDoc::from_json` and compares the restored run to
the original. The portability tests verify an 8,192-level workflow body
beside the original messages and an undo entry. Both the transcript reader
and the offline text preview reopen the archive. Duplicate, incomplete or
syntactically invalid sections fail. The archive keeps the public 1.x
`workflowStore.docs` and `workflowStore.events` fields. Reopening transcripts
does not install or execute the included workflows.

Saved screen values can reach the same depth. The native helper reads
each key as validated JSON text. It applies the original identity, key,
locking and atomic-write checks before replacing a value. A save of
`null` removes only its own key. The public screen API, MCP reads, 1.x
relay jobs and files retain their ordinary JSON objects. An internal
text field crosses the helper pipe only where a recursive JSON visitor
could overflow. The relay client refuses that private field as an input
from a peer. A read returns an actual object to the sandboxed screen.

`--operators` writes, reloads and clears a 512-level branch inside a run.
`node qa/workspace-native.mjs --screens` exercises the screen sandbox
itself, including the relay envelope near the recursive parser boundary
and an untouched sibling key. The host pages journey checks the file and
its malformed-write recovery. In unit tests the round trip uses the same
typed serializer as storage. Passing a deep activation through an extra
recursive `json!(run)` fixture instead hit `recursion limit exceeded`
in the test before it could verify the actual save.

## Condition evaluation

`tests/conditions.mjs` derives expected results from the 1.x template
module. The native and browser tests consume the same rows. They cover
whitespace, empty values, number formats, signed and fractional array
indices, placeholders, loop bullets, case folding, lookarounds,
backreferences, malformed expressions and deeply nested ordinary groups.

The PWA edits steps and uses the browser's `RegExp` for the differential
checks. The desktop lease holder uses the MIT or Apache-2.0 licensed
`regress` 0.12.0 dependency in Unicode mode. A separate blocking task
evaluates user expressions. GPUI, lease renewal, other runs and user
commands remain independent. A late answer needs both the session
generation and the original operation. Pausing defers the branch,
stopping discards it and lease recovery repeats the pure calculation
without another attempt. A discarded calculation already running in the
native regex engine can use CPU until it returns.

The native parser has a recursion guard. Deep expressions in the
ordinary shared grammar of literals, grouping, repetition, alternatives
and anchors fall back to Rust's iterative parser. Combining very deep
nesting with more specialized JavaScript syntax still depends on the
native library. No full equivalence with every JavaScript engine or
locale is claimed.

## Command start and stop order

A host can start a command before the supervisor learns its job ID.
After Stop commits, the driver releases its lease. The session keeps
only the dispatched request ID, workflow owner and execution environment
until the host answers. A valid job receipt results in one targeted Stop.
Duplicate, malformed or post-rebind replies cannot choose another job.
An unsent effect behind a pause or failed save creates no such obligation.

`cargo test --offline --locked --manifest-path workflow-engine/Cargo.toml
--test runtime` exercises two clients on one temporary 1.x relay. The test
holds five command receipts until four stops have committed. A fifth,
unrelated command receives its normal peek, full output and completion.
A rejected late Stop is visible to the user.
The test substitutes the screen job host and launches no user command.
There is no durable recovery of an unresolved job ID across a process
crash. A host failure while stopping the late job needs separate host
or operator intervention.

## Editing with touch

`node desktop-gpui/qa/workflow-graph.mjs` uses the built app with a
temporary 1.x relay. It combines browser taps with synthetic pointer
sequences dispatched through the application's canvas. The checks cover
tap-to-connect, dragging a port to another card, a stationary hold for
step actions, live preview and cancellation of a card drag, and touch
resizing and cancellation of the side inspector. They check camera and
step geometry together with the saved graph and document revision.
The mouse and keyboard cases remain in the same journey.

Chromium and WebKit emulation do not establish behavior on iPhone or
Windows touch hardware.
