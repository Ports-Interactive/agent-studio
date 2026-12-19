# Integrating history and file recovery

## Local commits

Skip equivalent changes already integrated. Read the [shared controller guide](../../revisions/README.md) for wire formats, fixture creation and platform boundaries.

1. `6d22ed86` adds `studio-revisions`. Exclude `revisions` from the root workspace and depend on `studio-revisions = { path = "revisions" }` on both targets.
2. `56360e0a` adds `Store::replace_idle`. `4ce50fe0` and `edcb2541` add the synthetic CLI histories, disposable checkpoint and lockfile. Keep the integrated fixture's `crate::profile` paths.
3. `f66ce8d7` adds immutable `PreparedChat` and worker validation. `18352313` isolates the desktop folder browser.
4. `478bfd01` adds the GPUI dialogs. `f63b64fb` adds the workspace and content adapters. `7d5144ca` restores 1.x identity field ordering for native sessions and Undo across Cargo feature sets.
5. This guide and `qa.mjs` supply reusable Windows journey assertions.

## Window hooks

* Add `pub mod revisions;` in main, `mod revisions;` in workspace, a `revisions: revisions::Bridge` field on Workspace and `revisions::Bridge::new(w, cx, inspect.clone())` during construction. Declare `mod revisions;` and `pub(super) use revisions::HiddenArtifact;` in `workspace/content.rs`. Give `content/actions.rs`'s `leave` method parent visibility. The media helpers `picture`, `remember`, `available`, `key`, `load_thumbnails` must be visible to workspace. The composition module supplies `Workspace::mention_scope` and sets `RunOptions::rewound` for later replies.
* Call `self.sync_revisions(w, cx)` before `maintain_images`. Mount `ws.revisions.view.clone()` once in the ready overlay layer next to repositories. When `view.read(cx).visible()` mask native web content and skip global keys. Outer Escape calls `view.update(cx, |v,cx| v.dismiss(cx))` once. Protect send, retry, deletion, settings and image staging during `ws.revisions.locked(id)`. Avoid opening a competing overlay during a history operation.
* Route the local commands rewind, undo and import to `Studio::open_rewind`, `open_undo_files` and `open_import`. Settings offers Import chats on desktop only. On a user message call `rewind_here(&message.id,w,cx)` after checking `studio_revisions::human`. On an edited response call `undo_files_for(run_id,w,cx)`. Offer `undo_rewind(w,cx)` when the active chat carries a rewind. All operations guard the actual loaded target again, including after a save.
* The header uses `can_fork(None)` and `fork_chat(None,w,cx)`. Reply actions pass `Some(&message.id)`. Sidebar actions on other chats use `fork_conversation(&chat.id,None,w,cx)`. The common adapter hydrates a light source and preserves the user's selection if they move on before persistence finishes.

## Tests

For each journey create one new profile using `await createHistory(dir)` from `host/history.mjs` in place of the ordinary workspace fixture. Pass `revisionJourney(route, { profile, state, saved, press, until, act, shot, type, input })` the real window harness. Routes are `imports`, `device`, `fork`, `files` and `rewind`. The device route uses `createHistory(dir, undefined, {device:true})`. The harness callback `state()` returns the latest geometry. For the test profile only expose `revision = ws.revisions.view.read(cx).report(cx)`, `busyHistory`, `historyRevision`, `rewound` and `filesUndone`. Map `act` to clicks on select, import, rewind, rewind-first, restore, undo, undo-last, fork-first and fork. The adapter inspects only marked synthetic files.

Run `node qa/workspace-native.mjs --debug --revision=device` after a debug build to exercise the local history option. Add `--narrow` to resize the open dialog to the desktop minimum. The dialog starts in private storage. Switching to the device clears account filters and selections, opens a new desktop-only reader, and retains no preference after closing. The fixture includes a changed transcript, a large response, two Claude Desktop organizations and a Codex title held only in its session index. The driver restores the changed file after the expected failure, refreshes and imports just the remaining chat. See [device history](../../host/DEVICE-HISTORY.md) for isolation and continuation rules.

A private lab at `42326a96` used a test-only action strip for those entry points. It exercised the actual GPUI dialogs, native host, fake CLI processes and disk writes. Windows passed all routes at 1200 logical pixels and the three dialogs at the native 690 pixel minimum. The browser build passed release Clippy. The parent window still owns final menu wiring, paired viewer checks and physical-device verification.
