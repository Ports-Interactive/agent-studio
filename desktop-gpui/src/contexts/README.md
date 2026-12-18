# Context inspection

One `Entity<Contexts>` belongs to one verified workspace. Keep it outside the conversation tree to share pending reads and recently seen metadata with the composer. Create a new entity for another workspace. The parent subscribes to `contexts::Event` and observes this entity to redraw badges and modal visibility.

## Controller

- Build `Selection` from the active chat or draft. It carries the full `Settings`, optional `Location` and saved `conversation_id`, `forked`, `running`, the three display names, and an optional `context_window`. Set `local` only when silent instruction-size checks are safe. This excludes remote computers, WSL and viewers. Call `select(selection, w, cx)` on changes. Identical selections do nothing.
- Load `dismissals(value, cx)` from device-local `agent-studio.instruction-warnings`. Persist `Event::Dismissed(value)` to this device only. Use `badge()` for the Model context button and collapsed toolbar. A cut file stays red.
- Open with `show(selection, w, cx)` after saving the chat. Mount the entity in an absolute, inset-zero overlay while `open()`. Its header, keyboard and backdrop own dismissal. Call `close(w, cx)` on parent dismissal or workspace teardown while the dispatcher can still cancel owned operations. Drop the entity upon expiry, sign-out or a workspace switch.
- For slash commands, call `refresh(cx)` on explicit invocation. `peek()` returns the current metadata, including `commands` and skill `entries`. Honor `loading()` and `error()`. A failed refresh keeps the last successful timestamp. `invalidate(w, cx)` handles a skills-changed signal. `sharing_changed(w, cx)` also clears the private prompt and management state.
- Prepend the text of `Event::UseSkill` to the existing draft, then focus the composer. Never send it automatically. `Closed` redraws the shell. `SourcesChanged` tells independently held composer results to refresh. This entity already invalidated its own inventory.
- Open `Event::OpenUrl(url)` only as the explicit user action on an authorization link. Use the platform's external opener and route an error to `failure(reason, cx)`. The host alone confirms completion. The QA adapter intercepts this event and never opens a browser.

### Requests

Dispatch every `Event::Request { id, method, args, connection_id }` exactly once through the normal native or remote dispatcher for its captured connection. The existing `Studio::request` accepts these method names and JSON arguments unchanged. Do not coalesce by method. Call `accept(id, result, w, cx)` on the original entity even if its dialog is closed. A late authorization handle may still need cancellation. No request contains a native session path or ID.

| Native method              | Remote job           | Purpose                                                                                             |
| -------------------------- | -------------------- | --------------------------------------------------------------------------------------------------- |
| `read_instruction_files`   | Local only           | File sizes without the provider startup query                                                       |
| `read_context`             | `context`            | Inventory, account commands, memory, hook and MCP metadata                                          |
| `read_native_instructions` | `nativeInstructions` | Recorded native text for a saved conversation on explicit tab entry                                 |
| `manage_plugins`           | `plugins`            | Installed plugin list, changes, details, temporary sources, skill enablement and trusted evaluation |
| `manage_mcp`               | `mcp`                | Server status, add, authentication, callback, polling, cancellation, logout and session changes     |

```rust
if let Event::Request { id, method, args, .. } = event {
    let ticket = *id;
    let original = view.downgrade();
    self.request(method, args.clone(), w, cx, move |_, result, w, cx| {
        let _ = original.update(cx, |context, cx| context.accept(ticket, result, w, cx));
    });
}
```

Never copy requests, prompts, transient authorization details or management editor values to the workspace, exports, diagnostics or logs. Only the metadata projection is cached. The operation ID and connection stay bound throughout cancellation. Pressing Complete or Cancel during a pending automatic check queues that action only until this same operation's response arrives. Closing releases any waiting callback. A different operation, terminal response or failed poll discards it.

## Shared context

Build `SharedContext::new(&fleet, connection_ids)` for one Claude or Codex account and call `show_shared(state, w, cx)`. On `Event::ApplyShared(candidate)`, recheck the latest fleet, running replies, host locality and installation availability using `candidate.apply(&mut fleet, running, local, installed)`. The last two predicates take an environment ID, with the provider as the second argument of `installed`. This operation validates every choice before the first edit. Mark the fleet dirty and wait for a durable save.

On success call `shared_saved(Ok(()), w, cx)` and open the separate sign-ins in `Committed::converted`. On failure call `committed.rollback(&mut fleet)`, mark the reverted metadata dirty, then `shared_saved(Err(reason), w, cx)`. Validation failures require only the last call. A rollback preserves any later source change on the same connection. Sharing never copies a login.

## Isolated checks

Run these checks from `desktop-gpui`.

```powershell
cargo test --release --locked --bin studio-gpui contexts::
cargo clippy --release --locked --bin studio-gpui -- -D warnings
cargo clippy --release --locked --target wasm32-unknown-unknown --bin studio-gpui -- -D warnings
cargo clippy --locked --manifest-path src/contexts/qa/cli/Cargo.toml --all-targets --target-dir target/context-cli -- -D warnings
```

The browser and window journey helpers attach to an opt-in geometry probe. A test driver needs a fresh directory from `host/fixture.mjs` under `out/workspace`. Before starting the app, replace the test CLI directory in the launcher environment with `stageContexts(out)`. This creates separate copies of the two context peers. It leaves the original executables intact, since these may be hard links to a Cargo test binary. The peers require a marked disposable profile and isolated home. They implement a subset of the CLI protocols, never call a provider and write only method names to the fixture operation log.

Send a synthetic Codex request and wait for its conversation to save. For remote verification pair the desktop to a fresh `pwaFixture()`, visit its loopback origin from an isolated browser and block other origins. Hook `Contexts::inspect` to the existing probe and merge `report()` under `frame.contexts`. The lab adapter exposes three entry buttons named `lab-context` for the saved Codex conversation, `lab-claude` for the synthetic Claude account and `lab-share` for the Codex account's source picker. Record `used` and `opened` booleans instead of sending text or navigating. Count `SourcesChanged` as `changedCount`. Count `ApplyShared` events as `attempts`. Use a copy of the synthetic fleet, reject and roll back the first save, then acknowledge the retry.

```javascript
import { stageContexts, verifyOperations } from '../src/contexts/qa/fixture.mjs';
import { exerciseContexts } from '../src/contexts/qa/journey.mjs';

const cli = stageContexts(out);
await startIsolatedWindow({ cli });
await sendAndSaveFixtureChat();
const operations = await exerciseContexts({ until, press, keyboard, type, scroll, shot });
verifyOperations(out, operations);
```

`until(test, label)` returns the matching geometry frame. `press(key)` clicks the marked control, `keyboard(key)` sends a named key, `type(text)` types into the focused field, and `scroll(deltaY)` scrolls inside `context-scroll`. `shot(name)` captures the window. For a phone viewer also pass `mobile: true` and `clipboard: {read, deny}` backed exclusively by a page-local test clipboard. The driver never reads the system clipboard.

The fixture exercises actual GPUI windows, the native host and the 1.x relay. The provider data, OAuth process, paid evaluation response and failing shared save are synthetic. Live OAuth, provider billing, WSL, elevation and physical iPhone behavior remain outside these checks.
