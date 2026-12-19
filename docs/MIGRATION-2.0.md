# Agent Studio 2.0: migration plan

Agent Studio 2.0 draws its desktop window natively in Rust with GPUI and does all of its work in
Rust. The phone's Viewer stays the Svelte app it is. Written on 2026-12-19, from that day's
evaluation and prototype.

The plan follows one rule, the user's own: a rewrite is welcome, a worse app is not. Each step
ends with the app working as before, and 2.0 ships only once it looks, moves and behaves at least
as well as 1.x, and runs as fast.

## Where things stand

- The desktop window is a Svelte page in WebView2, through Tauri 2: 153 components (55,000 lines)
  and 181 TypeScript modules (48,500 lines), covered by 630 browser tests and about 1,550 unit
  tests. The Rust side holds 131,000 lines and 1,160 tests.
- The page does more than draw. It syncs chats, records replies, sends queued messages, answers
  other devices and runs workflows ([RUST-MIGRATION.md](RUST-MIGRATION.md)), which is why the VPS
  still runs a hidden webview.
- The same page is the Viewer PWA, which the relay (Node) serves.
- The desktop page keeps settings in WebView2's own storage, where a native window cannot read
  them: the theme and appearance, panel and sidebar widths, the installation's id, usage readings
  and about ten more `agent-studio.*` keys.

## The approach

- **Desktop: GPUI, with GPUI Kit.** Kit 1.0 (2026-12-14) keeps its own API stable under semantic
  versioning, pins GPUI (0.3.0 today) and moves to a new GPUI only in its minor releases. Kit
  already has markdown with inline code chips and inline elements, text selection across
  elements, transitions and springs, virtual lists, tables, a diff view, charts, a command palette,
  and UI tests in headless windows.
- **What GPUI lacks, Agent Studio adds to it.** Three changes, proven by the prototype: a backdrop
  blur, a scale for pressed controls, and native views on Windows. They live in vendored copies of
  `gpui`, `gpui_platform_windows` and `gpui_renderer_d3d11`, and are offered upstream where GPUI
  wants them.
- **Web content stays web.** Artifacts, screens, visualizations, claude.ai pages, the 3D viewer,
  video and audio show in WebView2 views placed beneath GPUI's drawing, so menus and dialogs cover
  them and the chat clips them.
- **The Viewer stays Svelte**, with its browser tests. GPUI's web build draws one canvas, and GPUI
  Kit's own docs call it showcase-only.
- **The relay stays as it is.**
- **The work moves to Rust first**, inside 1.x, before any native screen exists.

## What the prototype proved

`artifacts/native-prototypes/hard-parts/` (outside Git; its README has the details) rebuilt what
the evaluation called hard, and compared each part with Chromium drawing the same scene with the
app's CSS values:

| Part | Result |
|---|---|
| Blur under dialogs | Within 2/255 of Chromium's `backdrop-filter` on the same frame. GPU: 0.16 ms at 1380x900, 0.99 ms for a 4K window (RTX 5080), only while a dialog is open |
| Press scale of a button with its text | Matches, with the text rasterized at the size shown |
| Rows clipped by rounded corners | Matches, by covering the corners, with no change to GPUI |
| Inline code chips, site icons | Match, through Kit's text view |
| A live page in the chat | Scrolls, is clipped under the toolbar, keeps its rounded corners, menus draw over it, clicks and hover reach it; under a dialog, a still of it is blurred |

Also found: GPUI's text comes out about 1.7% wider than Chromium's with the same font and size,
and Kit always underlines links. The three crates' changes came to 1,291 lines.

## Branches

- `2.0-codex` keeps the first experiment as it was. Nothing is taken from it without a decision.
- `2.0` holds this plan and the native app. It merges `development` at least once a week, so it
  never drifts far.
- Part 1 lands on `development` and ships in 1.x releases, a ticket at a time; `2.0` receives it
  by merging. A step that goes wrong there goes wrong small.

Part 2 can start beside part 1. Part 3 needs ticket 11.

## Part 1. Rust does the work (development, 1.x)

### 1. Free the Rust core from Tauri

The Rust side reaches Tauri in 324 places in 42 files, through `AppHandle`. Put what it needs
(telling an interface what changed, the app's folders, alerts, the windows it opens) behind an
interface of its own, which Tauri implements now, and the native app and the server later.

**Done when:** the core builds and runs its tests without Tauri.

### 2–9. The eight tickets of RUST-MIGRATION.md

In their order: Rust owns the chats, syncs them, records replies, sends messages, answers other
devices and runs workflows; the server starts without a window; the VPS switches over.

**Done when:** each ticket's own Done when holds, and the VPS runs without a webview.

### 10. Settings out of the page

Move what the desktop page keeps in WebView2's storage (the theme, appearance and opening looks,
panel and sidebar widths, the installation's id, usage readings, workflow preferences and the
other `agent-studio.*` keys) into app data, read and written through Rust, and copy each over once.

**Done when:** a fresh WebView2 profile loses nothing.

### 11. One interface API

Everything an interface does goes through one Rust API: commands in, a stream of what changed
out, chats read one at a time and never the whole workspace. The page's 122 commands become calls
of it. It must be able to serve two interfaces at once ([Later](#later)).

**Done when:** the page uses nothing else, and a test drives a chat from start to end through it
without a window.

## Part 2. The native app's foundations (2.0)

### 12. The GPUI fork

Vendor `gpui`, `gpui_platform_windows` and `gpui_renderer_d3d11` with the prototype's changes,
each change a commit of its own on top of the pristine sources, so that a new GPUI is a rebase.
Offer native views on Windows upstream, where GPUI itself lists them as missing. Port the blur to
the Metal and wgpu renderers for macOS and Linux, and run it at half resolution as Chromium does,
for about a quarter of the cost. The native app is a crate of its own beside `src-tauri`, built on
the same core; GPUI needs Rust 1.100 or newer.

**Done when:** the prototype's comparisons pass on Windows and macOS, and moving to a new GPUI is
a rebase.

### 13. The window

A native window with the app's own title bar, the tray, a single instance, starting with Windows,
desktop alerts and the chime, the taskbar badge, the watchdog and its diagnostics (watching GPUI's
window thread), and the updater. It keeps the identifier, the app data, the release feed and its
signing key, so 1.x updates itself to 2.0.

**Done when:** a 2.0 build installed over 1.x opens on the user's chats and updates itself.

### 14. The design system

The theme's tokens, built-in themes and the user's own, the fonts, sizes, line spacing, corners,
chat width and zoom of Settings → Appearance ([DESIGN-SYSTEM.md](DESIGN-SYSTEM.md)), the motion
rules (opacity fades, the press scale, reduced motion), and Agent Studio's own controls on Kit's
unstyled base: buttons, pickers, sliders, dialogs, menus, cards.

**Done when:** a page of every control matches the same page in 1.x side by side, dark and light.

### 15. Pictures and tests

A check that puts the native app and the 1.x page side by side in the same state and compares
them, as the prototype did (frames read back from GPUI's renderer against Chromium's); Kit's UI
tests for behaviour; frame-time budgets for a 240 Hz display; real-provider checks as today. Find
out why GPUI's text is wider than Chromium's, and decide whether to match it.

**Done when:** every screen of part 3 has its picture check and its behaviour tests.

### 16. Web content

A pool of WebView2 views shown beneath the GPUI window, for artifacts, screens, visualizations,
claude.ai pages, the 3D viewer, video and audio. Pages scrolled out of sight or under a dialog
become stills, so a chat full of visualizations keeps few live views. Keyboard focus, the page's
own cursor, and the wheel passing to the chat once the page cannot scroll further.

**Done when:** everything the 1.x app shows inside a reply or a panel shows the same way, and a
long chat with many pages scrolls at full frame rate.

## Part 3. The screens (2.0)

Each ticket rebuilds an area to the rules of its file in `.claude/rules/`. It is done when its
screens match 1.x side by side, in motion too, and its behaviour tests pass.

17. Sidebar: Active, History, Pinned, snooze, reordering, the row marks, agents at work, the footer.
18. Chat view: messages, markdown, code blocks with Copy and Run, following the end, reading
    positions, day divisions, collapsed content.
19. Work history: live activity, tool calls and results, reasoning, hooks, files edited,
    memories, the reply footer.
20. Composer: mentions, templates, drafts, slash commands, images, Build/Plan, Model, Reasoning,
    Steer.
21. Questions and plans: question forms, MCP elicitation forms, Plan mode and proposed plans.
22. Side panels: sub-agents, sent files, artifacts, screens, claude.ai pages.
23. Viewers: images, tables, documents, 3D models, video, audio, files compared side by side.
24. Connections and Settings.
25. Usage and costs: limit bars, pace, the cost and time reports.
26. Workflows: the editor's canvas, runs, dynamic workflows.
27. The rest: reservations, resources, model context, plugins and MCP servers, worktrees and
    comparisons, rewind and fork, import, private workspaces.

## Part 4. Release

### 28. Previews

From the first screens on, a preview build installs beside 1.x with an identifier of its own and a
copy of the user's data, so 2.0 can be tried without leaving 1.x.

### 29. 2.0

Once every screen has passed and the user has worked in previews for a while: the full pipeline,
then 2.0 replaces 1.x through the updater. 1.x stays downloadable and can still read the data.

## Later

- **A second interface.** On 2026-12-18 the user asked for 2.0 to have two complete interfaces
  over the same chats: today's look, and one where the whole app reads like a game, a village of
  agents at work. Ticket 11 keeps that possible: no screen owns what a chat does.
- **Linux.** GPUI has no native views on Linux yet. Until it has, Linux shows web content in
  windows of its own, or stays on 1.x.

## Risks

- GPUI is pre-1.0 and its API changes between releases, so the fork has to follow it. Keep the
  fork small, each change separate, and upstream what GPUI accepts.
- A long-lived branch drifts. `2.0` merges `development` every week, and part 1 ships in 1.x
  rather than waiting for 2.0.
- Text measured differently from Chromium moves line breaks (ticket 15).
- Every live web view costs memory; ticket 16's pool and stills keep few of them alive.
- Screen readers: GPUI exposes elements through AccessKit on all three desktops, and nothing may
  read worse than in 1.x.
