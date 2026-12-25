# The screens

How the native window's screens are built (part 2 of
[docs/MIGRATION-2.0.md](../docs/MIGRATION-2.0.md)). [README.md](README.md) says what the crate holds;
this file says how an area of it is made, what it may take from the others, and when it is done.

The user's rule comes first: a rewrite is welcome, a worse app is not. A screen looks, moves and
behaves as 1.x's does. Its behaviour is written down in `.claude/rules/`, a file for each area, and in
the Svelte component it replaces, which is the reference for every length, color, word and key.

## What stands beneath

| Place | What it gives |
|---|---|
| `src/model/` | What the window holds of the app, typed. `cx.model()` reaches it from anywhere (`HasModel`) |
| `model.workspace` | Every chat as a `Row` (its fields and newest messages without their work), the settings (`settings()`: fleet, preferences, pins, snoozes, order, colors, comparisons, queue, …), and changes to both |
| `Workspace::hold(id)` | A chat whole, as an `Entity<Chat>`, read if it is not. Whoever keeps the entity keeps it whole |
| `model.replies` | The replies that run here, followed: `send`, `stop`, and `ReplyTold` for what each reports |
| `model.accounts` | How each account stands, the models it offers, its limits, and the other computers |
| `model.link` | The pairing with the relay: how it stands, its last poll, connecting and leaving |
| `model.rounds` | What is looked at again by itself: the limits of the account shown, and the accounts and the relay as the window comes back |
| `model.next` | What the next message goes with: the settings and folder of the chat shown, or of a new one (`Scratch`), and choosing them |
| `model.nav` | Where the window is (`Place`), what lies over it (`open` a dialog's view, `close`), and the notice atop it (`tell`) |
| `model.device` | What this device keeps of its interface, by 1.x's own `agent-studio.*` names |
| `cx.clock()` | The time while drawing: what reads it is drawn again each second, only while on screen |
| `src/format.rs` | Times, dates and numbers in the system's language, as `Intl` writes them. Never format one by hand |
| `src/client.rs` | Calls by name to the app's interface API. `client.at(&host, …)` makes one on the computer that has it (`workspace.host_of(connection)`, `host_of_environment`) |
| `src/look/`, `src/ui/`, `src/motion.rs` | Tokens, controls, transitions |
| `src/web/` | Web content: `WebPage` and `web_view` |

What an element reads of an entity while it is drawn is drawn again as that entity changes. A screen
keeps only its own state (what is open, what is typed); it never copies what the model holds.

**Changes.** A chat's fields: `workspace.change_chat(id, |raw| …)`, on its JSON as it is saved. The
settings: `change_settings(|raw| …)`. Its messages: `edit_chat(id, |conversation| …)`, which changes
the chat as it is saved and answers once it is. Each shows at once, goes to the app in one line of
saves, and is merged with what others changed. What a save could not save waits, is tried again every
few seconds and before the app ends, and the window says so. A new chat with messages (`add_whole`)
and a deletion (`delete_chats`, with what the settings keep of the chats) show once they are saved, so
what follows them, such as a worktree's removal on `Told::Removed`, never goes for a chat that stays.
A call that builds on changes made before it goes through `after_saves`, and a message through
`sends_after_saves`, which waits for them ten seconds at most. Never write a chat another way.

**The core already does much of 1.x's page.** It records replies, sends queued messages, goes on after
limits, compacts idle chats, syncs, answers devices, runs workflows, ends interrupted replies at a
start. Look for a rule in `src-tauri/core/src` before porting it: the native crate depends on the core
and may use its public functions for what is worked out rather than done (what the window *does* goes
through the API). Make a function public there when it helps; add an API call only when nothing else
does (`.claude/rules/interface-api.md`).

## The areas

Each area is a folder of `src/`, owned by one ticket. Its `mod.rs` starts as a stub whose functions
are what the other areas call, documented there: keep their names and meaning, make them real, and add
what others need. An area draws nothing of another's: it calls it.

| Area | Ticket | Replaces |
|---|---|---|
| `sidebar` | 6 | the sidebar in `+page.svelte`, `ConversationContextMenu`, `ChatUses`, the row marks, `MessageFlights`, `SidebarResize`, the deletion dialog |
| `text` | 7 | `markdown.ts`, `code-blocks.ts`, `link-marks.ts`, the `.markdown` styles, `growing-text.ts`, selecting text |
| `chat` | 7 | the chat in `+page.svelte`, `MessageView`, the toolbar and its pickers, `FolderBrowser`, `NewChatSettings`, `ChatInstructions`, following the end, reading positions, days |
| `work` | 8 | `ToolActivity`, `ToolResult`, `FileChanges`, `ReplyFooter`, `BackgroundWork`, `RunningSubagents`, `PlanPanel`, `CompactionRow`, `NativeWorkflowPanel`, … |
| `composer` | 9 | the composer in `+page.svelte`, `ComposerCommands`, `InputTemplates`, `PlanModePicker`, the model and reasoning pickers, `GoalBar`, `ImageAttachments`, drafts, the queue, steering, account balancing |
| `questions` | 10 | `QuestionForm`, `ElicitationForm`, `PlanApproval`, `ProposedPlan`, `ImplementPlan` |
| `panels`, `screens` | 11 | `SubagentPanel`, `ArtifactViewer`, `ClaudePageViewer`, the artifact cards, `ScreenView`, `ScreenJobs`, `ScreenTree`, `PanelResize` |
| `viewers` | 12 | `FileViewer`, `ZoomableImage`, `TableView`, `DocumentView`, `ModelView`, `VideoView`, `AudioView`, `CompareView`, `SentFilesView`, `VisualizationView` |
| `now` | the revamp | nothing of 1.x: what needs the user, works, waits and ended, answered in place |
| `connections`, `settings` | 13 | `FleetManager` and its dialogs, `SettingsPage` and its cards: the pages of `Place::Settings` |
| `usage` | 14 | `UsagePanel`, `QuotaBars`, `CostReport`, `TimeReport`, `limit-use.ts`, `pace.ts`; its `page` is `Place::Usage`: limits, costs, time and this computer |
| `workflows` | 15 | `WorkflowView` and everything under it |
| `reservations`, `resources`, `worktrees`, `comparisons`, `context`, `history`, `administration` | 16 | `ReservationsDialog`, `ResourcesDialog`, `ChatStart`, `ComparisonView`, `ModelContext`, `RewindDialog`, `ImportChats`, `WorkspaceAdministration`, … |

**The chat's column.** The chat lays out one column of `chat::Piece`s, each alone and only near the
screen, so a reply of thousands of calls costs what is on screen of it. An area gives the pieces of
its part of a message (`work::pieces`, `questions::pieces`, `panels::pieces`, …) from a `chat::Of`: a
`key` that stays while it is the same thing, a `version` that changes with what it was made of, and a
closure that draws it. Make many small pieces rather than one tall one: a row of Work history is a
piece. What a piece remembers (open or closed) lives outside it, by its key, since a piece out of
sight is not drawn. One that shows text to choose from says it as well (`Piece::says`), in the order it
shows it, or Ctrl+F does not find it: `chat/tests/find.rs` compares the two.

**Dialogs.** A dialog is a view that draws `ui::dialog(…)`, opened with `nav.open("name", view, cx)`
and closed with `nav.close("name", cx)`. Focus, Escape and the blur are the control's.

## How it is written

- Read first: the area's file in `.claude/rules/`, the component, then `src/ui/` and one finished area.
  Match the code around you: short modules named for what they hold, a sentence of documentation that
  says why, no commented-out code, no history of the change.
- Tokens only (`cx.look()`), bare text, one lime accent: docs/DESIGN-SYSTEM.md holds here as there.
  Hover text for an icon alone (`hint`), names for assistive technology, the keyboard of 1.x.
- Motion is `motion.rs`'s: opacity, colors and the press scale, and none where the system asks for less.
- The window's thread never waits and never reads much: parse, sort and search large things in
  `cx.background_spawn`, keep the result by what it was made of, and draw from it.
  docs/PERFORMANCE.md holds: at 240 Hz a frame has 4 ms.
- No artificial limits (CLAUDE.md). Nothing is cut short silently.
- Split a file before it passes about 700 lines. Unit tests sit in the module; behaviour tests of a
  screen in its own `tests.rs`.

## How it is checked

**Beside 1.x.** `node native/pictures/compare.mjs <scene…> [--theme dark|light] [--shot name]` draws a
scene on both sides, compares where each named part is and how it looks, and writes
`artifacts/native-pictures/index.html`. While you work, `NATIVE_PROFILE=dev` in the environment builds
as the tests do, in seconds. `node native/pictures/sheet.mjs <file> [x y width height] [times]` puts a
part of the three pictures one under another, enlarged: look at it. Two kinds of scene:

- *A component*: `pictures/page/scenes/<name>.svelte` mounts 1.x's own component with its props, and
  `pictures/native/scenes/<area>.rs` draws the native one (register it in `scenes/mod.rs`).
- *The whole window*: `"app": "chats"` in the scene opens 1.x's real page over
  `pictures/workspaces/chats.json` and the native shell over the same file, at the same time of the
  same clock. `place` is the chat or page it opens on, `measures` names 1.x's parts by selector, and
  the native side names its own with `ui::measured(name, element)`. The workspace file holds the
  settings, `conversations`, `installation`, `accounts` (`clis`, `statuses`, `presence`, `models`,
  `usage` by connection, what Windows says of `wsl`, and the CLIs of each environment as
  `inventories`), this `device`'s settings, and `answers` to other calls by their names: one of
  `{ "$fails": "why" }` fails, and one of `{ "$waits": true }` is never answered. A scene may name its
  `window`, for one narrower than a desktop's usual, and the connection to `highlight`.

An area lists its scenes in `pictures/scenes/<area>.json` and brings its own workspaces. Cover each
state a user meets: at rest, hovered, open, running, failed, empty, long. A difference is a rule not
found yet, not a pixel to nudge: a collapsed margin, a line height, a parent's style, kerning.

**What it does.** `Model::stage(workspace, now, cx)` puts an app a test plays behind the model
(`model/staged.rs`): `staged.answers("call", …)`, `staged.asked("call")`, `staged.says(run, events)`,
`staged.ends(run, status)`, and for a call that takes its time `staged.holds("call")`, what it
`reports` meanwhile, and `release("call", answer)`. With `testing.rs`'s stage, a test clicks, types
and reads what a user would. 1.x's browser specs in `tests/` say what matters: port what they check of
the area. What one area asks of another is tested over the whole window (`src/shell_tests/`).

**Before it is handed over**: `cargo fmt`, `cargo clippy --all-targets --features pictures,checks -- -D
warnings`, `cargo test --lib --features pictures,checks`, and its scenes, dark and light.
