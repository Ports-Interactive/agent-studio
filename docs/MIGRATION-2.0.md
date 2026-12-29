# Agent Studio 2.0: migration plan

Agent Studio 2.0 draws its desktop window natively in Rust with GPUI and does all of its work in
Rust. The phone's Viewer stays the Svelte app it is. Written on 2026-12-19, from that day's
evaluation and prototype.

This plan covers the native window. The Rust base it stands on is planned in
[RUST-MIGRATION.md](RUST-MIGRATION.md), on `development`.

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
- **The work moves to Rust first**, inside 1.x, before any native screen exists
  ([RUST-MIGRATION.md](RUST-MIGRATION.md)).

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

Also found: GPUI's text comes out about 1.7% wider than Chromium's with the same font and size
(matched since: ticket 4), and Kit always underlines links. The three crates' changes came to 1,291 lines.

## Branches

- `2.0-codex` keeps the first experiment as it was. Nothing is taken from it without a decision.
- `2.0` holds this plan and the native app. It merges `development` at least once a week, so it
  never drifts far.
- The Rust base (RUST-MIGRATION.md) lands on `development` and ships in 1.x releases, a ticket at
  a time; `2.0` receives it by merging. A step that goes wrong there goes wrong small.

The foundations below can start beside the Rust base. The screens need its ticket 11.

## The Rust base

The eleven tickets of [RUST-MIGRATION.md](RUST-MIGRATION.md), on `development`, shipped in
1.x: the core freed from Tauri, the work the page does today moved to Rust, the server without a
window. Its last two are what the native window stands on: the settings out of WebView2's
storage (10), and one interface API (11).

## Part 1. The native app's foundations (2.0)

Built on 2026-12-21 and 22 (`native/`; [native/README.md](../native/README.md) says what is where
and how it is checked). It stands on Windows, and since 2026-12-29 on a Mac, all but its web
content, which has no views there yet.

| Ticket | Where it stands |
|---|---|
| 1. The GPUI fork | Six crates, 19 changes for the foundations and as many since for the screens, each a commit over 0.3.0 ([native/FORK.md](../native/FORK.md)). Beside the prototype's three: Chromium's text, layout and colors for the display's profile, groups that fade as one picture, letter spacing, zoom, and an appearance for the window's frame on Windows. GPUI's own suite passes on Windows and on a Mac. Open: the offer upstream, which GPUI wants a person to begin |
| 2. The window | Done on Windows and macOS: a 2.0 build installed over 1.x opens on its chats and updates itself, the first tried on Windows alone. Starting with Windows is new, and off unless chosen |
| 3. The design system | Done: 131 pictures of every control, the cards and the title bar match 1.x's own components, dark and light. The controls only one screen has come with that screen |
| 4. Pictures and tests | The checks stand: pictures beside 1.x, controls driven in windows nobody sees, real windows, frame budgets. GPUI's text was wider because it left out the fonts' kerning, which browsers apply; it is matched. Each screen of part 2 brings its own |
| 5. Web content | Done on Windows: everything of a reply or a panel shows as in 1.x, and a chat of 40 visuals scrolls at 240 Hz with 1 to 1.6% of its frames late, where 1.x's own had 2 to 4%, with stalls, until each had shown once |

What web content does not do yet: files dropped on a page, screen readers inside a page, and a
start of WebView2 before the first page needs it.

### 1. The GPUI fork

Vendor `gpui`, `gpui_platform_windows` and `gpui_renderer_d3d11` with the prototype's changes,
each change a commit of its own on top of the pristine sources, so that a new GPUI is a rebase.
Offer native views on Windows upstream, where GPUI itself lists them as missing. Port the blur to
the Metal and wgpu renderers for macOS and Linux, and run it at half resolution as Chromium does,
for about a quarter of the cost. The native app is a crate of its own beside `src-tauri`, built on
the same core; GPUI needs Rust 1.100 or newer.

**Done when:** the prototype's comparisons pass on Windows and macOS, and moving to a new GPUI is
a rebase.

### 2. The window

A native window with the app's own title bar, the tray, a single instance, starting with Windows,
desktop alerts and the chime, the taskbar badge, the watchdog and its diagnostics (watching GPUI's
window thread), and the updater. It keeps the identifier, the app data, the release feed and its
signing key, so 1.x updates itself to 2.0.

**Done when:** a 2.0 build installed over 1.x opens on the user's chats and updates itself.

### 3. The design system

The theme's tokens, built-in themes and the user's own, the fonts, sizes, line spacing, corners,
chat width and zoom of Settings → Appearance ([DESIGN-SYSTEM.md](DESIGN-SYSTEM.md)), the motion
rules (opacity fades, the press scale, reduced motion), and Agent Studio's own controls on Kit's
unstyled base: buttons, pickers, sliders, dialogs, menus, cards.

**Done when:** a page of every control matches the same page in 1.x side by side, dark and light.

### 4. Pictures and tests

A check that puts the native app and the 1.x page side by side in the same state and compares
them, as the prototype did (frames read back from GPUI's renderer against Chromium's); Kit's UI
tests for behaviour; frame-time budgets for a 240 Hz display; real-provider checks as today. Find
out why GPUI's text is wider than Chromium's, and decide whether to match it.

**Done when:** every screen of part 2 has its picture check and its behaviour tests.

### 5. Web content

A pool of WebView2 views shown beneath the GPUI window (ticket 1), for artifacts, screens,
visualizations, claude.ai pages, the 3D viewer, video and audio. Pages scrolled out of sight or
under a dialog become stills, so a chat full of visualizations keeps few live views. Keyboard
focus, the page's own cursor, and the wheel passing to the chat once the page cannot scroll
further.

**Done when:** everything the 1.x app shows inside a reply or a panel shows the same way, and a
long chat with many pages scrolls at full frame rate.

## Part 2. The screens (2.0)

Each ticket rebuilds an area to the rules of its file in `.claude/rules/`. It is done when its
screens match 1.x side by side, in motion too, and its behaviour tests pass.

Built on 2026-12-22 and 23 (`native/src`; [native/SCREENS.md](../native/SCREENS.md) says what each area
holds and how a screen is made). Every screen of 1.x's window is there, and the whole works on Windows
over real chats: all 2,188 of a copy of the user's open, and a new chat was written, sent, queued,
answered by a real Claude and named through it. 276 scenes, 1,436 pictures, match 1.x's own page, dark
and light, whole windows and moments of what moves among them; 77 differ on purpose, and each says why.
1,472 tests check what the screens do, and other checks do it in real windows. In all that was compared
fewer of its frames come late than of 1.x's ([PERFORMANCE.md](PERFORMANCE.md), The native window).

| Ticket | Where it stands |
|---|---|
| 6. Sidebar | Done. Thousands of chats cost what is on screen of them |
| 7. Chat view | Done. Markdown and code colors are ports of marked and highlight.js, compared with 1.x's on 40,000 random texts and 51 languages. Text is chosen across the whole chat. Ctrl+F finds words in it and the middle button scrolls, as WebView2 did both for 1.x |
| 8. Work history | Done |
| 9. Composer | Done. Drafts go between it and 1.x's page over the real relay. What is written is checked by the dictionaries Windows has |
| 10. Questions and plans | Done |
| 11. Side panels | Done, with claude.ai pages and screens in WebView2 views |
| 12. Viewers | Done |
| 13. Connections and Settings | Done |
| 14. Usage and costs | Done |
| 15. Workflows | Done: the canvas, all 18 kinds of step, the 8 triggers, runs and dynamic workflows |
| 16. The rest | Done |

What it does otherwise than 1.x:

- Emoji have flat colors: GPUI draws no gradients of a font's.
- Finding words covers the chat shown, not the pages, the file viewer or a sub-agent's panel, and
  Ctrl+F in a web page finds in the chat behind it.
- Tab reaches the links in sight, and no other box that merely overflows.
- Ctrl+N waits for any dialog, not for the deletion's alone. A refused rewind or undo is told atop the
  window. A workflow's times are in 24 hours.
- A digit chooses the option of its number in a question that waits, while no words are typed there.
- Text of another program can be dropped anywhere over a chat: in the field under the pointer, or
  else in the message being written.
- Better on purpose: several cards of a workflow move and are kept at once, every menu has the arrow
  keys, long outputs of a run are laid out in parts.
- The start reads chats as they were made light, kept in `light-chats/` beside them: the chats show
  about 0.25 s after the first frame, where 2 GB of them took 7 to 19 s.

What is open:

- Web content has no views on macOS yet, and no Linux computer has run the window (Part 1). On a Mac no
  real reply was tried in it, nor alerts, following the system between dark and light, or a real touchpad.
- With assistive technology: every state of the window is read by a test, and no screen reader read it.
- A chat that opens has one frame of 7 to 10 ms, and a window that is resized is laid out whole for
  each frame, so 2 to 3% of those frames are late at 239 Hz.
- A touchpad, a real alert and the chime were not tried from it on Windows either.

 6. Sidebar: Active, History, Pinned, snooze, reordering, the row marks, agents at work, the footer.
 7. Chat view: messages, markdown, code blocks with Copy and Run, following the end, reading
    positions, day divisions, collapsed content.
 8. Work history: live activity, tool calls and results, reasoning, hooks, files edited,
    memories, the reply footer.
 9. Composer: mentions, templates, drafts, slash commands, images, Build/Plan, Model, Reasoning,
    Steer.
10. Questions and plans: question forms, MCP elicitation forms, Plan mode and proposed plans.
11. Side panels: sub-agents, sent files, artifacts, screens, claude.ai pages.
12. Viewers: images, tables, documents, 3D models, video, audio, files compared side by side.
13. Connections and Settings.
14. Usage and costs: limit bars, pace, the cost and time reports.
15. Workflows: the editor's canvas, runs, dynamic workflows.
16. The rest: reservations, resources, model context, plugins and MCP servers, worktrees and
    comparisons, rewind and fork, import, private workspaces.

## Part 3. Release

### 17. Previews

From the first screens on, a preview build installs beside 1.x with an identifier of its own and a
copy of the user's data, so 2.0 can be tried without leaving 1.x.

Status: the first preview was tried on 2026-12-23, and what was felt in it is mended
([VERIFICATION.md](VERIFICATION.md)). Betas can follow it (asked for the same day): a push of this
branch to `beta` publishes its version for Windows to copies on the Beta channel, while 1.x stays the
stable release ([UPDATES.md](UPDATES.md#betas-of-20)). The first, 2.0.0, went out on 2026-12-24
("Publish the 2.0").

### 18. 2.0

Once every screen has passed and the user has worked in previews for a while: the full pipeline,
then 2.0 replaces 1.x through the updater. 1.x stays downloadable and can still read the data.

Before it: the macOS package, which was made and updated itself on a Mac on 2026-12-29 but shows no web
content yet, and the Linux one, whose window nobody has run, come back into this branch's workflow, and
`systems` in `scripts/release.ts` says `all`. Until then a push of 2.0 to `main`
publishes nothing. The server the VPS runs is back since 2026-12-24, when the VPS began to follow the
betas ([its channel](DEPLOYMENT.md#the-channel-a-server-follows)), so that the phone's Viewer is 2.0's.

## Later

- **A second interface.** On 2026-12-18 the user asked for 2.0 to have two complete interfaces
  over the same chats: today's look, and one where the whole app reads like a game, a village of
  agents at work. RUST-MIGRATION.md's ticket 11 keeps that possible: no screen owns what a chat
  does.
- **Linux.** GPUI has no native views on Linux yet. Until it has, Linux shows web content in
  windows of its own, or stays on 1.x.

## Risks

- GPUI is pre-1.0 and its API changes between releases, so the fork has to follow it. Keep the
  fork small, each change separate, and upstream what GPUI accepts.
- A long-lived branch drifts. `2.0` merges `development` every week, and the Rust base ships in
  1.x rather than waiting for 2.0.
- Text measured differently from Chromium moves line breaks (ticket 4).
- Every live web view costs memory; ticket 5's pool and stills keep few of them alive.
- Screen readers: GPUI exposes elements through AccessKit on all three desktops, and nothing may
  read worse than in 1.x.
