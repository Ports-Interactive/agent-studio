# What is next

What was decided and is not built, what waits for the owner, which faults are known, and which choices nobody has confirmed. A line goes as
it is done. The way to 2.0 itself is still in [MIGRATION-2.0.md](MIGRATION-2.0.md) and [REVAMP.md](REVAMP.md).

## Picked by the owner, being built

- **The rows of the chat list, and a new Customize around them** (picked on 28 and 29 December 2026). The grey names of chats at work go.
  What works has its name in the color of its state with a light passing over it (1C, 1D), what ended or asks a tag with its time and a mark
  on its icon (2C, 2E), working is blue and finished green (3A), with a strip of light at the right edge that reaches 35 (4B), and what was read
  already has the same, quieter (5A). Every other way stays a choice for everybody. Customize becomes a workbench: the part in a drawn
  window, dimmed around it or alone, zoom by the wheel and a Center button (6A with the window of 6B), the choices drawn in tabs (8A), and
  beside them templates that show as one points at them (7E). The phone's list gets the rows too.
- **A sub-agent opens like a chat** in 2.0, and not in the side panel (picked on 28 December 2026): a line under the head says whose it is, for
  the chats agents start as well (1B); a message box goes straight to a sub-agent of Claude's that runs, and through its chat to any
  other (2B); a small robot or speech bubble on the print tells the two apart (3B).
- **Worktrees that go from chat to chat, already built** (picked on 29 December 2026): turned on for a project in Settings (1B), free once its
  chat is closed (2C), kept while the disk has 50 GB free and for three days (3A with 3C). No chat ever waits for one, and none with uncommitted
  files, or with a chat or a program at work in it, is taken.
- **Web content on a Mac** in 2.0, by WebKit's views (yes on 29 December 2026). No other keys there for Option with a letter, and the Dock's
  number stays as it is.

## Waits for the owner's pick

- **An agent writes to a chat at rest that it did not start,** and so has it go on. Two steps are drawn; nothing is built.
- **Move to history in 2.0** goes on to the first chat of any folder once the folder has none left (`next_after` in
  `native/src/sidebar/actions.rs`), and a test holds it. For 1.x they had asked to stay in the folder: a new chat there, "never another
  folder's chat".
- **Limits nobody asked for** in a workflow's Merge step: text over 128 MiB fails the step, and JSON deeper than 64 levels becomes text
  (`src-tauri/core/src/workflows/engine/steps.rs`).
- **A Mac or a Linux package of 2.0:** none is published, and 2.0 cannot become stable before.

## Known faults

Found on the way and mended by nobody. Most were seen in December 2026: look whether one is still there before you begin.

**What a user can meet**

- A chat renamed on one computer can get its old name back where its reply went on on another (`same_run` in `relay_sync/chats.rs`, and
  `sameRun`).
- One missing file under `sync-chats/` makes the whole baseline count for nothing, and chats deleted elsewhere come back.
- A server whose disk refuses a write can lose a reply that ended, or send a queued message twice.
- What a CLI in WSL renews can be cut off: `Executable::renewal_lock` knows no lock there (`providers.rs`), so a login can end.
- A Codex login of Windows that another account took the place of is still lent to WSL.
- What is typed in 2.0 in the first moment, before the chats are read, is lost as they come.
- 2.0 does not follow Windows' switch for animations: nothing calls `set_reduce_motion`.
- 2.0's Find covers the chat alone, where 1.x's browser also found in Settings, Connections, Costs, workflows, screens, files and sub-agents.
- With 2.0's sidebar hidden, its Chats button opens a list 52 pixels wide, without names. In a window under 640 pixels the pages of Settings
  past Look and behavior are out of the mouse's reach. In a low window with Customize open and many lines written the message box has no room.
- In a Codex goal, what an earlier turn said stands below the next turn's steps. A first wait can show its note twice.
- A draft that was emptied on another device is kept (`takeEntry` in `draft-exchange.ts`), and a chat turned into a workflow stays read-only
  until a reload (1.x).
- `ScreenView.svelte` has a function that is never called where an `$effect` was meant, so the sidebar never hears of a screen's running
  jobs (1.x).

**Inside**

- A command that gets no processor on a full computer counts as idle (`machine::IDLE_CORE`), so a measurement may open beside it.
- Opening a chat (1.7 to 2.6% of its frames) and resizing (2 to 3.2%, a third over Connections) are later than 1 in 100. Each start works for
  some five seconds of a processor, and nobody looked at what.
- The window's crate still has the server's branches the server no longer runs (`SERVER_SILENCE` in `watchdog.rs`, `tray.rs`, `updates.rs`).
- The page stands on Svelte 5.57, behind a workaround for a fault that 5.63 no longer has (`.claude/rules/artifacts.md`).
- Some 110 files were never formatted with Prettier, and nothing checks it.
- `scripts/desktop-notification-controls.mjs` looks for the notifications where they no longer are.

**Tests that fail now and then, their cause not found**

- `tests/notifications.spec.ts`, an alert that is taken back on the phone: about one in six beside other work, in Edge.
- `tests/model-viewer.spec.ts`, a double click that flies there, in WebKit with four workers: one in four.
- `tests/compare-files.spec.ts` reads two panes across a jump: the file viewer draws its content for two frames before its heading is measured.
- `tests/screens.spec.ts`: a click that misses once in 300, in WebKit.
- `a_command_past_its_time_is_stopped_with_what_it_printed` (`screens/run.rs`) gives PowerShell two seconds to start, which it does not keep
  beside hundreds of tests. Count from its first output.
- `scripts/native-web-smoke.mjs files`: 250 ms from a press to a video's picture, while another program holds the graphics card.
- `scripts/native-window-smoke.mjs` stops at a menu that assistive technology is not told of, on a full computer.
- Unit tests that start programs, and those that read the whole source, as `performance-guards.test.ts` (1 s alone, 5 to 8 s beside builds), run
  past their five seconds on a full computer: `--testTimeout=60000` tells that from a fault.

**Left as they are, with a review that named them**

Rare, mostly older than the change whose review found them, and here so that the next review need not find them again.

- **Sync and the relay:** a queued message can reach the computer that runs its chat before the account or model that was changed with it; 64
  chats that wait for an image nobody here has, or one above 48 MB, hold back what else would be sent; settings changed during a first sync wait
  for its end; Stop from another device reaches only replies asked for through the relay.
- **Replies:** one that another turn follows within a second has no last reading of its account; a message that takes a waiting reply over and is
  refused at the limit in that moment leaves its chat without a plan to go on; a chat moved to another account whose first reply there was
  stopped before it began takes a message for the old account's session; a CLI that stops reading while it is written to hears no Stop.
- **After a restart:** a reply that begins in the last moment before it is cut off as any other; a chat that saved for it can still be woken by its
  own Monitor, and is told and waited for again.
- **Worktrees:** one reached by hand through its real path is not known to be in use; two devices that act on one within the same moment.
- **Artifacts and panels in 2.0:** a reply of another computer does not say which publish asked to be opened, nor their order; the panel over a
  narrow page and the one beside a wide one are closed each for itself; where all chats share one panel, a file opened beside one chat keeps
  another's artifact away.
- **The sidebar of 2.0:** within the 180 ms in which rows slide a press may miss its row; a line whose chat goes during a drag is blank.
- **The chat of 2.0:** text shown as it grows can be chosen from the line before for a frame or two; under 200 pixels of width a time leaves its
  step's heading; whoever goes to another chat before their message shows is followed there slowly; a grouped label with a part in red can wrap
  with room to spare.
- **Marks and names:** a phone's row of a comparison goes by its first run alone; a session in a terminal with the very name of a chat is taken
  for that chat; the badge is blurred on a second display of another scale until the next count.
- **Reservations:** a Codex build whose question ran out of time holds no memory; what a sub-agent sends to the background after a message took
  over its reply is followed by nobody.
- **Workflows:** after a conflict the page's engine can leave an agent running which the app's does not, and a template writes an object's keys
  sorted in the app and as they came in the page.
- **On a Mac:** Stop ends a CLI that ignores it, but not a command that runs in a group of its own.
- The core's own tests do not build on Linux (`wsl.rs`). Emphasis in Geist shows upright, since its italics are not bundled.
- A chat's context (`context_history`): a record whose earlier lines were changed by hand is not read again until the app starts; two scripts of
  Codex that run at once are both called after the later one.
- What agents are told (`context_files`): a file replaced by one as large and of the very same time counts as the same; between the last look at
  a file and its writing another program may still write it; the chats of all proposals share one folder, so one's script could change another's
  copies; instructions further down that git does not track are not found.

**Never tried**

What only tests, stand-ins or a hidden desktop have shown. Whoever has the thing at hand looks at it there once.

- **A Mac:** 2.0 ran there first on 29 December 2026, on one MacBook with macOS 26. Never tried on it: alerts, a real reply from the check's own
  login, a real touchpad, Split View, sleep, 2.0 installed over 1.x, an Intel Mac, an older macOS.
- **2.0 on Linux;** a touch screen; a real screen reader; a second taskbar.
- **A real iPhone** with most of what reaches the phone since December: WebKit on Windows stood for it.
- **A real restart** of the computer by the app, and what Windows says to an app then.
- The MSI of 2.0 over an installed 1.x MSI. A pull request changed on GitHub from the window.
- **Another real computer over the real relay** for: what a chat's context holds, all that agents are told, skills and memories, live output of a
  command, a started chat there.
- **Codex and Gemini** in the restart's dialog, as agents of a workflow, and in a reply another device asks for. An orchestrator on a real model with
  the app as its engine. A webhook and a Watch trigger's command on a real computer.
- A real usage limit reached and reset, and a real compaction of an idle chat, in 2.0.

## Chosen by an agent, never confirmed

They hold until the owner says otherwise. Ask before you take one for their wish.

- **Memories of a reply:** a folder's list counts for none; one both read and written counts as written; Edit changes a file whole.
- **A chat's context:** the two pictures and the two lists are switched by icons and begin with 1B and 2A; Compact now looks at the last reply
  and always asks; replies that only compacted have no number; closing the panel leaves an opened page. In the web of memories a project's name
  brings it close, and a dot that is let go of goes back.
- **What agents are told:** one count of chats stands for every kind of file; switches go into the user's own settings; a change can be taken
  back for a month; the agents of proposals have no tools of other servers.
- **After a restart:** a hang of PowerShell is known after some 45 seconds, and only there Restart… is offered; what was asked stays
  answerable; the phone has Continue and nothing of the restart.
- **Worktrees:** Stop leaves one that is being made to the next message; a second chat on its branch joins it.
- **Scrolling:** what changes elsewhere may show a quarter of a second later while something moves; a screen reader hears of it every two seconds.
- **Find:** F3 with the bar closed opens it on the last words, and Escape closes it only while the keyboard is in it.
- **A workflow's chat in a narrow panel:** its row of tools goes on in a second line.
- **Previews built for the owner** alert nobody either, until that is turned on in them.
