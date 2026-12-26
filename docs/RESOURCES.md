# CPU, memory and GPU in the sidebar

Requested 2026-12-16: "add a small CPU, memory and GPU tracker on the side menu, also separate
between what comes from Agent Studio (and it's agents, commands, etc) and everything else, by
clicking on it you can get full details".

## What it shows

The desktop sidebar's footer shows three meters, CPU, memory and GPU from the left
(`src/lib/components/ResourceTracker.svelte`): each is the whole computer's use in gray, with Agent
Studio's part of it over it in the accent. Its hover and its accessible name give both, in full. A
computer whose GPU cannot be read shows the first two.

Settings → Appearance chooses how they show, on each device (requested 2026-12-16: "a smaller
version of it which shows on the same row as the bottom side menu button, and a version where it's
just a button", then "Show the compacted version by default"): Compact, the default, three slim level
meters filling upwards among the footer's buttons, since bars stacked there read as a menu; Full, a
row of their own above the buttons, with their names and the computer's values; Button, a button
alone, whose hover still tells the numbers; or Off, which shows nothing and reads nothing. The choice
is `resourceMeters` in `agent-studio.appearance`, kept only when it is not Compact.

In 2.0's window Customize → Foot of the sidebar → This computer has Compact, Same row and Full,
`meters` in `agent-studio.look` (`compact`, `row`, `bars`; `native/src/resources/mod.rs`). 2.0.2 had
lost Full, and a look it kept takes 1.x's choice over once (2026-12-26: "is there a way to make the
usage bars like horizontal bars?", then "Yes, adapting to the new design"). Same row has Full's bars
among the buttons, as wide as those leave room ("Can you add option where it's on the same row as the
rest? (rather than 2 rows)").

A press opens Resources (`ResourcesDialog.svelte`):

- A tile for each, with its last ten minutes as a chart, Agent Studio's part under the rest, and both
  parts' values. A gap in a chart is a time the window was not seen.
- Who uses what, by CPU, memory, GPU and GPU memory, sorted by any of them: Agent Studio's own (the
  App, which is `agent-studio.exe`, its window's WebView2 processes and what it runs for no chat, such
  as the CLIs that write titles, then each chat, workflow command, screen job and merge train, named
  as Reservations names them), then everything else (your programs, the system, WSL, the Claude app, and Claude Code and
  Codex outside Agent Studio). Each row opens on its programs, a program's processes together, the
  first eight and then all of them, with what a chat's processes that ended between two readings used
  and, for a WSL chat, what its launch ran inside the distribution. A chat opens from its row.
- Each GPU, by the name DXGI gives it: its use, Agent Studio's part, its memory and Agent Studio's,
  and each kind of engine at work.

Desktop only, and never on a server host, whose window nobody sees. The Viewer has no computer of
its own. macOS has no reading of the computer yet, so it shows none; Linux shows CPU and memory.

## Whose a process is

As reservations tell it ([RESERVATIONS.md](RESERVATIONS.md), "Whose a process is"):
`machine::Owners` names each process the chat's whose job it is in, or whose CLI started it,
Agent Studio's when the app started it, and otherwise a session's outside Agent Studio, WSL's, the
system's or the user's. Agent Studio's part is the App's and every chat's.

## How it is read

A shown window asks every two seconds (`ResourceWatch` in `src/lib/resource-watch.svelte.ts`, the
`resource_usage` command, `src-tauri/core/src/resources.rs`), one ask at a time, and asks again at once
when it shows again. The app reads the computer at most once every 1.8 seconds, and only while the
window can be seen (`window_recovery::shown`: visible, not minimized, and on the desktop the
keyboard uses, so not while the screen is locked): a window hidden in the tray tells its page it is
still visible ([BACKGROUND.md](BACKGROUND.md)), so the page's own check is not enough. An ask
nothing can measure from, the first or one after ten seconds without a reading, reads twice, half a
second apart.

- Processes: one `NtQuerySystemInformation` call (`machine::read_all`) gives every process's CPU
  time, private working set, which Task Manager shows as its memory and which shared pages do not
  count twice in, start and session, protected processes such as `vmmemWSL` included. A process
  that began between two readings counts all its time.
- Chats: a chat's job tells all it ran (`JobObjectBasicAccountingInformation`), processes that ended
  between two readings included, where the same CLI ran in both; its programs are its processes'
  own, and the rest shows as Ended processes.
- CPU and memory in all: `GetSystemTimes` and `GlobalMemoryStatusEx`, whose parts that no process
  holds (interrupts, the kernel's memory, caches) are everything else's.
- GPU: Windows' GPU counters, as Task Manager reads them (`resources/gpu.rs`). A GPU's use is its
  busiest engine's, and Agent Studio's part its own share of that engine; an owner's or a program's
  use is its own busiest engine's. A process's GPU memory is its local usage, since its dedicated
  usage counts what it shares (14.6 GB for the window manager on a card using 2.6 GB, found
  2026-12-16), and a GPU's memory in use is the adapter's dedicated usage. Opening the counters takes
  about a second, once; a reading, a few milliseconds.
- WSL: while WSL chats have a CLI running, every ten seconds in the background, one reading at a time
  in each distribution, `wsl-usage.sh` finds its launches' processes by the job in their environment
  with one `grep` over every process's, cheap where the reservations' reading loops in bash over
  each. What they used since the reading before, the time of the children they waited for included
  and a child that ended counted once, moves from WSL's virtual machine to its chat, never more than
  the machine ran meanwhile. A reading older than thirty seconds no longer counts.

What it reads stays in the app's memory: the last ten minutes' totals, for the charts, and nothing of
it is saved, synced or exported. Its own reading counts in the App's part.

## Not yet

- macOS: no reading of the computer.
- Linux: no GPU.
- WSL: its GPU use stays WSL's.
