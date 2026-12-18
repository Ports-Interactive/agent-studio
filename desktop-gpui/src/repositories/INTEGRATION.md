# Repository workspace integration

The window adapter is `src/workspace/repositories.rs`. The shared controller owns requests and dialog decisions. The adapter calls the existing workspace persistence and reply paths. The list below covers the window hooks tested against `8916b195`.

## Local commits in order

Apply each once. Skip an equivalent patch already present. This guide follows the five implementation commits.

1. `a8c7e987` supplies the isolated Git fixture and process guards.
2. `071f31ef` adds `studio-repositories`.
3. `02334594` adds the picker footer and choice tooltip. The integrated snapshot already includes it.
4. `191855a3` supplies the GPUI entity. It uses `crate::history::file_totals` and `studio_usage`.
5. `7d21a1a9` adds the workspace adapter and dialog identity checks.

## Window and actions

* Exclude `repositories` from the root workspace. Add `studio-repositories = { path = "repositories" }` for both targets. In `main.rs` expose `pub mod repositories;`. In `workspace.rs` declare `mod repositories;`, store `repos: repositories::Bridge` on `Workspace`, construct it with `repositories::Bridge::new(w, cx, inspect.clone())`.
* At render entry call `self.sync_repository(cx)`. Mount `ws.repos.view.clone()` once in the ready overlay layer. Account for `view.read(cx).overlay_visible()` when embedding browser surfaces, routing keys and dismissing overlays. Call `view.update(cx, |r,cx| r.dismiss(cx))` on outer Escape. Retire the entity with its workspace. Refresh on window activation through `r.refresh(cx)`.
* Use `view.update(cx, |r,cx| r.runs_row(cx))` and `r.starting(cx)` above the prompt, `r.compare_button(cx)` and `r.branch_button(cx)` in the tools. Add `Repositories::worktree_indicator(chat, phone)` on existing chats and `r.settings(cx)` on desktop only. These callbacks need a mutable window context.
* In `check_send` block `ws.repos.locked(id)`. After attachment processing and options selection, before creating a new chat, return when `self.prepare_repository(&input, &options, w, cx)` handles the send. Use the same guard on alternate actions that start turns. In `activate_selection` call `self.select_comparison(&id, cx)`. In the title response call `s.copy_comparison_title(&id)` before flushing, including fallback titles. After every saved terminal status, after processing queues, call `s.advance_comparison(&owner, w, cx)`.
* Replace the ordinary feed and editor when `ws.comparison_grid()` returns a comparison. Pass `self.comparison_view(bodies, w, cx)` the normal message elements keyed by chat id, skipping the shared first prompt. Each column owns its scroll. Use `self.comparison_visible(id)` when refreshing rows and read state. Opening the lead from the sidebar returns to the grid.
* In sidebar grouping, ordering, history counts and `next_in_folder`, use `ws.repos.index.listed(id)` and `row_location(chat)`. Use `lead(id)` for group selection and `Comparison::face` to choose the active status. Make `Workspace::next_in_folder` visible to `crate::workspace`. Before ordinary archive or snooze, return if `self.archive_comparison(id, snooze, w, cx)`. After confirmed deletion, return if `self.remove_worktree(id, true, w, cx)`. The worktree-only menu uses `false`. The comparison confirmation must name every run being deleted.
* For incoming deletions capture just removed chats via `store.snapshot` before `receive`. After successful receive, call `self.drop_repository_chat(&previous, cx)` for each. On incoming running-to-idle transitions, pass the saved owner to `advance_comparison`. Skip initial history loading.
* Use `cargo test --locked --bin studio-gpui repositories::` and the isolated Git fixture described in [the controller guide](../../repositories/README.md). Geometry ids use the `repo-` prefix. The private lab exercised actual workspace storage and process dispatch with synthetic providers. The final parent window owns sidebar projection, normal message rendering, shortcuts and paired-device validation.
