# Screens

`studio-screens` owns the desktop and PWA screen library, folder tree, jobs and logs. It consumes the same wire records as `src/lib/screens.ts` and leaves every file, job and remote request to the owning computer. The UI supplies input and a clock. The controller has no GPUI, browser or process dependency.

## Controller

Use one `Library::default()` per signed-in workspace. Pass `set_computers(Vec<Computer>)` a row for each execution host. `Computer::new(id, name, environment)` starts online. Set `online` from local availability or presence, and `places` to the distinct additional environment IDs that the host manages, such as WSL distributions. A computer's main environment and its places all share a list but cannot file screens in each other's groups. Call `refresh()` when entering the library, or `refresh_one(computer)` after saving a screen.

After each action drain `effects()`. Route every `Effect::Request { ticket, environment, request }` through the same transport as the existing screen surfaces.

| Route | Method | Body |
| --- | --- | --- |
| Local native client | manage_screen | `{"request": request}` |
| Bridge or relay | screens | `{"environmentId": environment, "request": request}` |

Map each transport completion to `complete(ticket, result, now_ms)`, where result is `Result<Value, String>`. Drain the resulting effects again. Replies to replaced selections, closed panels and disconnected computers return false. Never fall back to an unrelated computer when routing fails.

| Effect | UI handling |
| --- | --- |
| Open | Pass the environment, detail and values directly to `studio_surfaces::Document::screen`. |
| Deleted | Close the matching computer and screen, retaining every other surface. |
| Focus | Reveal the returned item after an edit. An empty item denotes the computer. |
| Error | Show the returned message. Per-computer failures also remain on the shelf. |
| Wake | Schedule one `tick(at_ms)` using the same clock as `complete`. Recheck `next_wake()` for cancellation or a different due time. |

`tree(query)` returns flat rows suitable for virtualized display. Computer rows have depth zero. Nested groups precede the screens they hold. Group and computer names use case- and accent-insensitive natural order, and the host supplies screens newest first. A matched group keeps its contents. Matched screens keep their ancestors. Search ignores folded branches without changing them. `toggle(computer, group)`, `folded()`, `set_folded(keys)` and `reveal` follow the 1.x `screens/…` keys.

`open(computer, id)` reads the selected screen then loads its values. `open_at(computer, environment, id)` can open a chat card before the list loads. `cancel_open()` retires the previous selection. `shelf(computer)` exposes screen summaries, groups, paths, busy states and host capabilities. Older hosts that omit groups still support opening screens.

## Editing and gestures

Pass `change(computer, edit)` one of the following after applying applicable UI confirmation. Changes stay local to that computer. A rejected move or rename rolls back only the changed field. A failed second step of a group-with-screen operation retains the new group.

| Edit | Action |
| --- | --- |
| `Edit::new_group(name, parent)` | Create at the top or inside a group. |
| `Edit::group_with(name, screen)` | Create beside that screen then file it in the assigned group. |
| `Edit::Rename { group, name }` | Edit the name in place. |
| `Edit::Move { item, parent }` | Move a screen or a group. None means the top of its own computer. |
| `Edit::Ungroup { group }` | Lift its contents and let the host merge same-named groups. |
| `Edit::Delete { screen }` | Let the owning host stop its jobs and remove its stored values. |

`destinations` and `accepts` enforce the same boundaries for menus and dragging. No manual sibling rank exists in 1.x. A move changes only group membership or parent. Use `Drag::begin` on an unmodified primary press. A mouse or pen starts dragging after five pixels. A touch held for 500 ms opens a menu unless movement exceeds eight pixels. `scroll` supplies edge scroll distance at the original speed. Drop the state on Escape or lost pointer. Consume the final click after a drag or held tap.

## Jobs

`show_jobs(computer, id)` starts a list and follows the selected log. `jobs()` returns panel state, errors, the selected job, ordered stdout and stderr chunks, running count and output revision. Use `select_job` to change the visible job. Each output read sends `peek: true` so a transient job remains available to its page. Preserve reading position with `distance_from_end(pixels)` and `Jobs::follows_end()`. Only append or scroll when the revision changes. ANSI and terminal title sequences are suppressed. Streamed carriage returns redraw only their own stream.

For virtualized output call `take_output_update()` on the UI's controller. Clear the display when the selected job changes. Keep the unchanged prefix up to `update.after` bytes and append each `(stream, text)` from `update.chunks()`. A carriage return can replace a previous progress line without erasing another stream. These offsets apply only to the visible text. The remote cursor and full stored output remain unchanged.

`start_action` starts a declared action. The host checks parameters and shell execution. `stop(job)` cancels a running job, and `forget(job)` removes a finished one. Closing a panel only detaches the reader. `suspend(true)` suspends visible polling when the app backgrounds. `suspend(false)` resumes from the last cursor. The jobs list refreshes every two seconds while open and online. Nothing schedules reads for a closed panel.

## Verification

Run from `desktop-gpui/screens`.

```powershell
cargo fmt --check
cargo test --offline --locked
cargo clippy --offline --locked --all-targets -- -D warnings
cargo clippy --offline --locked --target wasm32-unknown-unknown -- -D warnings
node verify.mjs
node browser-check.mjs
```

The Windows suite covers a 5,000-level tree without recursive descent, matching and folding, numeric names, stale replies, rollback, cross-computer and WSL boundaries, legacy hosts, selection, suspended and offline reads, cancellation, removal, large output, interleaved escape sequences and gesture thresholds. These are synthetic controller tests. They do not verify GPUI layout or a physical touchscreen.

`verify.mjs` runs the Rust checks, then starts a local and a remote native host with fresh marked profiles and an empty CLI directory. The remote host uses the production desktop bridge in isolated mode and a real temporary 1.x relay bound only to loopback. Pairing uses an anonymous pipe and a disposable key. Once the remote computer has advertised a successful heartbeat, the controller edits both trees, reopens screens and saved data, checks bad moves and duplicate names, reads stdout, stderr and a nonzero exit code, stops another running process and removes its log. The only actions are synthetic shell scripts defined in `tests/journey/src/main.rs`.

`browser-check.mjs` builds the same controller and browser relay client to WebAssembly, starts fresh disposable computers and sends the remote actions from Chromium and WebKit with iPhone emulation. It verifies saved data, grouping, real shell output, cancellation and removal. The tests require Node.js 24, the project dependencies and Playwright browsers, the Rust dependencies in Cargo's cache and the matching wasm-bindgen from the GPUI web build or `GPUI_BINDGEN`. No installed provider, user workspace, persistent pairing or public server participates. Neither harness opens the GPUI shell.
