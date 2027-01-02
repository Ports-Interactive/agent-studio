# When something freezes, crashes or went wrong

How to find what happened on the owner's computer from what it kept, without guessing and without reading more of their chats than you need.

## Before you look for the cause

- **See which version runs.** The owner runs the installed app, the betas of 2.0: `(Get-Process agent-studio).Path` and its `ProductVersion`. Then
  look whether the mend is there already: `git log origin/beta..origin/2.0`, for a stable 1.x `git log origin/main..origin/development`. If it is,
  name the commit and say that no release has it yet.
- **What they call an impression was a real fault each time.** Measure it the way they met it, on a computer as busy as theirs.
- **Does PowerShell start at all?** `timeout 15 powershell -NoProfile -Command 1`. Where it hangs, so does every check that drives a hidden desktop
  ([below](#powershell-does-not-start)).
- **Look for the moment in several places.** What broke the app rarely wrote it down itself. Put the times beside one another: they tell the order,
  and the order tells the cause.

## Where a moment leaves traces

App data is `%LOCALAPPDATA%\com.vinicius.agentstudio`. Read ids, shapes and times, never what a chat says.

| What | What it tells |
| --- | --- |
| `diagnostics/` in app data | what the app itself noticed ([below](#the-reports)) |
| `chats/<chat id>.<n>.json` | the chat as it was last written whole, which makes a new number: `workspace.json` names the one that counts. Copy it at once, and read the copy |
| `chat-additions/<chat id>.<n>.jsonl` | what its running reply came to since, a line for each save; `savedChat` in `scripts/saved-files.mjs` reads both as one |
| `tool-output/<run>/<call>/` | what a call returned; when a picture there was last opened is when somebody looked at it |
| the CLI's own record | what the agent really did: [reading-a-cli.md](reading-a-cli.md) |
| `EBWebView\Crashpad\reports` | dumps of the browser beneath 1.x's window, whose keys name the reason. `artifacts/desktop-oom/crashpad-keys.mjs` in the owner's own checkout, where Git leaves it out, prints them: `node <that> <dmp>` |
| `EBWebView\Default\Local Storage\leveldb` | when 1.x's page last wrote anything, so that it still ran |
| `%LOCALAPPDATA%\CrashDumps` | Windows' dump of the app when it ended by itself |
| Windows' event log | 1000 a crash, 5008 Defender. On most days this computer also logs `Tcpip` 4231 and 4266 (no free port) and, nine to seventeen times, `LiveKernelEvent` 141 (the graphics driver reset) without any harm: neither is the cause only because it stands near the moment |

### Finding a reply

- In a chat's file a comment is `{"type":"activity","text":…,"progress":…}`, the answer a `markdown` block, and a call
  `{"type":"activity","tool":{…}}` with `detail`, `command`, `startMs` (from the reply's start) and `elapsedMs`. The plan is in the message's
  `plan.steps`.
- A picture names its reply by time: the `startMs` of something that still runs, plus the time shown on it, is how long the reply had run.

### Which version of an artifact a pane showed

Three records tell it without a sign-in.

- **The pane's cache,** `claude-ai/<account>/EBWebView/Default/Cache/Cache_Data` in app data: the files of an artifact come from
  `https://<artifact>.frame.claudeusercontent.com/_f/<version>/…`, and the first number of a version is when it was published (Unix time). When an
  entry was made says when that version was first loaded. When it was last used says nothing.
- **Each publish** in Claude Code's session files under `~/.claude/projects`: the results of `publish_files`, `edit_version` and
  `declare_capabilities` have `version` and `slug`. The saved chats have only what the app recognized.
- **`diagnostics/claude-pages.log`:** when each pane was made, showed a page, was hidden and by what, and where it lay. The first eight letters of an
  id stand for it.

claude.ai's own page keeps the version its reader has used for up to 20 minutes.

### A Claude account that is signed out

A Claude login ends about 30 days after its sign-in, whatever the app does, and that shows only at the next renewal. Tell it from a lost one without
reading a credential: `claude auth status` names a live login's `loginExpiresAt`, the time of the profile's `.credentials.json` says when it ended,
and `grep -c -E '"loginEnded": ?"time_limit"' <file>` is 1 where its time was up. Never print the file.

### A WSL distribution that starts nothing

`wsl -d Ubuntu --exec /bin/echo alive` hangs, while `wsl --list --verbose` says Running and `wsl --system` answers. To look inside, run a script from
`/mnt/c` with `wsl --system --user root --exec sh <script>`: it sees the distribution's processes, and `/proc/<pid>/syscall` says what each waits for.
Once `init-systemd` waited in `poll` for good, and why was never found. `wsl --terminate <distribution>` ends it, and with it all that runs there: ask
the owner first.

## The reports

`diagnostics/<UTC time>-<kind>.json`, the newest 30, and apart from them 3 dumps and 10 records of the window's last minutes.

| Kind | Who writes it | What it means |
| --- | --- | --- |
| `windowThread` | both | the window's thread left a task waiting for 10 seconds; has a dump |
| `windowNotDrawing` | both | a window in front and in use drew nothing for a minute, and was built again |
| `memoryWait` | both | Windows refused memory, and the app waited: how often, how long, for how much, and what Windows had promised by then |
| `panic` | both | a fault in Rust, with its place; `endedApp` is false where only its reply ended |
| `replyRecord` | both | a reply could not be saved in its chat |
| `windowSilent` | 1.x | the page stopped calling for a minute, and its window was built again; has a dump |
| `windowQueue` | 1.x | the window's thread took no tasks, three times in a row |
| `windowCalls` | 1.x | the page's own list of calls that nobody answered. A reply's call stays open for its whole length, so it stands in each |
| `ipcFallback` | 1.x | Tauri sent all open calls again by another way |
| `webviewProcess` | 1.x | a process of WebView2 failed: which, why and what was done |
| `replyFollowedAgain`, `replyEventFailed` | 1.x | the page lost a reply's events and took it up again, or could not show one |

`recoveredAfterMs` is there once it was over, `repair` what was done, and `error` why the last try failed. Time in which the computer slept counts for
nothing.

**`-windowMinutes.json`** is written as the app quits, updates or builds its window again, with its `reason`. It has a sample every 5 seconds: whether
the window drew (`painted`), how much input reached it (`inputs`), whether it was in front, how long nobody had used the computer (`userIdleMs`) and
how long the window's thread took (`windowThreadMs`); in 1.x also how busy the page was (`busyMs`).

**A dump** has the threads' stacks, handles and modules, and no heap. Read it with `minidump-stackwalk` (`cargo install minidump-stackwalk`):

```sh
minidump-stackwalk --symbols-url https://symbols.mozilla.org/ --symbols-cache <cache folder> <dump>
```

Thread 0 is the window's. Release builds carry no symbols, so the app's own frames are `agent-studio.exe + offset`; the frames of Windows and WebView2
around them name the call a thread waits in. A crash that names nothing: the crashing thread of Windows' dump holds a pointer to the panic's place, a
constant in the same program.

## Which kind of trouble it is

| What you find | What it was each time |
| --- | --- |
| The window draws and takes typing, and nothing it asks for happens | Its thread, or the way to the app, stands still: `windowThread` or `windowSilent` |
| `painted` true, `busyMs` near 0, many `inputs` up to a `reload`, and no report | A window that works, whose page answers nothing: look for a dialog that is open and not drawn, never for a process |
| A picture that no longer changes while replies run on, every process alive | WebView2 or the graphics stopped drawing: `windowNotDrawing` |
| 1.x's window empty in its background color, `browserProcessExited` | The browser's process ended. In its dump `SharedMemoryRegionCreationFailure … 1455` means that Windows had no memory left to promise |
| `renderProcessExited` with `outOfMemory` within seconds of every load, `stringify` under `sendIpcMessage` in the dump | One call writes too much as one text. A page's text holds 536,870,888 characters at most |
| The app gone with `0xc0000409` | Rust ended it: a refused allocation or a panic. With `0xe0000008` it was the part of WebView2 inside the app that was refused memory |
| Two replies fail at the very same moment while their CLIs work on | A call that came twice: look for `ipcFallback` right before |
| Other programs ended in the same minute, as RustDesk or Explorer | The computer, not the app |

**Memory runs out by promise, not by use.** Windows refuses once what it has promised reaches its limit (RAM and page file), often with gigabytes
free, and raises that limit only while programs press against it. A page file on a full disk cannot grow. The dumps' counters and `memoryWait` have
both numbers, and mostly another chat's build, game or test took it.

**Nothing in `diagnostics/`** means that no watch looks at what went wrong. Find it by the other traces, replay the reply's saved blocks in a browser
or a real window, and then add what would have told you.

## PowerShell does not start

Seen on 28 December 2026: from one minute on every new PowerShell stood still before its first line, for good, while `cmd` and Git Bash ran on.
Windows' Defender had hung on a file and crashed (events 5008 and 1000 for `MsMpEng.exe`). Each PowerShell asks it about what it is to run, and the
crashed process could not end, since threads of it waited in the kernel, so Windows started no other.

- **Only a restart helps. Shut down does not:** fast startup keeps the kernel.
- Codex runs every command on Windows in a PowerShell, Claude Code those of its PowerShell tool and some hooks. In 2.0 the chats that wait say so
  themselves ([Desktop](../promises/desktop.md#commands-that-wait-for-powershell-20-on-windows)).
- Until the restart work through Git Bash and Node.

## The app says that Windows redirects its data

A program started from inside a packaged one, as from Codex or from a shell of the Claude app, may write into that program's private `LocalCache`
without knowing it. The app looks for that before it reads anything, and does not open. From such a place start one that is built already with:

```sh
npm run start:windows                                    # src-tauri/target/debug, with npm run dev running
npm run start:windows -- -Executable "<path>"            # another build
npm run start:windows -- -CheckOnly                      # only the look at the storage
npm run start:windows -- -Executable "<path>" -SecondInstance   # a second start, which has to hand over
```

It goes through a task of Windows' scheduler that is removed at once, and leaves its result in `artifacts/startup/`. If it did not say that the app
started, look at the process before you try again. **Where data already lies in both places, keep both copies as they are,** and never rewrite an
installation's id or its chats to make the wrong one look right.

## Making it happen

Each of these says at its top what it does and how to build for it. They run beside the owner's app ([real-app.md](real-app.md)).

| What | How |
| --- | --- |
| **2.0:** chats, tray, a second start, Ctrl+R | `node scripts/native-window-smoke.mjs` |
| **2.0:** a stop, a PowerShell that hangs, a restart up to its dry run | `node scripts/native-stops-smoke.mjs` |
| **1.x:** the browser's process ended, its renderer ended, and all alive with nothing passing | `scripts/webview-recovery-native-smoke.mjs` |
| **1.x:** a picture that stands still and the record of the last minutes | `scripts/window-health-native-smoke.mjs`. Ctrl+R only with `--on-screen`, which brings a window to the front on the owner's own screen once nobody has used the computer for a while: ask them first |
| The start that Windows redirects | start a build of your own from a shell of Codex: it has to refuse and to write nothing. Then with `start:windows`: it has to open, and with the same chats at the next start |
| **1.x:** calls nobody answers, and the dump's helper | `scripts/window-answers-native-smoke.mjs` |
| **1.x:** all open calls sent twice | `scripts/ipc-replay-native-smoke.mjs` |
| **1.x:** chats of hundreds of megabytes | `scripts/storage-parts-native-smoke.mjs` |

To hold a process still without ending it, suspend it (`NtSuspendProcess`), as these do. To make memory run out for one program alone, start it in a
job object with a limit.
