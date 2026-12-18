# Repository controls

The native and web windows use one `Repositories` entity. Its companion `studio-repositories` owns draft checks, requests, responses and command ordering. See [the controller contract](../../repositories/README.md) for the host, persistence and cleanup rules.

## Window

* Create the entity with `Repositories::new(w, cx)`, observe it to refresh controls drawn in the window and subscribe to `RepositoryEvent`. Mount the entity once above the chat as an overlay host. Its ordinary view takes no layout space. Let the entity and picker receive keystrokes while `overlay_visible()` is true. An outer Escape handler can use `dismiss(cx)`. Honor `Overlay(bool)` when hiding native web surfaces.
* Pass `configure(Some(scope), cx)` for a new chat. Give it `None` when viewing an existing chat, a workflow or a comparison. Call `set_names(&meta, display_model, cx)` after updating the scope or model catalog. `refresh(cx)` reads the latest branches on focus. The picker also refreshes on open. `clear(cx)` retires requests on workspace retirement.
* Render `runs_row(cx)` and `starting(cx)` above the prompt. Place `compare_button(cx)` with the tools and `branch_button(cx)` last after Templates. Each returns `Option<AnyElement>`. An existing chat can show `Repositories::worktree_indicator(chat, phone)` instead. Place `settings(cx)` in desktop Settings only. This lazily reads the worktree destination.
* Validate settings and account availability before `prepare(Start::new(&scope, text), cx)`. Keep drafts until `Prepared`. Handle `Changed` by draft key, including device-local worktree preference updates. `cancel(draft, cx)` cancels preparation and the controller cleans up an unclaimed checkout. Send every host result back once through `complete(ticket, reply, cx)`. Check the current owner and busy status before answering `Release`.
* For the comparison grid use `ComparisonView::new(comparison, &meta.fleet, installation, |id| store.get(id)).names(meta.list("accountColors"), display_reply_model)`. The callback receives `(&Settings, Option<&Message>)`. Supply `comparison(view, bodies, w, cx)` with a `Vec<(String, AnyElement)>` keyed by run chat id. Each body starts after the shared first message. The columns keep their own vertical scroll handles. The horizontal scrollbar and arrow keys reach runs outside the viewport. On short displays the header scrolls with its run.
* Pass all chats to `inspect(chat, all, delete, cx)`. A false return lets ordinary deletion continue. A true return opens the held-work check. The confirmed `Delete` event completes the original deletion without starting another inspection. `WorktreeRemoved` retains the chat. `drop_deleted` handles disappearance during sync, `forget_comparison` handles deletion of the comparison itself.

## Verification

The optional `with_probe` hook measures controls by role and index. `report(cx)` returns no paths, account names, chat ids, content or credentials. It returns null when no probe is registered.

From `desktop-gpui`, use `cargo test --locked --bin studio-gpui repositories::` for comparison labels, repeat grouping, shared task images and live totals. The controller suite tests mutations and recovery. `host/verify.mjs` exercises real isolated Git. For the integrated window, use `host/fixture.mjs` and `host/project.mjs` to seed a marked disposable profile.

Exercise a branch change with an uncommitted conflict, the second discard warning, Back, stash and commit, folder choice and reset, inspecting a dirty worktree and removing it after release. For comparisons try matching runs on different accounts, repeated settings, sequential start, keyboard navigation, scrolling each column, preview failure and retry, picking a run, applying a patch and removing worktrees. Verify that a viewer and an unrelated computer cannot offer Apply or Remove.
