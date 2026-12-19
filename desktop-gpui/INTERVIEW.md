# Questions, approvals and MCP requests

The native and WebAssembly chat and workflow surfaces can host the same `interview::Interview` entity. Each instance owns one request. The parent keeps the entity alive for that request across view changes, dismisses its popovers on navigation and drops it on sign-out. No form input enters preferences or the workspace.

## Ownership and delivery

Construct a form when the typed event or run document arrives. Only use an active target for a request belonging to that exact running reply. The examples below use a GPUI window and the parent view context.

```rust
let target = interview::Target::chat(&chat_id, &run_id, connection_id.as_deref());
let form = cx.new(|cx| interview::Interview::new(target, request, w, cx)
    .track_parent(scroll.clone())
    .motion(motion));
cx.subscribe_in(&form, w, |controller, entity, response: &interview::Response, w, cx| {
    controller.answer(entity.downgrade(), response.clone(), w, cx);
}).detach();
```

- Supply a JSON question request or the public MCP receipt. `Target::History` never loads or answers anything. `Target::Writing` displays an inert Claude draft. `Target::workflow(run_id)` accepts the shape returned by `studio_workflow::question_request`. Pass a trusted chat renderer to `.render_plan(|text, window, app| ...)` to use the full Markdown view in a plan.
- Keep the entity per request, even offscreen. `set_request(target, value, w, cx)` updates its revision in place. `hide(cx)` dismisses open pickers. `close(cx)` withdraws an active request, discards the private body and invalidates every pending callback. Use `hidden()` when laying out answered questions. Preserve the answer in the originating message from its authoritative event just as in 1.x.
- Check `response.ticket()` against the active chat, run, connection and request. Use `response.destination()` to distinguish a provider request from a local page. Only `Destination::Request` carries a transport method and arguments. Open the validated page in the originating browser gesture with opener isolation or on a native worker, then recheck the pending attempt and receipt before applying the result. A successful open still needs Continue. For workflow questions, map `Response::AnswerChat` to `WorkflowAction::Answer`.
- Return the exact ticket with `form.settle(&ticket, result, w, cx)`. The fetch result is the private MCP body. An acknowledgement can be `Ok(Value::Null)`. A failed submission preserves what the user entered. Each attempt has a distinct ticket. Recheck ownership on delivery. Never log or persist response arguments, URLs, private schema, messages or values.

## Scope

The implementation follows `QuestionForm.svelte`, `PlanApproval.svelte`, `ElicitationForm.svelte`, `questions.ts` and `elicitations.ts`. It supports one visible question at a time, arbitrary step jumps, radio and multiple answers, custom multiline answers, explicit skip, cancelled history, approvals for entering and leaving plan mode, and receipt-only history for MCP. Ctrl+Enter or Command+Enter submits a completed final page or a form. It never approves a plan or continues a URL. The field picker, arrow navigation, accessible roles, input titles and invalid-field focus use the shared GPUI controls.

The Rust validator is the existing pure module in `src-tauri/src/providers/elicitation_schema.rs`. Both clients therefore check the same primitive values, numeric and Unicode length constraints, formats, regular expressions, named single and array choices, defaults and permitted URLs as the provider host. Nested named options in `oneOf` and `items.anyOf` are supported. Nested object-valued fields are rejected by that protocol. Private request details are fetched only on rendering a matching live receipt.

## Verification

Run `cargo test --release --locked -p studio-gpui --bin studio-gpui interview` in this directory. Nine model tests passed with synthetic requests, nested choices, old and foreign replies, interrupted pending actions, defaults and invalid URL cases.

On December 18 the isolated development harness hosted the production views with synthetic requests and local acknowledgements. The harness was excluded from the product build. The Windows release executable ran on a hidden desktop at 150% scale with page changes, private form typing and a plan choice. Chromium ran through three pages including arrow selection, multiple answers, custom text, Ctrl+Enter, invalid field focus and a typed MCP submission. In narrow touch emulation, WebKit submitted a named choice, a default integer, a boolean, a checked option and non-ASCII text. Chromium kept Continue inert until an explicit simulated page open. Both browsers used WebGL2. No URL was visited. These checks do not establish physical iOS, provider, relay or workspace integration.

## Integrated request journeys

From this directory, run `node qa/workspace-native.mjs --answers` and `node qa/workspace-native.mjs --requests` after both release targets have built. Use marked synthetic profiles and the private relay supplied by the driver. The installed providers are never involved.

The first journey drives two pages of nonblocking questions while work continues, leaves and returns, retries an answer refused by the isolated app-server, checks the native thread receipt, skips a subsequent request, steers a running reply and stops it. The second distinguishes a browser handoff from a provider action. It intercepts the native launch, gives Chromium and WebKit a routed page with no external request, verifies opener and referrer isolation, and checks disabled Continue, explicit retry, approval, decline, cancellation and interruption. Saved transcripts contain public decisions, no page addresses or private prompts. A successful browser handoff cannot confirm the external service's result. Continue stays a user decision.

The same harness has more focused journeys. Run each from `desktop-gpui` on Windows with both release builds ready.

```powershell
node qa/workspace-native.mjs --writing-questions
node qa/workspace-native.mjs --plans
node qa/workspace-native.mjs --gemini-acp
node qa/workspace-native.mjs --goals
```

- Claude drafts appear as disabled fields until the provider supplies the real request. The test changes chats, uses the keyboard, answers a custom choice and multiple options, and checks withdrawal and the saved transcript.
- Codex can implement a complete proposal in Build while preserving an existing draft. The desktop checks also cover incomplete proposals and Claude approval decisions.
- Gemini retains its plan artifact. The user returns to Build through the mode picker. The test follows the same ACP session through a correction, an elicitation, cancellation and a quota error, then retries successfully.
- Goal tests exercise persistent Codex state, pausing and resuming, including an acknowledgement lost while stopping.

The tests compare the saved record and synthetic provider trace where available. They leave sign-in and live quota behavior to the separate opt-in checks.
