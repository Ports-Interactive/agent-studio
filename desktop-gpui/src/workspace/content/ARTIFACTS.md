# Artifact journeys

These tests run against a disposable Studio profile, a scripted Codex app-server peer, and the production 1.x relay implementation bound to loopback. They use the real Rust tool handlers, workspace storage, GPUI input, browser Wasm, and Windows WebView2. They never sign in to a provider or visit a hosted Claude page.

From desktop-gpui after the documented native and web release builds, run

```powershell
node qa/workspace-native.mjs --published-pages
node qa/workspace-native.mjs --artifact-revisions
```

Each command runs Windows on a private desktop and both mobile browser emulations. Use --native-only or --web-only to isolate the host or viewers. STUDIO_TEST_WEB=webkit or chromium selects one engine. The flags refuse a reused workspace. The driver writes screenshots under its own artifacts/gpui/product-* directory.

The first journey patches a saved conversation from another synthetic device. Opening a synced chat should show cards only. A new revision updates the manual preview in place. The isolated native profile must refuse the hosted page, offer Retry and recognize that a later reply with revision 1 supersedes revision 7 of the old reply. The app counts explicit external intents in test mode. An attempted browser launch, additional tab or request to claude.ai fails the browser test. The Windows surface unit tests use a local test origin to cover successful WebView navigation, 503 recovery, distinct account folders, disabled host objects and popup handling.

The second journey rejects an unsupported file, then presents seven HTML and SVG revisions in one live run. Gates in the scripted peer advance only after the app has demonstrated each state. A reader can dismiss one page, reopen it, leave a different page waiting behind the current view, interact with the preview and keep a draft across a chat switch. Dismissal applies for this reply until the reader writes again or explicitly reopens that page. It also checks native focus and both browser sandbox layers, and compares downloaded SVG bytes with the saved source.

The preview tool may return four screenshot attachments or a specific “could not be previewed” report. The test prints the actual count for every step and rejects partial or unreported failure. Host rendering and revision persistence have separate waits so a delayed headless browser is distinguishable from a failed save.

The standalone surface journeys in surfaces/README.md also exercise a Unicode SVG larger than 11 MiB, nested scrolling, hidden children and forged messages. These results do not establish real Claude authentication, Internet navigation, OS protocol handling, iPhone behavior or provider availability.
