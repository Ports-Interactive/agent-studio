# Artifact journeys

These tests run against a disposable Studio profile, a scripted Codex app-server peer, and the production 1.x relay implementation bound to loopback. They use the real Rust tool handlers, workspace storage, GPUI input, browser Wasm, and Windows WebView2. They never sign in to a provider or visit a hosted Claude page.

From desktop-gpui after the documented native and web release builds, run

```powershell
node qa/workspace-native.mjs --published-pages
node qa/workspace-native.mjs --artifact-revisions
```

For a matched phone layout, point STUDIO_TEST_REFERENCE at the 1.x Svelte build if it is outside this worktree. The following command serves the same synthetic ferry timetable in two independent loopback workspaces, captures Preview and Source in both apps and compares control bounds. The 390 × 844 case uses ordinary motion and the 320 × 568 case uses reduced motion. Captures and geometry land in artifacts/gpui/artifact-layout-*. The browser probes include a tap inside the embedded page before switching to Source, hardware keys with the software keyboard closed and focus return. They check for a visible indicator along all four edges of the keyboard target after Enter, Tab, reverse Tab and Escape. The narrow case exercises global shortcuts inside the modal, a dock and its chat in the same accessibility tree, and the transition back to a drawer. They also check the preview's corner clipping through presentation changes and the download footer.

```powershell
node qa/artifact-layout.mjs
```

Each workspace-native command runs Windows on a private desktop and both mobile browser emulations. Use --native-only or --web-only to isolate the host or viewers. STUDIO_TEST_WEB=webkit or chromium selects one engine. The flags refuse a reused workspace. The driver writes screenshots under its own artifacts/gpui/product-* directory.

The first journey patches a saved conversation from another synthetic device. Opening a synced chat should show cards only. A new revision updates the manual preview in place. The source reader scrolls a multiline Unicode comment containing over 4,000 rows. Switching to Preview and back, or receiving another live revision, must preserve its reading position. The source index follows UTF-8 offsets and keeps comment and string highlighting across row boundaries. Its selection reader maps the display's tab stops back to original bytes. The browser probes copy in both directions, across unmounted rows as well as adjacent ones. A memory sink captures the result, including tabs, blank rows, Unicode and CRLF. Chat selection keeps its own field order and separators. Rendered rows can extend the horizontal range when a fallback font needs more space. The isolated native profile must refuse the hosted page, offer Retry and recognize that a later reply with revision 1 supersedes revision 7 of the old reply. The app counts explicit external intents in test mode. An attempted browser launch, additional tab or request to claude.ai fails the browser test. The Windows surface unit tests use a local test origin to cover successful WebView navigation, 503 recovery, distinct account folders, disabled host objects and popup handling.

The second journey rejects an unsupported file, then presents seven HTML and SVG revisions in one live run. Gates in the scripted peer advance only after the app has demonstrated each state. A reader can dismiss one page, reopen it, leave a different page waiting behind the current view, interact with the preview and keep a draft across a chat switch. Dismissal applies for this reply until the reader writes again or explicitly reopens that page. It also checks native focus, tab selection by keyboard, the 320-pixel action row, both browser sandbox layers and the downloaded SVG bytes against the saved source. The companion `--paired-content` journey exercises preview state across source and presentation changes, copy success, denial and delayed failure.

## Source indexing

On native, source lines and color roles are indexed on GPUI's background executor. Small browser documents use that same path. At 64 KiB the browser routes the entire document to a dedicated module worker. The threshold only changes where indexing runs. Both paths share the same Rust grammar, tab widths and newline handling, with no document cutoff.

The worker receives UTF-8 and a language tag. It returns an array of positions and color roles. The visible pane owns the job. Switching to Preview, hiding the panel or replacing the revision cancels pending work. Completed indexes survive a tab switch. An unavailable worker or incompatible packet falls back to the local indexer. Selected text always comes from the immutable revision. The worker only supplies offsets.

The build caches source-worker.js, source-index.js and source-index_bg.wasm with the other integrity-checked programs. The worker imports its own small grammar module and does not load studio_bg.wasm. To exercise a worker after the offline listener closes, run

```powershell
node qa/module-cache.mjs
```

The browser leg of `--published-pages` holds the first indexing request to exercise cancellation, observes two real worker results across revisions, then injects a stale packet for local recovery. The synthetic clipboard receives an exact range including both leading and trailing spaces. Keep these outer spaces in the fixture. A range that contains whitespace only in the middle will not detect trimming in the root Copy action.

## Host rendering

The preview tool may return four screenshot attachments or a specific “could not be previewed” report. The test prints the actual count for every step and rejects partial or unreported failure. Host rendering and revision persistence have separate waits so a delayed headless browser is distinguishable from a failed save.

When two `--artifact-revisions` runs overlap, a delay at `artifact-source-narrow` can be an unfinished host preview. Compare the synthetic `N.html` or `N.svg` creation with `preview-N` in `home/artifact-revisions-<target>` before investigating the source tab. The first file is the tool input. The second appears after the host has answered all four views. Run that journey by itself when diagnosing a delay.

The standalone surface journeys in surfaces/README.md also exercise a Unicode SVG larger than 11 MiB, nested scrolling, hidden children and forged messages. These results do not establish real Claude authentication, Internet navigation, OS protocol handling, iPhone behavior or provider availability.
