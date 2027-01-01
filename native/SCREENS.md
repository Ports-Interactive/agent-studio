# The screens

How the native window's screens are built. [README.md](README.md) says what the crate holds;
this file says how an area of it is made, what it may take from the others, and when it is done.

The user's rule comes first: a rewrite is welcome, a worse app is not. What a screen does is written down
in `.claude/rules/`, a file for each area, and loses nothing of what 1.x does. How it looks and where
things stand is the design of the revamp, whose page is the reference for every element, word and key:
[docs/standards/native-window.md](../docs/standards/native-window.md) says where it is kept, how a part of it is written and how it is proved.

## What stands beneath

| Place | What it gives |
|---|---|
| `src/model/` | What the window holds of the app, typed. `cx.model()` reaches it from anywhere (`HasModel`) |
| `model.workspace` | Every chat as a `Row` (its fields and newest messages without their work), the settings (`settings()`: fleet, preferences, pins, snoozes, order, colors, comparisons, queue, …), and changes to both |
| `Workspace::hold(id)` | A chat whole, as an `Entity<Chat>`, read if it is not. Whoever keeps the entity keeps it whole |
| `model.replies` | The replies that run here, followed: `send`, `stop`, `ReplyTold` for what each reports, and `Sends` as what the user sends goes |
| `model.accounts` | How each account stands, the models it offers, its limits, and the other computers |
| `model.link` | The pairing with the relay: how it stands, its last poll, connecting and leaving |
| `model.rounds` | What is looked at again by itself: the limits of the account shown, and the accounts and the relay as the window comes back |
| `model.next` | What the next message goes with: the settings and folder of the chat shown, or of a new one (`Scratch`), and choosing them |
| `model.nav` | Where the window is (`Place`), what lies over it (`open` a dialog's view, `close`), and the notice atop it (`tell`) |
| `model.device` | What this device keeps of its interface, by 1.x's own `agent-studio.*` names |
| `cx.clock()` | The time while drawing: what reads it is drawn again each second, only while on screen |
| `src/format.rs` | Times, dates and numbers in the system's language, as `Intl` writes them. Never format one by hand |
| `src/client.rs` | Calls by name to the app's interface API. `client.at(&host, …)` makes one on the computer that has it (`workspace.host_of(connection)`, `host_of_environment`) |
| `src/kit/`, `src/look/` | The design's elements, and how the reader has them arranged (`cx.own()`) |
| `src/ui/`, `src/motion.rs` | What stands beneath the kit: focus, scrolling, fields, kept parts, transitions |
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

Each area is a folder of `src/`. The functions of its `mod.rs` are what the other areas call, documented
there: keep their names and meaning, and add what others need. An area draws nothing of another's: it calls it.

| Area | Replaces |
|---|---|
| `sidebar` | the sidebar in `+page.svelte`, `ConversationContextMenu`, `ChatUses`, the row marks, `MessageFlights`, `SidebarResize`, the deletion dialog |
| `text` | `markdown.ts`, `code-blocks.ts`, `link-marks.ts`, the `.markdown` styles, `growing-text.ts`, selecting text |
| `chat` | the chat in `+page.svelte`, `MessageView`, the toolbar and its pickers, `FolderBrowser`, `NewChatSettings`, `ChatInstructions`, following the end, reading positions, days; `SubagentPanel`, as a page of its own (`chat/whose.rs`, `work/within.rs`, `composer/talk.rs`) |
| `work` | `ToolActivity`, `ToolResult`, `FileChanges`, `ReplyFooter`, `BackgroundWork`, `RunningSubagents`, `PlanPanel`, `CompactionRow`, `NativeWorkflowPanel`, … |
| `composer` | the composer in `+page.svelte`, `ComposerCommands`, `InputTemplates`, `PlanModePicker`, the model and reasoning pickers, `GoalBar`, `ImageAttachments`, drafts, the queue, steering, account balancing |
| `questions` | `QuestionForm`, `ElicitationForm`, `PlanApproval`, `ProposedPlan`, `ImplementPlan` |
| `panels`, `screens` | `ArtifactViewer`, `ClaudePageViewer`, the artifact cards, `ScreenView`, `ScreenJobs`, `ScreenTree`, `PanelResize` |
| `viewers` | `FileViewer`, `ZoomableImage`, `TableView`, `DocumentView`, `ModelView`, `VideoView`, `AudioView`, `CompareView`, `SentFilesView`, `VisualizationView` |
| `stops` | nothing of 1.x: the card of a chat a stop cut off, that of a command which waits for PowerShell, and the restart before which every chat saves (docs/promises/desktop.md) |
| `now` | nothing of 1.x: what needs the user, works, waits and ended, answered in place, and what was read until it is put away |
| `connections`, `settings` | `FleetManager` and its dialogs, `SettingsPage` and its cards: the pages of `Place::Settings`, and their list, which the sidebar has in the place of the chats meanwhile |
| `customize` | `AppearanceSettings`: the page Look and behavior, whose parts are in that list and whose choices stand where the side panel does |
| `usage` | `UsagePanel`, `QuotaBars`, `CostReport`, `TimeReport`, `limit-use.ts`, `pace.ts`; its `page` is `Place::Usage`: limits, costs, time, this computer and, 2.0's own, what its agents are told |
| `workflows` | `WorkflowView` and everything under it |
| `reservations`, `resources`, `worktrees`, `comparisons`, `context`, `history`, `administration` | `ReservationsDialog`, `ResourcesDialog`, `ChatStart`, `ComparisonView`, `ModelContext`, `RewindDialog`, `ImportChats`, `WorkspaceAdministration`, … |

**The chat's column.** The chat lays out one column of `chat::Piece`s, each alone and only near the
screen, so a reply of thousands of calls costs what is on screen of it. An area gives the pieces of
its part of a message (`work::pieces`, `questions::pieces`, `panels::pieces`, …) from a `chat::Of`: a
`key` that stays while it is the same thing, a `version` that changes with what it was made of, and a
closure that draws it. Make many small pieces rather than one tall one: a row of Work history is a
piece. What a piece remembers (open or closed) lives outside it, by its key, since a piece out of
sight is not drawn. One that shows text to choose from says it as well (`Piece::says`), in the order it
shows it, or Ctrl+F does not find it: `chat/tests/find.rs` compares the two.

**Dialogs.** A dialog is a view that draws `kit::dialog(…)`, opened with `kit::open_dialog("name", view, …)`
and closed with `kit::shut_dialog("name", cx)`. Focus, Escape and what lies beneath are the kit's.

**What lies over something else.** A press goes to what lies topmost and to what that stands in, as in a
browser, but the pointer rests on both: what floats over content that answers it, as "To the end" over a
chat, says `.block_mouse_except_scroll()`.

## How it is written

- Read first: the area's file in `.claude/rules/`, the design's page, then `src/kit/` and one finished area.
  Match the code around you: short modules named for what they hold, a sentence of documentation that
  says why, no commented-out code, no history of the change.
- Colors, sizes and spaces are the sheets' alone, text is bare, and there is one accent. Hover text for an
  icon alone (`title`), names for assistive technology (`says`), the keyboard of 1.x.
- Motion is the sheets': opacity, colors and the press scale, and none where the system asks for less.
- The window's thread never waits and never reads much: parse, sort and search large things in
  `cx.background_spawn`, keep the result by what it was made of, and draw from it.
  docs/standards/performance.md has what was slow: at 240 Hz a frame has 4 ms.
- No artificial limits (CLAUDE.md). Nothing is cut short silently.
- Split a file before it passes about 700 lines. Unit tests sit in the module; behaviour tests of a
  screen in its own `tests.rs`.

## How it is checked

**Beside the design.** docs/standards/native-window.md#proving-it: `pictures/mock` pictures the window over the
sample world beside the design's page in Edge. A new control or state gets a place there; look at both
pictures at full size, in more than one look. A difference is a rule not found yet, not a pixel to nudge: a
collapsed margin, a line height, a parent's style, kerning.

A workspace a picture or a test stands over (`pictures/workspaces`) holds the settings, `conversations`,
`installation`, `accounts` (`clis`, `statuses`, `presence`, `models`, `usage` by connection, what Windows
says of `wsl`, and the CLIs of each environment as `inventories`), this `device`'s settings, and `answers`
to other calls by their names: one of `{ "$fails": "why" }` fails, and one of `{ "$waits": true }` is never
answered. `world.json` is the design's sample world and holds something of everything.

**What it does.** `Model::stage(workspace, now, cx)` puts an app a test plays behind the model
(`model/staged.rs`): `staged.answers("call", …)`, `staged.asked("call")`, `staged.says(run, events)`,
`staged.ends(run, status)`, and for a call that takes its time `staged.holds("call")`, what it
`reports` meanwhile, and `release("call", answer)`. With `testing.rs`'s stage, a test clicks, types
and reads what a user would. 1.x's browser specs in `tests/` say what matters: port what they check of
the area. What one area asks of another is tested over the whole window (`src/shell_tests/`).

**In a real window.** `scripts/native-web-smoke.mjs` and the smoke scripts beside it use the app as its
user does, on a desktop nobody sees: run those for what the area touches ([README.md](README.md), Checks).

**Before it is handed over**: `cargo fmt`, `cargo clippy --all-targets --features pictures,checks -- -D
warnings`, `cargo test --lib`, and its pictures beside the design's, dark and light.
