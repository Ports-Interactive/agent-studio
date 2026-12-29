# Freezes and crashes

The desktop app is two halves: the page, which draws the window's contents and runs in WebView2,
and the native app, which runs replies, saves the workspace and owns the window itself. The page
reaches the native app only through calls that the app's window thread receives. When that thread
or that path stops, the page still draws and takes typing, but nothing it asks for happens.

## Before you look for the cause

- **See which version runs.** The owner runs the installed app, since 24 December 2026 the betas of 2.0:
  `(Get-Process agent-studio).Path` and its `ProductVersion`. Then look whether the mend is there already:
  `git log origin/beta..origin/2.0`, for a stable 1.x `git log origin/main..origin/development`. If it is, name the commit
  and say that no release has it yet.
- **What they call an impression was a real fault each time.** Measure it the way they met it, on a computer as busy as theirs.
- **Does PowerShell start at all?** `timeout 15 powershell -NoProfile -Command 1`. Where it hangs, so does every check that
  drives a hidden desktop ([below](#powershell-does-not-start)).

### Finding a reply

A chat is a file of its own in app data, `chats/<chat id>.<n>.json`, which each save replaces under a new number: copy the newest
at once and read the copy. Print shapes and times, never what it says.

- A comment is `{"type":"activity","text":…,"progress":…}`, the answer a `markdown` block, a call `{"type":"activity","tool":{…}}`
  with `detail`, `command`, `startMs` (from the reply's start) and `elapsedMs`. The plan is in the message's `plan.steps`.
- A picture names its reply by time: the `startMs` of something that still runs, plus the time shown on it, is how long the
  reply had run.
- What a sub-agent did is in Claude Code's own record ([standards/reading-a-cli.md](standards/reading-a-cli.md)).

### Which version of an artifact a pane showed

Three records tell it without a sign-in. Read ids and times alone.

- **The pane's cache**, `claude-ai/<account>/EBWebView/Default/Cache/Cache_Data` in app data: the files of an artifact come from
  `https://<artifact>.frame.claudeusercontent.com/_f/<version>/…`, and the first number of a version is when it was published
  (Unix time). When an entry was made says when that version was first loaded; when it was used last says nothing.
- **Each publish** in Claude Code's session files under `~/.claude/projects`: the results of `publish_files`, `edit_version` and
  `declare_capabilities` have `version` and `slug`. The saved chats have only what the app recognized.
- **`diagnostics/claude-pages.log`**: what each view loaded and when it was in sight.

claude.ai's own page keeps the version its reader has used for up to 20 minutes.

### A Claude account that is signed out

A Claude login ends about 30 days after its sign-in, whatever the app does, and is found out only at the next renewal. Tell that from
a lost one without reading a credential: `claude auth status` names a live login's `loginExpiresAt`, the time of the profile's
`.credentials.json` says when it ended, and counting is enough for why:
`grep -c -E '"loginEnded": ?"time_limit"' <file>` is 1 where its time was up. Never print the file.

### A WSL distribution that starts nothing

`wsl -d Ubuntu --exec /bin/echo alive` hangs, while `wsl --list --verbose` says Running and `wsl --system` answers. To look inside,
run a script from `/mnt/c` with `wsl --system --user root --exec sh <script>`: it sees the distribution's processes, and
`/proc/<pid>/syscall` says what each waits for. On 10 December 2026 `init-systemd` waited in `poll` for good; why was never
found. `wsl --terminate <distribution>` ends it, and with it all that runs there: ask the owner first.

## What happened on 2026-10-08

In a v0.7.0 session that ran from 09:00 to 13:54, every call from the page stopped being answered
at about 11:12 and never recovered:

- The last save of `workspace.json` held both running replies as they were at 11:12:10–11:12:14;
  the replies' own CLIs and the native side kept working until the app was ended at 13:54 (tool
  results were still written at 13:54:08).
- The page's relay heartbeats (`POST /v1/notification-view`, every 5 seconds) stopped reaching
  the relay at the same time.
- Messages sent afterwards stayed at Responding: a reply saved its message before starting its
  CLI, and that save never returned. Close saved drafts first and never closed. Dragging,
  Minimize and Maximize are calls too.
- No error was shown, Windows never marked the window Not Responding, and Windows logged no hang
  or crash for the app.

The session left no record of the window thread itself, so what held the calls cannot be
recovered. Ruled out by experiment on the same Tauri and WebView2 versions: a limit on pending
calls (1,024 pending calls left new ones unaffected), large payloads (64 MB arrived in under a
second), and Tauri's fallback to `postMessage` after a failed call (it keeps working). The machine
also ran out of ephemeral TCP and UDP ports during that session (`Tcpip` events 4231 and 4266),
as it had on most days since 2026-09-26 without a freeze. The changes below remove what could
hold the window thread, keep one unanswered call from stopping replies and Close, show a freeze at
once, and record the next one.

## What the app does now

- **No command runs on the window thread.** Every `#[tauri::command]` is `async`
  (`src/lib/performance-guards.test.ts` enforces it). Synchronous commands ran inside WebView2's
  request handler, so any wait in one held every later call. The taskbar overlay, which waits for
  Explorer through `ITaskbarList3`, is set by a thread of its own that keeps only the newest
  count (`src-tauri/src/badges.rs`).
- **The page checks that the app answers.** Every 5 seconds the page calls `window_heartbeat`,
  saying whether it is shown (`src/lib/window-answers.ts`). A check left unanswered for four
  checks in a row while the page is shown shows **Agent Studio stopped answering this window.**
  with **Reload window**. Hidden pages and a computer waking from sleep do not count.
- **One unanswered call no longer stops the rest.** A reply waits at most 10 seconds for its
  message's save, then starts. Close waits at most 2 seconds for the draft save. A save left
  unanswered for 30 seconds shows **Changes are not being saved.**
- **The app records freezes** (`src-tauri/src/watchdog.rs`). A thread posts a task to the window
  thread every second. If the task waits 10 seconds, or if a shown page stops calling for
  60 seconds while the window thread answers, or if posting fails three times, the app writes a
  report to app data `diagnostics/` and saves a minidump of every thread beside it. The report is
  completed with the time the freeze ended. Time the computer slept counts for nothing.
- **The page records what it waited on.** When it finds the app not answering, the page keeps the
  calls still waiting, with how long each has waited, in its own storage, and hands them to the
  app as a `windowCalls` report once the app answers again or the window next opens
  (`record_window_stall`). A running reply's `run_agent` call stays open for its whole reply, so
  it is listed with its age in any record taken while it runs.

## What happened on 2026-10-11

Two replies in different chats, running for 44 and 57 minutes, failed at the same moment, 17:41:31,
with **This conversation is already responding. Stop it or wait for it to finish.** while their
CLIs worked on. Images attached in that window afterwards failed with **The images could not be
kept: Send the image bytes**. Restarting the app cleared both.

- Only a second `run_agent` call for a conversation whose reply is still registered gets the
  first message, and only an image body other than raw bytes gets the second.
- Tauri's IPC script (`ipc-protocol.js`) posts each call with `fetch` to `http://ipc.localhost`.
  When a fetch fails, it logs *IPC custom protocol failed, Tauri will now use the postMessage
  interface instead*, sends the same call again through `postMessage`, with the same callbacks,
  and keeps using `postMessage` until the page reloads. `postMessage` carries only JSON: a
  `Uint8Array` body arrives as an array of numbers, and raw answers come back as one.
- Both replies' `run_agent` calls stay open for the whole reply. They failed together, and their
  second copies were refused as second replies. That refusal answered the page's original calls,
  so the page marked both replies failed, though they were still running.
- Windows logged a new `msedgewebview2.exe` process 0.25 seconds before (Application-Experience
  event 500), and nothing else at that moment: no crash, power, network or GPU event. A scratch
  app on the same Tauri 2.11.5 and WebView2 154 showed the cause: ending its WebView2 network
  service process sent every pending call again through `postMessage` 1 ms after WebView2
  started a new one, while ending the GPU process or the storage service changed nothing. Why
  the network service ended that day was not recorded; the `webviewProcess` report below now
  keeps it.

## Calls the window sends twice

- The page names every call with a fresh `studio-call` header (`invoke` in
  `src/lib/window-answers.ts`). Tauri sends a call's second copy with the same options, so the
  name survives the move to `postMessage`.
- The app's API runs each call that acts once per name (`src-tauri/core/src/api/once.rs`), and so
  does a window command that acts, through `call.once` (`src-tauri/src/calls.rs`). The first
  arrival runs the work, and a copy waits for its answer
  and returns the same one. Answers are kept ten minutes, and names a day: a copy after that is
  refused rather than run again. Replies, file Undo, question answers, MCP forms, steering,
  sign-ins and their codes, titles, folder icons, console runs, screen actions, CLI installs and
  update checks, plugin, MCP and account management, Claude file sharing, exports and artifact
  downloads run once. Reads, saves, imports and desktop alerts, which their tag deduplicates, end
  the same when repeated.
- The window keeps a copy's handle on the page's channel until its call answers, because
  Tauri ends a channel in the page when a handle on it goes (`src-tauri/src/forward.rs`).
- `store_chat_image` takes the image bytes raw or as the array of numbers `postMessage` carries.
  The page reads `read_chat_image` and `read_tool_output_model_file` answers either way
  (`answerBytes`).
- The page records the move as an `ipcFallback` report, with the failure and the calls then
  waiting. The app records each WebView2 process that fails (`ProcessFailed`) as a
  `webviewProcess` report, with its kind, reason, exit code and description, such as
  *Network Service*.

## What happened on 2026-10-20

The app (v0.11.0, running for eight hours) closed at 17:35:15 in the middle of a reply, which
showed **This response was interrupted when the app closed.** once the app started again.

- Windows logged exception 0xc0000409 (`FAST_FAIL_FATAL_APP_EXIT`) in `agent-studio.exe` and
  kept a minidump in `%LOCALAPPDATA%\CrashDumps`. The crashed thread, of the blocking pool, was
  in Rust's handler for a refused allocation, which prints `memory allocation of 268435456 bytes
  failed` and aborts. Its caller encoded the workspace for a save: `serde_json::to_vec` growing
  its buffer to 256 MiB for the 175 MB file.
- Windows had run out of commit. The dump's system counters show 87.24 GB promised of an
  87.68 GB limit: 61 GB of memory and a page file Windows was still growing, since the limit had
  been 86.68 GB 27 seconds earlier, in the dump of an Explorer crash. RustDesk, another Rust
  program, ended with the same exception a second after the app. The app held 1.9 GB itself; the
  dumps do not name what held the rest.
- A save of one conversation cost the app far more memory than the file. The host kept its last
  write as a `serde_json::Value` tree (820 MB for a 167 MB workspace), copied every unchanged
  conversation of it into the next tree (another 800 MB and 0.6 seconds in a release build), and
  encoded the whole file into one buffer of up to twice its size, every few seconds while a reply
  ran.

What the app does now:

- **A refused allocation waits for memory.** On Windows the app's allocator
  (`src-tauri/core/src/memory.rs`, installed by `main.rs`) asks again after pauses growing from 5 ms
  to a second, for up to a minute, while Windows grows its page file or another program lets
  memory go, and only then lets the refusal stand. A request larger than all the memory Windows
  can promise fails at once. Each wait is kept as a `memoryWait` report once it ends.
- **Saves no longer take memory in proportion to the workspace.** The host keeps the
  conversations of its last write as their JSON text (`StorageState.saved` in `lib.rs`), moves
  them into the next file rather than copying them, and writes the file straight to disk, as it
  does the sync checkpoint (`src-tauri/core/src/sync_state.rs`). A conversation the page sent is
  checked as a whole parse would check it (`readable`: read as raw JSON, text lets a lone
  surrogate escape through, which the next start of the app would refuse) and written as it
  came. The file is the same, byte for byte. Since 2026-12-07 the host keeps none of them in
  memory: each conversation has a file of its own, and a save writes those that changed
  (`src-tauri/core/src/chat_files.rs`).

## What happened on 2026-10-23

The window (v1.0.0) went empty at 12:00:44, showing only its background colour, and stayed so
until the app was quit and started again at 12:39:56. The three replies running then went on
unseen (175 of their calls ended in those 39 minutes) and were saved as **This response was
interrupted when the app closed.** when the app quit.

- Windows had run out of commit again. Volume Shadow Copy could not get paged memory at 12:00:36
  and 12:00:43, a test program another chat was running (`bluevox_render`, a debug build of a
  renderer's tests) had reached 17.3 GB of private memory when it crashed in Direct3D's shader
  compiler at 12:00:43, and the GPU driver reset at 12:00:47 (`LiveKernelEvent` 141).
- WebView2's browser process, which draws the page and owns WebView2's other processes, ended at
  12:00:44 with `0x80000003`, a deliberate crash. Its own crash report
  (`EBWebView\Crashpad\reports`) gives the reason as a crash key,
  `SharedMemoryRegionCreationFailure = create-file-mapping|1455`: Windows refused it shared memory
  with `ERROR_COMMITMENT_LIMIT`. The report's counters show 71.7 GB promised of a 79.2 GB limit
  and 4.3 GB of memory free once it was written.
- The app itself ran on, and its allocator never had to wait. It kept the failure as a
  `webviewProcess` report (`browserProcessExited`, `unexpected`) and the page's silence a minute
  later as `windowSilent` with a dump. But WebView2 closes a webview for good when its browser
  process ends, and nothing made another, so the window showed its own background. The page's
  warning, **Agent Studio stopped answering this window.**, belonged to the page that was gone.

What the app does now:

- **The window comes back by itself** (`src-tauri/src/window_recovery.rs`). When WebView2's
  browser process ends, the app builds the main window again from its configuration, in the same
  process. The new window starts hidden, takes the old one's place (`GetWindowPlacement`,
  `SetWindowPlacement`) and is maximized, shown, minimized and focused as the old one was through
  the window's own calls, so that it knows how it shows; a window hidden in the tray stays hidden.
  The app stays running while no window exists, unless it is quitting, installing an update or
  Windows is ending. The taskbar count, the process watch and the browser-key guard attach to the
  new window (`prepare`). The replies are detached from the page that ended (`Runs::reloaded`),
  so the new page follows them as after a reload (`reply_feed.rs`), with every event they
  reported meanwhile.
- **A page whose renderer ended loads again.** WebView2 shows its own error page then, in place
  of the whole window, title bar included.
- Repairs run one at a time and skip a failure an earlier window reported. The first waits a
  second, for the ended processes to go, and one that follows a failure within five minutes waits
  twice as long as the last, up to a minute. A window that cannot be built yet, as when WebView2
  cannot start while memory is short, is tried again with the same pauses. None gives up. GPU,
  utility and frame processes, which WebView2 starts again by itself, and a renderer that stopped
  answering, which may answer again, are only reported.

## What happened at 13:08 the same day

The app started again at 12:39:56 (v1.0.0). At 13:08:37 its window stopped getting answers: the
page warned **Agent Studio stopped answering this window.** and **Changes are not being saved.**,
four replies were running, and the user quit and started the app again at 13:44:08, 35 minutes
later. The app had not crashed and the page had not gone empty: it drew and counted on.

- The page's last call to arrive was the heartbeat of 13:08:32, and it was answered; the next, at
  13:08:37, never arrived. The app wrote `windowSilent` with a dump at 13:09:32, and the page's
  own record of the calls left waiting (the heartbeat, a workspace save, relay polls and the four
  replies' `run_agent`) arrived as `windowCalls` with the next start.
- In the dump the app waited for work that never came: the window thread idle in `GetMessageW`,
  every async worker parked, the I/O driver waiting for completions. No WebView2 process ended or
  reported a failure: no `webviewProcess` report, no crash report in `EBWebView\Crashpad`.
- What the replies reported after 13:08 never showed: a chat's reply took its background agent's
  result at 13:16 and went on working, while the page still showed it waiting at 13:29.
- Windows had run out of commit again. At 13:05 it had promised 52.7 GB of a 75.9 GB limit; the
  dump's counters show 77.2 GB promised of 84.2 GB, the page file grown under the pressure, with
  7.3 GB of memory free. Between 13:07 and 13:09 other chats ran two Unreal Editors for a
  networked test, six headless 4K renders of a game engine and a Blockbench build.

What broke inside WebView2 is not known: every process stayed alive, and none reported anything.
Reload window was unlikely to help, since a page loads its own files through the same kind of
request as its calls, and the repair added that morning waits for a WebView2 process to end.

What the app does now:

- **A silent page's window is built again** (`repair_silence` in
  `src-tauri/src/window_recovery.rs`). When a shown page has not called for a minute while the
  window thread runs its tasks, the watch writes `windowSilent` with its dump as before, then
  checks that the async runtime the page's calls run on takes a task within 10 seconds, ends the
  window's WebView2 browser process, held open since `prepare` so that its id names no other
  process, and builds the window again as after an ended browser process. Ending the browser
  process takes the page with it, and the new window starts a new one. What WebView2 reports of
  the old window afterwards asks for no repair of its own (`ended`). The report keeps the repair,
  why an attempt failed, and `recoveredAfterMs` once the new page calls.
- A window in front and not minimized counts as shown even when its page last said it was hidden,
  so a page whose calls stopped while its window was minimized or in the tray is repaired once the
  window comes back.
- A reply's events stay five minutes after its end, not one (`KEPT_AFTER_END` in
  `src-tauri/core/src/reply_feed.rs`): a page that went silent as a reply ended could not save that
  end, and finding and repairing it takes longer than a minute.
- A server's page is not repaired this way (its server restarts after five silent minutes), nor a
  page whose async runtime does not answer, which the report names as the error.

## What happened on 2026-11-13

The app (v1.3.1) could not be used from its start at 08:02: the window showed, went blank and
came back every 20 to 60 seconds.

- `diagnostics/` held a `webviewProcess` report for each round: `renderProcessExited` with
  `outOfMemory` (exit code -536870904), repaired by loading the page again, 1, 2, 4 … 60 seconds
  apart, and twice a `windowSilent` repair of the whole window in between. The same reports,
  fewer, went back to 2026-11-12.
- The Crashpad dumps of the renderer (`EBWebView\Crashpad\reports`) named the place:
  `v8-oom-main-cage-size: 4096.00MB`, `ran out of reservation`, 2,645 MB live after two
  last-resort collections 16.7 seconds into the page, and a `v8-oom-stack` of `stringify` in
  `processIpcMessage` in `sendIpcMessage`: Tauri writing the arguments of one call as text.
- The call was the first save of the start. `workspace.json` had reached 465 MB (604
  conversations). The page saves once it has loaded, and that save named no conversation, so it
  sent the whole workspace as plain arguments: `JSON.stringify` with Tauri's function for every
  value, reading the live workspace through the page's proxies, which made all of it reactive
  (docs/PERFORMANCE.md) while a text of 465 million characters was put together. The page that
  the app loaded in its place did the same.
- Nothing was lost: the save never reached the app, which kept the file of the night before, and
  replies run in the app, not in the page.
- A text in the page holds at most 536,870,888 characters. Loading the workspace and loading the
  sync checkpoint each took the file as one text too, so within days neither would have loaded
  at all, whatever memory was left.

What the app does now:

- **No saved file crosses between the page and the app as one text.** The app opens the
  workspace and the sync checkpoint for the page: everything but the conversations, which the
  page reads as lists of about 16 MB, and a save or checkpoint write of more than one list sends
  them ahead in calls of that size (`src-tauri/core/src/parts.rs`, `src/lib/saved-parts.ts`).
- **The first save of a start sends what the start changed.** The app has the other conversations
  as they are saved, so that save is a patch: the chats the start moved to History and the replies
  it found interrupted.
- **Conversations are sent as detached copies**, never the live ones as plain arguments.
- **The relay reads and writes its state a conversation at a time** (`scripts/vps/state-file.ts`).
  It saved its whole `workspace.json` as one text with every change and read it back as one when
  it started, under the same limit of 536,870,888 characters, and so did the VPS updater to count
  the replies still running (docs/DEPLOYMENT.md).

To tell this from the two earlier kinds of failure: `outOfMemory` on a renderer within seconds
of every load, with `stringify` under `sendIpcMessage` in the dump's `v8-oom-stack`
(`artifacts/desktop-oom/crashpad-keys.mjs <dmp>` prints it), is one call writing too much as
text. `scripts/storage-parts-native-smoke.mjs` runs a real build against copies of real files.

## What happened on 2026-12-09

At about 21:49 the window of the installed 1.5.3, with two replies running, showed a picture that
no longer changed and took no input, until the user quit it from the tray at 21:50:13, which
stopped both replies. Nothing in the app had stopped:

- `diagnostics/` held no report from that day: the window thread answered the watch every second,
  the page kept calling, and WebView2 reported no process failure, not even a renderer that left
  input unanswered.
- The page's own code ran on. Its Local Storage kept its usual three-minute flushes through
  21:48:46 (`EBWebView\Default\Local Storage\leveldb\LOG.old`) and wrote more before the quit,
  and at the quit it recorded both replies stopping and sent the desktop alert at 21:50:15.
- Windows logged a GPU engine timeout at 21:49:40 (LiveKernelEvent 141 twice and 0xA1000001,
  which AMD's crash reporting driver writes), right after RustDesk was opened by mistake and
  crashed in its encoder check. It came after the freeze began, the Unreal run of one of the two
  chats kept rendering about 100 frames a second through it on the same GPU, and the same
  timeouts happen 9 to 17 times a day on that computer without freezing the window.

What stopped inside WebView2 is not known: the page drew nothing new and took no input while it
and every process lived on. Every detector watched for something else, and Quit, the only way
out, ends the replies.

What the app does now:

- **The window's last minutes are recorded** (`src-tauri/src/window_health.rs`,
  `src/lib/window-health.ts`). With each check-in the page says whether the one animation frame
  the check-in before asked for was drawn (`painted`, none when it asked for none or too recently
  to tell), the milliseconds of long tasks since (`busyMs`, Chromium only), the presses, pointer
  moves, keys and wheel turns that reached it (`inputs`) and whether it had focus. The watch keeps
  ten minutes of that in memory with what it sees itself: whether the window was in front
  (`inFront`), how long since anyone used the keyboard or pointer on the computer (`userIdleMs`,
  from `GetLastInputInfo`) and the longest the window thread took to run its tasks
  (`windowThreadMs`), with a sample of its own when the page lets 7 seconds pass. It costs one
  animation frame asked for each 5 seconds and a counter per input event, about 20 KB of memory,
  and a file of a few tens of KB.
- **The record is written** as `diagnostics/<UTC time>-windowMinutes.json`, with its `reason`,
  when the app quits (`quit`), restarts to update (`update`), and whenever the window is built
  again on purpose (`reload`, `shortcut`), because it stopped drawing (`notDrawing`) or because
  its page went silent (`silent`, since 2026-12-19: the two silences that left a Codex reply
  looking stuck that night took their records with them). The newest 10 are kept, apart from the
  30 reports.
- **A window that stops drawing while in use is built again.** When the page keeps checking in
  but a window in front has drawn nothing for a minute while someone used the keyboard or pointer
  since, the watch writes `windowNotDrawing` (no dump: the app answers) and builds the window
  again as for a silent page, on a new browser process (`repair_drawing`), once until a page draws
  again. A window hidden, minimized or behind another, or a computer nobody uses, whose display
  may be asleep, is left alone.
- **Reload window in the tray menu, and Ctrl+R, build the window again on purpose**, at once and
  with replies running on (`reload` in `window_recovery.rs`). While the window is in front Ctrl+R
  is the app's own hotkey (`src-tauri/src/reload_key.rs`), so Windows hands it over even when the
  page takes no keys, and other apps keep their Ctrl+R whenever another window is in front; where
  another app holds the key, the page's guard takes Ctrl+R instead (`page_guard.rs`).
- **Before building the window again on purpose or for not drawing, the app lets the page save**:
  it asks with `studio-reloading`, the page saves its drafts and unsaved changes and answers with
  `window_reload_ready` and the chat it shows, and the app waits at most 3 seconds. The new page
  opens that chat (`app_session`'s `chat`), and does so after any reload of the window, with the
  chat the page before last named. The app notes it as the new page begins to load
  (`page_started` in `watchdog.rs`): the new page checks in before it has chosen a chat, which in
  the first native run left the window built again on a new chat.
- **Ctrl+R is the app's own only while its window is in front on the desktop the keyboard
  uses** (`in_front` in `window_recovery.rs`). A hotkey holds the key for every desktop of the
  session, so a window in front on a desktop of its own, as native checks run one, or while the
  screen is locked, holds nothing, and its drawing is not judged there either.

## What happened on 2026-12-10

The user rewound a chat with its claude.ai artifact open beside it, and then, until they sent a
message, could neither close the artifact nor open it again. Nothing recorded what the claude.ai
panes did, so the minutes that followed were read from other files: the chat's transcript, whose
CLI saved its total as it exited at 14:47:23.96 UTC, and the pane's own WebView2 profile, whose
browser history shows the artifact's page left at 14:47:24.4 and loaded again at 14:48:31.5, in a
browser started that second. So the rewind had closed the panel and its pane once the CLI ended,
nothing asked for a pane for a minute, and then one was made and loaded within 0.3 seconds, which
the user did not see. A build on a desktop that never shows, replaying the same steps with the GPU
on as in the user's app, closed the artifact and opened it again every time, also within 12 ms of
a close. It found one fault: a rewind closed the artifact only once the chat's CLI had ended,
seconds later, so an artifact opened again meanwhile closed by itself. A rewind then closed it as
it changed the conversation, and since 2026-12-26 leaves it open.

So that the next one can be read, the app keeps a journal of the panes (below).

## What happened on 2026-12-17

The installed 1.5.8 closed twice. At 09:22 Windows had promised all the memory it could, 133.9 of
133.9 GB, with its page file unable to grow on a nearly full C:. The part of WebView2 that runs
inside `agent-studio.exe` ended the process when a request was refused, with Chromium's
out-of-memory exception `0xe0000008`. RustDesk and a PowerShell ended in the same minute, while
the app's own allocator waited twice and was granted (`memoryWait`). At 14:10, with memory to
spare, a WSL chat's Monitor ended 4 ms after its reply, and its CLI began a turn by itself. The
reply that took the turn over held none of the chat's messages, and making the prompt it never
sends panicked (`expect("validated conversation")`). The release build aborted at any panic, so
one reply's fault closed the app and every reply with it, and the CLIs left behind ran on with
their tool calls refused. Nothing in `diagnostics/` said why. The place came from the WER dump,
whose crashing thread held a pointer to the panic's location, a constant of the same exe.

The reply that takes such a turn over makes no prompt now, and the release build unwinds. A panic
in a reply's work ends that reply with `Agent Studio hit an internal error:` followed by the
panic's message and place. Its reservations end, and its time and file changes are kept, as after
any failed turn. A panic in a window's request answers its call with the same error, and blocking
work a reply or request started answers its handle with the panic, which the caller already turns
into its error. A panic in the work the app keeps running, such as the watchdog or the
reservations gate, still ends the app (`src-tauri/core/src/panics.rs`). Each panic writes a `panic`
report (below).

## What happened on 2026-12-18 and 2026-12-19

The user reported on 2026-12-20 that "many times when opening a image while the chat is running and
replying it eventually breaks the app and it freezes everything until I reload". Nothing in
`diagnostics/` called it a freeze, since nothing had stopped. The records of the window's last
minutes before such reloads show a page that drew at every check-in, did next to no long tasks and
took hundreds of pointer moves. What happened came from three other files:

- The journal of the claude.ai panes: an image covered the pane at 02:54:10.598 UTC on 2026-12-19,
  and nothing gave it back until the window was built again 104 seconds later.
- Windows' last-access time of the pictures in `tool-output/<run>/<call>/`: one the running reply
  had looked at was read at 02:54:09.727, as the reader opened its call's row.
- The reply's blocks in its chat's file: its next call was an edit, 2.4 seconds later. The day
  before, a picture read at 19:22:33.7 was followed by an edit at 19:22:37.8, and the window was
  built again at 19:23:06.

Those blocks, replayed in a browser with the same picture open, froze the page at the same edit. A
call's row took whether it was open from an attribute, which Svelte writes again with whatever else
of the element changes, and a reply's recorded file changes are part of what each row is drawn
from. So each edit closed the rows the reader had opened, and the picture's dialog was drawn inside
one. An open modal dialog keeps the rest of the window inert whether it is drawn or not: every
press landed on the page's root element, and there was nothing to see or close. Escape would have
closed it. Calls that folded above an open row moved the row instead, which takes a dialog out of
the browser's top layer: the picture then lay over the chat without its scrim, under the composer,
and Escape did nothing.

Driving the page with a mouse and a keyboard while replies streamed found one more: an artifact
that opened by itself beside the chat took Escape from the picture over it. Browsers offer the key
to the dialog opened last alone, and a docked panel is one that is not modal, which refuses it.

What the app does now:

- **The chat has one viewer, drawn beside it** (`src/lib/file-viewer.svelte.ts`), which shows the
  images calls returned too. It keeps the picture until the reader closes it, whatever its reply
  folds, closes or ends.
- **A disclosure is the reader's once it is drawn** (`src/lib/disclosures.ts`): `bind:open` reads
  once how its chat recalls it, and nothing writes it again. `src/lib/chat-recall.test.ts` fails on
  a `<details open={…}>`.
- **A docked panel leaves Escape to the dialog over it** (`leaveEscape` in
  `src/lib/side-panels.ts`).
- **A hidden dialog never costs a reload**: the first press in a window one still holds closes it
  (`releaseHiddenDialogs` in `src/lib/dialog-backdrop.ts`).

To tell this kind from the others: `painted` true, `busyMs` near 0 and many `inputs` up to a
`reload` or `shortcut` record, with no report beside it, is a window that works and whose page
answers nothing. Look for a dialog, not for a stopped process.

## PowerShell does not start

On 2026-12-28 from 18:54 every new PowerShell on the computer stood still before its first line, for
good, while `cmd` and Git Bash ran on. Windows' Defender had hung on a file and crashed (events 5008
and 1000 for `MsMpEng.exe`), and each PowerShell asks it about what it is to run as it begins
(`MPCLIENT.DLL` was the last thing they loaded). The crashed process could not end, since threads of
it waited in the kernel, so Windows started no other. Only a restart of the computer cleared that;
Shut down would not have, since fast startup keeps the kernel. Codex runs every command on Windows in
a PowerShell, and Claude Code those of its PowerShell tool and some hooks, so eight chats waited for
an hour, and nothing in the app said why.

What the app does now (`src-tauri/core/src/powershell.rs`):

- **It looks at each PowerShell a chat starts**, told of by the chat's job object, until that got
  going. One that did nothing at all for 20 seconds and started no program of its own may still only
  sleep, so the app starts one of its own with nothing to do, the same program. Where that uses no
  processor, reads nothing and touches no new memory for 10 seconds, at an age of 20, none starts.
  How long it takes says nothing: builds slow every start. Windows' own PowerShell and the newer one
  (`pwsh`) are told apart by their files.
- **It tells a chat's that waits from one that sleeps** in a command it had long begun, which its user
  must never be offered to stop as one that hangs: it waits only where it touched no more memory than
  the app's own that stands still (measured here, some 15,700 pages until PowerShell asks Defender, and
  19,200 once it runs a command of its own), and began after the last one that got going.
- **The chats it hits say so** ([BACKGROUND.md](BACKGROUND.md#when-powershell-does-not-start)),
  about 45 seconds after the command began, and later ones after 5.
- **It looks once more before it ends one**, as you press **Stop the command**: what did anything since,
  or started a program, runs its command by now and stays, and so does one of which Windows cannot tell
  that now.
- **It asks again every minute**, also where the next one cannot even be started, so that all this ends
  by itself once one starts. Where the last one it asked cannot even be ended none joins it.
- **Nothing of it runs while a chat measures** ([RESERVATIONS.md](RESERVATIONS.md)): what stands
  still then is held for that, and the app's own start would disturb it.

Watched are the commands of replies alone. What a reply left running after its end, what a server it
left running starts, a console you opened with Run and other programs are not, and nor are those inside
WSL, which need no PowerShell of Windows.

## Reports and dumps

Each freeze writes `diagnostics/<UTC time>-<kind>.json`:

| Kind                 | Meaning                                                                           |
| -------------------- | --------------------------------------------------------------------------------- |
| `windowThread`       | A task posted to the window thread waited 10 seconds.                             |
| `windowSilent`       | A shown page stopped calling for 60 seconds; on Windows its window is rebuilt.    |
| `windowNotDrawing`   | A window in front and in use drew nothing for 60 seconds; it is rebuilt.          |
| `windowQueue`        | Tasks could not be posted to the window thread three times in a row.              |
| `windowCalls`        | The page's list of calls it waited on, from its own check.                        |
| `ipcFallback`        | Tauri moved the page's calls to `postMessage`: the failure, the calls sent again. |
| `webviewProcess`     | A WebView2 process failed: its kind, reason, exit code, description and repair.   |
| `memoryWait`         | Allocations waited for memory: how many, the longest wait, the largest request.   |
| `panic`              | A panic: its message and place, its thread, and whether it ended the app.         |
| `replyFollowedAgain` | The page followed a reply again whose events stopped arriving: what it held.      |
| `replyEventFailed`   | The page could not apply a reply's event: its kind and the error.                 |
| `replyRecord`        | The app could not save a reply in its chat: the chat, the run and the error.      |

Reports hold the time, how long the app had waited, the app version and process id, whether the
page last said it was shown, the dump's file name or why none was saved, and
`recoveredAfterMs` once the freeze ended (for `windowNotDrawing`, once a page draws again). A
`memoryWait` report's `memory` also gives the waits
that ended still refused and the memory Windows had promised, and could promise, when the latest
began. A `webviewProcess` report whose failure left the window empty names its `repair`
(`window` or `page`), keeps why the latest attempt failed in `error`, and has `recoveredAfterMs`
once the window or page is back. A `panic` report holds the panic's message and place in
`panic`, its `thread`, and `endedApp`, false when only its reply ended. On Windows a
`windowSilent` report names `window` as its repair
too, with any `error`, and its `recoveredAfterMs` says when the page, or the new window's, called. Only the minidump holds memory: thread stacks, handles
and module lists, no heap. The app keeps the newest 30 reports and 3 dumps, and apart from them
the newest 10 records of the window's last minutes (`<UTC time>-windowMinutes.json`: `reason`
and `samples`, each with its time, the page's `page` part when it came with a check-in,
`inFront`, `userIdleMs` and `windowThreadMs`). Nothing in `diagnostics/` is synced, exported or
sent anywhere.

`claude-pages.log` is the journal of the claude.ai panes (`journal` in
`src-tauri/src/claude_pages.rs`), written off the window thread: a line for each request the page
makes of them, with its number, view and account (the first eight characters of each), the
artifact, the slot or why the view hides its pane (`covered by` the element of the page in the
way, `out of sight`, `closed` by the reader, `gone` with its chat), and what came of it (late,
hidden, left to another view, loaded, shown, starting); then each account's WebView2 as it
answers or fails, each pane made, where Windows has a shown pane from the window's corner in
physical pixels and which windows are shown above it, the accounts kept, closes, process failures
and each browser as it ends. It starts again once it passes a megabyte, keeping the one before as
`claude-pages.old.log`.

The native window (native/) keeps the same file (`native/src/web/journal.rs`), from the panel's side
and the browser's: the account and the artifact in front of each line, then that the page came on
screen, left it or is covered by something that blurs it, or what the panel says of it; each view by
its number as it asks for its browser, is made, shows a page, is shown or hidden and where in the
window, in physical pixels, loads again, loses a process or closes; and each account's WebView2 as it
answers or fails and its browser as it ends. A view draws into the window itself, so nothing can lie
over it unseen, and no other windows are named.

A process cannot safely dump itself while it is stuck, so the watch starts the app's own program
as a helper, `agent-studio.exe --write-minidump <process id> <name>`, which exits before
anything else of the app starts. The helper dumps only a process running its own program, into
its own app data `diagnostics/` folder, under a name made of letters, digits and dashes.

To read a dump, install `minidump-stackwalk` (`cargo install minidump-stackwalk`) and walk it
with Mozilla's converted Windows symbols:

```sh
minidump-stackwalk --symbols-url https://symbols.mozilla.org/ --symbols-cache <cache folder> <dump>
```

Thread 0 is the window thread. Release builds carry no symbols of their own, so the app's frames
show as `agent-studio.exe + offset`; the Windows and WebView2 frames around them name the call the
thread waits in.

## Verification

- `src-tauri/src/badges.rs` tests: the overlay waits for its window, callers return while a
  taskbar call waits, only the newest count follows, and a failed count is set again. The opt-in
  `cargo test --lib overlay_reaches_the_taskbar -- --ignored` shows a window and sets its overlay
  through Explorer from another thread.
- `scripts/window-answers-native-smoke.mjs` drives an isolated build of
  `scripts/native-answers.tauri.json` (CDP 19761): the badge calls return, a shown and then a
  minimized window that answers write no report in 150 seconds, a page's record arrives as a
  `windowCalls` report while a malformed one is refused, and the app's own `--write-minidump`
  dumps the running app but refuses another program, a path as a name and missing arguments.
- `src-tauri/src/watchdog.rs` tests: a shown page is reported silent once and heard again, hidden
  pages and sleep owe no calls, reports keep the newest files, stall records accept only bounded
  command names, and the dump helper refuses other programs and names while writing a real dump.
- `src/lib/window-answers.test.ts`: when a stall begins and ends, hidden checks, and the record
  of waiting calls; each call's name in a header that survives JSON, the fallback noticed once
  with the calls then waiting, and bytes answered raw or as numbers.
- `src-tauri/core/src/api/once.rs` and `src-tauri/src/calls.rs` tests: a copy that arrives while
  the work runs, or after it ended, gets
  its answer (errors too) without running it again, work dropped unanswered tells its copies,
  answers are kept ten minutes and names a day, and only plain short names count.
  `chat_images` tests take image bytes raw or as numbers and refuse anything else, and
  `watchdog.rs` tests write `ipcFallback` and `webviewProcess` reports. A `lib.rs` test keeps
  the `run_agent` future under 16 KB: one of 182 KB overflowed the window thread's stack in a
  debug build as a reply started.
- `scripts/ipc-replay-native-smoke.mjs` drives an isolated build of
  `scripts/native-ipc-replay.tauri.json` (CDP 19831) with a real Codex or Claude reply in a
  disposable folder. Ten seconds into the reply it fails the reply's `run_agent` fetch, or with
  `IPC_REPLAY_QA_KILL=network` ends the app's WebView2 network service. The reply then finishes
  as one reply, the `ipcFallback` report lists `run_agent` among the calls sent again (and the
  `webviewProcess` report names the Network Service), and an image stores and reads back whole
  through `postMessage`. On 2026-10-11 both ways passed with Codex. The same driver on the build
  before this change failed the reply with **This conversation is already responding**, and
  storing an image after the move failed with **Send the image bytes**.
- `src-tauri/core/src/memory.rs` tests: a refused allocation is asked again until granted, the refusal
  stands once its patience runs out, every wait since the last report is counted, a request past
  all the memory Windows can promise never waits, and blocks are the system allocator's. A
  scratch program compiled with `memory.rs` inside a job object limited to 512 MB recreated the
  crash: holding 400 MB, a 256 MiB request ended it with `memory allocation of 268435456 bytes
  failed`; with the app's allocator the request waited 2.4 seconds, until a thread let the 400 MB
  go, and the program went on with one wait reported. `watchdog.rs` writes the `memoryWait`
  report.
- `src-tauri/core/src/panics.rs` tests: a reply's work ends as it returns, its panic becomes its error,
  and a reply's work inside another's ends with its error while the outer goes on. In a process
  of its own with the app's hook, a panic in a reply's work ends that reply with its message and
  place and the process goes on, and so does a panic in blocking work the reply started, whose
  handle answers with an error; blocking work no reply started ends the process with its panic;
  each leaves its `panic` report. Every command's body is caught and no blocking work starts
  outside `panics.rs`. `calls.rs` tests: a call whose work panics answers with its error, and so
  do its copies. `runner_claude_tests.rs` takes over a parked CLI's turns with the request the
  app makes (`peer_replies::template`), which holds none of the chat's messages.
- `workspace_file.rs` (in `lib.rs` until 2026-12-07): conversations stay the text they came as
  through later saves, a refused or failed save leaves what is saved, a version 2 file is backed up
  once, and the check of a sent conversation refuses exactly what a `Value` parse refuses. On a copy of the 175 MB workspace a whole save and three saves of its largest
  conversation (9.8 MB) wrote the file `serde_json` would; in a debug build the saves took
  0.3 seconds each, against 5.9 seconds for the copy and encoding they replace.
- `src-tauri/src/window_recovery.rs` tests: only an ended browser process or page renderer needs
  a repair, pauses double while failures keep coming and start over after five quiet minutes, and
  the new window shows as the old one did (one hidden in the tray stays hidden, a maximized one is
  maximized before it shows and a minimized one minimized after), a silent page's repair ends the
  browser process of its own window and of no other (a stand-in process, ended with Chromium's
  exit code 1, and no failure when it had ended already), and a free async runtime answers the
  check. `badges.rs` tests: a window built again gets the count on its own taskbar button.
  `watchdog.rs` tests write the `repair`, and keep a silent page's repair, error and recovery,
  written from two threads, in one report. A `reply_feed.rs` test keeps an ended reply's events
  longer than the longest search for and repair of a silent page.
- `scripts/webview-recovery-native-smoke.mjs` drives an isolated build of
  `scripts/native-webview-recovery.tauri.json` (CDP 19891) with a real Codex reply running
  `Start-Sleep -Seconds 30` in a disposable folder, in a maximized window. Ending the app's
  WebView2 browser process brings the window back maximized, drawn by a new browser process of the
  same app process; the reply, still running and its chat in Active, ends in the new page with its
  answer and calls, and the window restores to its earlier place and size. Ending the page's
  renderer then loads the page again. Each failure leaves a `webviewProcess` report with its
  repair and `recoveredAfterMs`. On 2026-10-23 it passed: the window was back 1.8 seconds after
  its browser process ended (1,423 ms in the report) and the page 2.4 seconds after its renderer
  ended (2,005 ms). It then suspends the browser process as a reply runs
  `Start-Sleep -Seconds 15`, which leaves every WebView2 process alive and the page drawing with
  nothing passing, as at 13:08. The same day the window was back 64.4 seconds later, drawn by a
  new browser process with none of the old one's left behind; the reply, which ended meanwhile,
  showed its answer in the new page; the `windowSilent` report (60,024 ms) had `repair: window`
  and `recoveredAfterMs` 65,234, and WebView2's report of the ended browser process no repair.
- `tests/window-answers.spec.ts`: the banner appears and clears and the stall is recorded; a reply
  starts while its save goes unanswered and the save warning clears; Close closes while the draft
  save goes unanswered.
- A native check app built around `watchdog.rs`, whose synchronous command held its window thread
  for 25 seconds, produced a `windowThread` report after 10 seconds, a 1.1 MB dump whose thread 0
  stack walked to `KERNELBASE.dll!WaitForSingleObjectEx` under that command, and
  `recoveredAfterMs` once the thread returned.
- `src-tauri/src/window_health.rs` tests: a window in front and in use that draws nothing for a
  minute is built again once, until a page draws; hidden, minimized or silent windows start the
  count again, and nobody at the computer leaves the window alone; the record keeps ten minutes and
  names its reason. `watchdog.rs` tests keep records apart from reports and the chat a page opens
  again, `page_guard.rs` takes Ctrl+R alone, and `window_recovery.rs` finds a desktop of its own is
  not the keyboard's. `src/lib/window-health.test.ts` and `tests/window-health.spec.ts` cover the
  page's side: frames, input, busy time, the save before a reload and the chat opened again.
- `scripts/window-health-native-smoke.mjs` drives an isolated build of
  `scripts/native-window-health.tauri.json` on a desktop of its own (`hidden-desktop.mjs`), with
  Claude Code played by `artifact-opens-cli-fixture.mjs`. On 2026-12-09 it saw the page report
  frames, none while its WebView2 GPU process was held still (`NtSuspendProcess`) and the page ran
  on, and frames again after; a window whose browser process was ended came back with its chat
  open; and the record written at the quit. With `--on-screen` it then starts the app on the user's
  desktop and, once nobody has used the computer for 15 seconds, brings it to the front for some
  seconds: Ctrl+R and Reload window built the window again with its chat open, Ctrl+R was the app's
  only while its window was in front, and Quit in the tray menu wrote its record.
