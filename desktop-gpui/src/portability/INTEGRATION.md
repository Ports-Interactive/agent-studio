# Workspace data

A05 and A06 live in `portability/`, `src/portability/` and `src/workspace/portability.rs`. The service archive comes from `WorkflowService::export`. The caller snapshots the verified relay session and the current workspace before assembly.

## Hooks

* Add `portability` to the workspace excludes, depend on `studio-portability = { path = "portability" }`, and refresh the root lockfile. Include Tokio features `rt`, `time` and `net` in native builds. The browser uses the existing wasm-bindgen and web-sys dependencies with `Window`, `Blob`, `BlobPropertyBag`, `Document`, `Element`, `HtmlAnchorElement`, `HtmlElement`, `Node` and `Url`.
* Add `pub mod portability;` to `src/main.rs`. Declare `mod portability;` in `src/workspace.rs` and initialize the workspace field `portability: portability::WorkspaceData` with `Default::default()`. Replacing the workspace drops any reader and releases its private images.
* In `src/workspace/settings.rs` mount `.child(self.workspace_data(width, cx))` on both platforms. Remove the temporary import-only section. The card supplies the original desktop Import chats action.
* In `src/workspace/layout.rs` mount `.children(self.transcript_layer())` beside the revisions view. Return early from `workspace_key` for an open transcript so that its own keyboard handlers run. Bind Ctrl+O to `self.open_transcript(w, cx)` after modal checks. Write `report["data"] = ws.portability.report(cx)` into the isolated probe. In `src/workspace/content.rs` and `src/workspace/content/grid.rs` block document service requests and native or iframe placement whenever `self.transcript_layer().is_some()`.
* The offline demo uses `studio_portability::parse_text` in `src/transcript.rs`. Authenticated readers use `prose::offline` in `src/prose/mod.rs`. Keep the separate Markdown and image safety tests. The two QA entry points in `qa/workspace-native.mjs` and `qa/workspace-web.mjs` call `src/portability/qa.mjs`.

## Verification

From `desktop-gpui` on Windows, run these checks in order.

```powershell
cargo test --manifest-path portability/Cargo.toml --locked
cargo test --locked --bin studio-gpui transcript::
cargo test --locked --bin studio-gpui prose::offline_tests
cargo test --locked --bin studio-gpui portability::
cargo build --locked --bin studio-gpui
node web/build.mjs
node qa/workspace-native.mjs --debug --paired --portability
```

Add `--native-only` to run just Windows, or `--web-only` for the paired viewer tests. All desktop activities use a hidden desktop and an explicitly marked synthetic host profile. Only this QA invocation reads the fixed transcript fixture from the profile's temporary folder. The regular desktop asks the OS for a file. The PWA uses the browser file chooser and a Blob download. Chromium and WebKit phone emulation leave physical Safari verification outstanding.

## Storage regression journeys

Enable `lightChats` (the number of projected chats) and `loadingChat` (the active chat still has a projection) in the isolated workspace report. Build the desktop and run the real hidden-window driver on a new profile for each case.

```powershell
foreach ($case in "v1", "v1-unlisted", "v2", "inline", "light", "checkpoint", "missing-chat", "unknown", "corrupt", "missing-list") {
    node qa/workspace-native.mjs --debug "--storage=$case"
    if ($LASTEXITCODE) { throw "Storage check failed for $case" }
}
```

The legacy cases compare migrated chats and preferences to 1.x and keep byte-exact backups. Inline images become content-addressed files. The large workspace includes rewound work and a photo, exports complete records while the chats stay projected, checks on-demand reads and reopens a draft without rewriting conversation files. The two recovery cases hide a single file in the fixture directory, either recovering through its checkpoint or restoring the missing file during shutdown. Invalid versions, corrupt manifests and orphaned chats must leave the only source unchanged. These synthetic checks avoid installed profiles and provider processes.

The `light` case also rotates through more than five desktop records, checks the restored logical reading offset, saves a title edit, waits for its thirty-second write grace period and checks the title, draft, tool output, diffs and rewound messages after a second rotation and restart.

Use the same fixture with the disposable loopback relay and Chromium and WebKit phone emulation.

```powershell
node web/build.mjs
node qa/workspace-native.mjs --debug --storage=viewer
```

The desktop pairs with all 24 chats still projected. Each viewer requests full work for the selected conversation and releases the previous one. The relay deliberately omits one requested record. The viewer must keep its existing projection, display a warning and successfully reload both chats on subsequent selections. These browser checks leave physical Safari behavior unverified.

## Boundaries

This is a portable data export. Queued work, credentials, drafts and durable sync checkpoints remain outside the file. User-authored chat content, including tool output and instructions, remains intact and may be sensitive. The reader renders only text and embedded PNG, JPEG or WebP pictures. It never follows a transcript's paths or image hashes, opens links, restores a live chat, runs code or instantiates a web content surface. Rewound messages stay separate.
