# Agent Studio 2.0 migration

**Base and integration branch** · `2.0`

**Project** · [desktop-gpui](README.md) on Windows x64 and an experimental [browser build](README.md#browser-and-pwa-preview)

**First milestone** · Replay a complete chat turn through typed Rust events, keeping the current offline demo usable. This is a suggested starting point. The user chooses which assignments to start.

## Keep both lines usable

Develop GPUI for desktop and mobile together. Keep the Svelte PWA in production throughout the migration. At the end, compare the installed GPUI and Svelte PWAs on the same iPhone. Check touch targets, scrolling, keyboard and text selection, rotation, offline launch and returning to a draft after backgrounding. Report the tradeoffs to the user, who decides whether to switch.

| Line              | Purpose                                                                      |
| ----------------- | ---------------------------------------------------------------------------- |
| `2.0`             | Rust and GPUI desktop, the WebAssembly PWA preview and shared fixtures       |
| `development`     | Ongoing 1.x improvements, fixes, the Tauri desktop and the Svelte mobile PWA |
| `main` and `beta` | Existing release channels, used only for requested releases                  |

Check `git status -sb` and `git worktree list` before editing. Open the checkout on `2.0` for one assignment. For concurrent writers, select a **separate worktree based on 2.0** for each agent in Agent Studio. If one was already assigned, stay there. A fresh clone can start with `git switch --track origin/2.0` when the branch is absent locally.

For example, to prepare one additional worktree for the event task from a checkout of this repository, run these commands once. Each extra task needs its own unused branch name and folder.

```powershell
git fetch origin 2.0
git worktree add --no-track -b gpui/event-replay ../agent-studio-event-replay origin/2.0
```

Keep commits scoped to the assignment. Bring completed tasks back to `2.0` one at a time, rechecking the combined result against the latest `origin/2.0` before pushing. If it advances, merge the new tip and verify again. Never force-push. Avoid a default merge target of `main` or `development`. Shared fixes start on 1.x and can be merged forward deliberately. Preserve this branch's instructions, native project and independent version when resolving conflicts.

## What runs today

[main.rs](src/main.rs) creates the GPUI window and routes actions. [shell.rs](src/shell.rs) renders the sidebar, toolbar, composer and pickers. [state.rs](src/state.rs) keeps each chat's queue, running reply, draft, scroll state and side panel in memory. [engine.rs](src/engine.rs) answers local example prompts from a frozen catalog of repository paths and byte counts. [transcript.rs](src/transcript.rs) projects an explicitly opened export into read-only replay data.

The CPU, RAM and GPU readings in [resources.rs](src/resources.rs) are live Windows counters. The [workflow](src/workflow.rs) is a visual simulation. Model and reasoning choices demonstrate UI state. The [chart](src/preview.rs) is the only Wry/WebView2 surface. The preview has no CLI login, provider run, tool execution, durable storage, relay or updater connection.

[browser.rs](src/browser.rs) starts the same GPUI window on the web. [web/](web/) hosts the installable offline preview on its own origin. The experiment shares Rust UI and example state with the desktop. Keep Windows dependencies behind target checks and exercise both builds after changes to shared code.

Keep the mobile PWA and its [transport](../src/lib/transport.ts) intact. Use [the 1.x protocol](../src-tauri/src/protocol.rs) as the reference for event semantics. Its types still depend on host modules. Keep new domain logic independent of both UI frameworks and make it testable with synthetic data. Use explicit test directories for persistence experiments. Never migrate or write into a live workspace during preview development.

## Independent starter assignments

Each row is a possible assignment. Agree on ownership before changing shared files, especially `main.rs`, `state.rs` and `Cargo.toml`. The event task owns the first integration with chat state. The other tasks can start with their own modules.

| Task                         | Start in                                                                | Acceptance check                                                                                                                                                                                                           |
| ---------------------------- | ----------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Event replay**             | [engine.rs](src/engine.rs) and [state.rs](src/state.rs)                 | Route an offline reply through typed activity and text events. Replaying cumulative text cannot duplicate output. Cancellation leaves the next queued request intact. Test two chats with interleaved updates and Unicode. |
| **Transcript compatibility** | [transcript.rs](src/transcript.rs) and synthetic JSON fixtures          | Cover single chats and multi-chat exports, multipart Markdown, activity and partial turns. Opening a file never executes or restores imported tools, pages or credentials. Verify source bytes stay unchanged.             |
| **Reading position**         | [chat.rs](src/chat.rs) and [scroll.rs](src/scroll.rs)                   | Keep the same visible turn and offset while paused above a streaming reply. Exercise switching chats, resizing, selecting text and jumping back to the end. Retain the stable range check.                                 |
| **Appearance and input**     | [appearance.rs](src/appearance.rs) and [reasoning.rs](src/reasoning.rs) | Match the [design system](../docs/DESIGN-SYSTEM.md). Check focus, keyboard and drag behavior across models, compact windows and reduced motion. Persistent stays deliberate and available only where supported.            |

After offline replay works, a useful next task is to adapt one provider behind the same event interface, using a separate test profile and an explicit live-provider assignment. Keep provider authentication with the installed CLI. Confirm stop, queue, errors and switching chats before adding more providers.

## Validate and hand back

Run `node desktop-gpui/verify.mjs` from the repository root. Also exercise changed behavior in the [actual preview](README.md#try-it). For browser or shared changes, run the [browser checks](README.md#browser-checks) too. For changes reaching 1.x, run the [applicable 1.x checks](../docs/DEVELOPMENT.md#checks-before-a-push). Keep captures in ignored `artifacts/` and use sample data. Report the branch and commit, changed behavior, exact checks run and what remains simulated or unverified. A passing demo does not establish live-provider support or compatibility with an installed iPhone PWA.
