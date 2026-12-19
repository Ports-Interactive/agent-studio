# Chat revisions

Both GPUI applications use this Rust library for history edits. The desktop can also import chats on this computer. This crate performs no I/O. Run whole-chat preparation against an immutable snapshot on the worker and use the domain store's `replace_idle` to commit or roll back against the same chat identity.

- `fork` ends at a finished reply, copies ancestry, working location and historical run evidence, remaps local message references and cancels pending interactions. The next turn still goes through the host's native session preparation.
- `revise` returns a changed history and, on rewind, a prompt. Restore the images from the owning computer, then call `Composer::prepend` using the currently selected connection and mention scope. Keep a per-window `Placement` so undo and nested rewinds reclaim only unchanged returned content. The complete removed history remains available until a new prompt supersedes it.
- `FileTarget` binds the request to the original conversation, revision, run, account and location. Call `check` before dispatch. `FileDialog` sequences the `undo_files` preview, explicit confirmation and save of the `filesUndone` receipt. If a save fails after the host changes files, retry the receipt only. The host checks paths and contents at execution time.
- `Catalog` merges independent source reads by opaque session key. Recency and file length break ties. Search and account filters preserve selections, including when a newer copy arrives. Parse each `Listing` and call `Job::convert` on workers. Dispatch one `import_chat` at a time. Only call `finished` with success once the new archived chat is durable. Stopping a batch completes the current import.

Source contracts include `src/lib/forks.ts`, `rewind.ts`, `imports.ts`, `components/ImportChats.svelte`, `src-tauri/src/imports.rs` and `undo.rs`. The host owns CLI access, opaque keys, transcript conversion, attachments, session records and file checkpoints. UI code never opens a transcript or checkpoint path.

## Checks

Run from this directory.

```powershell
cargo fmt -p studio-revisions --check
cargo test --offline --locked
cargo clippy --offline --locked --all-targets -- -D warnings
cargo clippy --offline --locked --target wasm32-unknown-unknown -- -D warnings
```

The 15 tests use synthetic records only. Coverage includes 10,001 sessions, cross-profile duplicates, search, cancellation, partial failures, image references, event revisions, nested rewinds, stale accounts and recovery of durable Undo receipts. They do not authenticate, manipulate real files or prove live provider integration.
