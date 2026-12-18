# Workflow views

The shared GPUI code lives in `src/workflows/`. Calls, leases, durable runs, automation and graph validation belong to `studio-workflow`. The workspace owns verified service lifetimes, ordinary chat state and provider operations. Keep the offline demo in `src/workflow.rs` separate.

## Mounting the views

Create one `Entity<workflows::Workflows>` for the workspace and subscribe in its window. Update the host on view notifications when its own tabs, chat or run badges depend on this child. Route every service update to `view.update(cx, |v, cx| v.receive(update, window, cx))`. The parent processes host requests and alerts separately. Send `WorkflowUpdate::Clear` on private workspace invalidation before admitting another session. Discard queued replies from the old session.

- `workflows::sidebar(&view, cx)` fits between the shared Agent and Workflow tabs and the sidebar footer. The entity owns its search input and filtered list. `badge()` yields the count of active foreground runs and whether questions are pending. `active_runs()` feeds Agent's Active list. `run_mark(summary, millis())` renders its elapsed time, question mark or paused state.
- Mount `view.clone()` below the app bar. With `chat_open()`, place the regular chat card at its left or over it on narrow screens. Keep the graph mounted when covered so it preserves its viewport and the driver's dialog can open. The chat divider and drawer belong to the workspace. `toggle_chat(window, cx)` handles the chat card's close button. Omit that button for `is_draft()`.
- Use `workflows::welcome(&view, cx)` in a new workflow chat, `workflows::driver_button(&view, cx)` in the composer and `workflows::conversion(&view, &chat, cx)` in a Claude or Codex chat's toolbar. Each optional button owns its action. Pass changes in the workflow chat's settings through `remember(settings, cx)` for the next workflow and new agent steps.
- `new_chat(window, cx)` starts a scratch workflow in the remembered mode. `draft(Kind::Static, window, cx)` or `draft(Kind::Dynamic, window, cx)` chooses explicitly. Restore its persisted fields via `restore_draft(value, window, cx)`. `open(id, window, cx)` selects a definition or run. `show_chat(id, window, cx)` restores the graph and selected chat without requesting the chat recursively. `hide(cx)` releases opened items, retaining unsaved edits. `flush(cx)` requests outstanding saves. Inspect `busy()` and any save error before dropping the service.
- Supply `set_catalog(Arc<Catalog>, cx)` when relevant metadata changes. `Catalog::from_meta(meta, here, online, server)` reads fleet, account and balancing metadata. For the viewer, `here` is empty. Fill in the device's IANA timezone, model capabilities per provider and connection, lightweight chat names, recent folders, screen identifiers by environment, and the public relay root in `webhook_base` when supported. Keep credentials out of this catalog. The visible run asks separately for relevant chat bodies.
- Use `chat_role(id)` for list visibility (`owned`), notification ownership (`isolated`), read-only worker conversations, the assistant or orchestrator home link, and external chat banners. `document_id()` is the workflow root while `run_id()` names the selected run. `current()` and `summary(id)` include the title and progress.

## Controller contract

Subscribe to `workflows::Event` using `cx.subscribe_in`. Commands carry owned data and can be dispatched without holding a GPUI borrow.

| Event | Workspace response |
| --- | --- |
| Action | Send the cloned action to the current workflow service. Return the service's ordered responses to the view. Never synthesize success. |
| Show | Remember the document, run and chat IDs in Workflow mode and select the indicated view. |
| NewChat | Create a scratch chat with the supplied settings and the supplied workflow JSON field. |
| DraftChanged | Replace that field on the active workflow draft. |
| Bound | Use the acknowledged binding to create or adopt its chat and dispatch the original request. See below. |
| BindFailed | Keep the scratch chat, release the pending send and report the supplied message. |
| OpenChat | Open this chat with its ownership and read-only state. |
| NeedChat | Load this one chat and call `set_chat(Arc<Chat>, hidden, cx)` or `chat_unavailable(id, cx)`. Supply later updates for loaded worker chats too. |
| DeleteChats | Remove the listed owned chats after confirmed workflow or run deletion. |
| Interview | Process this worker's chat form exactly as in [the interview component](INTERVIEW.md), including origin checks, URL decisions and settlement. |
| Flash | Show the supplied message. |
| Closed | Leave the removed workflow or cleared session. |

On a first send, retain the full pending request. Call `bind(text, settings, location, None, cx)`, which returns a document ID. Wait for the matching `Bound` before changing the chat or dispatching a provider. `conversation_id` either names the new assistant or orchestrator, names an existing chat being converted, or is absent because the other computer owns the orchestrator. Only the first two cases dispatch locally. Preserve attachments, mentions and settings. Set the chat's instructions from `instructions`, merge `request` into the run request, and use `prompt` only when present for a conversion. A binding without a conversation ID must never start a second orchestrator.

## Verification boundaries

The test modules cover editing and conflict rebases, model and account changes, schedule resets, trigger and run selection, per-computer continuation, ownership and background runs, typed first sends, graph routes, trigger and step labels, static and dynamic projections, history, template byte ranges and responsive layout thresholds. The shared layout tests live with `studio_workflow::layout`. `node desktop-gpui/qa/workflow-icons.mjs` verifies the glyphs against the installed Lucide component package. These checks by themselves do not establish rendered parity, provider execution, a relay round trip or physical iPhone behavior.

## Exercising a paired desktop and two viewers

Use `qa/workflow-journey.mjs` with the isolated workspace driver. The parent supplies its existing `until`, `press` and `shot` functions and the initial `nav-workflow`, `nav-agent` and viewer `open-nav` controls. The host must remain present, online and able to drive workflows throughout the test. In a test build only, attach `Workflows::inspect` to the geometry probe and publish `Workflows::report()` under `workflows`. The probe exposes counts, states and hit rectangles. It never needs names, prompts, paths, inputs or authentication data.

`exerciseWorkflows({ relay, out, until, press, shot })` requires a fresh loopback fixture with no workflows. It seeds a manual travel checklist, opens a step, checks inputs, selects a route and takes each confirmation branch across three runs. The desktop remains the execution host. Each client checks the relay's stored question answers, activation order, branch and final output independently of the UI. The browser legs use fresh phone contexts. A sign-in failure, missing branch, extra run, stale form or clipped control fails the journey.

### Component checks on 18 December 2026

- The standalone GPUI integration harness passed 28 workflow tests and Clippy with warnings denied on Windows and WebAssembly. Separate shared layout tests belong to `studio-workflow`. The icon check covered 26 glyphs.
- The real Windows GPUI window on a hidden desktop and Chromium and WebKit in 390 × 844 phone emulation used the same local relay. The harness injected an ephemeral pairing and isolated profiles. The shared `workflowRun` and `verifyTrip` checks passed for approval, rejection and approval respectively. The first phone pass caught a clipped submit button. The revised waiting area leaves space for full-height answer controls and has its own scrollbar. All three passed after the fix. The captures under the local harness's `artifacts/appearance/paired2-*` show graph, settings, inputs, question, confirmation and history.
- The isolated desktop also drove both branches with local storage. Chromium editing covered pointer drag, title autosave, template insertion, keyboard driver choice, remote deletion, an injected 503 followed by explicit retry and an injected conflicting revision followed by rebase. The stored revision after retry contained the changed title. The conflict kept both the remote description and the local title. A seeded dynamic run exercised the orchestrator, worker and task graph without launching agents.
- The comparison source was the unmodified Svelte build with the same synthetic definitions. Inspection of the step settings led to changes to font scaling, card layout, sidebar emphasis and template chips. Local captures include `sflow01-1.png` and `wflow04-1.png`.

The standalone harness uses the actual workflow editor, service and relay protocol. It bypasses the final application's navigation and sign-in. It does not validate an installed provider, worker execution, a real remote computer, a production webhook or an iPhone. The relay test exposed slow refreshes when the service relied on its periodic fallback. Recheck with the workspace bridge's revision notifications and with the full application before treating those paths as verified.
