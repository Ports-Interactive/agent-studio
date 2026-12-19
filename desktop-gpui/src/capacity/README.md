# Reservations, resources and shutdown

The native host owns the gates, process sampler, persistent history, build grants, turns, landing and shutdown interlocks. `studio-capacity` projects its wire data and drives a ticketed, asynchronous controller. This GPUI module presents that state and `src/workspace/capacity.rs` adapts the controller to the workspace. A viewer never starts the local controller. A server can show its broker but cannot arm a countdown or poll hardware.

## Workspace hooks

- Add `studio-capacity = { path = "capacity" }` and exclude `capacity` from the main Cargo workspace. Declare `pub mod capacity;` in `main.rs`, `mod capacity;` in `workspace.rs` and initialize `Workspace.capacity: capacity::Binding` with `capacity::Binding::new(inspect.clone(), w, cx)`.
- Set `Native.server` from the installation's server flag. After restoring local work and limits call `self.start_capacity(w, cx)`. In native host events route `"studio-pc" => self.pc_snapshot(data, w, cx)`. Call `self.capacity_visibility(w, cx)` on visibility, focus, tray show and hide. Apply `self.capacity_appearance(w, cx)` when look changes or before desktop layout with a ready workspace.
- Render `.children(self.capacity_overlay(cx))` above workspace dialogs. Return early from workspace shortcuts when `self.capacity_open(cx)`. Register the reservations command with `self.has_reservations(cx)` and `self.open_reservations(w, cx)`.
- Above the footer use `crate::capacity::meters(&ws.capacity.view, w, cx)`. Replace the old workspace Resources panel with `crate::capacity::footer(&ws.capacity.view, slot, w, cx)`. Append `crate::capacity::shutdown(&ws.capacity.view, slot, cx)` before the browser-only install action. Use `sidebar_tool_count()` to allocate a maximum slot width to each footer action, including the three shell buttons. Each helper returns an option for `.children(...)`. In Settings use `crate::capacity::settings(&self.ws().capacity.view, cx).map(|d| self.settings_card(d, width))`. The offline preview keeps its own Resources page.
- Resolve only the pending message IDs against the cached navigation entries in `Studio::pc_mail_rows`. Map each ID through `ws.repos.index.lead(id)` and pass the resulting `(row_top, row_height, message_endpoint_id, pinned, active)` iterators to `MailLane::new`. Comparison members share the row's position and selection, preserving each member's own delivery state. The lane uses the virtual list's actual clipping bounds and scroll offset.
- The sidebar calls `self.capacity_status(ids, row_state, cx)` with all comparison members or the single conversation ID. The returned `Standing` includes tooltip notes, one priority mark and a separate envelope. A delivered envelope stays visible when another member still has mail in flight. Attach `crate::capacity::mail_overlay(&ws.capacity.view, cx)` to the sidebar. Reduced motion and the sidebar motion preference both disable flights.

- In a running reply call `History::reservation(chat_id, message_id, self.reservation_wait(chat_id, cx))` before projecting the history. Use `wait_label(chat_id, reply.wait_call)` for the live reply heading. Render `Row::Reservation` with `self.reservation_card(chat_id, cx)`. A train may replace its caller's wait row even when it holds no separate reservation. The owner of a waiting measurement has a wait card only while it calls `pc_wait`. After the active body append `self.reservation_tail(chat_id, reply.has_reservation, cx)` so an active grant is visible without duplicating a wait.
- For opt-in QA only, add `report["pc"] = ws.capacity.view.read(cx).report();` after constructing the report. The report omits command arguments, host paths, process names and chat content.

## Safety and recovery

Only native, local desktop profiles may change power state. The workspace adapter rejects power commands and notifications in inspected workspaces, test CLI profiles and installed-provider verification. The controller discards superseded state and cancelled tickets. A pending countdown queries the host, counts locally driven chats and workflow leases, captures edits, waits for local draft, conversation and workflow saves, and offers the relay 15 seconds to acknowledge outstanding changes. Local save failure cancels the attempt. Host and local work are checked again before submission. New work restarts watching. A missing host response never grants permission to shut down.

Run the standalone checks from `desktop-gpui` with Node 24 available.

```powershell
cargo test --manifest-path capacity/Cargo.toml --locked
cargo clippy --manifest-path capacity/Cargo.toml --locked --all-targets -- -D warnings
cargo clippy --manifest-path capacity/Cargo.toml --locked --target wasm32-unknown-unknown --all-targets -- -D warnings
```

The controller tests advance synthetic clocks and examine effects. Six differential suites call the corresponding 1.x TypeScript modules for history, markup data, precedence, chart samples, flight geometry and countdown transitions.

## Reproducing the private Windows journey

The `qa` directory has no production imports. In a disposable copy of the native QA harness only, attach the test sink from `src/workspace.rs` using `#[path = "capacity/qa/lab.rs"] mod capacity_lab;`. Keep the test sink out of production.

1. In the test copy extend the binding's event handler condition with `&& !s.lab_event(event, w, cx)`. It asserts inspection is on, intercepts power requests and notifications before dispatch, supplies synthetic hardware readings and simulates a host detecting new work on submission. Add `report["powerLab"] = self.lab_report();`. Route the harness's Ctrl+F to `self.lab_snapshot(w, cx)`. The first call injects a synthetic broker event, the next consumes mail.
2. To inspect cards without running a real build, mount `reservation_card` for a held last assistant message and `reservation_tail` for the last assistant message even when completed in this test copy. Normal rendering restricts these to running replies.
3. In `qa/workspace-native.mjs` require a fresh profile from `host/fixture.mjs`, no supplied fixture path. Before launch call `const fixture = stageCapacity(profile)` from `src/capacity/qa/fixture.mjs`. This writes 21 fixture conversations and a broker history to a fresh, empty, marked workspace. The launch uses the ordinary test CLI and an isolated Windows desktop. Build the private native binary before starting the journey.
4. Choose the harness's paired path with a fresh local relay. Immediately after `await pairDesktop(relay)`, call `exerciseCapacity` from `src/capacity/qa/journey.mjs` and return. The helpers come from the native harness.

```javascript
await exerciseCapacity({
  fixture,
  relay,
  profile,
  press,
  type,
  input,
  until: async (test, name) => {
    await until(test, name, 13000);
    return frame.state;
  },
  shot: async (name) => {
    await pause(250);
    await desktop.picture(handle, join(out, 'desktop-' + name + '.png'));
  },
});
```

For a desktop reference use `renderReference({build, profile, out})` from `qa/reference.mjs` with an unmodified Svelte build and a separate freshly staged profile. It uses Chromium with the 1.x desktop test adapter, a 1200 × 760 viewport and DPR 1.5. Requests outside its loopback origin are aborted.

The Windows journey exercises host settings persistence, wait and active cards, navigation, history and detail scroll restoration, meter expansion and sorting, a simulated cancel and resumption, and a real draft read from a second loopback relay device. It does not change real reservations, send notifications, initiate an OS shutdown, measure live processes, run a real merge train or verify another OS.
