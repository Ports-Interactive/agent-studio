# Branches, worktrees and comparisons

`studio-repositories` is the shared state machine for the composer and comparison grid. It has no GUI, Git process, filesystem or transport. The native host reuses `src-tauri/src/worktrees.rs` and its chat, branch and disk space modules. A viewer routes an existing `repository` job to the owner of the folder. A local desktop can prepare project comparisons and choose the worktree destination.

## Window contract

Keep one `Controller` per window, or use the GPUI `Repositories` wrapper that owns it. Drain events on every update. Return each request result with `complete(ticket, Result<Value,String>)`. A ticket is valid once in one workspace. `clear()` retires every ticket before a workspace changes. Leaving a draft alone preserves pending starts. A cancelled creation is cleaned up by id if the host subsequently confirms success.

* `Event::Request { ticket, environment, command, args }` carries native command names and the same JSON as the 1.x transport. For `manage_repository`, `environment` is the folder's own environment id. Use `execution_host(fleet, environment)` for routing. A remote `repository` job takes the same `args`. Commands with `environment: None` are local only, including `create_comparison_worktrees` whose arguments can name managed WSL.
* `Event::ChooseFolder { ticket }` asks for a native folder dialog. Reply with the chosen directory as a JSON string or null for cancellation. `read_folder`, `choose_folder` and `set_folder(None)` read, choose and reset this computer's destination.
* `Event::Release { ticket, chats }` waits for every named chat. Check that no reply is running and that the set of chats sharing each tree is still current. Release their parked processes, use `clear_prompt_cache(&mut chat)` after release, persist if changed and answer with null. On failure answer with the error. Deletion and removal commands are sent only after this step.
* `Event::WorktreeRemoved { chat }` keeps the chat. A later reply recreates its worktree in the host. `Event::Delete { chat }` authorizes finishing the confirmed deletion. `inspect(chat, all_chats, delete)` returns false if ordinary deletion applies, including a fork whose worktree stays with another chat. `drop_deleted` covers remote deletion without discarding dirty work.
* `Event::Pick`, `Applied` and `Removed` name the comparison. Update its latest record with `picked`, `applied` or `removed` then `save(&mut meta)`. Only the owner confirms changes. `Applied` includes the run used for the patch. `Event::StartNow` must recheck `waiting(chat)` before starting. `OpenChat` opens an individual run. `Overlay` allows the window to hide native child views under a dialog.

## New chats

1. Build `Scope::new(draft_key, settings)` for a new chat. Disable the controls on workflow drafts. Include the location for a selected computer, even when its project path is empty. `Folder::from_fleet(&fleet, &location, installation.as_deref(), |host| ...)` validates ownership. The closure answers whether that host advertises repositories. Pass the result to `with_folder(folder, &preferences)`. Restore `with_scratch(&scratch)` and this window's optional `scope.runs` per draft. Set `scope.working` from `folder.working(store.chats())` when preparing a switch.
2. On `Event::Changed` use `choice.write(&mut scratch)` and on a toggle `choice.remember(&location, &mut preferences)`. The latter updates device-local `worktreeFolders` only. Retain `runs` in memory by draft key. Both `choice.json()` and `runs.json()` expose their wire shape. Refresh branches when the folder changes, on picker open and on window focus.
3. Validate the draft and store any attachments as for a normal send. `scope.validate(&fleet, |settings| ...)` checks every selected account and invokes the caller's readiness check. Pass `Start::new(&scope, text)` to `prepare` and keep the draft until `Prepared`. A synchronous error or `Cancelled { reason, .. }` preserves it. The reason is absent for user cancellation.
4. `Prepared { draft, plan }` supplies an `Arc<Plan>`. At the same timestamp, create each domain chat via `item.chat(now)`. Use `item.move_mentions(plan.source.as_ref(), &mut mentions)` before adding a fresh copy of the task. `item.worktree` is already written by `chat()`. Save `plan.comparison` with `comparison.save(&mut meta)`, insert all chats in order and persist the initial message for each, including waiting chats. Open the first chat if this is the selected draft. Start the chats with `item.start`. If binding fails before insertion, `unbound(&plan)` cleans up only the worktrees made for it.
5. Build `ComparisonIndex::read(&meta)` on comparison metadata changes. Use `listed`, `lead`, `row_location` and `comparison.face(lookup, limited)` for rows and search. Preserve the lead title, id and folder. Borrow the face's status and messages. `comparison.next(lookup, runs_here)` gives the next serial start after a terminal event. Recheck readiness there too. `comparison.copy_title` propagates the generated title to the other pending runs. Archive and delete every member id, using `forget_comparison` on the owning computer for deletion. Keep `comparisons: []` after the last removal for sync.

## Checks

From this directory, run the following checks.

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown -- -D warnings
node ../host/verify.mjs
```

The Rust tests use synthetic replies. `host/verify.mjs` additionally exercises actual Git inside fresh profiles. `host/project.mjs` seeds the same project for window checks. No branch is fetched or published.
